# Patch Android di atas pin Horizon

Semua perubahan ke upstream resmi `horizon-rust/horizon` dilakukan lewat
patch terdaftar di folder ini, diterapkan berurutan ke pin bersih
`050b30414bdb49c022cc73e0bcdee6af25f6ea6a` (Nightly 2026-12-27, tag
`nightly-source/2026-12-27-050b304`, Minecraft 26.4.1, protocol 779)
oleh `app/tools/apply-patches.sh`. Pin sebelumnya
`0342a42bd8279d6d5ba4b06ef6f3271b797f5667` (Nightly 2026-12-25) tetap
jadi titik rollback: satu entri versi 26.4.1, isinya yang diganti. Script itu menolak jalan kalau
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

Nama file dipertahankan dari pin sebelumnya supaya tidak ada file patch
lama tertinggal di repo; isinya sekarang **hanya sentuh-sebagai-mouse**.
Bagian lifecycle patch versi pin lama dibuang 2026-12-28 karena nightly
ini sudah membawa perbaikan upstream-nya sendiri (`bff84ba127`
"fix(android): restore the render surface after app resume", satu-satunya
commit Android di antara kedua nightly): `Renderer::
suspend_android_surface()`/`resume_android_surface()` di `gfx.rs`
(drop kedua slot surface + join thread pemegang surface lama, buat
surface baru di window winit yang sama + resize + tangani device-lost),
`suspended()`/`resumed()` cabang Android di `Game`/`Loading`/`Missing`/
`App`/`Split` (termasuk compositor splitscreen), `pause_for_android_
suspend()`, dan guard idle/about_to_wait saat window hilang. Semua itu
lebih lengkap dari patch lifecycle tulisan sendiri di pin lama
(`adopt_window` dkk), jadi tidak ada yang dipertahankan dari sana.

Yang tersisa, karena upstream masih hanya mencatat `WindowEvent::Touch`
sebagai `last_input` dan menu hanya mengerti mouse:

- `touch_as_mouse()` + `PRIMARY_TOUCH` di `window_handler.rs`: jari
  pertama = pointer mouse (down = klik kiri, move = gerak cursor,
  up/cancel = lepas), jari lain diabaikan.
- Hook-nya di tiga tempat: `Game::handle_window_event_as`,
  `Loading::window_event`, `Missing::window_event`.

Ini bukan kontrol sentuh Minecraft; kontrol penuh Tahap 3/4 tulisan
sendiri. Patch ini 3 file, +70/−0.

## Verifikasi

Tanpa compile (compile hanya GitHub Actions Ben):

```sh
git -C upstream/horizon rev-parse HEAD   # harus pin di atas, tree bersih
bash app/tools/apply-patches.sh          # --check + apply berurutan
```

Hasil verifikasi rebase 2026-12-28 ke nightly `050b304`: patch
0001–0003 versi lama apply bersih apa adanya; patch 0004 versi lama
gagal persis di 4 file (`loading_screen.rs`, `no_resources.rs`,
`split/mod.rs`, `window_handler.rs`) karena lifecycle upstream sudah
masuk. Sesudah 0004 dirampingkan jadi sentuh-sebagai-mouse saja,
keempat patch apply bersih berurutan ke tree bersih nightly baru
(23 file berubah, +224/−4832; penghapusan Starling sama persis).
Clone utama tetap di pin lama bersih untuk rollback; verifikasi jalan
di worktree terpisah. Compile Actions berikutnya yang membuktikan
sisanya — belum diklaim boot.
