# JAVA-MANIFEST — paket build JRE 17/21/25 siap push (persiapan, belum di-push)

Disiapkan 2026-12-26. Tidak ada push, tidak ada akses device, tidak ada compile
lokal. Ini persiapan saja; keputusan memakai rute ini tetap di Ben.
Semua compile resmi lewat GitHub Actions sesuai PRD.

Latar: gate OpenJDK 17 dari mirror device gagal 2026-12-26 (`java`/`keytool`
segfault exit 139 di com.terminal, juga dengan JAVA_HOME/LD_LIBRARY_PATH/
TMPDIR; Node 26 kontrol OK). Paket ini menyiapkan alternatif build sendiri
JRE 17/21/25 android/arm64 di Actions, sama seperti Java 8 yang sudah hijau.

## File siap push dan pemetaan ke repo `efxd29/build-anything`

Satu push berisi persis 2 file ini (aturan Ben: semua file dalam satu push):

| File di paket ini | Path di repo |
|---|---|
| `.github/workflows/mcsmanager-java-build.yml` | `.github/workflows/mcsmanager-java-build.yml` |
| `JAVA-MANIFEST.md` | `mcsmanager/JAVA-MANIFEST.md` |

Workflow terpisah dari `mcsmanager-build.yml` (bundle/PTY/7z/Java 8) supaya
push paket ini tidak memicu rebuild komponen yang sudah hijau, dan sebaliknya.

## Rute dan pin (terverifikasi dari clone branch, 2026-12-26)

Repo: `ZalithLauncher/Android-OpenJDK-Build`. HEAD tiap branch saat clone
cocok persis dengan pin di bawah.

| JRE | Branch | Commit pin | Source JDK | NDK / API | Boot JDK |
|---|---|---|---|---|---|
| 17 | `Build_JRE_17` | `8d3afb06c9ba5122cd3524627bbeab6d07077384` | jdk17u `jdk-17.0.21.1-ga` | r21, API 21 | Temurin 17 (setup-java, sama seperti workflow upstream) |
| 21 | `Build_JRE_21.0.13.1` | `58540ff1dc2bf048b6a2885eb83237b7afd1cf67` | jdk21u `jdk-21.0.13.1-ga` | r21, API 21 | OpenJDK GA 20 (diunduh `get_boot_jdk.sh` upstream sendiri) |
| 25 | `Build_JRE_25` | `cc7dec66fa4c6af7e3981fd3a464e6aeec891f6d` | jdk25u `jdk-25.0.5.1-ga` | r28, API 21 | **Temurin 24** (menggantikan unduhan Oracle JDK 24.0.2 upstream; direktori tujuan tetap `jdk-24.0.2` persis yang diharapkan `build_jdk.sh`) |

Versi JDK-nya sama persis dengan kandidat mirror device yang segfault
(17.0.21.1 / 21.0.13.1 / 25.0.5.1), jadi pemetaan era Java PRD tidak berubah:
17 untuk MC 1.17–1.20.4, 21 untuk 1.20.5–1.21.x, 25 untuk 26.x.

Runner mengikuti workflow upstream tiap branch: 17 di `ubuntu-22.04`,
21 dan 25 di `ubuntu-latest`. Build menjalankan script upstream apa adanya:
`bash ci_build_arch_aarch64.sh` (yang mengunduh NDK-nya sendiri, clone JDK
pada tag di atas, apply patch Android upstream, configure, `make images`,
jlink JRE, elf-cleaner, strip, tar). Tidak ada kode upstream yang diubah
selain penggantian sumber boot JDK 25 di atas.

## Yang sengaja dibuang dari workflow upstream

- **Matrix arch lain** (aarch32, x86, x86_64): MCSManager di Note 20 hanya
  butuh aarch64. Satu workflow, matrix 3 versi × aarch64 saja.
- **Job repack Pojav/FCL** (`fcl` + `repack_jre.sh`, artefak multiarch):
  itu format launcher Pojav/FCL, bukan JRE normal. Yang diambil tarball JRE
  normal per versi: `jre<v>-arm64-<tanggal>-release.tar.xz`.
- Trigger `pull_request` upstream; workflow ini hanya `workflow_dispatch`
  dan push yang menyentuh file paket ini.

## Gate verifikasi di workflow

