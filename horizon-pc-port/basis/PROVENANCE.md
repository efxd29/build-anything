# Provenance basis bersih (M0)

Basis ini adalah salinan **official** Horizon Launcher PC + crate pendukungnya,
dibersihkan dari sisipan fork Android. Bukan port Android siapa pun: tidak ada
Starling, tidak ada crate `horizon-android`, tidak ada modul Android fork.

## Asal

- Sumber salinan: snapshot `~/workspace/horizon-android/` (tree fork di atas
  upstream official; lihat `../docs/00-official-vs-fork.md`).
- Upstream official: `https://github.com/ludovic111/horizon`
- Commit upstream yang sudah di-merge fork di snapshot:
  `8c02c0b8534e11b7bb8be14238b140a8534280a0` (nightly-2026-11-01).
  Base commit fork: `d65282fb0f0fd7ba57876aef87dc4c6c2b5fa04b`.
- Jadi isi basis = perilaku desktop official per snapshot itu, sesudah cabang
  fork di bawah dibuang. Bukan tree upstream yang diambil ulang dari GitHub.

## Isi (struktur sama seperti snapshot)

- `launcher/` — Horizon Launcher PC official (workspace Cargo sendiri).
  Dikecualikan: `launcher/benchmarks/` dan `launcher/docs/` (screenshot/webm
  dokumentasi, ±3,8 MB, tidak dibutuhkan build).
- `crates/` — hanya 13 crate yang dirujuk `launcher/Cargo.toml`:
  `horizon-mod-api-gen`, `horizon-shader-api`, `horizon-theme`,
  `horizon-core`, `horizon-prepare`, `horizon-friends`, `horizon-bench`,
  `horizon-port-pack`, `horizon-mods`, `horizon-release-sign`,
  `horizon-telemetry`, `horizon-protocol`, `horizon-world`.
  Transitif path-dep antar-crate itu tertutup di dalam daftar ini.
- File pendukung yang dirujuk compile-time dengan path relatif dari
  launcher/crate, path dipertahankan persis:
  `packaging/icons/` (ikon desktop/Windows/macOS), `packaging/linux/horizon.desktop`,
  `native-hooks.json` dan `docs/modpacks/atm10-mods.csv` (include_str
  `horizon-port-pack`), `LICENSE`.
- `Cargo.toml` (root basis) — **baru, ditulis untuk basis ini**: workspace
  minimal agar `edition/license/rust-version/lints.workspace = true` di crate
  pendukung ter-resolve. `[workspace.package]`, `[workspace.lints]`, dan
  profile disalin dari root `Cargo.toml` snapshot; members dipangkas ke 13
  crate di atas, `launcher` di-exclude (workspace sendiri), dan
  `[patch.crates-io]` (third_party winit/wgpu-hal/naga) **tidak** dibawa
  karena `third_party/` tidak disalin dan lockfile launcher memakai registry.
- Dikecualikan di mana-mana: `target/`, `.git`.

## Yang dibuang / dikembalikan ke perilaku desktop

Cabang `cfg(target_os = "android")` sisipan fork di 6 file launcher
(`account.rs`, `account/session.rs`, `browser.rs`, `browser/horizon.rs`,
`browser/installed.rs`, `proxy.rs`): semua gate `not(android)` dibuka
(perilaku desktop jadi tanpa syarat), semua cabang `android` dihapus.

Rinci per file:

