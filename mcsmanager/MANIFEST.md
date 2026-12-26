# MANIFEST — paket build MCSManager siap push (tahap 2, belum di-push)

Disiapkan 2026-12-26. Tidak ada push, tidak ada akses device, tidak ada compile final lokal.
Semua compile resmi lewat GitHub Actions sesuai PRD.

## File siap push dan pemetaan ke repo `efxd29/build-anything`

Satu push berisi persis 4 file ini (aturan Ben: semua file dalam satu push):

| File di paket ini | Path di repo |
|---|---|
| `.github/workflows/mcsmanager-build.yml` | `.github/workflows/mcsmanager-build.yml` |
| `patches/p1-pty-tmpdir.patch` | `mcsmanager/patches/p1-pty-tmpdir.patch` |
| `patches/p2-kill-tree-android.patch` | `mcsmanager/patches/p2-kill-tree-android.patch` |
| `MANIFEST.md` | `mcsmanager/MANIFEST.md` |

`PATCH-CHECK.txt` adalah bukti lokal, tidak ikut di-push.
Workflow membaca patch dari `mcsmanager/patches/` di repo yang sama.

Pilihan workflow: **satu file multi-job** (4 job paralel), bukan beberapa file.
Alasan: satu push memicu tepat satu run yang menghasilkan semua artefak sekaligus,
pin semua komponen tercatat di satu tempat (`env:`), dan kegagalan satu job tidak
menyembunyikan hasil job lain (`fail-fast` tidak dipakai antar-job). Java 8 yang
paling lama jalan paralel sejak awal, tidak menunggu bundle.

## Pin komponen (terverifikasi 2026-12-26)

| Komponen | Pin |
|---|---|
| MCSManager | tag `v10.22.3` = `312b70294dca0a28b0b765aad694b956f00cbee0` (panel 10.22.3, daemon 4.19.5) |
| MCSManager/PTY | `09fc369dfa278504831260de2771d7cbd98d01c4` (HEAD saat verifikasi) |
| MCSManager/Zip-Tools | `3ff608f9ccee242d4a3e75bc30281a21fbb22e34` (HEAD saat verifikasi) |
| 7-Zip | tag `25.01` = `5e96a8279489832924056b1fa82f29d5837c9469` (sama dengan `7z.version` Zip-Tools: 2501) |
| AngelAuraMC buildjre8 | `f03a5a05d76394bc3e91317e9ff4b8c21e5cb802` (HEAD branch buildjre8) |
| OpenJDK 8u | tag `jdk8u482-ga` commit `cea3cd4c1d7aa70e998d45ca2e419793a550321e` (objek tag beranotasi `4af7a23c…` bukan commit; branch yang di-clone `clonejdk.sh` upstream) |
| NDK Java 8 | **r10e persis** (diunduh script upstream sendiri, `setdevkitpath.sh`) |
| NDK 7z | r26d, target `aarch64-linux-android24`, libc++ statis |
| Node build bundle | 22.x (CI upstream), smoke juga di 26.x (versi device) |
| Go | 1.22 (toolchain PTY 1.22.6; Zip-Tools go 1.19) |

## Patch (bukti apply)

- `p1-pty-tmpdir.patch` — pipe PTY dari `/tmp/mcsmanager-instance-pipe` ke
  `$TMPDIR/mcsmanager-instance-pipe`, fallback `<cwd>/tmp/mcsmanager-instance-pipe`
  (PATCHES.md P1, file `daemon/src/entity/commands/pty/pty_start.ts`).
- `p2-kill-tree-android.patch` — kill process-tree untuk `linux || android`
  (PATCHES.md P2, file `common/src/process_tools.ts`).
- Bukti: clone shallow tag `v10.22.3` (`312b7029…`), `git apply --check` kedua
  patch sendiri-sendiri dan bersamaan: **OK** (lihat `PATCH-CHECK.txt`, 2026-12-26).
  Clone sementara dihapus setelah bukti dicatat.
- YAML workflow divalidasi parser Python (`yaml.safe_load`): valid, 4 job
  (bundle 10 step, go-binaries 6, sevenzip 5, java8 7).

## Job, artefak, dan gate verifikasi

Urutan: keempat job paralel. Di dalam bundle: build Node 22 → smoke Node 22 →
smoke Node 26 → manifest. Artefak akhir tanpa branding/label tambahan; nama
binary mengikuti rumus upstream `*_android_arm64`.

1. **bundle** → artefak `production-code` (`web/app.js`+`public/`, `daemon/app.js`,
   `LICENSE` Apache-2.0) + `SHA256SUMS` per file.
   Gate: patch apply bersih, tidak ada sisa string `/tmp/mcsmanager-instance-pipe`,
   build persis `install-dependents.sh` + `build.sh` upstream, smoke run panel
   (23333) dan daemon (24444) benar-benar listen di Node 22 **dan** Node 26.
   Smoke memakai stub `file_zip_linux_x64` dkk. hanya di salinan smoke CI,
   tidak masuk artefak.
