# STATUS — Minecraft

Terakhir diperbarui: 2026-12-30 (pin naik ke nightly resmi
`fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6`, nightly-source/2026-12-29,
Minecraft 26.4.1 protocol 779; patch 0001/0003 diregenerasi untuk pin
ini. Job baru `reborn-direct`: engine yang sama ditanam ke APK Zalith
Reborn 1.4.4.0-TOWO, menu dipertahankan, Play masuk NativeActivity,
artifact `Minecraft-Reborn-<nomor>.apk` saja, tidak dipublish. Lihat
`app/tools/reborn-direct/README.md`. Compile + tes HP pin baru dan
reborn-direct belum ada; seksi-seksi lama di bawah adalah riwayat
pin 32847fd dan sebelumnya.)

## Tahap
- **Tahap 1 (riset + rencana port): selesai** — `PORT-PLAN.md`.
- **Persiapan Tahap 2: selesai di sisi kode/dokumen, belum terbukti.**
  Scaffold app + patch + workflow siap push ke GitHub Actions Ben.
  **Compile/build/package unsigned sudah terbukti (run 52102117257),
  verify hijau + belum tes HP, tidak diklaim bisa
  boot.** Tahap 2 baru lolos kalau Horizon 26.4.1 tampil sampai title
  screen di HP Ben (`app/TESTING.md`).
- Tahap berikutnya tidak dimulai sebelum tahap sebelumnya terbukti
  (PRD §6).

## Pin (dibekukan dan diverifikasi)
- Nightly resmi: **Nightly 2026-12-25**, commit
  `0342a42bd8279d6d5ba4b06ef6f3271b797f5667`, tag permanen
  `nightly-source/2026-12-25-0342a42` terkonfirmasi `git ls-remote`
  menunjuk commit itu; itu tag `nightly-source/*` terbaru yang terbaca.
- Di pin terverifikasi: Minecraft 26.4.1, protocol 779, data version
  5141, Java prepare 25 (`crates/horizon-core/src/version.rs`,
  `research-lock.json`), Rust `1.99.1` (`tools/ci/rust-version`),
  winit 0.30.13 + android-activity 0.6.1 + wgpu 31.0.1 (Cargo.lock pin),
  CI upstream `android-arm64.yml` hanya `cargo check` no-default-features.
- Clone resmi `upstream/horizon/` sudah dikembalikan ke pin bersih
  sesudah patch dibuat dan diverifikasi apply. Clone tidak ikut dipush.
- Diff main audit (`d586e2f`) ↔ pin: pin ancestor main, jarak 659
  commit, 2336 file. File kunci rencana tidak berubah. Selisih yang
  mengubah rencana (addendum `PORT-PLAN.md` §7):
  1. **Suspend/resume surface Android belum ada di pin** — masuk main
     sesudah pin (`bff84ba127`). Tidak di-cherry-pick (nightly-only);
     patch lifecycle ditulis sendiri (0004), ditinjau/dibuang saat
     nightly berikutnya membawa perbaikan upstream.
  2. Baris `target_os = "android"` di `crates/`: pin 53, main 93.
  3. SDL3 belum ada di pin (ditambah di main); tidak relevan, controllers
     dimatikan.
  4. Modul adaptasi Starling identik pin↔main.

## Yang siap push (di `app/`)
- `src/lib.rs` — shell dari nol: cdylib `android_main` NativeActivity,
  folder eksternal user `/storage/emulated/0/games/com.mojang/`
  (`logs/`, `crash-reports/`, `resourcepacks/`, `hmods/`, `input/`,
  juga `--home` engine; perintah Ben 2026-12-27, konsep ZaRust: folder
  eksternal kecil, data download/assemble + game dir besar di storage
  internal app, `game/resourcepacks`+`game/mods` internal di-symlink
  ke eksternal bila bisa), log/crash ke `logs/` + `crash-reports/`
  eksternal, `input/READ-ME.txt` tiap start. Android 13 scoped
  storage + NativeActivity `hasCode=false` tidak bisa minta izin
  runtime: `MANAGE_EXTERNAL_STORAGE` dideklarasikan di manifest
  supaya Ben bisa memberi all-files access di Settings; sebelum
  diberi, shell fallback ke
  `Android/data/com.mojang/files/games/com.mojang/` (subfolder sama)
  dan mencatat alasan di log + READ-ME, tidak crash,
  assemble resources tanpa Java (jalur facts+jar+index) atau
  pre-assembled `input/resources`, layar no-resources upstream + log
  jelas bila resources belum ada, injeksi argv/path, stack sendiri
  128+8+16 MiB ditukar di thread `android_main`.
- `AndroidManifest.xml` — package **`com.mojang`** (keputusan Ben
  2026-12-27, dipakai langsung, bukan placeholder), `hasCode=false`,
  NativeActivity landscape, minSdk 26, targetSdk 33 (HP Ben Note 20
  SM-N980F, Android 13, arm64, Exynos 990 — dari memory).
- `patches/0001–0004` + `patches/README.md` — keluarkan modul Starling,
  event loop Android + injeksi argv, inspeksi guest stack Android,
  lifecycle suspend/resume + sentuh-sebagai-mouse sementara. Keempatnya
  terverifikasi apply berurutan ke pin bersih (25 file, +412/−4832).
- Workflow root repo `.github/workflows/minecraft-reborn-build.yml`
  (sumber awal `app/.github/workflows/build.yml`, disesuaikan ke layout
  subfolder di payload) — **compile-first sejak 2026-12-27 malam**:
  job `build-apk` jalan dari push tanpa secret apa pun (checkout pin,
  patch, cargo check graph app, build release `aarch64-linux-android`
  NDK API 26, packaging unsigned aapt2/zipalign tanpa Gradle, verify
  mode unsigned tanpa apksigner: tanpa `.dex/.jar/.class` +
  `hasCode=false` + package `com.mojang`), artifact
  `Minecraft-<nomor>-unsigned.apk` = bukti compile, summary menyatakan
  belum bisa diinstall final. Signing job terpisah `sign-apk`
  (needs build-apk): hanya jalan kalau 4 secret `MINECRAFT_*` ada,
  menghasilkan `Minecraft-<nomor>.apk` signed + verify mode signed;
  secret belum lengkap = signing dilewati dengan pesan jelas menyebut
  yang kurang, compile tidak digagalkan. Tidak ada debug key, tidak ada
  keystore dibuat di CI, tidak ada fallback diam-diam. Job
  `prepare-facts`/`assemble-check`: lihat seksi Jalur resources di
  bawah (download resmi Mojang di dalam CI, tanpa upload file Mojang).
  Tanpa aset Minecraft di repo.
