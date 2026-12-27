# app/ — Android shell + launcher menu

Shell Android tulisan sendiri untuk Horizon desktop resmi (pin nightly
2026-12-27, `050b30414bdb49c022cc73e0bcdee6af25f6ea6a`, Minecraft 26.4.1).
Nol Java/Kotlin: satu cdylib Rust (`libminecraft.so`) di belakang
`android.app.NativeActivity` dengan `hasCode=false`, package `com.mojang`.

## Isi

- `src/lib.rs` — `android_main`: folder app, log/crash, README input,
  menu launcher, prepare/assemble resources tanpa Java, injeksi argv/path,
  stack 128+8+16 MiB, lalu `horizon_game::main()`.
- `src/menu.rs` — menu Rust software-framebuffer di NativeActivity:
  Home, versi nightly satu entri, akun, Settings, Download, Files/.hmod,
  kontrol, keyboard layar sendiri, About/remap/logs. Checklist 314 item
  di `../MENU-INVENTORY.md`; item stored-not-applied belum dianggap selesai.
- `src/account.rs` + `src/download.rs` — store akun tersegel, Microsoft/
  Ely.by/offline, download pertama Mojang untuk pemilik Java Edition.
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
  tanpa `.dex/.jar/.class`, dan dengan `EXPECT_FACTS=1` asset facts
  terbundel; mode `unsigned` tanpa apksigner + tanpa entri signature,
  mode `signed` dengan apksigner verify.
- `tools/fetch-mojang-inputs.py` — CI saja: download file 26.4.1 terpin
  dari CDN resmi Mojang ke workspace Actions (SHA-1 diverifikasi
  research-lock), karena repo publik tidak boleh menampung file Mojang
  dalam bentuk apa pun. Job `prepare-facts` membuat facts (tabel
  hitungan, tanpa kode/aset/jar Mojang, cache per pin+versi);
  `build-apk` membundelnya di dalam APK sebagai
  `assets/horizon-facts-26.4.1.zip` supaya first-run pemain hanya
  install -> login -> download otomatis -> game. `assemble-check`
  membuktikan assemble+check di CI dan tidak meng-upload apa pun.
- `tools/make-input-package.py` — hanya jembatan tes title screen di
  mesin koordinator, BUKAN cara final pengguna: kemas facts CI +
  jar/index/159 objek subset milik Ben jadi satu zip `input/`. Zip
  berisi file Mojang: kirim ke Ben privat saja, jangan ke
  repo/release/artifact publik.
- Workflow compile hanya di GitHub Actions Ben: di repo
  `efxd29/build-anything` file-nya di root repo
  `.github/workflows/minecraft-reborn-build.yml`, project ini di subfolder
  `minecraft-reborn-horizon/` branch `main`. Push yang menyentuh subfolder
  itu langsung menjalankan build; `workflow_dispatch` cadangan manual.
- `TESTING.md` — checklist Tahap 2 + daftar tes ulang permanen.

## Folder di HP

Folder eksternal kecil (perintah Ben 2026-12-27),
data download besar di internal app.

- Eksternal user: `/storage/emulated/0/games/com.mojang/` berisi
  `logs/`, `crash-reports/`, `resourcepacks/`, `hmods/`, `input/`,
  `config/`, `controls/`, `backgrounds/`, `mouse/`, `shaderpacks/`,
  `world-downloads/` (app menulis `input/READ-ME.txt` tiap start).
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

Compile+signing build sebelum menu terbukti di Actions; Minecraft-6 terinstall+terbuka di HP Ben sampai layar no-resources (resources kosong). Menu baru belum compile/tes HP. Audio mati secara default
(feature `audio`; cpal Android belum terbukti) sampai build khusus
membuktikannya. Azure app id belum diberikan dan tidak ditulis di repo.
Tidak ada aset Minecraft di folder ini.
