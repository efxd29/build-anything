#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Horizon Nightly ee172b7 butuh rustc 1.97 (wasmtime/cranelift), bukan stable runner.
rustup toolchain install 1.97.0 --profile minimal
rustup target add --toolchain 1.97.0 aarch64-linux-android
if ! cargo +1.97.0 ndk --version >/dev/null 2>&1; then
  cargo +1.97.0 install cargo-ndk --locked
fi
SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-/usr/local/lib/android/sdk}}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$SDK_ROOT/ndk/25.2.9519653}"
test -d "$ANDROID_NDK_HOME"
cd crates/horizon-android-bridge
cargo +1.97.0 ndk -t arm64-v8a --platform 26 build --release
mkdir -p ../../zalith1/ZalithLauncher/src/main/jniLibs/arm64-v8a
cp target/aarch64-linux-android/release/libhorizon_android_bridge.so \
   ../../zalith1/ZalithLauncher/src/main/jniLibs/arm64-v8a/libhorizon_android.so
ls -lh ../../zalith1/ZalithLauncher/src/main/jniLibs/arm64-v8a/