- `tools/` (apply-patches, package-apk, verify-apk), `TESTING.md`
  (checklist Tahap 2 + daftar tes ulang), `README.md`.
- Audio mati default Tahap 2 (feature `audio` off; cpal Android belum
  pernah dicek upstream). Workflow punya input untuk mencobanya.

## Audit compile pertama (2026-12-27 malam, `COMPILE-AUDIT.md`)
Audit statis berbasis source pin selesai, tanpa compile lokal. Asumsi
API (AndroidApp path/Clone, visibilitas helper, signature assemble,
feature unification, patch vendored, build.rs discovery, let-chains)
terbukti benar dari source/dokumen resmi. Satu bug nyata ditemukan dan
diperbaiki sebelum compile: `resume_unwind` di dalam guest stack
menyeberangi asm = UB, sekarang payload panic dibawa keluar lewat slot
(`app/src/lib.rs`). Juga diperbaiki: verify-apk cek
`ANativeActivity_onCreate` + nilai lib_name + DT_NEEDED + zipalign/
apksigner, pin NDK 27.2.12479018 + build-tools 34.0.0, build `--locked`
sesudah seed lockfile + `cargo check` graph app sebenarnya, validasi
build_number, password apksigner lewat env. Payload disinkronkan
(20 file termasuk COMPILE-AUDIT.md).

## Compile pertama: GAGAL (2026-12-27 malam) + fix
- Push pertama masuk main sebagai commit `3244673`; Actions run
  `52099399441`, job `build-apk` gagal di step Cargo check (4m8s):
  `error[E0433]: unresolved crate jni` di `app/src/lib.rs:50`
  (`use jni::objects::{GlobalRef, JObject};`).
- Root cause: shell versi terpush memakai crate `jni` (akses activity
  untuk izin storage/folder eksternal) tapi `app/Cargo.toml` tidak
  mendeklarasikan dependency `jni` — audit statis melewatkannya karena
  fokus asumsi API, bukan kelengkapan dependency terhadap import.
- Fix (sudah di app/ + payload, siap commit susulan): pemakaian `jni`
  dihapus total, bukan ditambah dependency. Folder eksternal baru
  `/storage/emulated/0/games/com.mojang` (perintah Ben 2026-12-27)
  tidak butuh JNI: `MANAGE_EXTERNAL_STORAGE` dideklarasikan di
  manifest, Ben memberi all-files access di Settings, sebelum diberi
  shell fallback ke folder app-specific dan mencatat alasannya.
  Grep membuktikan nol `jni::`/`use jni` di app/src + payload, dan
  semua crate yang dipakai lib.rs (winit, libc, horizon-game,
  horizon-prepare, horizon-client) terdeklarasi di Cargo.toml.
  Catatan versi bila suatu saat JNI benar-benar dibutuhkan:
  android-activity 0.6.1 di Cargo.lock pin memakai jni 0.22.5
  (lock juga memuat jni 0.21.1 dari dependency lain) — jangan tebak.
- Commit susulan yang sama membawa perubahan branding Minecraft/Mojang
  dan folder `0/games/com.mojang` yang belum terpush.

## Compile kedua: GAGAL (2026-12-27 malam) — E0107 EventLoop generik
- Commit main `48089f2`, Actions run `52100579005`, step cargo check
  upstream package set `--no-default-features` sesudah patch 0001-0004:
  fix jni terbukti lewat. Error ASLI dari log mentah:
  `error[E0107] missing generics for struct EventLoop` di
  `crates/horizon-client/src/entry.rs:27:32`,
  `Result<winit::event_loop::EventLoop, ...>` expected 1 generic.
  (Catatan E0507 sebelumnya salah kutip dari laporan parent, diabaikan
  dan diganti seksi ini.)
- Root cause: patch 0002 menulis return type `build_event_loop` sebagai
  `EventLoop` tanpa generik. winit 0.30.13 `EventLoop<T>` tidak punya
  default T (beda dari `ApplicationHandler<T = ()>`), jadi signature
  eksplisit wajib menyebut T. Call site upstream `EventLoop::new()`
  tidak kena karena T ter-infer dari `run_app(&mut app)`.
- Bukti T = `()`, bukan tebakan: semua pemanggil `build_event_loop`
  menjalankan app yang `impl ApplicationHandler` tanpa generik di pin
  (loading_screen.rs:684 `App`, no_resources.rs:102 `Missing`,
  window_handler.rs:617 `Game`, split/mod.rs:644 `Split`,
  app_hook.rs:10 `GameApp: ApplicationHandler`), tidak ada
  `user_event`/`EventLoopProxy` di runtime, dan upstream sendiri
  menulis `EventLoop<()>` eksplisit (native_hooks/shared.rs:7122,
  set_pointer_tests.rs:23, shader_pack_looks_tests.rs:115).
- Fix: patch 0002 return type jadi
  `Result<winit::event_loop::EventLoop<()>, winit::error::EventLoopError>`
  (app/ + payload sinkron). Grep membuktikan tidak ada `EventLoop`
  tanpa generik lain di app/src + patch. Verifikasi: patch 0001-0004
  apply berurutan bersih ke pin `0342a42` di worktree sementara,
  entry.rs:27 hasil apply memuat `EventLoop<()>`. Compile lokal tidak
  dijalankan (PRD: Actions saja); bukti compile menunggu run berikutnya.
- Warning unused width/height/s, spawn_worker, Status, must_use spawn:
  warning upstream Android-cfg, bukan dead code shell. Tidak diubah:
  mengubah upstream di luar patch terdaftar demi warning melanggar
  disiplin patch.

## Compile ketiga: cargo check + build + package SUKSES, verify GAGAL sintaks (2026-12-27 malam) + fix
- Commit main `301bac1`, Actions run `52102117257`: cargo check
  SUKSES, build release `libminecraft.so` SUKSES, package unsigned
  `Minecraft-3-unsigned.apk` SUKSES. Step Verify gagal 1 detik:
  `dump xmltree: missing required flag --file` di
  `app/tools/verify-apk.sh`.
- Root cause: sintaks lama `aapt2 dump xmltree "$APK" AndroidManifest.xml`
  salah untuk build-tools 34.0.0; bentuk benarnya
  `aapt2 dump xmltree --file AndroidManifest.xml "$APK"`.
