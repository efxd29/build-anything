# Zalith Reborn Horizon

Project BARU terpisah total dari workflow Minecraft lama (order Ben
2026-12-30, ulangi buruan, jangan campur).

- Host: Zalith Reborn 1.4.4.0-TOWO ASLI dari
  <https://appteka.store/apps/d4cr285417/download> (sha256 ter-pin
  `29d9a74e…48f8e`). Package `com.movtery.zalithlauncher`, label/icon/
  menu/authorities original — menggantikan Zalith Reborn terpasang,
  BUKAN meng-update aplikasi Minecraft `com.mojang` lama.
- Java dibuang total: `assets/components/**` (JRE/LWJGL/caciocavallo),
  lib renderer/pojavexec/non-arm64 di-strip. Menu dex tetap.
- Play: `LauncherActivity.event(LaunchGameEvent)` dipotong ke
  `android.app.NativeActivity` (`:game`, `lib_name=minecraft`) yang
  menjalankan Horizon desktop nightly `fbf1ec3` (2026-12-29,
  Minecraft 26.4.1, protocol 779) hasil porting sendiri
  (`app/patches/0001-0004`, tanpa portingan orang lain/Starling/
  Horizon Android).
- Folder engine: `/storage/emulated/0/games/com.movtery.zalithlauncher`.
- versionCode `142420 + nomor build` (di atas asli 142420),
  versionName `1.4.4.0-TOWO`, artifact `ZalithReborn-<nomor>.apk`.
- Signing: keystore project ini sendiri
  (tag `zalith-reborn-signing-key`, alias `zalithreborn`), password
  dari secret `ZALITH_REBORN_KEYSTORE_PASSWORD` (fallback secret
  lama kalau belum dibuat). Key bukan key developer asli, jadi
  install pertama menimpa Reborn stok ditolak Android — uninstall
  Reborn stok sekali dulu (data aplikasinya ikut hilang), sesudah
  itu update normal.
- Workflow sendiri: `.github/workflows/zalith-reborn-horizon.yml`
  (prepare-facts -> build-engine -> plant-reborn). Artifact saja,
  tidak publish, server tidak disentuh.

Play langsung Horizon: menu/account/download shell lama dihapus
total dari `.so` (2026-12-31), halaman splash Agree/install
di-bypass langsung ke menu Reborn. Resources yang sudah ada di HP
dipakai lagi; tanpa resources di HP, Horizon menampilkan layar
no-resources-nya sendiri. Menu dan engine belum berbagi folder;
Play->game belum terbukti sampai tes HP Ben.

## 2026-12-31 Ben orders (this payload)

- Version name is just `26.4.1` (old `Horizon 26.4.1` folder migrates);
  side/home text shows the installed nightly `nightly-2026-12-29-fbf1ec3`.
- Download tabs unchanged (Mod/Modpack/ResourcePack/World/ShaderPack):
  Search Platform default is Horizon (official horizon-mods registry,
  same catalogue as the official Horizon launcher), Modrinth stays,
  CurseForge removed. Kinds land in their original tabs; installs go
  to the engine folders (`hmods/`, `resourcepacks/`, `shaderpacks/`,
  `world-downloads/`) with SHA-256 verified.
- Java version list entry (Install new version) and Execute .jar file
  menu item removed (visibility=gone, original layouts/menus kept).
