# Patch Android di atas pin Horizon

Semua perubahan ke upstream resmi `horizon-rust/horizon` dilakukan lewat
patch terdaftar di folder ini, diterapkan berurutan ke pin bersih
`fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6` (Minecraft 26.4.1,
protocol 779) oleh tooling CI project ini. Tooling itu harus menolak
jalan kalau HEAD upstream bukan pin persis atau tree tidak bersih.
Tidak ada edit diam-diam ke upstream.

Urutan wajib: 0001 → 0002 → 0003 → 0004 → 0005.

Patch-patch ini adalah port Android kami sendiri di pin yang sama,
diadaptasi bersih untuk host Zalith Reborn: baris tambahan patch
0001/0002/0004 dinetralkan dari identitas project lama (env sekarang
`REBORN_HORIZON_ARGS`, kontrol adalah overlay original host lewat
CallbackBridge). Baris minus patch 0001 adalah kode upstream yang
dihapus, dibiarkan persis apa adanya supaya patch tetap apply —
termasuk header atribusi stack pihak ketiga yang dibuang itu dan satu
nama item Minecraft. Guard anti-campuran harus
mengecualikan baris minus patch 0001 dan nama file patch 0001, atau
guard akan gagal pada patch penghapusannya sendiri.

## 0001 — buang stack touch adaptasi pihak ketiga

Mengeluarkan modul upstream yang berheader adaptasi pihak ketiga
(`touch`, `keypad`, `android_runtime`, `android_gamepad` beserta
submodul dan test-nya), 0% port Android pihak lain. Termasuk:

- hapus file modul/test tersebut, termasuk submodul `touch/holds.rs`
  (tanpa header adaptasi sendiri, tapi hanya dideklarasikan dari
  `touch.rs` dan hanya dipakai modul itu + touch iOS di bawah, jadi
  ikut keluar);
- hapus registrasi modul di `horizon-client-render/src/lib.rs`;
- hapus field/init `touch_settings` di `game.rs`, assignment-nya di
  `game/runtime/split/players.rs`, dan `touch_settings_path()` di
  `game/interface/options.rs`;
- tulis ulang `game/native_hooks/touch_buttons.rs` sebagai implementasi
  minimal tulisan sendiri (`touch_mode -> None`, `touch_buttons -> []`),
  karena trait mod API tetap mewajibkan kedua method itu. Registrasi
  touch button oleh mod tidak disentuh. Kontrol sentuh pemain adalah
  overlay original host, bukan layout engine;
- `game/interface/android_touch.rs` (play touch Android upstream, tapi
  state machine-nya dari modul yang dibuang) ditulis ulang sebagai
  implementasi minimal tulisan sendiri: hook play-touch inert
  (`touch_play_active -> false`, poll `PadState` kosong, draw kosong),
  sedangkan owner-counting `touch_mapped_key`/`touch_mouse_mapping`
  dipertahankan persis supaya rute pad `Source::Touch` + parity
  test-nya tidak berubah;
- `game/interface/touch_input.rs` (touch iOS, bergantung modul yang
  dibuang) dihapus beserta call site cfg-iOS-nya.

## 0002 — event loop Android + injeksi argv

- Registry `AndroidApp` di `horizon-client/src/entry.rs`:
  `pub fn set_android_app(app)` dipanggil lib.rs sebelum
  `horizon_game::main()`.
- `build_event_loop()`: di Android memakai
  `EventLoop::builder().with_android_app(app).build()` (wajib menurut
  dokumentasi winit 0.30; tanpa itu panic), di platform lain
  `EventLoop::new()` seperti semula. Tiga call site upstream
  (`loading_screen.rs`, `resource_loader.rs`, `no_resources.rs`)
  diganti ke helper ini, jadi hanya satu event loop per proses.
- Injeksi argv: Android tidak punya argv proses, jadi lib.rs menulis
  argumen (`--game-dir`, `--home`, `--resources`, `--fullscreen`, satu
  per baris) ke env `REBORN_HORIZON_ARGS`; `prepare()` menambahkannya
  sesudah command line asli, hanya di Android.

## 0003 — inspeksi stack guest di Android

`horizon-guest-stack` mensyaratkan stack 128 MiB + headroom 8 MiB,
tapi di pin inspeksi stack platform selain Linux/FreeBSD/Apple/Windows
mengembalikan error dan `prepare()` keluar dengan exit(1) — game
tidak akan pernah start di Android. Bionic tidak punya
`pthread_getattr_np` yang bisa diandalkan, jadi cabang Android membaca
`/proc/self/maps`, mencari mapping rw yang memuat anchor frame, dan
menghitung room = anchor − awal mapping. Entry memetakan stack-nya
sendiri (128+8+16 MiB) dan menukar stack pointer di thread
`android_main` yang sama.

## 0004 — sentuh-sebagai-mouse

Upstream hanya mencatat `WindowEvent::Touch` sebagai `last_input` dan
menu hanya mengerti mouse, jadi patch ini menambah jembatan pointer
untuk menu (input play datang dari overlay original host lewat patch
0005):

- `touch_as_mouse()` + `PRIMARY_TOUCH` di `window_handler.rs`: jari
  pertama = pointer mouse (down = klik kiri, move = gerak cursor,
  up/cancel = lepas), jari lain diabaikan.
- Hook-nya di tiga tempat: `Game::handle_window_event_as`,
  `Loading::window_event`, `Missing::window_event`.

Lifecycle/surface resume memakai perbaikan upstream di pin ini apa
adanya; tidak ada patch lifecycle tulisan sendiri.

## 0005 — input kontrol original host

- `AndroidInput` + antrean `push_android_input`/`drain_android_input`
  di `horizon-client/src/entry.rs` (Android saja). Simbol JNI
  CallbackBridge di lib.rs mengisi antrean ini dari overlay kontrol
  original host di activity game yang sama.
- Di `window_handler.rs`: terjemahan keycode GLFW (yang dikirim
  kontrol original) ke winit, lalu input antrean diterapkan sebagai
  key/mouse/cursor/scroll engine. Penampilan, layout dan default
  kontrol tidak disentuh patch ini.

## Verifikasi

Compile hanya di CI project ini. Sebelum compile, yang bisa dicek
lokal: urutan patch di atas, HEAD upstream = pin persis, tree bersih,
lalu apply berurutan dengan tooling CI. Belum ada klaim boot/main
sebelum hasil CI dan tes di HP Ben.
