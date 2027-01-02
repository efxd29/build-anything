# Patch Android di atas pin Horizon

Semua perubahan ke upstream resmi Horizon desktop dilakukan lewat
patch terdaftar di folder ini, diterapkan berurutan ke pin bersih
`0632bb989214233e82dcd837950a521c15d97d02` (nightly 2027-01-01,
Minecraft 26.4.1) oleh `../tools/apply-patches.sh`. Script itu
menolak jalan kalau HEAD upstream bukan pin persis atau tree tidak
bersih. Tidak ada edit diam-diam ke upstream.

Apply toleran rebase kecil: patch yang tidak apply bersih dapat
satu percobaan `git apply --3way` (merge tiga arah terhadap blob
asal patch), jadi drift konteks beberapa baris tidak menggagalkan
build. Itu butuh blob asli ada di checkout — CI wajib fetch full
history (`fetch-depth: 0`). Konflik nyata tetap gagal keras:
tree upstream di-reset bersih ke pin, script exit 1, tidak ada
keadaan setengah ter-patch. Semua patch membawa baris `index`
blob dari pin ini (diregenerasi 2027-01-02 sesudah run #1 gagal
apply), jadi jalur `--3way` tersedia untuk kelimanya.

Urutan wajib: 0001 → 0002 → 0003 → 0004 → 0005.

## 0001-remove-third-party-touch.patch

Mengeluarkan modul yang berheader adaptasi dari project Android
pihak ketiga (`touch`, `keypad`, `android_runtime`,
`android_gamepad` beserta submodul dan test-nya), supaya engine
ini 0% port Android pihak lain. Termasuk:

- hapus file modul/test tersebut (termasuk submodul
  `touch/holds.rs`: tanpa header adaptasi sendiri, tapi hanya
  dideklarasikan dari `touch.rs` yang berheader adaptasi dan
  hanya dipakai modul itu + touch iOS di bawah, jadi ikut keluar);
- hapus registrasi modul di `horizon-client-render/src/lib.rs`
  dan modul `touch` di `horizon-client-ui` (di pin ini touch
  sudah pindah dari render ke crate UI);
- hapus field `touch_settings` di `game.rs`, init-nya di
  `game/loop_split/game_init.rs`, assignment-nya di
  `game/runtime/split/players.rs`, dan `touch_settings_path()`
  di `game/interface/options.rs`;
- tulis ulang `game/native_hooks/touch_buttons.rs` sebagai
  implementasi minimal tulisan sendiri (`touch_mode -> None`,
  `touch_buttons -> []`), karena trait mod API tetap mewajibkan
  kedua method itu. Registrasi touch button oleh mod tidak
  disentuh;
- `game/interface/android_touch.rs` (wiring play-touch Android
  upstream, tapi state machine-nya dari modul pihak ketiga itu)
  ditulis ulang minimal tulisan sendiri: hook play-touch inert
  (`touch_play_active -> false`, poll `PadState` kosong, draw
  kosong; jari tetap jadi mouse lewat patch 0004, dan kontrol
  original host masuk lewat patch 0005), sedangkan
  owner-counting `touch_mapped_key`/`touch_mouse_mapping`
  dipertahankan persis supaya rute pad `Source::Touch` + parity
  test-nya tidak berubah;
- `game/interface/touch_input.rs` (touch iOS, bergantung modul
  pihak ketiga itu) dihapus beserta call site cfg-iOS-nya
  (`window_handler`, `hud`, `ime`, `pointer_capture`, `pad/mod`,
  `play_input`); save-for-background iOS upstream di
  `window_handler` tidak disentuh.

Sesudah patch ini, header adaptasi pihak ketiga di tree
ter-patch hanya tersisa sebagai teks yang dihapus patch ini
sendiri. Kontrol sentuh yang dipakai adalah kontrol original
host (patch 0005); patch 0004 hanya jembatan sentuh-sebagai-mouse
untuk menu.

## 0002-android-event-loop-and-argv.patch

