# Tes M1 ketiga Ben (20 Des 2026 20.02 WITA): stuck splash + fullscreen

## Gejala dari screenshot + log asli HP Ben

- Ikon adaptif terkonfirmasi Ben sudah full shape. Tidak diubah.
- Aplikasi stuck di splash HORIZON. Folder publik
  `/storage/emulated/0/Horizon` OK, renderer Vulkan Adreno 618 OK,
  frame pertama selesai digambar (splash tampil), lalu PANIC berulang:
  1. `crates/gpui-android/src/state.rs:379:32` "RefCell already
     borrowed" di tugas foreground, tepat sesudah log density/surface.
  2. gpui-fast `entity_map.rs:169` "cannot update Launcher while it is
     already being updated" di frame dan tugas foreground.
- Notch belum full layar, navigation bar masih kelihatan
  (surface 2285x1080, bukan 2400x1080).

## Akar reentrancy (terbukti dari kode + log)

`event_loop.rs` memompa tugas foreground dengan bentuk:

```rust
drained = shared.borrow().dispatcher.drain_main_queue();
```

Borrow sementara `shared.borrow()` hidup selama seluruh statement
(temporary extension), jadi `Shared` terpinjam selama semua runnable
foreground berjalan. Runnable pertama sesudah frame splash (timer/
notify splash) meng-update entity Launcher dan memanggil
`frame_waker` -> `request_frame` -> `shared.borrow_mut()`
(state.rs:379) -> panic "RefCell already borrowed" DI TENGAH update
entity. Di gpui-fast, entity yang sedang di-update di-lease keluar
dari map; panic di tengah update membuat lease tidak pernah
dikembalikan, jadi entity Launcher hilang permanen dan semua update
berikutnya panic "cannot update Launcher while it is already being
updated". Splash tidak pernah maju, aplikasi tidak mati: stuck.

## Perbaikan (backend kita saja, UI official tidak diubah)

- `event_loop.rs`: Arc dispatcher di-clone dulu, borrow `Shared`
  dilepas sebelum runnable mana pun jalan.
- `dispatcher.rs`: flag `frame_requested` pindah dari `Shared`
  (RefCell) ke `AtomicBool` di dispatcher; `request_frame()` di
  dispatcher aman dipanggil reentrant dari update/render mana pun.
  Drain foreground catch_unwind per runnable, bukan per batch.
- `state.rs`: `request_frame` tidak lagi meminjam `Shared` sama
  sekali (dispatcher global tunggal proses ini).
- `window.rs`: `frame_waker` menangkap Arc dispatcher langsung;
  `draw` menyetel flag atomik.

## Immersive fullscreen sejati

- `jni_bridge::immersive_fullscreen` (baru): 
  `layoutInDisplayCutoutMode = SHORT_EDGES` (API 28+),
  `setDecorFitsSystemWindows(false)` (API 30+), status+navigation
  bar disembunyikan via `WindowInsetsController.hide` dengan
  `BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE` (swipe dari tepi
  memunculkan bar transient, Back/tombol sistem tetap terjangkau);
  fallback API <30: `systemUiVisibility` immersive sticky.
- Diterapkan di InitWindow (sebelum surface dibuat, agar surface
  langsung ukuran layar penuh termasuk notch), GainedFocus, Resume.
- `res/values/themes.xml` (baru): tema `HorizonTheme` turunan
  Theme.NoTitleBar.Fullscreen + `windowLayoutInDisplayCutoutMode
  shortEdges`; `Cargo.toml` shell memakai tema ini.

## Verifikasi

- `bash crates/launcher-android/scripts/check-android.sh`
  (cargo check aarch64-linux-android): lulus exit 0
  (60 warning dead-code lama).
- `aapt2 compile --dir crates/launcher-android/res`: lulus,
  termasuk `values_themes.arsc.flat`.
- Belum terbukti di HP Ben: surface harus jadi 2400x1080 dan splash
  lanjut ke Home. Bila masih gagal, log di
  `/storage/emulated/0/Horizon/logs/horizon-launcher.log` penentunya.
