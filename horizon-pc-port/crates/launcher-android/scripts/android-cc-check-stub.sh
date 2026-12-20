#!/bin/sh
# CC stub KHUSUS `cargo check` target Android tanpa NDK lokal.
# Bukan compiler sungguhan: kompilasi -c menghasilkan objek ELF aarch64
# kosong (check tidak me-link), probe/preprocess diteruskan ke clang host.
# Build APK nyata (GitHub Actions + NDK) tidak memakai ini.
out=""
compile=0
prev=""
for a in "$@"; do
  if [ "$prev" = "-o" ]; then out="$a"; fi
  if [ "$a" = "-c" ]; then compile=1; fi
  prev="$a"
done
if [ "$compile" = "1" ] && [ -n "$out" ]; then
  empty="$(mktemp /tmp/empty-XXXXXX.c)"
  clang --target=aarch64-linux-android26 -c "$empty" -o "$out"
  rc=$?
  rm -f "$empty"
  exit $rc
fi
exec clang "$@"