1. **Pin**: HEAD clone branch harus sama persis commit pin, kalau tidak job
   gagal sebelum build.
2. **Patch reject**: upstream menerapkan patch Android dengan GNU patch
   `--fuzz=6` (17/21) dan `git apply --reject || echo` (25), jadi hunk yang
   ditolak **tidak** menggagalkan build upstream dengan sendirinya. Workflow
   ini meng-grep log build (`FAILED`, `git apply failed`, `.rej`, `reject`)
   dan mencari file `*.rej` di tree; ada satu saja = job gagal. JRE dengan
   patch Android setengah terpasang tidak boleh lolos.
3. **Tarball**: diekstrak di CI, `bin/java` harus executable, `file` = ARM
   aarch64, PT_INTERP persis `/system/bin/linker64` (bionic), dan tidak ada
   NEEDED glibc (`libc.so.6`, `libstdc++.so.6`, `libm.so.6`, `libdl.so.2`,
   `libpthread.so.0`, `ld-linux`). Licence GPLv2+CE (`legal/`) dan file
   `release` harus ada di dalam tarball.
4. **SHA256SUMS**: sha256 tarball ditulis dan ikut terunggah; dicocokkan lagi
   sebelum install ke device, sama seperti artefak tahap 2.

Artefak hasil: `jre17-aarch64`, `jre21-aarch64`, `jre25-aarch64`, masing-masing
berisi tarball JRE normal + `SHA256SUMS`. `fail-fast: false`, jadi satu versi
gagal tidak membatalkan dua versi lain. Tidak ada release/publish yang dibuat.

## Risiko yang dicatat (jangan diklaim sebelum bukti device)

- **Headless-only**: ketiga branch configure dengan
  `--enable-headless-only=yes`. Tidak ada AWT/X11 sungguhan; server Minecraft
  headless memang tidak butuh itu, tapi fitur panel/mod yang menyentuh
  `java.awt` non-headless akan gagal. Bukti final tetap jalan di Note 20.
- **Tanpa `jdk.compiler`**: daftar modul jlink upstream memasukkan
  `java.compiler` tapi **tidak** `jdk.compiler`, jadi tidak ada `javac` dan
  compiler API penuh di JRE hasil. Server yang hanya menjalankan jar tidak
  terpengaruh; yang meng-compile saat runtime (mis. sebagian plugin/mod
  scripting) bisa gagal. Ini bawaan rute upstream, bukan pilihan paket ini.
- **Patch Android upstream** (fuzz/reject di atas): gate reject menangkap
  hunk yang gagal total, tapi hunk yang terpasang dengan fuzz tetap bisa
  bergeser konteksnya. CI hijau bukan bukti perilaku benar di device.
- **API 21**: binary ditargetkan API 21, device Android 13 (API 33), jadi
  dari sisi API harusnya kompatibel; tetap belum terbukti jalan di
  com.terminal sampai `java -version` + server beneran jalan di Note 20.
- **Boot JDK 25 Temurin 24**: penggantian dari Oracle 24.0.2 belum pernah
  dibuktikan build-nya hijau; run pertama adalah buktinya.
- Ukuran tarball, RSS, dan perilaku di RAM Note 20 belum terukur.

## Persis yang terjadi saat push pertama (kalau Ben memutuskan)

1. Dua file di tabel atas di-push dalam **satu push** ke
   `efxd29/build-anything` (route push mengikuti aturan Ben yang berlaku;
   paket ini sendiri tidak di-push oleh penyiapnya).
2. Push itu menyentuh path workflow ini, jadi `mcsmanager-java-build`
   langsung terpicu satu run (juga bisa di-`workflow_dispatch` manual).
   Workflow `mcsmanager-build` yang sudah hijau tidak ikut jalan.
3. Tiga job matrix jalan paralel (JRE 17/21/25, aarch64 saja), timeout
   180 menit per job. Tidak ada release/publish — hasil hanya artefak Actions.
4. Job yang lolos semua gate mengunggah `jre<v>-aarch64` + `SHA256SUMS`.
5. Setelah run selesai, artefak diunduh, sha256 dicocokkan, lalu tiap JRE
   dibuktikan di device (`java -version`, lalu server per era Java) sebelum
   didaftarkan ke panel. Keputusan Download Java / self-update / Termux:Boot
   tidak disentuh paket ini.
