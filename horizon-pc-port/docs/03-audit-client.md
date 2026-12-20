# Audit client game untuk Android tanpa mesin fork

Client official: `crates/horizon-client` (+ render/input/core/world/protocol).
Game loop official sudah berbentuk `impl ApplicationHandler for Game`
(`game.rs:16495`) di atas **winit 0.30.13** dan render **wgpu 30**
(Vulkan/GLES). winit resmi mendukung Android (NativeActivity/GameActivity),
wgpu resmi mendukung Vulkan/GLES Android. Jadi fondasi windowing/render
official memang bisa dibawa; yang fork tambahkan di atasnya yang harus
ditulis ulang sendiri.

## Yang sudah portabel dari official

- Gameplay, worldgen, protokol, menu/title screen, HUD, inventory — Rust murni.
- Renderer wgpu + shader WGSL (naga). GLES fallback sudah ada di official
  untuk non-macOS. Performa di GPU HP belum terverifikasi oleh kita.
- Audio: cpal 0.16 (fitur `audio`) — cpal punya backend Android (AAudio/Oboe
  lewat `oboe` di versi tertentu); apakah kombinasi cpal 0.16 + target Android
  langsung jalan **belum terverifikasi**, perlu cek build. `audio.rs` di
  render mengandung cabang android fork yang harus dibuang.
- Clipboard game: arboard hanya untuk non-Android (sudah di-gate official/fork
  di Cargo.toml) → adapter ClipboardManager sendiri.
- Controller: gilrs (fitur `controllers`) tidak untuk Android → gamepad
  Android lewat event input activity, ditulis sendiri bila dibutuhkan.

## Yang kurang dan harus ditulis sendiri (pengganti modul fork)

1. **Entry point Android**: `android_main` + lifecycle activity
   (pengganti `android_main.rs`/`android_lib.rs` fork). winit Android
   mengharuskan event loop dibuat dari `AndroidApp`; struktur `Game`
   official yang `ApplicationHandler` membantu, tapi `main.rs` desktop
   (spawn proses, argumen CLI, folder) perlu jalur masuk Android sendiri.
2. **Surface lifecycle**: surface hilang saat pause/rotate/home — renderer
   harus lepas & buat ulang surface tanpa kehilangan state game. winit
   memberi `suspended/resumed`; official sudah punya hook itu (game.rs:16497)
   tapi isinya untuk desktop; perilaku Android-nya ditulis/diuji sendiri.
3. **Input sentuh sebagai lapisan tambahan** (pengganti `touch.rs` ±3.168
   baris + `keypad.rs` fork): kontrol virtual di atas gameplay yang tidak
   berubah. Ini pekerjaan besar tersendiri dan menyentuh aturan Ben soal
   kontrol (digital 8-arah gaya Zalith, bukan analog) — keputusan desainnya
   milik Ben, bukan disalin dari fork.
4. **IME/teks**: chat, sign, anvil, search — soft keyboard Android ke
   input teks game (pengganti `native_ime.rs` fork).
5. **Storage**: folder game di storage privat aplikasi; impor/ekspor
   world/pack lewat SAF (pengganti documents/document_bridge fork).
   Path absolut desktop di options/saves harus tetap kompatibel.
6. **Login/session di dalam game**: token dari launcher diteruskan
   in-process (pengganti `login.rs`/`secure_store.rs` fork) — sejalan dengan
   model satu APK launcher+game.
7. **DNS/jaringan**: ureq + soket Rust umumnya jalan di Android; resolver
   sistem Android kadang beda perilaku (fork punya `dns.rs`) — uji nyata
   saat milestone multiplayer, jangan diasumsikan.
8. **Updater game**: tidak ada; versi game = versi APK/artefak yang
   dipasang launcher (pengganti `updater.rs` fork dibuang).

## Kesimpulan client

Tidak ada penghalang arsitektur yang membunuh port client official:
winit+wgpu memang jalur Android resmi. Pekerjaannya di lapisan platform
(entry, lifecycle, sentuh, IME, storage) — besar, tapi terpisah jelas dari
gameplay/menu yang tidak berubah. Urutan aman: buktikan launcher GPUI dulu
(milestone 1), baru client masuk APK yang sama.
