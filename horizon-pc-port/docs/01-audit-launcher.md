# Audit launcher vs target `aarch64-linux-android`

Launcher: `launcher/` (156 file .rs, ±3,1 MB src; `main.rs` ±4.892 baris UI,
`backend.rs` ±5.047 baris logika). Entry: `main()` → `gpui_platform::application()`
(main.rs:4673). Workspace Cargo terpisah dari game.

## Penghalang utama

| # | Penghalang | Di mana | Rencana adapter Android (tulisan sendiri) |
|---|---|---|---|
| 1 | **GPUI platform tidak punya backend Android.** `gpui_platform` 0.1.12 hanya memilih macOS/Windows/Linux(wl+x11)/iOS/wasm; di Android `current_platform` tidak punya cabang. | `launcher/Cargo.toml` (gpui-fast + gpui-fast-platform fitur wayland/x11/font-kit), `main.rs:4673` | Tulis crate `gpui-android` sendiri: implementasikan trait `Platform`/`PlatformWindow`/`PlatformDisplay` di atas NativeActivity + renderer wgpu resmi gpui (`gpui-fast-wgpu`). Detail: docs/02. Ini pekerjaan terbesar. |
| 2 | **Spawn binary desktop**: client game, `horizon-prepare`, Python prepare lama, `ps`, shell wrapper. Android tidak bisa exec binary sembarang dari storage aplikasi (W^X, API 29+). | `backend.rs:1883,1892,2200,2231,2305`, `launch.rs:268-408`, `process.rs` | Game dijalankan **in-process** sebagai library dalam APK yang sama (activity/surface berganti launcher→game), bukan proses anak. Prepare dijalankan in-process (memang sudah bisa: horizon-prepare ter-link). Jalur Python dibuang di Android. |
| 3 | **Java 25 prepare**: exporter Mojang dijalankan via JVM desktop; tidak ada JVM desktop di Android. | `java.rs`, `java_launch.rs:479`, `crates/horizon-prepare` (exporters.rs, java.rs) | Blocker fungsional terbesar setelah GPUI. Opsi jujur: (a) prepare di PC/VPS sekali, hasil `.local` disalin ke HP; (b) tulis ulang exporter Java ke Rust murni (besar, belum terukur); (c) bundel runtime Java ARM64 (lisensi/ukuran/kompatibilitas belum terverifikasi). Milestone awal pakai (a); keputusan (b)/(c) sesudah PoC. Jangan janji prepare on-device sebelum diaudit. |
| 4 | **Native mod toolchain**: download Rust toolchain portable lalu compile mod di mesin user. | `rust_toolchain.rs:676`, `native_mods.rs`, `native_mods/crates.rs:373`, `native_cache/` | Tidak realistis compile Rust di HP untuk milestone awal. Native mod dibuild di PC/GitHub lalu `.so` ARM64 dipasang; content mod `.hmod` tetap jalan. UI halaman Mods tidak berubah, hanya jalur build-nya yang diganti sumber artefak. |
| 5 | **Keychain akun Microsoft**: oo7 (Linux Secret Service) / keyring (mac/win). Tidak ada cabang Android. | `account.rs` (satu-satunya pemakai oo7/keyring), Cargo.toml target deps | Adapter sendiri: Android Keystore (kunci AES-GCM di Keystore, ciphertext di storage privat aplikasi) via JNI/NDK. Cabang android fork di account.rs dibuang, ditulis ulang. Login device-code Microsoft sendiri murni HTTPS (ureq) → portabel. |
| 6 | **Trash sistem** | `desktop_seams.rs` (satu-satunya pemakai crate `trash`) | Seam official sudah rapi: ganti `system_trash` Android = pindah ke folder `.trash` privat aplikasi (perilaku terlihat sama: bisa dikembalikan). Kecil. |
| 7 | **Folder data** (`dirs`): home/config/data desktop. | `backend.rs`, `desktop.rs`, `sources.rs`, `java.rs`, `main.rs`, dll (10 file) | Petakan ke `getFilesDir`/`getExternalFilesDir` aplikasi; env `HORIZON_LAUNCHER_HOME`/`HORIZON_HOME` yang sudah didukung official dipakai sebagai pintu masuknya. Kecil–sedang. |
| 8 | **Locale sistem** (`sys-locale`) | `i18n.rs` | Ambil dari konfigurasi Android (JNI `LocaleList`) atau fallback bahasa launcher. Kecil. `sys-locale` sendiri mungkin compile di Android, belum terverifikasi. |
| 9 | **File dialog** (`prompt_for_paths` GPUI) | `main.rs` + halaman datapacks/modpacks/packs/servers/skin/themes/instance_icons | Implementasi di backend GPUI Android via Storage Access Framework (ACTION_OPEN_DOCUMENT). Perlu jembatan JNI + callback async. Sedang. |
| 10 | **Buka URL/browser** | `internet.rs`, `main.rs`, banyak halaman (`open_url`) | Intent `ACTION_VIEW` via JNI. Kecil. |
| 11 | **Self-update launcher** (download binary + ganti exe; mac codesign/ditto) | `backend.rs`, `cli.rs`, `main.rs`, `mac_update.rs` (mac saja) | Di Android: nonaktifkan self-update binary; update = pasang APK baru (pribadi). Verifikasi tanda tangan rilis (`horizon-release-sign`) tetap dipakai untuk artefak game. Kecil. |
| 12 | **Shortcut desktop, Tailscale app, agents/MCP, CLI** | `shortcut.rs`, `tailscale.rs:186-188`, `agents.rs`, `mcp.rs`, `cli.rs` | Shortcut/Tailscale-desktop tidak ada padanan langsung: sembunyikan aksinya di Android tanpa mengubah layout halaman (tombol nonaktif/jelas). CLI/MCP tidak relevan di APK. Kecil. |
| 13 | **Clipboard** | seam `desktop_seams.rs` + GPUI platform | ClipboardManager Android via JNI di backend GPUI. Kecil. |
| 14 | Sisanya portabel: ureq/TLS, serde, zip/tar/flate2, sha1/sha2, pulldown-cmark, image, chrono, getrandom, clap | seluruh backend | `getrandom` di Android butuh backend yang benar (umumnya jalan via getentropy). `ureq` rustls di Android umumnya jalan. Tetap harus dibuktikan saat build pertama di GitHub Actions, bukan diasumsikan. |

## Kesimpulan launcher

Logika launcher (backend/account/browser/mods/servers/worlds) pada dasarnya
portabel Rust. Yang menghalangi murni lapisan platform: GPUI backend (besar),
model proses (game in-process), Java prepare (besar/keputusan), toolchain
native mod (diganti artefak), dan adapter kecil (keychain/trash/folder/
locale/dialog/URL/clipboard).