- Fix: baris xmltree di `verify-apk.sh` diganti bentuk `--file`
  (app/ + payload sinkron, `bash -n` OK). Audit semua panggilan
  aapt2/apksigner/zipalign lain di `verify-apk.sh` + `package-apk.sh`
  + workflow: `dump badging <apk>`, `compile --dir/-o`,
  `link -o/-I/--manifest/--version-code/--version-name`,
  `zipalign -f/-c -p 4`, `apksigner sign --ks/--ks-pass env:/
  --ks-key-alias/--key-pass env:/--out`, `apksigner verify [--verbose]`
  — semuanya sintaks benar; compile/link/zipalign/package sudah
  terbukti jalan di run ini, badging terbukti lewat sebelum xmltree.
  Tidak ada panggilan lain yang perlu diubah.
- Bukti compile konfigurasi persis app ini sekarang ada (check +
  release + package); yang belum terbukti: verify hijau penuh
  (hasCode/lib_name/exports/DT_NEEDED) menunggu run berikutnya,
  signing, dan boot/title screen di HP.

## Belum terbukti
1. Verify APK hijau penuh sesudah fix xmltree + signing signed;
   compile/build/package unsigned sudah terbukti run 52102117257.
2. Boot/title screen di HP: stack hasil mmap, wgpu Vulkan/GLES Exynos
   990, lifecycle surface, path external storage, assemble ±23 ribu file.
3. Ukuran resources hasil prepare/assemble belum terukur (sounds
   ±380 MB terpisah, opsional).
4. Audio Android, keyboard layar, kontrol Reborn, login — tahap lanjut.

## Kebutuhan Ben persis sebelum build pertama
1. **Signing satu-password (redesain 2026-12-27 malam, menggantikan
   jalur 4-secret/base64):** Ben cukup mengedit SATU secret repo
   `MINECRAFT_KEYSTORE_PASSWORD` (sudah dibuat parent dengan isi
   sementara `isi-nanti`) menjadi password pilihannya sendiri —
   disarankan panjang huruf+nomor. Alias tetap `minecraft`
   (`MINECRAFT_KEY_ALIAS` hanya dipakai bila isinya bukan
   placeholder/kosong). `MINECRAFT_KEYSTORE_BASE64` dan
   `MINECRAFT_KEY_PASSWORD` TIDAK dipakai lagi, Ben tidak perlu paste
   base64 apa pun. Keystore dibuat SEKALI di CI (keytool RSA 2048,
   validitas 36500 hari, key password = store password), dienkripsi
   `openssl enc -aes-256-cbc -pbkdf2 -iter 200000` dengan password
   Ben, disimpan sebagai asset release `minecraft-signing-key/
   minecraft.jks.enc` via `GITHUB_TOKEN` (job sign-apk saja yang
   `contents: write`); run berikutnya download+dekripsi dan TIDAK
   generate ulang selama asset ada, supaya update menimpa tanpa
   uninstall. Password masih `isi-nanti`/kosong = signing dilewati
   pesan jelas, compile tidak gagal. **Risiko dicatat terbuka: asset
   terenkripsi berada di release repo ini, keamanannya bergantung
   penuh pada kekuatan password Ben** — password panjang huruf+nomor
   wajib disarankan. Mengganti password sesudah asset dibuat tidak
   mengenkripsi ulang: dekripsi gagal terang (keystore tidak
   di-generate ulang diam-diam); menghapus asset = kunci signing
   berubah = uninstall wajib. Keystore lama
   `private-signing/minecraft.jks` TIDAK dipakai jalur ini dan tidak
   disentuh. Belum terbukti: run signing pertama sesudah Ben mengisi
   password aslinya.
2. **File Java Edition 26.4.1 milik Ben: SUDAH diambil** 2026-12-27
   malam dari VPS Instabox Ben via SSH langsung (rute yang Ben namai,
   bukan RDC/panel; baca+salin saja, tidak ada yang dijalankan/diubah di
   VPS). Sumber di VPS: instalasi
   `~/.local/share/rustlaunchermc/horizon/minecraft/` (client
   `versions/26.4.1/26.4.1.jar`+`.json`, `assets/indexes/36.json` +
   `assets/objects/`, `libraries/`) dan
   `~/.local/share/rustlaunchermc/horizon/server-jars/26.4.1.jar`.
   Catatan: `~/.minecraft/versions/26.4.1/` di VPS hanya berisi
   `26.4.1.json` (client jar belum terunduh di sana; 26.3 lengkap di
   sana) — yang dipakai salinan lengkap di atas. Verifikasi cocok
   persis `research-lock.json` pin + version json (id `26.4.1`, assets
   `36`): client sha1 `c51ee711a01fe08367403248f57ab6be85b372ac`
   (42.629.497 B), server sha1
   `20079a472e74225dc17f924ae69eb7710b372f58` (64.187.408 B), asset
   index 36 sha1 `0ce67b61b37acccf33b9851b92095c2b8343f9a9`
   (626.816 B); sha256 lokal = sha256 sumber VPS untuk keempat file
   kunci. Asset objects lengkap: 5.404/5.404 objek index ada, ukuran
   semua cocok, total 485.393.412 B; libraries 67 file
   (84.617.606 B, sama dengan sumber). Tersalin ke folder privat
   `private-assets/` (total 677.502.683 B, di-`.gitignore`, jangan
   masuk repo/push/artifact publik) dan sudah dikemas siap CI:
   `private-assets/minecraft-inputs.tar.gz` (566.409.439 B, sha256
   `ce351c65e7040a1b38e01734fcbf16c23e8b0364876a9ef677dcf201afc1d6da`,
   isi `minecraft/` + `server.jar`, 5.887 entri). Tarball itu TIDAK
   di-upload ke mana pun: repo `efxd29/build-anything` publik, dan jalur
   resources yang dipilih (seksi di bawah) tidak membutuhkannya lagi --
   CI download file terpin yang sama dari CDN resmi Mojang, paket HP
   dikemas lokal dari salinan privat ini.
3. Package id: **selesai, `com.mojang`**. HP target: sudah diketahui.
   Azure app id: belum diberikan, tidak dibutuhkan Tahap 2, jangan
   ditulis di repo.

## Langkah parent
1. Payload siap push ada di `push-payload/` (struktur persis repo tujuan:
   `.github/workflows/minecraft-reborn-build.yml` di root repo +
   `minecraft-reborn-horizon/{PRD.md,PORT-PLAN.md,STATUS.md,app/...}` di
   branch `main`), daftar file/hash di `PUSH-MANIFEST.md` (di luar
   payload). Push SATU commit lewat cloud browser ke
   `efxd29/build-anything`; jangan dispatch terpisah — trigger push
   (path `minecraft-reborn-horizon/**` + workflow itu sendiri) langsung
   menjalankan `build-apk` dari push yang sama. `workflow_dispatch`
   hanya cadangan manual. Jangan push clone upstream, aset Minecraft,
   atau keystore.
