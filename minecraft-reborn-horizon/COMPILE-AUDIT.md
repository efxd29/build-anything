# Audit risiko compile pertama — Minecraft Reborn + Horizon

Tanggal: 2026-12-27 malam. Metode: audit statis berbasis bukti source pin
`0342a42bd8279d6d5ba4b06ef6f3271b797f5667` (clone `upstream/horizon`
bersih, tidak diubah) + dokumen resmi. **Tidak ada compile lokal** (PRD:
compile hanya GitHub Actions Ben), tidak push. Ben minta kerja terlihat
dan transparan 100%: tabel ini membedakan terbukti / diperbaiki /
belum terbukti apa adanya.

## Terbukti benar dari source pin / dokumen resmi

| Asumsi | Bukti |
|---|---|
| winit 0.30.13 re-export `AndroidApp` di `winit::platform::android::activity`; android-activity 0.6.1 | `upstream/horizon/Cargo.lock:8650-8652,165-167`; `app/src/lib.rs:45`; docs.rs winit 0.30 |
| `internal_data_path`/`external_data_path` → `Option<PathBuf>` | docs.rs android-activity 0.6 (`native_activity/mod.rs`); pemakaian `app/src/lib.rs:111-113`. Catatan: docs terbaca 0.6.2, lock 0.6.1, signature sama di seri 0.6 |
| `AndroidApp: Clone`, Send+Sync, reference-counted | docs.rs android-activity; registry patch 0002 `Mutex<Option<AndroidApp>>` + clone |
| `android_main` tanpa `extern "C"`, `#[unsafe(no_mangle)]` | glue android-activity deklarasi fn Rust-ABI, `AndroidApp` bukan repr(C); `app/src/lib.rs:490-491` |
| `horizon_client::entry::set_android_app` terlihat (Android) | `pub mod entry` `crates/horizon-client/src/lib.rs:9`; patch 0002 menambah `pub fn` cfg Android |
| `build_event_loop` + 3 call site upstream | patch 0002; `loading_screen.rs:44`, `no_resources.rs:45`, `resource_loader.rs:440` di pin |
| `touch_as_mouse` patch 0004 antar sibling modul `game` | discovery flatten `crates/horizon-client/build.rs:30-37` + `horizon-game-discovery/src/lib.rs:42-90`; `pub(super)` terlihat sibling. Field `Touch` winit: belum terbukti dari tree |
| `horizon_game::main` + `GAME_IDENTITY` pub | `crates/horizon-game/src/lib.rs:25-26,54`; contoh resmi `:8-15` |
| `horizon_prepare::facts::assemble` + `Sources` persis | `crates/horizon-prepare/src/facts.rs:427-448`; `Log`/`Progress` `src/lib.rs:40,43`; pemanggilan `app/src/lib.rs:295-308` cocok |
| Feature unification game/client/extras, controllers keluar | `app/Cargo.toml:49,57`; `horizon-game/Cargo.toml:11,33-35`; `horizon-client/Cargo.toml:151,161,164` |
| `horizon-prepare` tanpa `[features]`, deps aman statis, Java exporter tidak dipanggil | `crates/horizon-prepare/Cargo.toml:1-27` |
| `[patch.crates-io]` 4 vendored identik upstream, tidak ada yang hilang | `app/Cargo.toml:72-75` vs `upstream/horizon/Cargo.toml:122-132`; versi cocok lock pin |
| build.rs discovery sesudah patch 0001: tidak ada referensi yatim, stub `touch_buttons.rs` dipertahankan | crate render tanpa build.rs; grep generator/discovery kosong |
| Let-chains edition 2024, `set_var` unsafe terbungkus, `forbid(unsafe_op_in_unsafe_fn)` dipatuhi | `app/Cargo.toml:20,24`; toolchain pin 1.99.1; `app/src/lib.rs:36,76-77,373-384` |
| Asm tukar stack: offset stp/ldp, save x19-x21/x30, `clobber_abi("C")`+in x20/x21/x0, alignment sp, cast `enter`, lifetime `run_ref`, munmap return normal | `app/src/lib.rs:408-474` (audit instruksi per instruksi) |
| NDK clang linker env, API 26 = minSdk | workflow build step; `AndroidManifest.xml` minSdk 26 |
| mimalloc masuk graph, feature override mati | `horizon-threads/Cargo.toml:11-12`; `horizon-client/src/lib.rs:15-17` |
| aapt2 compile/link, vector icon minSdk 26, zipalign→apksigner urutan, targetSdk 33 = platform jar | `app/tools/package-apk.sh`; workflow SDK step |
| Manifest hasCode=false + lib_name=minecraft ↔ cdylib `libminecraft.so`, exported, singleTask | `AndroidManifest.xml`; `app/Cargo.toml:30-31` |

## Diperbaiki statis dalam audit ini (file berubah)

1. **Bug nyata fatal jalur panic** — `resume_unwind` di dalam guest stack
   menyeberangi asm + `extern "C"` = UB. Diperbaiki: payload panic dibawa
   keluar lewat slot, di-resume sesudah stack switch return normal.
   File: `app/src/lib.rs` (+ salinan payload). Komentar patch 0003→0002
   dan 136→152 MiB juga dibetulkan di file yang sama.
2. **verify-apk.sh diperkuat** — sekarang juga cek: nilai lib_name persis
   `"minecraft"`, ekspor `ANativeActivity_onCreate` (tanpa ini APK
   terinstall tapi tidak bisa launch), ELF AArch64, whitelist DT_NEEDED
   library sistem (menangkap `libc++_shared.so`), `zipalign -c`,
   `apksigner verify`. File: `app/tools/verify-apk.sh` (+ payload).
