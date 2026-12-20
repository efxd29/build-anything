#!/bin/bash
# cargo check launcher-android untuk aarch64-linux-android TANPA NDK lokal.
# Build script ring (TLS) butuh clang Android; stub di sebelah script ini
# menghasilkan objek aarch64 kosong agar check Rust jalan (check tidak
# me-link). Ini BUKAN pengganti build APK: build nyata di GitHub Actions
# memakai NDK asli dan tidak memakai stub ini.
set -o pipefail
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CC_aarch64_linux_android="$PWD/scripts/android-cc-check-stub.sh"
export AR_aarch64_linux_android=llvm-ar
export RANLIB_aarch64_linux_android=ranlib
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/../../target-android}"
cargo check --target aarch64-linux-android "$@"