2. Compile tidak menunggu secret: push menjalankan `build-apk`
   (unsigned) lalu `sign-apk` yang dilewati terang-terangan selama
   `MINECRAFT_KEYSTORE_PASSWORD` masih `isi-nanti`. Ben mengedit SATU
   secret itu ke password pilihannya (panjang huruf+nomor) kapan pun
   siap; run berikutnya membuat keystore sekali di CI + asset
   terenkripsi, lalu menghasilkan APK signed final. Tanpa paste
   base64, tanpa fallback debug key.
3. Pantau compile, laporkan hasil apa adanya; artifact unsigned adalah
   bukti compile saja (belum bisa diinstall final), artifact signed
   `Minecraft-<nomor>.apk` ke Ben untuk tes `app/TESTING.md`.

## Batas dipatuhi
Tidak compile/check/build lokal, tidak push, tidak sentuh
server/panel/RDC, tidak buka ZaRust/project lama/port Android lain
(modul Starling dikeluarkan, bukan dipakai), aset Minecraft tidak
diunduh dari internet — disalin dari VPS Instabox Ben sendiri via SSH
atas perintah Ben, disimpan privat di `private-assets/` (gitignored),
Azure app id tidak dikarang, `PRD.md` tidak diubah
(sha256 `882ad5c2…c050`).

## Branding (perintah Ben 2026-12-27 malam)
Semua branding Zalith Reborn/Zalith Launcher di app dibersihkan: nama
app Minecraft, package `com.mojang` (satu-satunya identifier com.*,
tidak ada com.* lain di app/payload), komentar manifest/Cargo/icon/
patch/workflow diganti Minecraft. `PRD.md` Ben tidak diubah; sebutan
Zalith Reborn di PRD/PORT-PLAN/COMPILE-AUDIT adalah konteks acuan
menu, bukan branding app. Kandidat rename sesudah push selesai:
folder `minecraft-reborn-horizon` dan workflow
`minecraft-reborn-build.yml` (belum di-rename, push lagi jalan).

## Audit ukuran APK (2026-12-27 malam, run 52106451982)
APK unsigned pertama 1.222.599.790 byte. Penyebab terbukti dari
konfigurasi (artifact tidak diunduh): APK hanya manifest+res kecil +
satu `libminecraft.so` yang disimpan TANPA kompresi (`zip -0` di
package-apk.sh), jadi ukuran APK = ukuran .so. .so sebesar itu karena
`strip = false` + `debug = "line-tables-only"` mempertahankan symtab
penuh graph ~80 crate (wasmtime/wgpu/naga termasuk), dan
`codegen-units = 16` (upstream release: 1) melemahkan DCE antar-unit.
Bukan aset terbundel: package-apk.sh hanya memasukkan lib/, tidak ada
aset Minecraft di APK. Artifact zip ~270 MB membuktikan isinya sangat
kompresibel (symtab/line-tables), bukan kode mesin murni.
Perbaikan diterapkan (perilaku game tidak berubah): profile.release
`strip = "symbols"`, `debug = 0`, `codegen-units = 1` (persis upstream),
dan package-apk.sh deflate `zip -9` (sah karena
`extractNativeLibs=true`, installer mengekstrak .so; alignment halaman
di dalam APK hanya perlu untuk extractNativeLibs=false). Tradeoff
tercatat: backtrace crash kehilangan file:line (lokasi panic tetap);
split-debuginfo ditinjau lagi di Tahap 5. Ukuran hasil perbaikan belum
terbukti sampai compile berikutnya.


## Install HP pertama: paket tidak valid (2026-12-27 22:09 WITA)

Ben install `Minecraft-6.apk` (64,14 MB, run 52111710054 signed sukses)
→ "Aplikasi tidak diinstal karena paket tampaknya tidak valid".

Audit konfigurasi: urutan zipalign→apksigner benar, apksigner verify
--verbose hijau di CI, minSdk 26/targetSdk 33, hasCode=false +
NativeActivity lib_name=minecraft benar, .so deflated +
extractNativeLibs=true sah, versionCode 6. Penyebab paling terbukti:
app lama package `com.mojang` yang sama dari project Minecraft
sebelumnya masih terinstall di HP dengan kunci signing berbeda;
kunci CI baru ini pertama kali dibuat, jadi Android menolak update
beda tanda tangan sebagai paket tidak valid. Fix di HP: uninstall
app Minecraft lama (com.mojang) dulu, baru install Minecraft-6.apk.
Verify CI diperkuat apksigner verify --verbose --print-certs supaya
digest sertifikat tercatat tiap build. Belum terbukti sampai Ben
uninstall + install ulang.

## Jalur resources dipilih + diimplementasikan (2026-12-27 malam)

Fakta pemicu: Minecraft-6 terinstall+terbuka di Note 20, layar
"No prepared game files", resources kosong. Tiga pilihan dievaluasi:

1. **Input terenkripsi ke CI: ditolak.** Repo publik; ciphertext
   566 MB di release tetap distribusi file Mojang yang keamanannya
   bergantung password, dan koordinator tidak tahu password secret Ben
   untuk mengenkripsi (mengarang password dilarang). Lebih buruk dari
   pilihan terpilih di semua sisi.
2. **Paket input siap HP: DIPILIH, digabung download resmi di CI.**
   Bukti kunci: (a) version JSON Ben memuat URL resmi piston-data
   client/server + asset index piston-meta, semua SHA-1 cocok
   research-lock pin (manifest `2e78ccd2...`, client `c51ee711...`,
   server `20079a47...`, index 36 `0ce67b61...`), jadi CI Ben bisa
   download file terpin persis dari Mojang sendiri -- tidak ada file
   Mojang di-upload ke repo/release/artifact publik, tidak ada secret
   baru, tidak ada langkah Ben untuk facts. (b) Facts = tabel hitungan
   saja, tanpa kode/aset/jar Mojang (docs/prepare-without-java.md),
   jadi artifact facts boleh; assembled resources berisi aset Mojang
   jadi job assemble-check sekarang verify-only, upload-nya dihapus.
   (c) Assemble di HP hanya menyalin subset asset store
   panorama/fonts/packs/languages: 159 objek, 99.813.372 byte (bukan
   5.404 objek/485 MB; sounds 384 MB terpisah, audio mati Tahap 2).
   Paket zip input (jar+index 36+subset, tanpa facts) sudah dibangun
   dan terverifikasi lokal: 60.559.073 byte, sha256
   `f568cdee...beadf`, di `private-assets/` (jangan kirim versi
   no-facts ini ke Ben). Sesudah CI facts jadi, koordinator menjalankan
   `app/tools/make-input-package.py --facts <facts.zip>` menghasilkan
   paket lengkap, mengirimnya ke Ben privat, Ben ekstrak satu zip ke
   `0/games/com.mojang/` lalu buka app (Minecraft-6 yang sudah
   terinstall sudah bisa; APK baru tidak wajib untuk title).
