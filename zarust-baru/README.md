# ZaRust-baru

Project baru, terpisah total. Bukan tanam APK, bukan campuran
project lain.

- Host: fork source Zalith Launcher 2 terbaru **2.9.3**, pin
  `a82ffd63b77cac3803132b953c574f49bc32d793`, di-clone di CI lalu
  dipatch `host/patch-host.py` (pattern-based, gagal keras kalau
  pola tidak ketemu, idempotent). Menu/UI/controls launcher original
  apa adanya; yang diubah cuma seam di bawah.
- Engine: port sendiri Horizon desktop nightly 2027-01-01, pin
  `0632bb989214233e82dcd837950a521c15d97d02`, Minecraft **26.4.1**,
  tertanam sebagai `lib/arm64-v8a/libminecraft.so` +
  `assets/horizon-facts-26.4.1.zip` (facts dari job `facts`:
  download Mojang resmi di CI terverifikasi SHA-1, lalu
  `horizon-prepare pack-facts`, di-cache per pin+versi).
- Workflow sendiri `.github/workflows/zarust-baru.yml` (file-nya di
  `zarust-baru/.github/workflows/` di workspace ini; di repo wajib
  tinggal di root `.github/workflows/zarust-baru.yml`, path project
  diasumsikan `zarust-baru/`). Job: `guard` (anti-campuran, grep
  source kita, gagal keras) -> `facts` + `engine` (clone Horizon
  pin, apply `engine/patches` via `engine/tools/apply-patches.sh`,
  cargo build aarch64) -> `host` (clone ZL2 pin, patch-host,
  gradle assembleDebug arm64, sign, verify, upload).
- Artifact saja `ZaRust-baru-<nomor>.apk`. **Tidak publish/release,
  server tidak disentuh**, workflow lama tidak diubah.

## Host seam (patch-host.py)

- `applicationId com.zarust.launcher` + suffix `.debug` original
  build type = **`com.zarust.launcher.debug`** (install menimpa
  ZaRust lama), `versionCode 202000+<run>`,
  `versionName 2.9.3-zarust-baru.<run>`, nama app **ZaRust**.
- Signing wajib key ZaRust original (`scrcpy-remote-mod/zarust/
  zarust.jks.b64` di branch `zarust`, sparse-checkout, alias
  `zarust`, byte keystore + fingerprint cert dipin di workflow).
  Key tidak pernah diregenerasi; tidak ada unsigned fallback.
  Password dari secret `ZARUST_KEYSTORE_PASSWORD`, atau diekstrak
  runtime dari patch build lama di branch itu
  (`host/extract-zarust-signing.py`, tidak dicetak/ditulis di sini).
- Runtime Java dibuang: `assets/components`, `assets/runtimes`
  (JRE + JNA), `assets/app_runtime` (LWJGL), AAR LWJGL di `libs/`,
  blok `externalNativeBuild` ndkBuild (pojavexec/renderer) dan
  `.so` pojavexec/renderer apa pun di tree. Native JNA
  `libjnidispatch.so` masuk lewat AAR dependency (run #4 gagal
  verify di situ), jadi dibuang lewat `packaging.jniLibs.excludes`
  sekalian pojavexec/renderer/exithook/LWJGL/JVM; class JNA tetap
  ada buat compile, menu original utuh. Konsekuensi jujur:
  jalur Java lama (VMActivity dkk) masih ada di source tapi tidak
  bisa jalan lagi; Play tidak lagi ke sana.
- Play dialihkan ke `HorizonGameActivity` (baru, `NativeActivity`,
  `lib_name minecraft`, process `:game`, atribut manifest disalin
  dari entry VMActivity original, fullscreen immersive + cutout).
  Jalur Play asli 2.9.3: `GameLaunchFlow` -> `runGame()` yang
  tinggal di bawah VMActivity.kt; intent di dalam `runGame()`
  itu yang dialihkan. `runJar()` tetap original. `runGame()`
  tidak ketemu/tidak teralihkan = build gagal keras.
- `host/verify-baru.py` scan APK final: nol string campuran,
  `libminecraft.so` + facts ada dan facts zip valid, sisa runtime
  Java tidak ada, manifest/package/version/label cocok (aapt2 di
  CI), dex structural valid.

## Gap jujur (belum terbukti, jangan klaim lebih)

- **Overlay belum terbukti di HP.** Call-site `GameScreen`
  original diekstrak script dari source host; parameternya state
  VMActivity/GameHandler yang tidak ada di NativeActivity, jadi
  tidak bisa ditempel verbatim. Fallback yang ditempel:
  `ControlBoxLayout` original + `assets/default_layout.json`
  original di ComposeView di atas surface engine. Tombol render
  original, tapi **input overlay belum terhubung ke engine**
  (EventHandler default no-op), dan apakah ComposeView di atas
  NativeActivity tampil/klik benar hanya tes HP yang membuktikan.
- **Progress download original tidak terhubung.** Tidak ada
  mekanisme original host/engine untuk progress bar/logo selama
  download data resmi pertama; tidak dikarang pengganti. Selama
  download yang tampil surface engine apa adanya, progress cuma
  di log engine.
- Login akun launcher ke engine, masuk world, katalog/mod lama,
  dan semua menu yang bergantung runtime Java: belum terbukti.
- Belum ada build CI / tes HP untuk project ini saat README ini
  ditulis. Yang sudah dites lokal cuma `py_compile`, parse YAML
  workflow, dan fixture patch-host minimal (`host/tests/`).