- `launcher/src/account.rs`
  - Konstanta `NOT_CONFIGURED` versi Android ("Microsoft sign-in is coming
    soon…") dibuang; versi desktop tanpa gate.
  - `pub fn fresh()` (adapter sesi Android fork, `cfg(any(android, test))`)
    dibuang seluruhnya.
  - Di `store()`: cabang `crate::secure_store::AndroidStore` dibuang
    (modul `secure_store` memang tidak ada di launcher); fallback
    `MemoryStore` tanpa gate Android.
  - `java_player()` / `java_player_with()` tanpa gate.
- `launcher/src/account/session.rs`
  - `selected_session()` + `selected_session_with()` (API sesi Android fork,
    hanya dipakai test-nya sendiri) dibuang.
- `launcher/src/account/tests.rs`
  - Test fork `android_session_keeps_valid_tokens_and_renews_legacy_tokens`
    dan `a_late_selected_session_does_not_restore_…` dibuang (menguji fungsi
    yang dibuang di atas).
- `launcher/src/browser.rs`
  - Modul `java_instance` tanpa gate; `datapack_support()` kembali selalu
    lewat `i18n::tr` (cabang Android yang melewati terjemahan dibuang).
- `launcher/src/browser/horizon.rs`
  - `trust_and_capabilities(id)` versi Android (1 argumen, teks "full access
    to your device") dibuang; versi desktop
    `trust_and_capabilities(id, instance)` tanpa gate.
  - Loader tambahan `"hnmod"` khusus Android di `project_of()` dibuang.
  - Cabang Android di `search()` (tanpa filter works-on) dan di install
    (selalu versi terbaru, tanpa `fitting`) dibuang; jalur desktop dipakai.
  - 17 item desktop dibuka gate-nya: `fitting`, `usable`, `works_on`,
    `Standing`, `standings`, `works_lines`, `Fitted`, `fitted`,
    `install_chosen`, `fitting_update`, `older_fit`, `try_older`,
    `fit_versions`, modul `auto`, dll.
- `launcher/src/browser/installed.rs`
  - 3 gate desktop dibuka: cek `fitting_update` di `update_for()`,
    `DataPackInstall`, `install_datapack()`.
- `launcher/src/proxy.rs`
  - `written()` versi Android (`crate::catalog::Config`, modul `catalog`
    tidak ada di launcher) dibuang; versi desktop (`Settings`) tanpa gate.
- `launcher/src/browser/modrinth.rs`
  - Komentar "Android labels this catalog experimental" dibuang.
- Pemanggil yang diubah fork mengikuti signature Android dikembalikan:
  - `launcher/src/cli.rs`: `trust_and_capabilities(&p.id, instance.as_ref())`
    (instance dari `--instance`/terpilih; `home` kini meminjam `instance`,
    bukan memindahkannya).
  - `launcher/src/mods_page.rs`: `trust_and_capabilities(&p.id, Some(&instance))`
    dengan `instance = horizon_launcher::instances::selected()`.
- Crate pendukung:
  - `crates/horizon-port-pack/src/android_port.rs` (286 baris, modul port
    Android fork; hanya dipakai `horizon-client/src/android/*` fork, tidak
    dipakai launcher) dibuang beserta `pub mod android_port;` di `lib.rs`.
  - 12 crate pendukung lain: 0 cabang `cfg(target_os = "android")`.

## Sisa penyebutan "Android" yang sengaja dipertahankan

Bukan cabang fork dan menghapusnya mengubah API/data, jadi dicatat, bukan
dibuang diam-diam:

- `crates/horizon-mods/src/index/native.rs`: field manifest
  `permissions` + komentar "shown to the player on Android".
- `crates/horizon-protocol/src/resolver/dns.rs`: hook generik
  `install_system_srv_lookup` + komentar soal resolver Android.
- `crates/horizon-theme`: font Google Sans + komentar "Jetpack Compose
  Material You Android UI" (tidak dipakai launcher).
- Komentar saja: `horizon-shader-api/src/inputs.rs` (HDR ratio Android),
  `horizon-world/src/level/data/cache.rs` (`current_exe` Android).
- `launcher/Cargo.lock`: paket transitif `android_system_properties` /
  `wgpu-core-deps-windows-linux-android` dari wgpu — dependensi registry
  biasa, bukan kode fork.

## Verifikasi

- `grep -rn 'target_os = "android"|GoyDevv|Starling|horizon-android|secure_store|AndroidStore|crate::catalog|android_port' basis/`
  (di luar `Cargo.lock`): **bersih, 0 hit**.
- `cargo check` launcher desktop dari `basis/launcher`: lihat laporan M0.
  Catatan: satu test launcher (`native_mods/api.rs`,
  `generated_main_uses_the_games_allocator`) `include_str!` ke
  `crates/horizon-client/src/main.rs` yang memang tidak ada di basis ini —
  itu hanya memengaruhi kompilasi test, bukan `cargo check` biasa.

### Hasil `cargo check` (20 Des 2026, lokal)

`cargo check` di `basis/launcher` **gagal: 15 error di `horizon-launcher`
(lib)**, semuanya di kode yang tidak disentuh pembersihan M0 — artinya
launcher desktop di snapshot fork memang sudah tidak compile sebelum
dibersihkan (fork mengubah/menghapus API yang dipakai file launcher lain).
Dependensi dan 13 crate pendukung ter-compile; yang gagal hanya lib launcher.

Error kunci:

- `account.rs:1618` let-chain butuh edition 2024, `launcher/Cargo.toml`
  edition 2021.
- `native_mods.rs`: `horizon_core::prepare::clone_or_copy` tidak ada
  (yang ada `horizon_prepare::clone_or_copy`, dipakai `backend.rs`);
  `backend::copy_dir_except`, `backend::native_mod_architecture_error`,
  `Settings.native_profile`, `Settings.native_cache_gib` tidak ada;
  `backend::in_use` private.
- `build_import.rs`: `backend::reuse_prepared_for` tidak ada;
  `settings.save()?` padahal `save()` mengembalikan `()`.
- `github.rs`: `backend::agent` private.
- `skins/cloud.rs`: crate `url` tidak ada di `launcher/Cargo.toml`.
- `github_mods.rs`: initializer `Manifest` kurang field `permissions`
  (field yang dicatat di atas).

Fungsi/field yang hilang itu **tidak dikarang ulang** di M0: memulihkannya
butuh tree upstream official atau keputusan tersendiri, bukan tebakan.

### Perbaikan compile M0 (20 Des 2026)

Sesudah itu drift di atas diperbaiki sekecil mungkin, setia perilaku desktop
yang sudah ada di basis (padanan yang sudah ada dipakai dulu; yang benar-benar
hilang dipulihkan dari konteks pemanggilnya, bukan stub). UI/menu/fitur tidak
diubah; tidak ada kode Starling/`horizon-android`/fork yang masuk.

Per file:

- `launcher/src/account.rs` — let-chain (`if after != before && let …`, butuh
  edition 2024) ditulis ulang jadi `if` bersarang; edition tetap 2021 dan
  perilakunya sama persis.
- `launcher/src/native_mods.rs` — `horizon_core::prepare::clone_or_copy`
  (2 tempat) diganti padanan yang sudah ada dan sudah dipakai `backend.rs`:
  `horizon_prepare::clone_or_copy`.
- `launcher/src/backend.rs`
  - `agent()` dan `in_use()` (kedua varian cfg) jadi `pub(crate)`: pemanggilnya
    `github.rs` dan `native_mods::prune` memang di crate yang sama.
  - `copy_dir_except(from, to, skip)` dipulihkan: `copy_dir` yang sudah ada
    kini delegasi ke sini dengan `skip = None`; entri di path `skip` dilewati
    beserta isinya, sama seperti `files_with_api` di `native_mods/source.rs`
    meninggalkan folder `target/` paket API bundle dari daftar file-nya.
    Pemanggilnya `native_mods::copy_bundle` menyalin bundle tanpa output
    build Cargo paket API-nya.
  - `reuse_prepared_for(tag)` dipulihkan sebagai pembungkus publik
    `reuse_prepared(&versions_dir(), tag)` yang sudah ada: build impor
    (`build_import`) yang folder basisnya belum ter-prepare memakai resource
    versi terinstal lain yang kompatibel, seperti sesudah install biasa.
  - `native_mod_architecture_error()` dipulihkan: `Some(error)` hanya bila
    `rust_toolchain::host()` tidak ada untuk sistem/arsitektur launcher ini
    (tidak ada toolchain Rust terkelola yang dikirim untuknya), dengan kalimat
    yang sama seperti kegagalan `rust_toolchain::install` di titik itu;
    kecocokan arsitektur game vs toolchain tetap dicek
    `native_mods::platform_for_game` saat basis build diketahui. Jadi build
    di platform yang didukung tidak berubah, yang tidak didukung gagal di
    awal dengan alasan yang sama, bukan di tengah.
  - Field `Settings` yang hilang dipulihkan: `native_profile:
    Option<native_mods::Profile>` (unset = ikuti switch lama `native_release`,
    persis `Profile::chosen`) dan `native_cache_gib: Option<u64>` (unset =
    `native_mods::DEFAULT_CACHE_GIB`). Keduanya `serde(default,
    skip_serializing_if = "Option::is_none")`, jadi `settings.json` lama
    terbaca sama dan tidak ditulis ulang dengan kunci baru. `Settings::parse`
    membuang nilai kedua field itu yang tidak terbaca (pola yang sama seperti
    `appearance`/`language`), supaya satu nilai asing tidak mengosongkan
    semua setting.
- `launcher/src/build_import.rs` — `settings.save()?` jadi `settings.save();`:
  `save()` memang mengembalikan `()` dan semua pemanggil lain mengabaikannya.
- `launcher/src/github_mods.rs` — initializer `Manifest` ditambah
  `permissions: Vec::new()` (field `horizon-mods` di atas; kosong tidak
  diserialisasi, jadi bytes `.hnmod` yang dibuat tidak berubah).
- `launcher/Cargo.toml` + `Cargo.lock` — dependensi `url = "2"` ditambah
  karena `skins/cloud.rs` memang memakainya untuk mem-parse dan mengecek host
  URL tekstur cloud; paketnya sudah ada di lockfile (2.5.8, lewat gpui), jadi
  lockfile hanya bertambah satu baris di daftar dependensi launcher.
- Drift bin yang baru terlihat sesudah lib lulus (pemanggil lama, API lib
  yang lebih baru):
  - `launcher/src/cli.rs`, `launcher/src/main.rs` —
    `Profile::from_setting(native_release)` yang sudah tidak ada diganti
    `Profile::chosen(&settings)` yang ada (menghormati `native_profile`,
    fallback switch lama). Setter CLI `native-profile` dan switch
    "Release build" di `launcher/src/mods_page.rs` kini juga menulis
    `native_profile` yang sejalan, supaya pilihan pemain di kontrol yang
    sudah ada tetap yang berlaku; tampilan dan pilihan yang ditawarkan
    (fast/release) tidak berubah, profil `dev` tetap hanya lewat
    `settings.json`.
  - `launcher/src/cli.rs`, `launcher/src/main.rs` — `native_mods::build`
    kini menerima argumen `on_base`. CLI mengisi `false` (tidak ada pilihan
    itu di command line; build boleh pindah ke revisi yang di-pin mod, seperti
    sebelumnya). Jendela mengisi `true` hanya untuk tombol "Rebuild on
    Horizon {version}" (`native_update` terisi: build tetap di commit versi
    itu, sesuai label tombol dan dokumentasi `build`), `false` untuk Build
    biasa.
  - `launcher/src/cli.rs`, `launcher/src/mods_page.rs` —
    `installed::update_for` kini menerima `home` (folder game instance yang
    sedang dibuka, yang memang sudah dipegang kedua pemanggil) supaya update
    mod native registry yang dipilih yang bisa build di Horizon yang dimainkan
    folder itu. Pemanggil test yang sama di
    `launcher/src/browser/installed/tests.rs` disesuaikan sekalian.

Hasil akhir (20 Des 2026, lokal): `cargo check` di `basis/launcher`
**lulus, exit 0, tanpa warning** — lib dan bin `horizon-launcher`:

```
    Checking horizon-launcher v0.2.0 (…/basis/launcher)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 5.57s
```

Kompilasi test tetap di luar cakupan ini dan masih terhalang file yang memang
tidak ada di snapshot/basis (`crates/horizon-client/src/main.rs` untuk satu
`include_str!` test, dan `launcher/src/browser/horizon/auto/tests.rs` yang
dirujuk `#[cfg(test)] mod tests` di `browser/horizon/auto.rs`).

## Penyambungan UI ke backend GPUI Android (20 Des 2026)

UI official disambungkan ke `crates/gpui-android` (backend sendiri) lewat
shell `crates/launcher-android`: file `launcher/src/main.rs` yang sama
dimasukkan sebagai modul `ui` dengan `#[path]`, jadi halaman/menu/fitur
yang ter-compile di Android adalah file official yang sama persis dengan
bin desktop — tidak ada salinan UI, tidak ada tampilan baru, tidak ada
Starling/`horizon-android`/modul fork. Perubahan di basis hanya seam
platform berikut; perilaku desktop tidak berubah (`cargo check` desktop
tetap lulus tanpa warning):

- `launcher/src/main.rs`
  - `fn main()` diekstrak jadi `pub fn run(application: gpui::Application)`;
    bin desktop kini `main() { run(gpui_platform::application()) }`
    (`cfg(not(target_os = "android"))`), shell Android memanggil
    `run(gpui_android::application())` sesudah `set_android_app`.
  - Di Android jendela dibuka `WindowBounds::Fullscreen` tanpa
    `window_min_size` (satu surface fullscreen; bounds desktop tetap jadi
    restore size), sisanya `WindowOptions` sama persis.
  - `cli::run()` hanya di non-Android: Android tidak punya command line.
    Kode CLI/MCP tetap ter-compile (60 warning dead-code di check Android),
    tidak dibuang.
  - 52 `mod` halaman + `backend`/`i18n` (re-export) + `text`/`keyboard`/
    `hover_fade`/`track_hover`/`mark`/`offline_name` jadi `pub(crate)`,
    agar shell bisa me-re-export nama `crate::<nama>` yang dirujuk modul
    halaman (di bin desktop `crate::` adalah root main.rs, di shell root
    crate shell). Visibilitas saja, isi tidak berubah.
- `launcher/src/cull.rs` — test desktop interaktif yang memakai
  `gpui_platform` di-gate `cfg(not(target_os = "android"))`.
- `launcher/Cargo.toml` — `gpui_platform` dan `trash` pindah ke
  `[target.'cfg(not(target_os = "android"))'.dependencies]` (versi/fitur
  sama). Dependensi lain (`dirs`, `sys-locale`, `ureq`, dll) ter-compile
  apa adanya untuk `aarch64-linux-android`, tidak di-gate.
- `launcher/src/desktop_seams.rs` — Android tidak punya trash sistem dan
  crate `trash` tidak punya backend Android, jadi `system_trash` di
  Android memindahkan file ke folder `trash/` di dalam data folder
  launcher (`backend::data_dir()`), memakai `to_folder` yang sudah ada:
  tetap bisa dikembalikan, bukan hapus permanen. `on_own_thread` di-gate
  non-Android/test.

Stub/adapter tercatat (jujur, padanan Android menyusul milestone
berikutnya, bukan fitur dibuang diam-diam):

- Keychain akun Microsoft: `account::store()` di Android jatuh ke
  fallback `MemoryStore` yang sudah ada di kode official (cabang
  Secret Service/Keychain/Credential Manager hanya linux/macos/windows),
  jadi sign-in tidak persisten antar restart sampai adapter Android
  Keystore ditulis.
- CLI/MCP/benchmark tidak punya titik masuk di Android (tidak ada argv);
  kodenya tetap ada dan ter-compile.
- Direktori rumah/data: shell Android mengarahkan `HOME`/`XDG_*_HOME` ke
  `internal_data_path()` aplikasi sebelum UI jalan, supaya `dirs` membaca
  folder data aplikasi; folder Minecraft eksternal (SAF) belum ada.
- Trash Android = folder `trash/` internal aplikasi (di atas), belum ada
  UI untuk mengembalikan isinya dari dalam launcher.

Verifikasi (20 Des 2026, lokal, tanpa NDK):
`cargo check --target aarch64-linux-android` di `crates/launcher-android`
**lulus, exit 0** (60 warning dead-code CLI/MCP/benchmark saja).
Catatan jujur: build script `ring` (TLS `ureq` + `horizon-release-sign`)
butuh clang Android dari NDK yang tidak ada lokal, jadi check lokal memakai
CC stub khusus-check yang menghasilkan objek aarch64 kosong (check tidak
me-link); kode C `ring` belum ter-compile lokal dan wajib terverifikasi di
build APK GitHub Actions dengan NDK asli.