3. **Download otomatis di app dari Mojang: ditunda, bukan ditolak.**
   Benar untuk jangka panjang (update/circle), tapi malam ini berarti
   kode downloader+TLS+sha1 baru, siklus compile baru, dan gerbang
   kepemilikan (login Microsoft/Azure id belum ada; aset tidak boleh
   terbuka tanpa kepemilikan). Paket pilihan 2 sampai title lebih
   cepat dengan APK yang sudah terbukti terbuka.

Perubahan: workflow `prepare-facts`/`assemble-check` download resmi
via `app/tools/fetch-mojang-inputs.py` (seleksi libraries linux
terbukti persis 67 file salinan privat Ben; dry-run lokal cocok pin:
client 42.629.497, server 64.187.408, libraries 84.617.606/67,
objects all 485.393.412/5.404, subset assemble 99.813.372/159),
dispatch default prepare+assemble true, input `build_apk` untuk run
prepare-saja, `prepare_inputs_release` dihapus. Shell index diperbaiki
26.json (contoh docs upstream) -> 36.json (id asli 26.4.1; shell lama
tetap menerima satu JSON apa pun, jadi Minecraft-6 tidak rusak).
Workflow duplikat basi `app/.github/workflows/build.yml` dihapus
(kanonis payload root repo; duplikat itu masih memuat upload resources
Mojang). Belum terbukti: run CI prepare/assemble pertama, facts size,
assemble+title di HP. Risiko dicatat: artifact facts di repo publik
bisa diunduh siapa pun yang login selama belum dihapus koordinator
(tabel hitungan saja; keputusan publish facts upstream masih terbuka,
jadi hapus artifact segera sesudah paket dibuat); paket HP berisi file
Mojang milik Ben, kirim privat saja dan link-nya jangan disebar.

## Jalur C: login + download pertama (2026-12-27 malam, kode saja)

Modul terpisah `app/src/account.rs` + `app/src/download.rs` +
`app/ACCOUNT-DOWNLOAD.md`, wiring tipis di `lib.rs` (template config
Azure, store akun, log `first-run state`, session/`--name` ke engine;
tidak ada download otomatis, menu Jalur B yang menggambar + memicu).
Microsoft device-code mengikuti pola launcher desktop Horizon resmi di
pin (devicecode → polling → Xbox → XSTS → Minecraft → entitlements →
profil, refresh <1 jam, session file sekali-baca 0600 persis format
desktop). Ely.by via API resmi authserver.ely.by (authenticate/refresh/
invalidate, 2FA `password:token`, password tidak disimpan); offline =
username tervalidasi. Token tersegel ChaCha20-Poly1305 di storage
internal (0600), `accounts.json` hanya data publik. Download pertama
hanya untuk Microsoft pemilik Java Edition yang diverifikasi segar ke
Minecraft services sebelum fetch; Ely.by/offline ditolak di modul dan
jalurnya import file sendiri. Sumber hanya Mojang resmi (piston-meta
terpin SHA-1 research-lock, piston-data, resources.download), tiap file
cek ukuran+SHA-1, `.part`+Range resume, scope Essential (subset assemble
panorama/font/packs/bahasa) sebelum Full (semua objek+sounds),
libraries Java tidak diunduh. Assemble shell sekarang juga menerima
jar+index hasil download. Azure app id Ben BELUM diberikan: konfigurasi
`0/games/com.mojang/config/microsoft-client-id.txt` (dibuat berisi
instruksi) atau variabel build `MINECRAFT_MSA_CLIENT_ID`, tidak ditulis
di repo; app juga harus lolos review Mojang. Belum terbukti: compile
Actions dengan dependency baru, login Microsoft/Ely.by asli, download +
resume nyata di HP, session diterima engine/join online-mode, server
online-mode Ely.by (butuh session service engine, belum dibuat —
Ely.by/offline launch `--name`). Detail + risiko: ACCOUNT-DOWNLOAD.md.


## Jalur B: menu launcher dari inventaris APK acuan (2026-12-27 malam, kode saja)

APK acuan Zalith Reborn `1.4.4.0-TOWO` diunduh hanya untuk inventaris
tampilan/fitur (330.065.344 byte, SHA-256
`29d9a74e...48f8e`, lokal di `reference/`, tidak ikut payload/push).
Checklist bukti `MENU-INVENTORY.md`: **314 item** — 107 implemented,
4 implemented-editor, 1 implemented-launcher, 61 adapted, 78 stored-not-applied,
35 not yet, 28 PRD-excluded. Tidak ada klaim screenshot-match/100%.

Menu Rust baru `app/src/menu.rs` dirender software-framebuffer lewat
`ANativeWindow_lock` + polling android-activity yang sudah dilink winit;
tidak consume winit event loop sebelum game, tidak tambah egui/wgpu kedua.
Layar: Home, Account, Settings 5 tab/62 setting, Version list/manager/config
(satu entri nightly 26.4.1), Download resource/world/shader, Files, .hmod,
Control Manager/Editor, Custom Background/Mouse, About, Controller Remap,
Logs, notice/dialog, keyboard layar sendiri. Akun memakai store Jalur C
(Microsoft device-code + cancel, Ely.by + 2FA, offline), bukan store kedua.
First-run final (penegasan Ben 22:26): install -> layar login -> sesudah
login Microsoft pemilik download Mojang Essential jalan OTOMATIS di layar
download khusus (fase/file/byte/% dari `download::Progress`, cancel/resume)
-> selesai langsung assemble + masuk game, tanpa tekan Launch Game lagi dan
tanpa paket manual. Facts dibundel di dalam APK sebagai asset oleh CI
(`build-apk` needs `prepare-facts`, cache per pin+versi) dan diekstrak app
ke internal storage; paket input manual hanya jembatan tes title screen.
Azure app id diinjeksikan dari repository variable
`MINECRAFT_MSA_CLIENT_ID` (tidak di repo); kosong = Microsoft
not-configured. Ely.by/offline tidak bisa download file Mojang: sesudah
login mereka diarahkan tambah Microsoft pemilik atau import file sendiri;
bila akun Microsoft pemilik juga tersimpan, download tetap otomatis lalu
main sebagai akun terpilih. Render distance + worker threads diterapkan; setting lain yang
belum menyentuh engine ditandai stored-not-applied di inventaris.

