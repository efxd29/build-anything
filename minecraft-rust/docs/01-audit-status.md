# Audit & status (24 Des 2026)

## Temuan awal
- `~/workspace/horizon-mod/zalith_src/` BUKAN Zalith 1 full: hanya library
  kontrol LayerController (61 file, 408 KB). Source Zalith 1 full diambil
  dari upstream resmi `ZalithLauncher/ZalithLauncher` (archived, 1.4.1.4,
  GPL-3.0), 433 MB sebelum bedah.
- Horizon Nightly terbaru saat mulai (dicek 24 Des 2026): launcher 0.2.122,
  game Nightly 2026-12-23 `4d72ee1` (build-2026-12-23-5), Minecraft 26.4.1
  protocol 779. Tag `nightly-source/2026-12-23-4d72ee1` di-clone sparse
  ke `horizon-nightly/` (245 MB, di luar zip; workflow clone tag yang sama).
- Upstream Horizon sudah punya jalur Android sebagian: `horizon-client`
  memakai winit 0.30.13 `android-native-activity` khusus target Android,
  wgpu Vulkan/GLES, beberapa `cfg(target_os="android")`. Entry bersama:
  `crates/horizon-client/src/entry.rs` (`prepare()` + `start()`).

## Sudah dikerjakan
- Hapus total mesin Java: aset JRE 8/17/21/25 (160 MB), Caciocavallo,
  LWJGL, modul `jre_lwjgl3glfw`, `src/main/jni` JVM launcher, jniLibs
  GL4ES/OSMesa/ANGLE/VirGL/imgui-java dll, aar LWJGL/OpenAL, Exagear jar.
  Total terbuang ±437 MB; tree Zalith 1: 433 MB -> 15 MB.
  Sisa jniLibs hanya `arm64-v8a/libc++_shared.so`.
- Install new version dihapus: fragment + selector dicabut, tombol
  `installNew` GONE, konstanta versi tunggal di `HorizonVersion.kt`
  (26.4.1 / Nightly 2026-12-23-4d72ee1). Referensi BUNDLE_MC_VERSION
  dialihkan ke konstanta itu.
- Label aplikasi **Minecraft** (`launcher_app_name=Minecraft`).
- Signing diganti alias `efxd29` dari env CI; key Zalith dibuang.
  Blob enc sama persis proyek lain (MD5 90a1b7f526f462506128ee90a362add8).
- Bridge Rust `crates/horizon-android-bridge` + `HorizonBridge.kt`:
  engine tertanam `libhorizon_android.so`, JNI nativeVersion.
- Workflow sendiri `ci/zalith1-horizon.yml`: clone Nightly tag persis,
  cargo-ndk build .so arm64, tanam ke jniLibs, Gradle assembleRelease,
  terbitkan APK. Bukan smoke Madify/Pojav, tidak disatukan.

## Blocker jujur (belum bisa dimainkan)
1. Jalur launch Zalith lama (`LaunchGame.kt`, `JREUtils`, GameService,
   kontrol -> GLFW/AWT) masih menunjuk mesin Java yang sudah dibuang.
   Harus di-wire ulang: tombol Play -> HorizonBridge -> Surface +
   input kontrol Zalith (LayerController utuh) -> winit Android ->
   `entry::prepare/start`. Ini bedah terbesar berikutnya.
2. `entry::prepare()` membaca args/current_exe ala desktop; di Android
   perlu seam argumen (home/game dir `/storage/emulated/0/...`,
   resources hasil prepare, akun sesi Microsoft resmi).
3. Prepare data 26.4.1: exporter Horizon butuh Java 25 di sisi prepare
   (bukan di APK); data hasil prepare diunduh/disiapkan belakangan dari
   file Minecraft milik Ben sesudah login. Login tetap tergantung
   approval Mojang App ID Ben (belum ada balasan per 24 Des 2026).
4. Audio, IME/chat, clipboard, gamepad, lifecycle pause/resume surface
   Android belum di-wire.
5. Belum ada bukti compile: VM ini tidak punya cargo; Gradle Zalith 1
   belum dijalankan. Bukti pertama harus dari workflow CI proyek ini,
   lalu emulator/HP Ben hanya sesudah gerbang title screen terbukti.
   APK percobaan tidak dikirim ke Ben.

## Berikutnya
1. Wire Play -> HorizonBridge + Activity surface fullscreen landscape.
2. Input: LayerController Zalith -> event keyboard/mouse Horizon.
3. Seam args/home/resources + sesi login Microsoft resmi.
4. CI hijau .so + APK, bukti title screen, baru kabari Ben + zip.

## Wiring Play (24 Des 2026, persetujuan eksplisit Ben)
- Play (`LaunchGame.preLaunch`, sesudah login Microsoft resmi Zalith)
  -> `HorizonLaunch.launch`: cek data prepare
  `/storage/emulated/0/Minecraft/resources/26.4.1/horizon-resources.json`,
  tulis session file resmi Horizon (name/uuid/access_token/user_type=msa,
  izin owner-only, dibaca sekali lalu dihapus game) + `horizon-launch.json`
  (gameDir `/storage/emulated/0/Minecraft`, home `.horizon-home`,
  resources, sessionFile, width/height layar), buka `HorizonGameActivity`.
