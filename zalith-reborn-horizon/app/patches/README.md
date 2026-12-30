# Patch Android di atas pin Horizon

Semua perubahan ke upstream resmi `horizon-rust/horizon` dilakukan lewat
patch terdaftar di folder ini, diterapkan berurutan ke pin bersih
`fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6` (Nightly 2026-12-29, tag
`nightly-source/2026-12-29-fbf1ec3`, Minecraft 26.4.1, protocol 779)
oleh `app/tools/apply-patches.sh`. Patch 0001/0003 diregenerasi untuk
pin ini 2026-12-30 (0002/0004 apply bersih apa adanya; lihat
`minecraft-reborn-direct/REBASE-fbf1ec3.md` di workspace Ben, tidak
ikut ter-push). Pin sebelumnya `32847fd831fbc510add5a2596e3350a8df2d0790` (nightly
2026-12-27, Minecraft-13) tetap jadi titik rollback: satu entri versi
26.4.1, isinya yang diganti; patch versi pin lama ada di riwayat repo. Script itu menolak jalan kalau
HEAD upstream bukan pin persis atau tree tidak bersih. Tidak ada edit
diam-diam ke upstream.

Urutan wajib: 0001 → 0002 → 0003 → 0004.

## 0001-remove-starling-touch.patch

Mengeluarkan modul yang berheader "Adapted from Starling"
(`touch`, `keypad`, `android_runtime`, `android_gamepad` beserta submodul
dan test-nya) karena PRD melarang 0% port Android pihak lain. Termasuk:

- hapus 13 file modul/test tersebut (termasuk submodul baru
  `touch/holds.rs` di nightly ini: tanpa header Starling sendiri, tapi
  hanya dideklarasikan dari `touch.rs` yang berheader Starling dan
  hanya dipakai modul itu + touch iOS di bawah, jadi ikut keluar);
- hapus registrasi modul di `horizon-client-render/src/lib.rs`;
- hapus field/init `touch_settings` di `game.rs`, assignment-nya di
  `game/runtime/split/players.rs`, dan `touch_settings_path()` di
  `game/interface/options.rs`;
- tulis ulang `game/native_hooks/touch_buttons.rs` sebagai implementasi
  minimal tulisan sendiri (`touch_mode -> None`, `touch_buttons -> []`),
  karena trait mod API tetap mewajibkan kedua method itu. Registrasi
  touch button oleh mod tidak disentuh.

Nightly ini juga membawa dua wiring touch baru di atas modul Starling
itu, jadi patch ini menanganinya sekalian:

- `game/interface/android_touch.rs` (play touch Android part 11a
  tulisan upstream, tapi state machine-nya `TouchControls` dari modul
  Starling) ditulis ulang sebagai implementasi minimal tulisan
  sendiri: hook play-touch inert (`touch_play_active -> false`, poll
  `PadState` kosong, draw kosong; jari tetap jadi mouse lewat patch
  0004, yang hook-nya di awal `handle_window_event_as` memang sudah
  mendahului branch play-touch upstream), sedangkan owner-counting
  `touch_mapped_key`/`touch_mouse_mapping` dipertahankan persis
  supaya rute pad `Source::Touch` + parity test-nya tidak berubah.
- `game/interface/touch_input.rs` (touch iOS dari port Raymon82777,
  `#![cfg(target_os = "ios")]`, bergantung modul Starling) dihapus
  beserta call site cfg-iOS-nya (`window_handler`, `hud`, `ime`,
  `pointer_capture`, `pad/mod`, `play_input`); save-for-background
  iOS upstream di `window_handler` tidak disentuh.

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
  sesudah command line asli, hanya di Android. Di nightly ini upstream
  menambah helper host command line untuk iOS (`entry::set_args`/
  `entry::args()`, `prepare()` sekarang membaca `args()`); injeksi env
  dipertahankan apa adanya sesudah `args()` — kontrak shell tidak
  berubah dan `set_args` tidak dipakai.

## 0003-android-guest-stack-inspection.patch

`horizon-guest-stack` mensyaratkan stack 128 MiB + headroom 8 MiB, tapi
di pin inspeksi stack platform selain Linux/FreeBSD/Apple/Windows
mengembalikan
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

Hasil verifikasi rebase 2026-12-28 ke nightly `32847fd`: patch 0004
apply bersih apa adanya (+70/−0, 3 file). Patch 0001 versi lama gagal
di `touch.rs`/`touch/draw.rs`/`touch/layout.rs` (upstream mengubah
ketiganya + menambah `touch/holds.rs` dan wiring android_touch/
touch_input di atasnya), 0002 gagal di `entry.rs` (helper `args()`
iOS baru), 0003 gagal di `horizon-guest-stack/src/lib.rs` (cabang
FreeBSD baru). Sesudah 0001–0003 diregenerasi dengan intent yang sama
(0001: 26 file +64/−6292; 0002: 4 file +68/−3; 0003: 1 file +65/−4,
isi kode Android sama, hanya daftar cfg yang kini memuat FreeBSD),
keempat patch apply bersih berurutan ke tree bersih nightly baru
(31 file berubah, +267/−6299). Clone utama tetap di pin lama bersih
untuk rollback; verifikasi jalan di worktree terpisah, yang
direset bersih sesudahnya. Compile Actions berikutnya yang
membuktikan sisanya — belum diklaim boot.