Belum terbukti: compile Actions untuk menu/dependency langsung
`flate2`/`png` + API android-activity/NativeWindow, menu tampil/sentuh di
Note 20, login/download asli, Play masuk Horizon sesudah menu. Belum dibuat:
overlay sentuh/virtual mouse/gyro/gesture/hotbar/floating game menu di
dalam game, banyak efek setting engine, filter/kategori/sort/detail/
dependency download, search world online, SAF/share/browser intent.
Compile hanya Actions; tidak compile lokal, tidak push dari jalur ini.

## Compile ketujuh: GAGAL (2026-12-27 22:34 WITA, run 52123609553, commit cb668bb) + fix

pack-facts sukses (artifact horizon-facts-26.4.1 3,76 MB), build-apk
gagal di Build libminecraft.so, sign-apk skipped, tidak ada artifact APK.
Error dari log: menu.rs:218 `output_buffer_size()` (png 0.18 mengembalikan
`Option<usize>`, sekarang `?`), menu.rs:4229 `app.input_events` tidak ada
di android-activity 0.6.1 (sekarang `input_events_iter()` + `iter.next()`
sesuai contoh docs.rs crate itu), menu.rs:1894/2071 temporary
`&menu.…_query.clone()` di cabang else (sekarang borrow field langsung,
pola sama dibersihkan di auth_status/game_download_error/dialog/keyboard),
warning download.rs:617 assignment `have = 0` tidak pernah dibaca (dihapus).
Satu error yang dilaporkan sebagai menu.rs:799 `rect.w / 3` expected u32
tidak ditemukan di file yang dipush (baris 799 adalah format string
save_controls, tidak ada ekspresi `rect.w / 3` di seluruh menu.rs; semua
pembagian lebar i32÷i32). Audit statis penuh menu/account/download/lib
menemukan dan memperbaiki error berikutnya sebelum compile ulang:
`unsafe extern "C"` wajib di edition 2024 (menu.rs:333), borrow E0502
editor drag (`menu.setting_bool` saat `menu.controls` terpinjam mutabel,
snapping sekarang dihitung sebelum `get_mut`), dan dead_code
(refresh_elyby, Action::Scroll, KbTarget::Layout*, BtnStyle::Plain,
Btn.label) diberi `#[allow(dead_code)]`. Belum terbukti: compile Actions
berikutnya. Tidak compile lokal, tidak push dari jalur ini.

## Compile kedelapan: GAGAL 1 error (2026-12-27 malam, run #8) + fix

Satu error: `menu.rs:799` format string `save_controls` punya 20
placeholder, 19 argumen. Root cause: kolom flags formatnya 8 slot,
argumennya cuma 7 bool (toggle/swipeable/passthru/forward_lock/
finger_tracking/in_game/in_menu); field ke-8 yang hilang adalah
`orientation` (0 Free, 1 Up, 2 Down, 3 Left, 4 Right) — satu-satunya
field `ControlButton` yang belum masuk baris utama (sebelumnya cuma
baris `orientation=` terpisah). Fix bukan hapus placeholder:
`save_controls` sekarang menulis `b.orientation` sebagai flags[7],
`load_controls` membacanya dari `flags.get(7)` (file lama 7 flags
tetap kebaca, baris `orientation=` tetap dihormati dan menimpa dengan
nilai sama). Data kontrol round-trip penuh: nama, 4 keycode,
geometri, style, 7 bool, orientation.

Audit semua format macro di `app/src/*.rs` (format!/writeln!/eprintln!/
panic!/assert! dengan string literal): 227 macro, sesudah fix
0 mismatch placeholder vs argumen. assert_eq!/matches!/json! tidak
memakai format string. Verifikasi statis saja; belum terbukti compile
Actions berikutnya. Tidak compile lokal, tidak push dari jalur ini.

## Compile kesembilan: compile+package SUKSES, Verify false-negative (run #9) + fix

Run #9 gagal hanya di Verify unsigned APK:
`verify-apk: FAIL: libminecraft.so is not AArch64`, padahal
`android_main` + `ANativeActivity_onCreate` terbaca dari .so yang sama.
Error identik pernah di run #5; run #6 lolos. Root cause terbukti:
`verify-apk.sh` memakai `set -o pipefail` + `readelf -h | grep -q
AArch64`. `grep -q` keluar begitu baris Machine cocok, readelf yang
masih menulis kena SIGPIPE (exit 141), pipeline dianggap gagal walau
match — race, makanya intermittent. Direproduksi lokal (pipeline
serupa exit 141).

Fix: deteksi AArch64 dari byte header ELF langsung via `od` —
magic ELF, EI_CLASS=2 (ELF64), EI_DATA=1 (LE), e_machine offset 18
u16 LE harus 183 (EM_AARCH64); selain itu tetap FAIL dengan nilai
e_machine terbaca. Diuji lokal tanpa compile app: header sintetis
AArch64 lolos; x86-64 (62), ARM32, bukan-ELF, dan /bin/ls host
(x86_64) semua FAIL benar. `bash -n` lolos. Sisa `grep -q` di script
produsernya `echo` variabel tertangkap (satu write kecil), bukan
proses eksternal, tidak kena race yang sama. Payload sinkron,
PUSH-MANIFEST diperbarui (verify-apk.sh 7085 B, sha256 856bda01…).
Siap push; belum terbukti sampai compile Actions berikutnya.

## Compile kesepuluh SUKSES + tes HP pertama menu (2026-12-28 01:18 WITA) + fix dead-end

Run #10 (52133509596, commit 456980e) sukses total 32m52s: pack-facts
23s, build-apk 31m38s, sign-apk 45s; artifact signed `Minecraft-10.apk`
72.004.204 byte. Screenshot Ben di Note 20 membuktikan: menu terbuka,
akun offline "SSSN" berhasil dibuat + terpilih. Belum terbukti:
download Mojang, assemble, title screen, login Microsoft/Ely.by asli.

Bug dari screenshot itu: layar Account hanya menampilkan teks bawah
"LOGIN TO DOWNLOAD MINECRAFT AUTOMATICALLY" tanpa langkah berikutnya
yang jelas, judul MINECRAFT bertumpuk teks kecil, latar checkerboard,
tombol atas cuma "DL"/"SET". Root cause terbukti dari kode:
1. Penjelasan ownership + tombol Import hanya ada di dialog yang bisa
   ditutup (Return/Back); sesudah ditutup tidak ada panel permanen.
