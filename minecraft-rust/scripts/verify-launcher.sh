#!/usr/bin/env bash
# Buktikan launcher Zalith 1 benar-benar kebuka di emulator sebelum APK
# diterbitkan ke Ben. Build hijau saja tidak cukup (build #5 hijau tapi
# crash "terus berhenti" di HP Ben). Screenshot + logcat disimpan sebagai
# artefak CI; step ini gagal -> APK tidak diterbitkan.
#
# Emulatornya dinyalakan reactivecircus/android-emulator-runner di
# workflow (pola yang terbukti di horizon-emulator-smoke.yml repo yang
# sama), BUKAN manual di skrip ini: cara manual lama (sdkmanager +
# avdmanager + emulator & + adb wait-for-device tanpa batas) menggantung
# 92 menit di run #6 sampai job kena timeout 120 menit dan cancelled,
# padahal APK release sudah jadi. Skrip ini hanya install + launch +
# cek, dan semua perintah adb diberi timeout tegas supaya kegagalan
# berikutnya gagal cepat dengan bukti, bukan menggantung.
# APK yang dipasang varian x86_64 khusus emulator (dibangun di step
# sebelumnya); APK arm64 yang diterbitkan ke Ben tidak diubah.
set -u
APK="${1:-/tmp/minecraft-x86_64.apk}"
OUT="${2:-/tmp/launcher-verify}"
mkdir -p "$OUT"
PKG="com.movtery.zalithlauncher"
echo "[verify] APK=$APK OUT=$OUT"
test -f "$APK" || { echo "FAIL: APK verifikasi tidak ada: $APK"; exit 1; }
ls -lh "$APK"

timeout 60 adb wait-for-device || { echo "FAIL: adb wait-for-device timeout"; exit 1; }
timeout 15 adb shell getprop sys.boot_completed | tee "$OUT/boot.txt" || true

# Pelajaran smoke Horizon: Pixel Launcher bawaan image google_apis bisa
# ANR dan dialognya menutup layar; matikan sebelum launch (launcher kita
# diluncurkan eksplisit, tidak butuh home launcher).
timeout 30 adb shell pm disable-user --user 0 com.google.android.apps.nexuslauncher || true
timeout 15 adb shell settings put secure immersive_mode_confirmations confirmed || true

if ! timeout 180 adb install -r -g "$APK" > "$OUT/install.log" 2>&1; then
  cat "$OUT/install.log"
  echo "FAIL: adb install gagal/timeout"
  exit 1
fi
cat "$OUT/install.log"

timeout 15 adb logcat -c || true
timeout 30 adb shell am start -n "$PKG/com.movtery.zalithlauncher.ui.activity.SplashActivity" | tee "$OUT/start.log"
sleep 20
timeout 15 adb shell pidof "$PKG:launcher" > "$OUT/pid.txt" 2>&1 || \
  timeout 15 adb shell pidof "$PKG" > "$OUT/pid.txt" 2>&1 || true
timeout 30 adb shell dumpsys activity activities > "$OUT/activity.txt" 2>&1 || true
timeout 30 adb exec-out screencap -p > "$OUT/launcher.png" || true
timeout 30 adb logcat -d > "$OUT/logcat.txt" 2>&1 || true
grep -E "topResumedActivity|ResumedActivity" "$OUT/activity.txt" | head -5 | tee "$OUT/resumed.txt" || true
echo "[verify] pid: $(cat "$OUT/pid.txt" 2>/dev/null)"

FAIL=0
[ -s "$OUT/pid.txt" ] || { echo "FAIL: proses launcher tidak hidup"; FAIL=1; }
grep -q "zalithlauncher" "$OUT/resumed.txt" || { echo "FAIL: activity launcher bukan yang teratas"; FAIL=1; }
if grep -A5 "FATAL EXCEPTION" "$OUT/logcat.txt" | grep -q "zalithlauncher"; then
  echo "FAIL: FATAL EXCEPTION launcher di logcat"; FAIL=1
fi
if [ "$FAIL" != "0" ]; then
  echo "[verify] === FATAL EXCEPTION (dari logcat) ==="
  grep -A 30 "FATAL EXCEPTION" "$OUT/logcat.txt" | head -n 60 || true
fi
ls -lh "$OUT"
exit "$FAIL"