- Registry `AndroidApp` di `horizon-client/src/entry.rs`:
  `pub fn set_android_app(app)` dipanggil `src/lib.rs` sebelum
  `horizon_game::main()`.
- `build_event_loop()`: di Android memakai
  `EventLoop::builder().with_android_app(app).build()` (wajib
  menurut dokumentasi winit 0.30; tanpa itu panic), di platform
  lain `EventLoop::new()` seperti semula. Tiga call site upstream
  (`loading_screen.rs`, `resource_loader.rs`, `no_resources.rs`)
  diganti ke helper ini, jadi hanya satu event loop per proses.
- Injeksi argv: Android tidak punya argv proses, jadi
  `src/lib.rs` menulis argumen (`--game-dir`, `--home`,
  `--resources`, `--fullscreen`, satu per baris) ke env
  `ZARUST_BARU_ARGS`; `prepare()` menambahkannya sesudah command
  line asli, hanya di Android.

## 0003-android-guest-stack-inspection.patch

`horizon-guest-stack` mensyaratkan stack 128 MiB + headroom
8 MiB, tapi inspeksi stack platform selain
Linux/FreeBSD/Apple/Windows mengembalikan error dan `prepare()`
keluar — game tidak akan pernah start di Android. Bionic tidak
punya `pthread_getattr_np` yang bisa diandalkan, jadi cabang
Android membaca `/proc/self/maps`, mencari mapping rw yang
memuat anchor frame, dan menghitung room = anchor − awal
mapping. `src/lib.rs` memetakan stack-nya sendiri
(128+8+16 MiB) dan menukar stack pointer di thread
`android_main` yang sama.

## 0004-android-lifecycle-and-touch-as-mouse.patch

Isinya hanya sentuh-sebagai-mouse; lifecycle/surface-resume
Android adalah perbaikan upstream sendiri dan tidak disentuh.
Upstream mencatat `WindowEvent::Touch` sebagai `last_input` dan
menu hanya mengerti mouse, jadi:

- `touch_as_mouse()` + `PRIMARY_TOUCH` di `window_handler.rs`:
  jari pertama = pointer mouse (down = klik kiri, move = gerak
  cursor, up/cancel = lepas), jari lain diabaikan.
- Hook-nya di tiga tempat: `Game::handle_window_event_as`,
  `Loading::window_event`, `Missing::window_event`.

Ini jembatan menu, bukan kontrol sentuh penuh; kontrol penuh
adalah kontrol original host lewat patch 0005.

## 0005-android-controls-input.patch

Antrian input kontrol original host Zalith Launcher 2:

- `AndroidInput` + `push_android_input()`/`drain_android_input()`
  di `horizon-client/src/entry.rs` (Android saja, antrian
  dibatasi 4096). Simbol JNI `CallbackBridge` di `src/lib.rs`
  mengisi antrian ini; nama simbol persis API host original.
- Di `window_handler.rs`: pemetaan keycode GLFW (yang dikirim
  kontrol original host) ke winit, dan drain antrian di
  `Game::handle_window_event_as` — key lewat
  `mapped_key_event`, mouse button/cursor/scroll diteruskan
  sebagai `WindowEvent` yang sama seperti input fisik.

## Verifikasi

Tanpa compile (compile hanya GitHub Actions):

```sh
git -C upstream/horizon rev-parse HEAD   # harus pin di atas, tree bersih
bash engine/tools/apply-patches.sh       # apply berurutan, --3way fallback
python3 engine/tools/guard-no-mixing.py  # source kita bersih campuran
```

Terbukti 2027-01-02: sesudah run #1 gagal apply (patch lama
ditulis dari konteks pin sebelumnya, touch sudah pindah crate),
kelima patch diregenerasi dari source original pin ini dengan
intent yang sama, lalu `apply-patches.sh` dijalankan lokal dari
tree pin bersih: 0001-0005 semua apply bersih berurutan (33 file
berubah), header adaptasi pihak ketiga tersisa nol di tree
ter-patch, guard anti-campuran lolos. Compile tetap hanya CI;
boot/tombol/world belum terbukti sampai tes HP.