2. **go-binaries** → artefak `daemon-lib-go` (`pty_android_arm64`,
   `file_zip_android_arm64`, licence MIT keduanya, `SHA256SUMS`).
   Build `CGO_ENABLED=0 GOOS=android GOARCH=arm64` dari source upstream tanpa
   perubahan kode. Gate: `file` = ARM aarch64, tidak ada interpreter glibc
   (`ld-linux`), tidak ada NEEDED `libc.so.6`/`libstdc++.so.6`.
3. **sevenzip** → artefak `daemon-lib-7z` (`7z_android_arm64`, `7z-License.txt`,
   `7z-copying.txt`, `SHA256SUMS`). Build bundle Alone2 (7zz) NDK r26d
   aarch64-linux-android24, `-static-libstdc++`.
   Gate: `file` = ARM aarch64, PT_INTERP `/system/bin/linker64`, tidak ada
   NEEDED glibc.
4. **java8** → artefak `jre8-android-arm64` (tarball JRE normal
   `jre8-android-arm64-<tanggal>-release.tar.xz`, bukan repack Pojav, +
   `SHA256SUMS`). Runner ubuntu-22.04, boot JDK 8 zulu, dependensi apt persis
   workflow upstream, jdk8u di-pre-clone pada pin di atas sehingga
   `clonejdk.sh` upstream no-op, lalu `ci_build_arch_aarch64.sh` apa adanya
   (NDK r10e diunduh script itu sendiri).
   Gate: tarball berisi `bin/java` executable ARM aarch64 tanpa NEEDED glibc;
   licence GPLv2+CE ada di dalam tarball JRE.

## Keputusan Ben yang masih menunggu (workflow jalan tanpa keduanya)

- **Tombol Download Java** (PATCHES.md P3): belum diputuskan dipatch sumber
  unduhannya atau dibiarkan. Titik sisip ditandai komentar `TODO(Ben decision)`
  di step Apply patches job bundle — kalau Ben pilih patch, itu jadi file patch
  ketiga di `mcsmanager/patches/`. Workflow sekarang tidak menyentuhnya.
- **Self-update**: belum diputuskan dimatikan via config atau tidak. Itu pilihan
  config saat install (`updateSourceUrl`), bukan langkah build; ditandai komentar
  di step smoke Node 26. Workflow tidak memutuskannya.
- **Termux:Boot**: terakhir, hanya kalau Ben nanti memutuskan pasang. Tidak ada
  di paket build ini sama sekali.

## Risiko yang masih belum terbukti (jangan diklaim sebelum bukti)

- **PTY `GOOS=android`**: creack/pty di build tag android belum pernah dibuktikan
  compile + jalan. Job go-binaries adalah buktinya; kalau gagal compile, itu
  temuan tahap 2 dan opsi berikutnya patch build-tag minimal yang dicatat.
- **Node 26 menjalankan bundle**: smoke CI Node 26 membuktikan di Linux x64,
  bukti final tetap Node 26.15.1 di device com.terminal.
- **OpenJDK 17/21/25 dari mirror device di prefix com.terminal**: di luar paket
  build ini (paket Termux, bukan Actions). Gate-nya `java -version` tiap versi
  saat install test pertama; RPATH/shebang hardcoded com.termux belum terbukti
  ter-relokasi oleh mod Ben.
- **Java 8 headless/AWT** di Termux ini, pidusage/os-utils di android, proxy
  data-plane via Tailscale, RSS nyata, soak 24 jam: semua urusan tahap 3–5.
- CI hijau bukan bukti jalan di device; bukti final eksekusi di Note 20.

## Persis yang terjadi saat push pertama

1. Empat file di tabel atas di-push dalam **satu push** ke `efxd29/build-anything`
   (route push mengikuti aturan Ben yang berlaku; paket ini sendiri tidak di-push
   oleh penyiapnya).
2. Push itu menyentuh path `mcsmanager/**` dan workflow-nya, jadi workflow
   `mcsmanager-build` langsung terpicu satu run (juga bisa di-`workflow_dispatch`
   manual). Tidak ada workflow lain yang berubah.
3. Empat job jalan paralel: bundle, go-binaries, sevenzip, java8. Java 8
   diperkirakan paling lama (timeout job 180 menit); tiga job lain jauh lebih
   cepat. Tidak ada release/publish yang dibuat — hasil hanya artefak Actions.
4. Setiap job yang lolos gate-nya mengunggah artefaknya + `SHA256SUMS`.
   Job yang gagal tidak membatalkan artefak job lain, jadi hasil parsial tetap
   bisa diperiksa (mis. PTY gagal tapi bundle + 7z + Java 8 tetap ada).
5. Setelah run selesai, artefak diunduh untuk tahap 3 (install): `production-code`
   + `daemon/lib/{pty,file_zip,7z}_android_arm64` + tarball JRE 8, sha256
   dicocokkan dengan `SHA256SUMS` sebelum dipasang ke device.
