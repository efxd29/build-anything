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

# First-run bersih: hapus instalasi lama supaya layar awal benar-benar
# first-run (bukan sisa data build sebelumnya).
timeout 60 adb uninstall "$PKG" > "$OUT/uninstall.log" 2>&1 || true
if ! timeout 180 adb install -g "$APK" > "$OUT/install.log" 2>&1; then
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

# Bukti UI first-run: dump hierarchy halaman utama. Wajib tampil versi
# tertanam 26.4.1, dan TIDAK boleh ada layar authlib-injector /
# Agree and Install / "No versions installed".
dump_ui() {
  timeout 30 adb shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1 || return 1
  timeout 30 adb exec-out cat /sdcard/ui.xml > "$1" 2>/dev/null
  [ -s "$1" ]
}
for i in 1 2 3 4 5 6; do
  dump_ui "$OUT/ui-home.xml" && grep -q "26.4.1" "$OUT/ui-home.xml" && break
  sleep 5
done
timeout 30 adb exec-out screencap -p > "$OUT/home.png" || true
echo "[verify] teks UI halaman utama:"
grep -o 'text="[^"]*"' "$OUT/ui-home.xml" 2>/dev/null | sort -u | head -40 || true

# Tap nama versi di halaman utama -> daftar versi (Version Management).
# Koordinat diambil dari bounds node teks 26.4.1 di dump, bukan tebakan.
TAP=$(python3 - "$OUT/ui-home.xml" <<'PYEOF'
import re, sys
try:
    xml = open(sys.argv[1], encoding="utf-8", errors="ignore").read()
except Exception:
    sys.exit(0)
for m in re.finditer(r'text="26\.4\.1"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', xml):
    x = (int(m.group(1)) + int(m.group(3))) // 2
    y = (int(m.group(2)) + int(m.group(4))) // 2
    print(x, y)
    break
PYEOF
)
echo "[verify] tap versi di: $TAP"
if [ -n "$TAP" ]; then
  timeout 15 adb shell input tap $TAP || true
  sleep 5
  dump_ui "$OUT/ui-versions.xml" || true
  timeout 30 adb exec-out screencap -p > "$OUT/versions.png" || true
  echo "[verify] teks UI daftar versi:"
  grep -o 'text="[^"]*"' "$OUT/ui-versions.xml" 2>/dev/null | sort -u | head -40 || true
fi
echo "[verify] pid: $(cat "$OUT/pid.txt" 2>/dev/null)"

FAIL=0
[ -s "$OUT/pid.txt" ] || { echo "FAIL: proses launcher tidak hidup"; FAIL=1; }
grep -q "zalithlauncher" "$OUT/resumed.txt" || { echo "FAIL: activity launcher bukan yang teratas"; FAIL=1; }
grep -q "26.4.1" "$OUT/ui-home.xml" 2>/dev/null || { echo "FAIL: halaman utama tidak menampilkan 26.4.1"; FAIL=1; }
if grep -qiE "authlib-injector|Agree and Install|No versions installed|No version!" "$OUT/ui-home.xml" 2>/dev/null; then
  echo "FAIL: halaman utama masih menampilkan authlib/Agree/No versions"; FAIL=1
fi
grep -q "26.4.1" "$OUT/ui-versions.xml" 2>/dev/null || { echo "FAIL: Version Management tidak menampilkan 26.4.1"; FAIL=1; }
grep -q "Horizon Rust" "$OUT/ui-versions.xml" 2>/dev/null || { echo "FAIL: Version Management tidak menampilkan Horizon Rust"; FAIL=1; }
if grep -qiE "authlib-injector|Agree and Install" "$OUT/ui-versions.xml" 2>/dev/null; then
  echo "FAIL: daftar versi masih menampilkan authlib/Agree"; FAIL=1
fi
# Branding lama wajib hilang total dari teks yang tampil (package name
# internal di atribut dump tidak dihitung, hanya text="...").
for UI in "$OUT/ui-home.xml" "$OUT/ui-versions.xml"; do
  if grep -o 'text="[^"]*"' "$UI" 2>/dev/null | grep -qi "zalith"; then
    echo "FAIL: teks UI $UI masih mengandung Zalith"; FAIL=1
  fi
done
if grep -A5 "FATAL EXCEPTION" "$OUT/logcat.txt" | grep -q "zalithlauncher"; then
  echo "FAIL: FATAL EXCEPTION launcher di logcat"; FAIL=1
fi
if [ "$FAIL" != "0" ]; then
  echo "[verify] === FATAL EXCEPTION (dari logcat) ==="
  grep -A 30 "FATAL EXCEPTION" "$OUT/logcat.txt" | head -n 60 || true
fi
ls -lh "$OUT"
exit "$FAIL"
