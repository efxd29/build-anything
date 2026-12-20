# Bedah gpui-fast 0.1.12: permukaan backend Android

Sumber: crate resmi crates.io `gpui-fast`, `gpui-fast-platform`,
`gpui-fast-linux`, `gpui-fast-wgpu`, `gpui-fast-web` versi 0.1.12
(diunduh & dibaca 20 Des 2026; bukan kode fork Horizon).

## Arsitektur

- `gpui-fast` = inti GPUI (layout, elemen, scene, teks, input dispatch).
  Tidak terikat OS; trait platform ada di `src/platform.rs` (±3.947 baris).
- `gpui-fast-platform` = pemilih backend per OS. Cabang yang ada:
  macOS, Windows, Linux/FreeBSD (Wayland/X11), iOS (`gpui-pre-ios`), wasm (web).
  **Android tidak ada** — di target Android crate ini tidak menyediakan
  `current_platform`. Jadi kita menulis backend baru dan memanggil
  `gpui::Application::with_platform(...)` sendiri; launcher official hanya
  perlu diganti satu baris pemanggilan itu di Android.
- Renderer Linux/web memakai **`gpui-fast-wgpu`** (wgpu, bukan blade):
  `WgpuRenderer::new(gpu_context, window, config, hint)` menerima window apa
  pun yang `HasWindowHandle + HasDisplayHandle` (raw-window-handle 0.6),
  ±9.965 baris termasuk atlas + **cosmic-text** sebagai `PlatformTextSystem`.
  Ini kabar baik terbesar: rendering + teks **tidak** ditulis ulang; backend
  Android cukup menyediakan surface Android (ANativeWindow) ke renderer yang
  sama. wgpu di Android = Vulkan/GLES, sudah jalur resmi wgpu.
- Catatan versi: dependensi wgpu di `gpui-fast-wgpu` hanya dideklarasikan
  untuk linux/freebsd di Cargo.toml-nya — perlu patch/fork kecil crate itu
  (atau vendor) agar wgpu ikut ter-build di Android. Itu modifikasi
  deklarasi target, bukan menulis ulang renderer.

## Trait yang harus diimplementasikan

Dari `gpui-fast/src/platform.rs`:

| Trait | Baris | Method | Catatan |
|---|---|---|---|
| `Platform` | 367 | 78 | Banyak yang desktop-spesifik (dock menu, jump list, screen capture, thermal, notifikasi) dan punya default/no-op; inti wajib: executor, text_system, run/quit, displays, open_window, open_url, prompt_for_paths, clipboard, credentials, cursor, keyboard layout. |
| `PlatformWindow` | 1225 | 104 | Inti wajib: bounds/scale_factor, on_input, on_resize, on_request_frame/schedule_frame, draw(scene), sprite_atlas, set_input_handler (IME), activate/visibility. Sisanya (tab, traffic light, layer shell, drag eksternal) default/no-op. Sudah ada hook mobile: `insets`, `show_soft_keyboard`, `set_back_handler`, `visual_viewport_bounds`. |
| `PlatformDisplay` | 630 | 6 | id/uuid/bounds/refresh/visible/default. Kecil. |
| `PlatformTextSystem` | 1543 | 14 | Dipenuhi `CosmicTextSystem` dari gpui-fast-wgpu; font launcher dibundel sendiri (Geist/Bricolage). |
| `InputHandler` | 2331 | — | Sisi aplikasi (IME composition); backend meneruskan event teks Android ke sini. |
| Dispatcher/executor | `platform/threaded_dispatcher.rs`, `executor.rs` | — | Foreground = thread UI Android (looper), background = thread pool. GPUI menyediakan `ThreadedDispatcher` yang bisa dipakai ulang. |

## Acuan implementasi minimal yang sah dipakai

- `src/platform/test/` di gpui-fast (platform.rs 853 + window.rs 611 +
  dispatcher 148 + display 44 baris): implementasi `Platform`/`PlatformWindow`
  lengkap tapi tanpa rendering nyata — acuan terbaik untuk bentuk trait-nya.
- `gpui-fast-linux` headless window (208 baris): window yang layout+input
  tanpa gambar.
- Backend Linux penuh ±19.506 baris (Wayland+X11+clipboard+cursor+portal) —
  itu batas atas, bukan target kita: Android satu window fullscreen jauh
  lebih sempit (tanpa window manager, tanpa multi-window, tanpa dekorasi).
- Keberadaan backend iOS resmi (`gpui-pre-ios`) membuktikan GPUI memang
  dirancang bisa jalan di mobile fullscreen; hook insets/soft-keyboard/back
  di trait adalah bekas kebutuhan itu. Kode iOS-nya tidak dipakai (beda OS),
  hanya bukti permukaannya cukup.

## Perkiraan ukuran backend kita

Satu window fullscreen NativeActivity:

- Activity/looper/surface lifecycle + resize/rotation: sedang.
- Input: sentuh → event mouse GPUI (down/move/up, scroll dari drag/wheel),
  keyboard fisik + IME lunak → KeyDown/teks. Ini bagian paling rawan rasa
  (scroll momentum, klik vs drag) karena UI PC dirancang untuk mouse.
- Render: serahkan `Scene` ke `WgpuRenderer::draw` + atlas; tangani
  surface hilang/berubah (pause/resume/rotate).
- Layanan: clipboard, open_url, file picker SAF, locale, appearance
  (dark/light), insets (status/nav bar, keyboard), back button.

Perkiraan kasar 2.500–4.500 baris Rust + sedikit JNI/Kotlin shell.
Realistis untuk PoC; yang tidak bisa dijanjikan sebelum dicoba di HP Ben:
performa scroll/animasi sky launcher di GPU HP-nya dan rasa input sentuh
pada UI sepadat PC.
