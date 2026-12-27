# app/ — scaffold Android Tahap 2

Shell Android tulisan sendiri untuk Horizon desktop resmi (pin nightly
2026-12-25, `0342a42bd8279d6d5ba4b06ef6f3271b797f5667`, Minecraft 26.4.1).
Nol Java/Kotlin: satu cdylib Rust (`libminecraft.so`) di belakang
`android.app.NativeActivity` dengan `hasCode=false`, package `com.mojang`.

## Isi

- `src/lib.rs` — `android_main`: folder app, log/crash, README input,
  prepare/assemble resources tanpa Java, injeksi argv/path, stack
  128+8+16 MiB, lalu `horizon_game::main()`.
- `AndroidManifest.xml`, `res/` — manifest NativeActivity landscape,
  ikon placeholder gambar sendiri (bukan aset Mojang; diganti Tahap 4).
- `patches/` — semua perubahan ke upstream, terdaftar dan berurutan
  (lihat `patches/README.md`). Modul adaptasi Starling dikeluarkan di
  0001; tidak ada port Android pihak lain yang dipakai.
- `tools/apply-patches.sh` — terapkan patch ke pin bersih, gagal terang
  kalau HEAD bukan pin.
- `tools/package-apk.sh` — aapt2/zipalign (+apksigner mode signed) tanpa
  Gradle. Mode `SIGN_MODE=unsigned` menghasilkan APK unsigned bukti
  compile tanpa secret/keystore apa pun; tidak ada debug key.
- `tools/verify-apk.sh` — buktikan package `com.mojang`, `hasCode=false`,
  tanpa `.dex/.jar/.class`; mode `unsigned` tanpa apksigner + tanpa entri
  signature, mode `signed` dengan apksigner verify.
- Workflow compile hanya di GitHub Actions Ben: di repo
  `efxd29/build-anything` file-nya di root repo
  `.github/workflows/minecraft-reborn-build.yml`, project ini di subfolder
  `minecraft-reborn-horizon/` branch `main`. Push yang menyentuh subfolder
  itu langsung menjalankan build; `workflow_dispatch` cadangan manual.
- `TESTING.md` — checklist Tahap 2 + daftar tes ulang permanen.

## Folder di HP

Konsep ZaRust (perintah Ben 2026-12-27): folder eksternal kecil,
data download besar di internal app.

- Eksternal user: `/storage/emulated/0/games/com.mojang/` berisi
  `logs/` (shell.log + latest.log), `crash-reports/`, `resourcepacks/`,
  `hmods/`, dan `input/` (app menulis `input/READ-ME.txt` tiap start).
  Folder ini juga `--home` engine. `game/resourcepacks` dan `game/mods`
  di internal di-symlink ke `resourcepacks/` dan `hmods/` eksternal
  bila filesystem mengizinkan.
- Internal app: game dir (saves/options) dan resources hasil
  download/assemble — data besarnya di sini, folder eksternal tetap
  kecil.
- Android 13 scoped storage: NativeActivity `hasCode=false` tidak bisa
  minta izin runtime; `MANAGE_EXTERNAL_STORAGE` dideklarasikan supaya
  Ben bisa memberi all-files access di Settings. Sebelum diberi, shell
  fallback ke `Android/data/com.mojang/files/games/com.mojang/`
  (subfolder sama, tanpa izin) dan mencatat alasannya di log +
  READ-ME, tidak crash.

## Batas

Belum pernah compile dan belum pernah tes HP. Audio mati secara default
(feature `audio`; cpal Android belum terbukti) sampai build khusus
membuktikannya. Azure app id belum diberikan dan tidak ditulis di repo.
Tidak ada aset Minecraft di folder ini.
