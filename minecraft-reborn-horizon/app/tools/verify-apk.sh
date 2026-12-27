#!/usr/bin/env bash
# Verifies the Tahap 2 APK contract (PRD section 3):
#   - package id is exactly com.mojang
#   - android:hasCode="false"
#   - no .dex, .jar or .class entry anywhere in the APK
#   - lib/arm64-v8a/libminecraft.so is present and exports android_main
#   - EXPECT_FACTS=1: assets/horizon-facts-26.4.1.zip is bundled (final
#     first-run flow; without it the player would need a manual package)
# Usage: verify-apk.sh <apk> [unsigned|signed]
#   unsigned: compile-proof artifact; zipalign is checked, apksigner is
#             NOT run, and the APK must carry no signature entries.
#   signed (default): additionally apksigner verify must pass.
set -euo pipefail

APK="${1:?usage: verify-apk.sh <apk> [unsigned|signed]}"
MODE="${2:-signed}"
case "$MODE" in
  unsigned|signed) ;;
  *) echo "verify-apk: mode must be unsigned or signed, got '$MODE'" >&2; exit 1 ;;
esac
echo "verify-apk: mode=$MODE apk=$APK"
SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:?ANDROID_SDK_ROOT/ANDROID_HOME is required}}"
# Pinned build-tools (audit 2026-12-27), same version package-apk.sh uses.
BUILD_TOOLS="$SDK_ROOT/build-tools/${BUILD_TOOLS_VERSION:-34.0.0}"
AAPT2="$BUILD_TOOLS/aapt2"

fail() { echo "verify-apk: FAIL: $*" >&2; exit 1; }

echo "verify-apk: entries"
ENTRIES="$(unzip -Z1 "$APK")"
echo "$ENTRIES"
if echo "$ENTRIES" | grep -qiE '\.(dex|jar|class)$'; then
  fail "APK contains a .dex/.jar/.class entry (PRD: zero Java/Kotlin)"
fi
echo "$ENTRIES" | grep -qx 'lib/arm64-v8a/libminecraft.so' \
  || fail "lib/arm64-v8a/libminecraft.so missing"
echo "$ENTRIES" | grep -qx 'AndroidManifest.xml' \
  || fail "AndroidManifest.xml missing"
if [ "${EXPECT_FACTS:-0}" = "1" ]; then
  echo "$ENTRIES" | grep -qx 'assets/horizon-facts-26.4.1.zip' \
    || fail "assets/horizon-facts-26.4.1.zip missing (facts not bundled)"
  echo "verify-apk: bundled Horizon facts asset present"
fi

echo "verify-apk: badging"
BADGING="$("$AAPT2" dump badging "$APK")"
echo "$BADGING" | head -n 5
echo "$BADGING" | grep -q "^package: name='com.mojang'" \
  || fail "package id is not com.mojang"

echo "verify-apk: manifest xmltree"
# build-tools 34.0.0 syntax: aapt2 dump xmltree --file <file> <apk>
# (run 52102117257 failed here: "dump xmltree: missing required flag --file").
XMLTREE="$("$AAPT2" dump xmltree --file AndroidManifest.xml "$APK")"
echo "$XMLTREE" | grep -i 'hasCode' || true
# aapt2 prints hasCode as a boolean attribute; accept the false spellings it
# emits across build-tools versions, reject true or absence.
if echo "$XMLTREE" | grep -qiE 'hasCode.*(true|=0x1\b)'; then
  fail "android:hasCode is true"
fi
echo "$XMLTREE" | grep -qiE 'hasCode.*(false|=0x0\b)' \
  || fail "android:hasCode=false not found in manifest"
echo "$XMLTREE" | grep -q 'android.app.NativeActivity' \
  || fail "NativeActivity not declared"
echo "$XMLTREE" | grep -q 'android.app.lib_name' \
  || fail "android.app.lib_name meta-data missing"
# The lib_name VALUE must be exactly "minecraft" (= libminecraft.so), not
# merely present (audit 2026-12-27).
echo "$XMLTREE" | grep -A2 'android.app.lib_name' | grep -q '"minecraft"' \
  || fail "android.app.lib_name value is not \"minecraft\""

echo "verify-apk: zipalign + signature ($MODE)"
"$BUILD_TOOLS/zipalign" -c -p 4 "$APK" || fail "zipalign check failed"
if [ "$MODE" = "signed" ]; then
  "$BUILD_TOOLS/apksigner" verify --verbose --print-certs "$APK" || fail "apksigner verify failed"