- `HorizonGameActivity` = NativeActivity (`lib_name=horizon_android`,
  fullscreen landscape, proses `:game`) + overlay kontrol Zalith 1 utuh
  (`ControlLayout` + `Touchpad` + `TouchCharInput`, layout default).
- Bridge Rust `android_main`: baca config dari internal_data_path,
  pasang `HORIZON_HOME`/`HORIZON_SESSION_FILE`/`HORIZON_ANDROID_ARGS`
  (argumen Launch API resmi: --game-dir/--home/--resources/--fullscreen/
  --width/--height/--session-file), serahkan AndroidApp ke seam, lalu
  `horizon_official::register()` + `horizon_game::main()` persis
  executable desktop (entry::prepare -> entry::start).
- Seam Android di engine: `patches/horizon-android-seam.patch`
  (383 baris, diterapkan workflow sesudah clone Nightly):
  `android_seam.rs` (AndroidApp + antrean input + peta keycode GLFW),
  3 titik `EventLoop::new` -> `android_seam::event_loop()`,
  `entry::prepare` baca args env di Android, `idle()` menguras antrean
  input jadi WindowEvent. Isi engine lain tidak diubah.
- Input: JNI `CallbackBridge` (pengganti jni GLFW lama, load
  `horizon_android`) -> antrean seam -> WindowEvent
  (key/char/cursor/mouse/scroll/resize).
- Workflow: sparse-checkout tambah `extras` (horizon-official butuh
  extras/mods/inventory), apply patch seam, Cargo.lock bridge = lock
  Horizon persis (wasmtime/cranelift butuh rustc 1.97).

## Bukti compile + ikon (24 Des 2026)
- `cargo +1.97.0 check --target aarch64-linux-android` bridge: **EXIT=0**
  (Finished dev profile 2m17s). Seam yang terbukti perlu: patch
  wgpu-hal/naga/libmimalloc-sys Horizon, system-allocator (mimalloc
  mi_thread_id tidak ada di Android), controllers mati (gilrs/hidapi
  libudev), sparse checkout +extras/tools/third_party/packaging.
- Build release `.so` lokal: OOM di VM 8GB saat horizon-client-render
  (jobs=2, LTO fat, codegen-units=1); retry jobs=1. CI runner yang
  membuktikan link release + Gradle APK.
- Ikon aplikasi: creeper Ben `assets/creeper_icon.png` 1024x1024 pixel
  asli (md5 sama kiriman), adaptive foreground full-bleed semua density,
  background hitam solid (gradient putih lama dibuang), legacy/round
  komposit hitam. Tanpa background putih.
- Retry release lokal jobs=1 codegen-units=16 LTO thin: horizon-client
  tetap OOM di VM 8GB. Link release .so + Gradle APK dibuktikan CI
  (runner 16GB), bukan lokal. Jangan klaim .so/APK jadi sebelum CI hijau.

## Port ulang Nightly 2026-12-24 ee172b7 (24 Des 2026, run pantau 19.13 WITA)
- Nightly game baru terbit sesudah cek 18.43 WITA: **Nightly 2026-12-24
  `ee172b7`** (commit `ee172b7b26ebc080a62d0914363e5e3c4de68c84`,
  tag `nightly-source/2026-12-24-ee172b7`, build-2026-12-24-1),
  menggantikan baseline 2026-12-23 `4d72ee1`. Tidak ada stable game.
  Minecraft tetap 26.4.1.
- `horizon-nightly/` lokal diganti full ke tag baru itu; patch seam
  Android (`patches/horizon-android-seam.patch`) nempel bersih tanpa
  konflik, isi engine lain original. Konstanta versi diperbarui di
  `HorizonVersion.kt`, `HorizonBridge.kt`, bridge `lib.rs`,
  `ci/zalith1-horizon.yml` (tag + notes; nama workflow kini
  **Minecraft Rust** sesuai perintah Ben), README.
- Bukti: `cargo +1.97.0 check --target aarch64-linux-android` bridge
  **EXIT=0** (11m42s, jobs=2). Cargo.lock bridge tidak berubah.
- Belum: upload zip + trigger workflow Minecraft Rust untuk versi ini,
  karena run Minecraft Rust #1 (51570189815, Nightly lama 4d72ee1,
  mulai 18.56 WITA) masih berjalan dan dipegang chat utama — jangan
  ditabrak. APK versi ee172b7 belum ada, belum dikirim ke Ben.
  Zip source lokal diperbarui (zalith1-horizon.zip).

## Fix crash startup + ikon (24 Des 2026 23.49 WITA, tes HP Ben build #5)
- Crash "Minecraft terus berhenti": BaseActivity -> Tools.updateWindowSize
  menyentuh CallbackBridge, static init-nya loadLibrary("horizon_android")
  (163 MB) di proses launcher sebelum UI tampil. Fix akar: load malas
  (ensureNativeLoaded) hanya di proses game saat metode native dipanggil;
  HorizonBridge sama. Akun offline/lokal Zalith tetap original.
- Ikon: foreground adaptive diskala 0,587 canvas (hijau saja, transparan,
  background hitam solid) -> render akhir hijau 52,7% lebar, persis
  proporsi ikon kiri Ben; bukti docs/icon-adaptive-proof.png.
- CI: step emulator (scripts/verify-launcher.sh) membuka SplashActivity,
  screenshot+logcat artefak launcher-verify, gagal = APK tidak diterbitkan.
