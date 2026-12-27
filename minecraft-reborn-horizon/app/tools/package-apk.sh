#!/usr/bin/env bash
# Packages libminecraft.so into an APK with aapt2/zipalign (+ apksigner
# when signing). No Gradle, no Java/Kotlin compilation: the APK is
# manifest + resources + one native library (hasCode="false").
#
# SIGN_MODE=unsigned (explicit): package + zipalign only, NO signature.
#   The output is a compile-proof artifact (Minecraft-<number>-unsigned.apk)
#   and is NOT installable as the final app. No keystore is read, no debug
#   key is created or used, ever.
# SIGN_MODE=signed (default): additionally sign with Ben's keystore.
#   Signing is a separate step/job that only runs when all four
#   MINECRAFT_* secrets exist; this script fails loudly if asked to sign
#   without them instead of falling back to anything.
#
# Required environment:
#   ANDROID_SDK_ROOT (or ANDROID_HOME) with build-tools + platforms/android-33
#   VERSION_CODE (numbered build), VERSION_NAME
#   LIB_PATH (path to libminecraft.so), OUT_APK
#   FACTS_PATH (optional here, required by the final workflow):
#     horizon-facts-<version>.zip bundled as an APK asset so first run
#     is login -> download -> game with no manual package. Computed
#     tables only; no Mojang code/assets/jars.
#   signed mode only: KEYSTORE_PATH, KEYSTORE_PASSWORD, KEY_ALIAS, KEY_PASSWORD
set -euo pipefail

SIGN_MODE="${SIGN_MODE:-signed}"
case "$SIGN_MODE" in
  unsigned|signed) ;;
  *) echo "package-apk: SIGN_MODE must be unsigned or signed, got '$SIGN_MODE'" >&2; exit 1 ;;
esac

: "${LIB_PATH:?LIB_PATH is required}"
: "${OUT_APK:?OUT_APK is required}"
: "${VERSION_CODE:?VERSION_CODE is required}"
: "${VERSION_NAME:?VERSION_NAME is required}"
if [ "$SIGN_MODE" = "signed" ]; then
  : "${KEYSTORE_PATH:?KEYSTORE_PATH is required in signed mode (signing secret missing?)}"
  : "${KEYSTORE_PASSWORD:?KEYSTORE_PASSWORD is required in signed mode}"
  : "${KEY_ALIAS:?KEY_ALIAS is required in signed mode}"
  : "${KEY_PASSWORD:?KEY_PASSWORD is required in signed mode}"
fi

APP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:?ANDROID_SDK_ROOT/ANDROID_HOME is required}}"
# Pinned build-tools (audit 2026-12-27): never silently take the newest
# preinstalled one; the workflow installs exactly this version.
BUILD_TOOLS="$SDK_ROOT/build-tools/${BUILD_TOOLS_VERSION:-34.0.0}"
AAPT2="$BUILD_TOOLS/aapt2"
ZIPALIGN="$BUILD_TOOLS/zipalign"
APKSIGNER="$BUILD_TOOLS/apksigner"
ANDROID_JAR="$SDK_ROOT/platforms/android-33/android.jar"
TOOLS=("$AAPT2" "$ZIPALIGN" "$ANDROID_JAR" "$LIB_PATH")
if [ "$SIGN_MODE" = "signed" ]; then
  TOOLS+=("$APKSIGNER" "$KEYSTORE_PATH")
fi
for tool in "${TOOLS[@]}"; do
  if [ ! -e "$tool" ]; then
    echo "package-apk: missing $tool" >&2
    exit 1
  fi
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "package-apk: aapt2 compile resources"
"$AAPT2" compile --dir "$APP_DIR/res" -o "$WORK/res.zip"

echo "package-apk: aapt2 link manifest (package com.mojang, versionCode $VERSION_CODE)"
"$AAPT2" link \
  -o "$WORK/unsigned.apk" \
  -I "$ANDROID_JAR" \
  --manifest "$APP_DIR/AndroidManifest.xml" \
  --version-code "$VERSION_CODE" \
  --version-name "$VERSION_NAME" \
  "$WORK/res.zip"

if [ -n "${FACTS_PATH:-}" ]; then
  [ -f "$FACTS_PATH" ] || { echo "package-apk: FACTS_PATH missing: $FACTS_PATH" >&2; exit 1; }
  facts_name="$(basename "$FACTS_PATH")"
  echo "package-apk: add assets/$facts_name (bundled Horizon facts, stored)"
  mkdir -p "$WORK/stage/assets"
  cp "$FACTS_PATH" "$WORK/stage/assets/$facts_name"
  # Stored, not deflated: the facts archive is already a zip; the app
  # streams it out through AAssetManager on first run.
  (cd "$WORK/stage" && zip -q -0 -r "$WORK/unsigned.apk" assets)
fi

echo "package-apk: add lib/arm64-v8a/libminecraft.so (deflated)"
mkdir -p "$WORK/stage/lib/arm64-v8a"
cp "$LIB_PATH" "$WORK/stage/lib/arm64-v8a/libminecraft.so"
# Deflate, not store: manifest sets extractNativeLibs=true, so the
# installer extracts the .so at install time and page alignment inside
# the APK is not needed (that only matters for extractNativeLibs=false
# direct mmap). Stored made the first APK 1,222,599,790 bytes while the
# same bytes deflated to a ~270 MB artifact zip (run 52106451982).
(cd "$WORK/stage" && zip -q -9 -r "$WORK/unsigned.apk" lib)

echo "package-apk: zipalign"
"$ZIPALIGN" -f -p 4 "$WORK/unsigned.apk" "$WORK/aligned.apk"

if [ "$SIGN_MODE" = "unsigned" ]; then
  # Compile-proof artifact only: deliberately unsigned, no debug key,
  # no keystore created. Signing happens in the separate sign-apk job
  # once all four MINECRAFT_* secrets exist.
  cp "$WORK/aligned.apk" "$OUT_APK"
  echo "package-apk: UNSIGNED output (not installable as the final app): $OUT_APK"
else
  echo "package-apk: apksigner sign (alias $KEY_ALIAS)"
  KEYSTORE_PASSWORD="$KEYSTORE_PASSWORD" KEY_PASSWORD="$KEY_PASSWORD" \
  "$APKSIGNER" sign \
    --ks "$KEYSTORE_PATH" \
    --ks-pass env:KEYSTORE_PASSWORD \
    --ks-key-alias "$KEY_ALIAS" \
    --key-pass env:KEY_PASSWORD \
    --out "$OUT_APK" \
    "$WORK/aligned.apk"

  "$APKSIGNER" verify --verbose "$OUT_APK"
  echo "package-apk: wrote signed $OUT_APK"
fi
sha256sum "$OUT_APK"