2. Toast "Login to download..." dari first-run tidak pernah
   dibersihkan, jadi tetap tampil sesudah login offline berhasil.
3. Menu tidak pernah memeriksa file import di `input/`: import lengkap
   pun balik ke dialog ownership, dan Play tidak bisa mencapai
   assemble di lib.rs — jalur import buntu total.
4. Menambah akun Microsoft pemilik mengganti akun terpilih (upsert
   memilih akun baru), jadi pemain offline tidak lagi yang main.

Fix (kode saja, belum compile/tes HP): panel first-run permanen di
layar Account (+ tombol yang sama di note Home) selama resources
belum ada — Add Microsoft Account / Import Own Files / Check Imported
Files, atau Download Minecraft / Assemble & Play sesuai state, dengan
path import persis (`<external>/input`, `26.4.1.jar` +
`assets/indexes/36.json` + `assets/objects/`) dan daftar yang masih
kurang. Deteksi import di menu: buka ulang app / Resume sesudah copy
= assemble otomatis + main sebagai akun terpilih; saat menu terbuka,
panel berubah jadi Assemble & Play dalam ~2 detik. Akun Microsoft
pemilik yang sudah tersimpan tetap download otomatis; menambah akun
Microsoft tidak lagi mengganti pemain Ely.by/offline terpilih.
Batas kepemilikan tidak berubah: offline/Ely.by sendiri tidak membuka
download Mojang, tidak ada aset Mojang didistribusikan. Layout: top
bar opaque, judul + versi satu baris tidak bertumpuk, tombol atas
"Download"/"Settings", latar gradient polos (checkerboard dibuang),
glyph M/N/W dibedakan, teks panjang (path) wrap benar.

## Rebase ke nightly baru 050b304 (2026-12-28, kode saja, belum push/compile)

Nightly resmi baru terdeteksi ±02:20 WITA: tag `nightly` dan
`nightly-source/2026-12-27-050b304` sama-sama menunjuk commit
`050b30414bdb49c022cc73e0bcdee6af25f6ea6a` (diverifikasi `git ls-remote`
+ fetch; 680 commit di depan pin lama, pin lama ancestor-nya). Tetap
Minecraft 26.4.1, protocol 779, data version 5141, Java prepare 25
(`version.rs` di commit itu); `research-lock.json` tidak berubah sama
sekali, jadi pin file Mojang + facts tidak berubah isinya (cache facts
CI berkunci pin, jadi pack-facts jalan sekali lagi). Rust tetap 1.99.1;
winit 0.30.13, wgpu 31.0.1, android-activity 0.6.1, cpal 0.16.0,
wasmtime 50.0.4 — semua sama dengan pin lama. Satu entri versi 26.4.1
tetap; yang diganti isi entrinya (pin), sesuai PRD §4. Pin lama
`0342a42` adalah titik rollback dan clone utama tetap bersih di sana.

