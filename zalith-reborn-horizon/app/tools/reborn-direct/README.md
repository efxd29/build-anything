# reborn-direct — tanam engine Horizon ke APK Reborn

Order Ben 2026-12-30: Horizon desktop nightly terbaru
`fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6` (nightly-source/2026-12-29,
Minecraft 26.4.1, protocol 779), hasil porting kita sendiri
(`libminecraft.so` dari job `build-apk`), ditanam langsung ke APK
Zalith Reborn 1.4.4.0-TOWO dari
<https://appteka.store/apps/d4cr285417/download>. Menu Reborn
dipertahankan, Play masuk engine, Java/Pojav/JRE/LWJGL dibuang,
package/label/icon/menu Reborn ASLI dipertahankan
(`com.movtery.zalithlauncher` / Zalith Reborn, menggantikan Reborn
terpasang, bukan update aplikasi Minecraft `com.mojang` lama),
folder engine `/storage/emulated/0/games/com.movtery.zalithlauncher`. Tidak dipublish (artifact
Actions saja), server tidak disentuh.

## Script

- `fetch-reborn.py` — fetch halaman download Appteka, parse link
  `.apk` bertanda tangan (kedaluwarsa, tidak pernah di-hardcode),
  download, gagal keras kalau sha256 bukan file hasil audit
  `29d9a74e…48f8e` (330.065.344 byte).
- `patch-reborn.py` — patch pohon hasil `apktool d`: manifest
  (package/label/icon/authorities ASLI Reborn, NativeActivity
  `:game` + `lib_name=minecraft`, configChanges 0xdf0,
  versionCode 142420+nomor build, versionName `1.4.4.0-TOWO`),
  resources/branding tidak disentuh, smali Tier 1
  (`LauncherActivity.event(LaunchGameEvent)` → `startActivity`
  NativeActivity langsung), `SplashActivity.initItems` daftar
  kosong, strip `assets/components/**` + lib renderer/pojavexec/
  non-arm64, tanam `lib/arm64-v8a/libminecraft.so` +
  `assets/horizon-facts-26.4.1.zip`. Idempotent; gagal keras kalau
  pola smali/manifest hasil audit tidak ketemu persis.
- `verify-reborn.py` — verifikasi APK final: package/label dari
  badging aapt2, NativeActivity + `lib_name` dari xmltree, tidak ada
  `assets/components`/JRE/LWJGL/pojavexec/renderer/non-arm64, `.so`
  dan facts ada, ukuran + sha256 dicetak.

Job CI-nya `reborn-direct` di
`.github/workflows/minecraft-reborn-build.yml`: `needs: build-apk`
(ambil `.so` + facts dari artifact unsigned), JDK 17, apktool
2.12.1 ter-pin, decode → patch → rebuild → zipalign → sign dengan
mekanisme yang sama persis seperti job `sign-apk` (satu secret
`MINECRAFT_KEYSTORE_PASSWORD`, keystore terenkripsi di release asset
`minecraft-signing-key/minecraft.jks.enc`, tidak bikin key baru) →
verify → artifact `Minecraft-Reborn-<nomor>.apk` saja. Bukan
release, bukan publish.

## Keputusan yang diambil (plain)

- **Package/label/icon ASLI Reborn** (`com.movtery.zalithlauncher`,
  Zalith Reborn, icon mipmap bawaan APK, authorities asli) — order
  Ben 2026-12-30 sesudah -16 ternyata meng-update aplikasi Minecraft
  `com.mojang` lama. versionCode dinaikkan di atas asli 142420
  supaya Android menerimanya sebagai update Reborn. **Signing key
  tetap key kita, bukan key developer asli**, jadi install pertama
  menimpa Reborn stok akan ditolak Android (signature beda): Reborn
  stok harus di-uninstall dulu sekali, sesudah itu update berikutnya
  normal. Data aplikasi Reborn lama ikut hilang saat uninstall itu.
- **Icon**: icon asli Reborn dari APK-nya, tidak diganti.
- **Lib yang disisakan** (arm64): `libbytehook.so`,
  `libc++_shared.so`, `libzstd-jni*.so`, `libjnidispatch.so` —
  audit tidak bisa membuktikan menu tidak memuatnya saat boot
  (ByteHook.init terjangkau dari dex). Sisanya dibuang.
- **Menu dan engine belum berbagi folder**: engine memakai
  `/storage/emulated/0/games/com.movtery.zalithlauncher`; home menu Reborn tetap di
  folder app-nya sendiri (`getLauncherHome` tidak dipatch).
- **`.so` masih membawa menu shell kita sendiri** (home, akun
  Microsoft/Ely.by/offline, settings, download Mojang otomatis
  sesudah login pemilik) sebelum masuk game. Jadi Play di menu
  Reborn → menu shell → game, belum Play langsung title screen.
  Mengubah shell itu pekerjaan terpisah, bukan payload ini.
- **StringFog/branding**: tidak disentuh sama sekali; semua teks
  Zalith Reborn asli tetap seperti APK stok.
- Keluar dari game mematikan proses `:game` saja (shell memang
  `process::exit`); proses menu `:launcher` tetap hidup, Play bisa
  ditekan lagi masuk proses `:game` baru.

## Belum terbukti (wajib tes HP, jangan diklaim beres)

1. Baseline apktool decode→rebuild APK ini sendiri belum pernah
   terbukti install/jalan (nama res teracak, multidex 3, StringFog,
   resource shrinking). Build pertama bisa gagal di rebuild atau
   crash saat boot; itu risiko nomor satu payload ini.
2. Splash dengan daftar install kosong: apakah adapter 0-item
   lanjut ke menu atau macet di splash.
3. `Renderers.init`/`PluginLoader` di `BaseActivity.onResume`
   tanpa lib renderer.
4. Login Microsoft menu (package asli, jadi ikatannya sama seperti stok); token menu tidak
   diteruskan ke engine (memang tidak ada jalurnya di APK ini).
5. Play → NativeActivity → shell menu → login → download → game
   di Note 20 Ben, termasuk grant MANAGE_EXTERNAL_STORAGE manual
   untuk folder `games/com.movtery.zalithlauncher`.
