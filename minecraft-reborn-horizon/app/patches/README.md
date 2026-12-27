# Patch Android di atas pin Horizon

Semua perubahan ke upstream resmi `horizon-rust/horizon` dilakukan lewat
patch terdaftar di folder ini, diterapkan berurutan ke pin bersih
`0342a42bd8279d6d5ba4b06ef6f3271b797f5667` (Nightly 2026-12-25, Minecraft
26.4.1) oleh `app/tools/apply-patches.sh`. Script itu menolak jalan kalau
HEAD upstream bukan pin persis atau tree tidak bersih. Tidak ada edit
diam-diam ke upstream.

Urutan wajib: 0001 → 0002 → 0003 → 0004.

## 0001-remove-starling-touch.patch

Mengeluarkan modul yang berheader "Adapted from Starling"
(`touch`, `keypad`, `android_runtime`, `android_gamepad` beserta submodul
dan test-nya) karena PRD melarang 0% port Android pihak lain. Termasuk:

- hapus 12 file modul/test tersebut;
- hapus registrasi modul di `horizon-client-render/src/lib.rs`;
- hapus field/init `touch_settings` di `game.rs`, assignment-nya di
  `game/runtime/split/players.rs`, dan `touch_settings_path()` di
  `game/interface/options.rs`;
- tulis ulang `game/native_hooks/touch_buttons.rs` sebagai implementasi
  minimal tulisan sendiri (`touch_mode -> None`, `touch_buttons -> []`),
  karena trait mod API tetap mewajibkan kedua method itu. Registrasi
  touch button oleh mod tidak disentuh.

Sesudah patch ini, grep "Adapted from Starling" di tree ter-patch hanya
menyisakan komentar di file pengganti yang menjelaskan penghapusan.
Kontrol sentuh Minecraft ditulis sendiri di Tahap 3/4; patch 0004 hanya
memberi jembatan sentuh-sebagai-mouse sementara untuk title screen.

## 0002-android-event-loop-and-argv.patch

- Registry `AndroidApp` di `horizon-client/src/entry.rs`:
  `pub fn set_android_app(app)` dipanggil shell sebelum
  `horizon_game::main()`.
- `build_event_loop()`: di Android memakai
  `EventLoop::builder().with_android_app(app).build()` (wajib menurut
  dokumentasi winit 0.30; tanpa itu panic), di platform lain
  `EventLoop::new()` seperti semula. Tiga call site upstream
  (`loading_screen.rs`, `resource_loader.rs`, `no_resources.rs`) diganti
  ke helper ini, jadi hanya satu event loop per proses.
- Injeksi argv: Android tidak punya argv proses, jadi shell menulis
  argumen (`--game-dir`, `--home`, `--resources`, `--fullscreen`, satu
  per baris) ke env `MINECRAFT_ANDROID_ARGS`; `prepare()` menambahkannya
  sesudah argv asli, hanya di Android.

## 0003-android-guest-stack-inspection.patch

`horizon-guest-stack` mensyaratkan stack 128 MiB + headroom 8 MiB, tapi
di pin inspeksi stack platform selain Linux/Apple/Windows mengembalikan
error dan `prepare()` keluar dengan exit(1) — game tidak akan pernah
start di Android. Bionic tidak punya `pthread_getattr_np` yang bisa
diandalkan, jadi cabang Android membaca `/proc/self/maps`, mencari
mapping rw yang memuat anchor frame, dan menghitung room =
anchor − awal mapping. Shell memetakan stack-nya sendiri (128+8+16 MiB)
dan menukar stack pointer di thread `android_main` yang sama.

## 0004-android-lifecycle-and-touch-as-mouse.patch

Ditulis sendiri di atas pin karena perbaikan lifecycle upstream
(`bff84ba127` "restore the render surface after app resume") masuk
sesudah pin dan PRD mewajibkan nightly-only — commit main itu tidak
di-cherry-pick. Saat nightly berikutnya membawa perbaikan upstream,
patch ini wajib ditinjau dan bagian lifecycle-nya dibuang/diganti.

- `Renderer::adopt_window()` di `gfx.rs`: ganti window, buang
  spare/surface lama, buat surface baru.
- `Game`/`Loading`/`Missing`: `suspended()` melepas surface,
  `window = None`, control flow Wait; `resumed()` cabang Android
  mengadopsi window pengganti dan resize. `App` dan `Split` meneruskan
  `suspended()`; splitscreen dengan surfaces non-kosong dicatat sebagai
  belum ditangani di Android (Tahap 2 mengasumsikan kosong di HP).
- Guard idle/about_to_wait: saat suspended (window None) tunggu resume,
  jangan tick/render ke surface yang sudah diambil Android.
- Sentuh-sebagai-mouse sementara: jari pertama = pointer mouse
  (down = klik kiri, move = gerak cursor, up/cancel = lepas), jari lain
  diabaikan. Ini bukan kontrol sentuh Minecraft; kontrol penuh Tahap 3/4.

## Verifikasi

Tanpa compile (compile hanya GitHub Actions Ben):

```sh
git -C upstream/horizon rev-parse HEAD   # harus pin di atas, tree bersih
bash app/tools/apply-patches.sh          # --check + apply berurutan
```

Hasil verifikasi persiapan Tahap 2: keempat patch apply bersih berurutan
ke pin (25 file berubah, +412/−4832), lalu clone dikembalikan ke pin
bersih. Compile pertama di Actions yang membuktikan sisanya.
