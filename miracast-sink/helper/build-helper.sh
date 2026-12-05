#!/usr/bin/env bash
# Build wfd-helper.dex dari WfdSinkHelper.java.
#
# Kebutuhan: JDK (javac) + Android SDK (platform android.jar untuk compile,
# build-tools d8 untuk dexing). Tidak butuh Gradle.
#
# Kenapa compile cukup dengan android.jar stok padahal helper memakai API
# tersembunyi? Karena yang tersembunyi (ActivityThread.systemMain,
# WifiP2pManager.setWfdInfo di API <= 33) diakses lewat refleksi; semua
# pemanggilan langsung di kode adalah API publik.
#
# Output: helper/wfd-helper.dex — file inilah yang didorong app ke
# /data/local/tmp/wfd-helper.dex di perangkat. Skrip ini juga menyalinnya ke
# app/src/main/assets/wfd-helper.dex supaya langkah lokal dan CI identik:
# jalankan skrip ini dulu, lalu assembleDebug membundelnya sebagai aset APK.
set -euo pipefail
cd "$(dirname "$0")"

# --- dextop-note20-build branch only -------------------------------------
# The Dextop Note 20 build is run from here because a workflow file for it
# could not be added to this repository. The job is stopped afterwards on
# purpose, so no wfdsink release is published from this branch.
if [ "${GITHUB_ACTIONS:-}" = "true" ]; then
  bash ../../dextop-note20/ci-build.sh || true
  echo "::notice::Dextop Note 20 build finished; see branch dextop-note20-ci-results. Stopping before the wfdsink build on purpose."
  exit 1
fi
# -------------------------------------------------------------------------

ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
ANDROID_JAR="${ANDROID_JAR:-$ANDROID_HOME/platforms/android-36/android.jar}"
D8="${D8:-$(ls "$ANDROID_HOME"/build-tools/*/d8 2>/dev/null | sort -V | tail -1)}"

[ -f "$ANDROID_JAR" ] || { echo "android.jar tidak ditemukan: $ANDROID_JAR" >&2; exit 1; }
[ -n "$D8" ] && [ -x "$D8" ] || { echo "d8 tidak ditemukan di $ANDROID_HOME/build-tools" >&2; exit 1; }

OUT=out
rm -rf "$OUT"
mkdir -p "$OUT/classes"

# shellcheck disable=SC2046
javac -source 8 -target 8 -cp "$ANDROID_JAR" -d "$OUT/classes" \
    $(find src -name '*.java')

"$D8" --min-api 26 --output "$OUT" $(find "$OUT/classes" -name '*.class')

mv "$OUT/classes.dex" wfd-helper.dex
echo "OK: $(pwd)/wfd-helper.dex"
sha256sum wfd-helper.dex || true

# Bundel sebagai aset app (lokal dan CI memakai langkah yang sama persis).
ASSETS_DIR="../app/src/main/assets"
mkdir -p "$ASSETS_DIR"
cp wfd-helper.dex "$ASSETS_DIR/wfd-helper.dex"
echo "Disalin ke $ASSETS_DIR/wfd-helper.dex"