Verifikasi patch di worktree terpisah pada commit baru (clone utama
tidak disentuh): 0001–0003 apply bersih apa adanya. Patch 0004 versi
lama gagal persis di 4 file (`loading_screen.rs`, `no_resources.rs`,
`split/mod.rs`, `window_handler.rs`) — claim terbukti. Sebabnya satu
commit Android di antara kedua nightly, `bff84ba127` "fix(android):
restore the render surface after app resume": upstream sekarang punya
lifecycle Android sendiri yang lebih lengkap dari patch kita
(`suspend_android_surface`/`resume_android_surface` di renderer,
`suspended`/`resumed` di Game/Loading/Missing/App/Split termasuk
compositor splitscreen, `pause_for_android_suspend`, guard
idle/about_to_wait). Bagian lifecycle patch 0004 karena itu dibuang
total (termasuk `adopt_window`); yang dipertahankan hanya
sentuh-sebagai-mouse (upstream masih hanya mencatat Touch sebagai
`last_input`), sekarang 3 file +70/−0, nama file patch sama supaya
tidak ada file lama tertinggal di repo. Sesudah itu keempat patch
apply bersih berurutan dari tree bersih: 23 file, +224/−4832
(penghapusan Starling sama persis; modul Starling di nightly baru file
yang sama dan tidak berubah isinya, sesudah patch grep "Adapted from
Starling" hanya menyisakan komentar file pengganti kita).

Audit permukaan shell di nightly baru: entry/argv tidak berubah
(`entry.rs` hanya tambah satu hook mod; tiga call site `EventLoop::new`
sama, ditangani patch 0002; belum ada `android_main` upstream),
`horizon-guest-stack` tidak berubah (patch 0003 tetap perlu),
`horizon_game::main`/`GAME_IDENTITY`/`horizon_prepare::facts::assemble`
tidak berubah, feature `horizon-extras`/`audio` tetap ada, SDL3 kini
masuk tapi hanya di feature `controllers` yang mati di build kita,
cfg wgpu `gles` tetap mencakup Android, CI Android upstream tidak
berubah. Baris cfg Android di `crates/`: 53 → 93 (hampir semua dari
commit lifecycle itu).

Pin digeser di: workflow `HORIZON_PIN` (+ teks nightly 2026-12-27),
`app/tools/apply-patches.sh`, `app/src/lib.rs` (`HORIZON_PIN`),
komentar pin di `app/Cargo.toml`, `app/README.md`, `app/src/account.rs`,
`app/src/download.rs`, `app/ACCOUNT-DOWNLOAD.md`,
`app/tools/make-input-package.py`, `app/patches/README.md`, patch 0004
baru; payload disinkronkan + `PUSH-MANIFEST.md` diregenerasi. Dokumen
historis (PORT-PLAN §1–7, COMPILE-AUDIT, seksi lama STATUS) tetap
menyebut pin lama sebagai sejarah; addendum PORT-PLAN §8 mencatat
rebase ini.

Belum terbukti: compile Actions di pin baru (termasuk apakah graph
680 commit upstream lolos cargo check Android + build release kita),
boot/title screen, lifecycle suspend/resume upstream di Note 20,
sentuh-sebagai-mouse di menu/title. Build lama (Minecraft-10, pin
`0342a42`) tetap yang terpasang/terbukti sampai build pin baru terbukti
di HP; jangan klaim nightly baru jalan sebelum itu.

## Rebase ke nightly baru 32847fd (2026-12-28 ±07:20 WITA, kode saja, belum push/compile)

Nightly resmi baru terdeteksi ±07:20 WITA: tag `nightly` dan
`nightly-source/2026-12-27-32847fd` sama-sama menunjuk commit
`32847fd831fbc510add5a2596e3350a8df2d0790` (diverifikasi
`git ls-remote`; pin lama `050b304` ancestor-nya, 172 commit di
belakang, 616 file berubah). Tetap Minecraft 26.4.1, protocol 779,
data version 5141, Java prepare 25 (`version.rs` di commit itu);
`research-lock.json` tidak berubah, jadi pin file Mojang + isi facts
tidak berubah (cache facts CI berkunci pin, pack-facts jalan sekali
lagi). Rust tetap 1.99.1; winit 0.30.13, wgpu 31.0.1,
android-activity 0.6.1, cpal 0.16.0, wasmtime 50.0.4 — semua sama
dengan pin lama (Cargo.lock hanya +36 baris: member `horizon-ios`).
Satu entri versi 26.4.1 tetap; yang diganti isi entrinya (pin),
sesuai PRD §4. Pin lama `050b304` adalah titik rollback
(Minecraft-12 dari pin itu sukses compile di Actions run #12, tes HP
title-screen masih owed) dan clone utama tetap bersih di `0342a42`,
tidak disentuh.

Verifikasi patch di worktree terpisah `upstream/wt-32847fd` (direset
bersih dulu dari sisa apply --3way, dan direset bersih lagi
sesudahnya): patch 0004 apply bersih apa adanya (+70/−0, 3 file).
Patch 0001–0003 versi lama gagal persis di file yang diubah upstream
dan diregenerasi dengan intent yang sama:

- 0001 (26 file, +64/−6292): upstream mengubah `touch.rs` (+2),
  `touch/draw.rs`, `touch/layout.rs` (+29) dan menambah submodul
  `touch/holds.rs` (+96, tanpa header Starling sendiri tapi hanya
  dideklarasikan dari `touch.rs` berheader Starling dan hanya dipakai
  modul itu + touch iOS) — holds ikut dikeluarkan bersama 12 file
  Starling lama. Di atas modul itu upstream kini punya wiring
  play-touch Android sendiri (part 11a,
  `game/interface/android_touch.rs`, state machine-nya
  `TouchControls` Starling) dan touch iOS dari port Raymon82777
  (`game/interface/touch_input.rs`, cfg iOS saja). android_touch
  ditulis ulang minimal tulisan sendiri: hook inert
  (`touch_play_active` false, poll kosong, draw kosong — jari tetap
  mouse lewat 0004 yang hook-nya mendahului branch play-touch
  upstream), owner-counting `touch_mapped_key`/`touch_mouse_mapping`
  dipertahankan persis untuk rute pad `Source::Touch` + parity
  test-nya. touch_input dihapus beserta call site cfg-iOS-nya
  (window_handler/hud/ime/pointer_capture/pad/play_input);
  save-for-background iOS upstream tidak disentuh. Sesudah patch,
  grep "Adapted from Starling" hanya menyisakan komentar file
  pengganti kita.
- 0002 (4 file, +68/−3): upstream menambah host command line iOS di
  `entry.rs` (`set_args`/`args()`/`set_notice`, `prepare()` membaca
  `args()`). Registry `AndroidApp` + `build_event_loop()` + injeksi
  argv env dipertahankan persis, injeksi kini sesudah `args()`;
  `set_args` tidak dipakai supaya kontrak shell tidak berubah. Tiga
  call site `EventLoop::new` sama seperti pin lama.
- 0003 (1 file, +65/−4): upstream menambah cabang inspeksi stack
  FreeBSD; cabang Android `/proc/self/maps` kita dipertahankan persis,
  hanya daftar cfg yang diperluas memuat `target_os = "android"` di
  samping FreeBSD. Android tetap lewat `prepare()` non-Linux/FreeBSD
  -> `inspect_current()`.

Sesudah regenerasi, keempat patch apply bersih berurutan dari tree
bersih `32847fd`: 31 file berubah, +267/−6299.

Audit permukaan shell di nightly baru: belum ada `android_main`
upstream; `horizon_game::main`/`GAME_IDENTITY` tidak berubah
(`crates/horizon-game/` tidak berubah sama sekali);
`horizon_prepare::facts::assemble`/`Sources` tidak berubah (diff
prepare hanya metadata steps + versi launch API 0.1.2); feature
`horizon-extras`/`audio` tetap ada di horizon-game/horizon-client;
SDL3 tetap hanya di feature `controllers` yang mati di build kita;
cfg wgpu `gles` tetap di horizon-client + horizon-client-render; CI
Android upstream hanya berubah soal cache. Member workspace baru
`ios/rust/horizon-ios` + exclude `ios/rust/winit` tidak mengganggu
build Android kita: app adalah workspace sendiri dengan path-dep ke
crate upstream saja, horizon-ios tidak di-depend siapa pun di graph
kita, dan manifest-nya valid di checkout pin (cargo check subset
upstream di workflow tetap mem-parse workspace itu — belum terbukti
sampai Actions jalan). Baris cfg Android di `crates/`: 93 -> 100.

Pin digeser di: workflow `HORIZON_PIN` (teks nightly tetap
2026-12-27, sesuai tag), `app/tools/apply-patches.sh`,
`app/src/lib.rs` (`HORIZON_PIN`), komentar pin di `app/Cargo.toml`,
`app/README.md`, `app/src/account.rs`, `app/src/download.rs`,
`app/ACCOUNT-DOWNLOAD.md`, `app/tools/make-input-package.py`,
`app/patches/README.md`, patch 0001–0003 baru; payload disinkronkan
+ `PUSH-MANIFEST.md` diregenerasi. Dokumen historis (PORT-PLAN §1–8,
COMPILE-AUDIT, seksi lama STATUS) tetap menyebut pin lama sebagai
sejarah; addendum PORT-PLAN §9 mencatat rebase ini.

Belum terbukti: compile Actions di pin baru (termasuk apakah graph
172 commit upstream + stub android_touch + penghapusan touch_input
lolos cargo check Android dan build release kita, dan workspace
dengan member horizon-ios ter-parse di CI), boot/title screen,
lifecycle suspend/resume upstream di Note 20, sentuh-sebagai-mouse
di menu/title, play-touch inert tidak mengganggu input pad/keyboard.
Build lama tetap yang dipakai sampai build pin baru terbukti masuk
game di HP; world dicadangkan sebelum ganti nightly. Jangan klaim
nightly baru jalan sebelum itu.
