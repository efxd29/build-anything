#!/usr/bin/env bash
# Buktikan launcher Zalith 1 benar-benar kebuka di emulator sebelum APK
# diterbitkan ke Ben. Build hijau saja tidak cukup (build #5 hijau tapi
# crash "terus berhenti" di HP Ben). Screenshot + logcat disimpan sebagai
# artefak CI; step ini gagal -> APK tidak diterbitkan.
set -u
SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-/usr/local/lib/android/sdk}}"
export ANDROID_SDK_ROOT="$SDK_ROOT" ANDROID_HOME="$SDK_ROOT"
APK="${1:-/tmp/minecraft.apk}"
OUT="${2:-/tmp/launcher-verify}"
mkdir -p "$OUT"
SDKMANAGER=""
for cand in "$SDK_ROOT/cmdline-tools/latest/bin/sdkmanager" "$SDK_ROOT"/cmdline-tools/*/bin/sdkmanager; do
  if [ -x "$cand" ]; then SDKMANAGER="$cand"; break; fi
done
test -n "$SDKMANAGER" || { echo "sdkmanager tidak ditemukan"; exit 1; }
yes | "$SDKMANAGER" --sdk_root="$SDK_ROOT" --licenses > /dev/null 2>&1 || true
"$SDKMANAGER" --sdk_root="$SDK_ROOT" "emulator" "platform-tools" \
  "system-images;android-34;google_apis;x86_64" || exit 1
# KVM di runner GitHub
echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' | sudo tee /etc/udev/rules.d/99-kvm4all.rules > /dev/null || true
sudo udevadm control --reload-rules || true
sudo udevadm trigger --name-match=kvm || true
export PATH="$SDK_ROOT/emulator:$SDK_ROOT/platform-tools:$SDK_ROOT/cmdline-tools/latest/bin:$PATH"
echo no | avdmanager create avd -n verify -k "system-images;android-34;google_apis;x86_64" --force || exit 1
emulator -avd verify -no-window -no-audio -no-boot-anim -gpu swiftshader_indirect \
  -no-snapshot -camera-back none -camera-front none > "$OUT/emulator.log" 2>&1 &
EMU_PID=$!
adb wait-for-device
for i in $(seq 1 60); do
  [ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = "1" ] && break
  sleep 5
done
adb shell getprop sys.boot_completed | tee "$OUT/boot.txt"
PKG="com.movtery.zalithlauncher"
if ! adb install -r -g "$APK" > "$OUT/install.log" 2>&1; then
  cat "$OUT/install.log"
  if grep -q "NO_MATCHING_ABIS\|INSTALL_FAILED" "$OUT/install.log"; then
    echo "APK arm64 tidak bisa dipasang di emulator x86_64, build varian x86_64 buat verifikasi launcher"
    (cd minecraft-rust/zalith1 && ./gradlew --no-daemon :ZalithLauncher:assembleRelease -Darch=x86_64) || exit 1
    XAPK=$(find minecraft-rust/zalith1/ZalithLauncher/build/outputs/apk -name "*x86_64*.apk" | head -1)
    test -n "$XAPK" || exit 1
    adb install -r -g "$XAPK" > "$OUT/install-x86.log" 2>&1 || { cat "$OUT/install-x86.log"; exit 1; }
  else
    exit 1
  fi
fi
adb logcat -c || true
adb shell am start -n "$PKG/com.movtery.zalithlauncher.ui.activity.SplashActivity" | tee "$OUT/start.log"
sleep 20
adb shell pidof "$PKG:launcher" > "$OUT/pid.txt" 2>&1 || adb shell pidof "$PKG" > "$OUT/pid.txt" 2>&1 || true
adb shell dumpsys activity activities > "$OUT/activity.txt" 2>&1 || true
adb exec-out screencap -p > "$OUT/launcher.png" || true
adb logcat -d > "$OUT/logcat.txt" 2>&1 || true
grep -E "topResumedActivity|ResumedActivity" "$OUT/activity.txt" | head -5 | tee "$OUT/resumed.txt" || true
FAIL=0
[ -s "$OUT/pid.txt" ] || { echo "FAIL: proses launcher tidak hidup"; FAIL=1; }
grep -q "zalithlauncher" "$OUT/resumed.txt" || { echo "FAIL: activity launcher bukan yang teratas"; FAIL=1; }
if grep -A5 "FATAL EXCEPTION" "$OUT/logcat.txt" | grep -q "zalithlauncher"; then
  echo "FAIL: FATAL EXCEPTION launcher di logcat"; FAIL=1
fi
ls -lh "$OUT"
adb emu kill || true
kill "$EMU_PID" 2>/dev/null || true
exit "$FAIL"
