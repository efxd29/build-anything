# Official vs fork di snapshot `~/workspace/horizon-android/`

Snapshot itu **bukan** tree official murni. Bukti dari snapshot sendiri
(`docs/android-upstream.json`):

- Upstream official: `https://github.com/ludovic111/horizon`
- Fork: `https://github.com/GoyDevv/Horizon-Android`, branch `android`
- Base commit fork: `d65282fb0f0fd7ba57876aef87dc4c6c2b5fa04b`
- Upstream yang sudah di-merge fork: `8c02c0b8534e11b7bb8be14238b140a8534280a0`
  (nightly-2026-11-01), 41 file existing termodifikasi, 3.106/3.147 file cocok.

## Yang official (basis port)

- `launcher/` — Horizon Launcher PC official. README-nya menunjuk
  `horizon-rust/horizon` + playhorizon.dev, bersih dari referensi
  GoyDevv/Starling. UI GPUI, halaman Home/Mods/Servers/Versions/Notes/Settings.
  - Catatan: 6 file launcher (`account.rs`, `account/session.rs`, `browser.rs`,
    `browser/horizon.rs`, `browser/installed.rs`, `proxy.rs`) mengandung
    39 cabang `cfg(target_os = "android")` tambahan fork (mis. pesan
    "Microsoft sign-in is coming soon" di Android). Cabang-cabang itu
    **bukan** official dan harus dibuang/ditulis ulang, bukan dipakai.
- Crate pendukung launcher yang bersih dari cabang android (0 hit):
  `horizon-client-core`, `horizon-prepare`, `horizon-theme`.
- Inti client game official: `crates/horizon-client` (gameplay, title screen,
  menu), `horizon-client-render`, `horizon-client-input`, `horizon-world`,
  `horizon-protocol`, dll — **di luar** modul android fork di bawah.
  Kontaminasi cabang `cfg(android)`: horizon-client 38 file/347 hit,
  horizon-client-render 25 file/146 hit, horizon-client-input 3 file/9 hit.
  Sebagian besar berupa gate kecil, tapi tetap harus diaudit satu-satu saat
  mengambil basis official; tidak boleh dianggap official begitu saja.

## Yang fork — WAJIB dikecualikan / ditulis ulang sendiri

- `crates/horizon-android/` (crate mesin Android fork; terdaftar di workspace root).
- `crates/horizon-client/src/android/` — 27 file, ±26.215 baris
  (platform.rs & updater.rs mengandung referensi GoyDevv; sisanya
  launcher/login/IME/SAF/documents/secure_store/dll buatan fork).
- `crates/horizon-client/src/android.rs`, `android_lib.rs`, `android_main.rs`,
  `android_resources.rs` (entry point + resource bridge fork).
- `crates/horizon-client-render/src/android_gamepad.rs`, `android_runtime.rs`,
  `touch.rs` (±3.168 baris), `keypad.rs` — lapisan sentuh/runtime fork.
- Cabang `cfg(target_os = "android")` di file official (angka di atas).
- `CONTRIBUTING_ANDROID.md`, `docs/android-*.md`, `docs/android-upstream.json`.

## Keputusan basis port

Basis ideal = tree upstream official pada commit yang setara snapshot
(merged upstream `8c02c0b8…` / nightly-2026-11-01 atau lebih baru bila bisa
diakses), lalu backend Android kita tempelkan di atasnya. Kalau tree upstream
tidak bisa diambil (repo disembunyikan/404), basis = snapshot dengan semua
bagian fork di atas **dihapus** dan cabang android di file official
dikembalikan ke perilaku desktop, diverifikasi per file. Yang tidak boleh:
menyalin modul fork lalu mengaku port sendiri.