else
  # Unsigned compile-proof artifact: no apksigner, and it must not carry
  # JAR-signature entries (a signed APK must never pass as unsigned).
  if echo "$ENTRIES" | grep -qiE '^META-INF/[^/]+\.(SF|RSA|DSA|EC)$'; then
    fail "unsigned mode but APK contains signature entries"
  fi
  echo "verify-apk: unsigned confirmed (no signature entries); NOT installable as final app"
fi

echo "verify-apk: android_main + ANativeActivity_onCreate exports, DT_NEEDED"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
unzip -q -o "$APK" 'lib/arm64-v8a/libminecraft.so' -d "$WORK"
# llvm-nm/readelf from the NDK if present, else host nm/readelf.
NM=""
for candidate in \
  "${ANDROID_NDK_HOME:-}/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-nm" \
  "$(command -v llvm-nm || true)" "$(command -v nm || true)"; do
  if [ -n "$candidate" ] && [ -x "$candidate" ]; then NM="$candidate"; break; fi
done
if [ -n "$NM" ]; then
  EXPORTS="$("$NM" -D --defined-only "$WORK/lib/arm64-v8a/libminecraft.so")"
  echo "$EXPORTS" | grep -w android_main \
    || fail "libminecraft.so does not export android_main"
  # Without the NativeActivity glue entry the APK installs but cannot
  # launch (audit 2026-12-27); verify must not stay green without it.
  echo "$EXPORTS" | grep -w ANativeActivity_onCreate \
    || fail "libminecraft.so does not export ANativeActivity_onCreate"
  READELF=""
  for candidate in \
    "${ANDROID_NDK_HOME:-}/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf" \
    "$(command -v llvm-readelf || true)" "$(command -v readelf || true)"; do
    if [ -n "$candidate" ] && [ -x "$candidate" ]; then READELF="$candidate"; break; fi
  done
  [ -n "$READELF" ] || fail "cannot verify DT_NEEDED without readelf"
  # AArch64 check from the ELF header bytes directly, NOT
  # `readelf -h | grep -q AArch64`: with pipefail, grep -q exits on the
  # Machine line while readelf is still writing, readelf dies with
  # SIGPIPE (141) and the pipeline "fails" despite the match. That race
  # false-failed runs #5 and #9 while run #6 passed by luck.
  # ELF: e_ident[EI_CLASS]=2 (64-bit), [EI_DATA]=1 (little-endian),
  # e_machine (offset 18, u16 LE) = 183 (EM_AARCH64).
  ELF_HDR="$(od -An -tu1 -N20 "$WORK/lib/arm64-v8a/libminecraft.so" | tr -s ' ')"
  echo "verify-apk: ELF header bytes:$ELF_HDR"
  # shellcheck disable=SC2086
  set -- $ELF_HDR
  [ "${1:-}" = "127" ] && [ "${2:-}" = "69" ] && [ "${3:-}" = "76" ] && [ "${4:-}" = "70" ] \
    || fail "libminecraft.so is not an ELF file"
  [ "${5:-}" = "2" ] || fail "libminecraft.so is not ELF64 (EI_CLASS=${5:-?})"
  [ "${6:-}" = "1" ] || fail "libminecraft.so is not little-endian (EI_DATA=${6:-?})"
  E_MACHINE=$(( ${19:-0} + ${20:-0} * 256 ))
  [ "$E_MACHINE" = "183" ] \
    || fail "libminecraft.so is not AArch64 (e_machine=$E_MACHINE, want 183)"
  echo "verify-apk: libminecraft.so ELF64 LE e_machine=183 (AArch64) OK"
  NEEDED="$("$READELF" -d "$WORK/lib/arm64-v8a/libminecraft.so" | grep NEEDED || true)"
  echo "$NEEDED"
  # Only Android system libraries may be needed; anything else (notably
  # libc++_shared.so) is not in the APK and would fail dlopen on the phone.
  BAD_NEEDED="$(echo "$NEEDED" | grep -oE '\[[^]]+\]' | tr -d '[]' | grep -vE '^(libandroid|libc|libdl|liblog|libm|libmediandk|libOpenSLES|libvulkan|libEGL|libGLESv2|libGLESv3|libaaudio|libjnigraphics|libnativewindow|libsync)\.so$' || true)"
  [ -z "$BAD_NEEDED" ] || fail "libminecraft.so needs non-system libraries: $BAD_NEEDED"
else
  echo "verify-apk: no nm available; android_main export NOT checked" >&2
  fail "cannot verify android_main export without nm"
fi

echo "verify-apk: OK $APK"
sha256sum "$APK"
ls -l "$APK"