3. **Pin NDK + build-tools** — workflow install `ndk;27.2.12479018` +
   `build-tools;34.0.0` eksplisit, tidak lagi mengambil yang tertinggi
   bawaan runner; kedua script memakai `build-tools/34.0.0` tetap.
   File: workflow payload + `app/.github/workflows/build.yml`,
   `app/tools/package-apk.sh`, `app/tools/verify-apk.sh`.
4. **Build `--locked`** — sesudah seed lockfile dari pin,
   `cargo generate-lockfile` lalu `cargo check --locked` graph app
   sebenarnya (shell+game+extras+prepare+mod-host/wasmtime) sebelum
   `cargo build --locked`. File: kedua workflow.
5. **Validasi build_number** numerik + range versionCode di workflow.
6. **Password apksigner lewat env**, bukan argv. File: `package-apk.sh`.

## Masih risiko compile/boot pertama (belum terbukti, hanya build yang memutuskan)

- Konfigurasi persis app ini belum pernah di-compile untuk Android di
  mana pun: horizon-game + horizon-extras/friends, horizon-prepare,
  mod-host/mod-wasm/**wasmtime 50** (tanpa cfg Android di seluruh rantai;
  build-script fiber, signal handler, JIT execmem targetSdk 33), dan
  audio cpal (off default). Upstream hanya membuktikan client
  `--no-default-features`. Langkah `cargo check` graph app baru di
  workflow memberi sinyal pertama lebih awal, tapi bukan bukti link/boot.
- Link cdylib final + DT_NEEDED nyata (verify sekarang menangkapnya).
- Drift resolusi registry: `app/Cargo.lock` belum ada di repo; seed dari
  pin + `--locked` menutup drift dalam satu run, lock hasil generate
  sebaiknya di-commit sesudah build pertama hijau.
- Boot: stack mmap + bounds pthread Bionic, wgpu Vulkan/GLES Exynos 990,
  lifecycle surface, assemble ±23 ribu file, render ikon OneUI,
  configChanges recreate. Semua butuh tes HP Ben.
- Action ref workflow masih melayang (`@v4`, `@stable`) vs upstream pin
  SHA — reproducibility, bukan blocker compile.
- Ukuran APK: `.so` stored + line tables tanpa strip, membengkak;
  keputusan extractNativeLibs/kompresi ditunda sampai ukuran nyata terlihat.

## Kesimpulan jujur

Tidak ditemukan asumsi API yang salah secara fungsional. Satu bug nyata
(panic unwind) ditemukan dan diperbaiki sebelum compile pertama, plus
celah verifikasi/pinning ditutup. Sisanya adalah risiko compile pertama
yang memang hanya bisa diputuskan GitHub Actions + tes HP, bukan audit.


## Addendum menu Jalur B (2026-12-27 malam)

- Menu tidak compile lokal (PRD). Risiko pertama di Actions: API persis
  android-activity 0.6.1 (`native_window`, `NativeWindow::ptr`, varian
  `MainEvent::Resume`, input event/action/keycode), FFI
  `ANativeWindow_lock/unlockAndPost/setBuffersGeometry/getWidth/getHeight`,
  dan borrow/layout kode menu 4 ribu baris.
- Dependency langsung baru hanya `flate2` + `png`; `ureq`/`serde_json`
  sudah dependency Jalur C. Semua ada di graph pin, tetapi workflow seed
  `Cargo.lock` dari upstream lalu `cargo generate-lockfile` + `--locked`:
  resolusi feature/version tetap harus dibuktikan run Actions.
- Risiko runtime: polling menu sebelum winit event loop game, format/stride
  framebuffer RGBA/RGB565, suspend/resume window, sentuh/scroll/long-press,
  thread auth/download, dan Play sesudah menu. Semua butuh tes Note 20.
- Inventaris jujur di `MENU-INVENTORY.md` (314 item): in-game overlay,
  virtual mouse, gyro, gesture, hotbar, floating game menu, dan 78 setting/
  perilaku stored-not-applied belum selesai; jangan klaim menu 100%.

## Addendum first-run final + facts terbundel (2026-12-27 22:26)

- `AndroidApp::asset_manager().open(&CString)` + `Read` untuk ekstrak
  `assets/horizon-facts-26.4.1.zip`: nama method mengikuti docs
  android-activity 0.6 (AssetManager aplikasi, lifetime static), tetapi
  tipe persis `ndk::asset::AssetManager/Asset` tidak dinamai di kode;
  tetap harus dibuktikan compile Actions + tes HP.
- Workflow: `build-apk` sekarang `needs: prepare-facts`, facts di-cache
  per pin+versi, dibundel `package-apk.sh` (`FACTS_PATH`) dan diverifikasi
  `EXPECT_FACTS=1`. Kegagalan prepare-facts (download Mojang/Java exporter)
  sekarang memblokir APK final dengan sengaja: APK tanpa facts akan
  memaksa paket manual, yang Ben larang sebagai cara final.
- Azure app id dari repository variable `MINECRAFT_MSA_CLIENT_ID` masuk
  lewat `option_env!`; `app/build.rs` menyatakan
  `rerun-if-env-changed` supaya ganti variable tidak memakai cache lama.
  Variable kosong = Microsoft not-configured, bukan compile gagal.
- Ukuran facts belum terukur: APK bertambah sebesar facts zip (stored).
  Keputusan publish facts upstream masih terbuka; facts hanya tabel
  hitungan tanpa kode/aset/jar Mojang, pemakaian pribadi sesuai PRD.
