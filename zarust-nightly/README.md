# ZaRust Nightly

Order Ben 2026-12-31: ZaRust dimodif, engine diganti porting sendiri
Horizon desktop nightly paling baru terverifikasi
`fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6` (nightly 2026-12-29,
Minecraft 26.4.1, protocol 779), 100% original upstream + patch
Android terdaftar `app/patches/0001-0005`, tanpa Horizon Android,
tanpa portingan orang lain.

- Launcher ZaRust tetap: host APK ZaRust terpublish dipakai apa
  adanya (menu/UI/controls launcher tidak diubah), cuma engine
  `.so` di `lib_name` manifest diganti + facts 26.4.1 ditanam.
- Versi lama dibersihin total: plant script menghapus asset/facts
  versi lama, menulis ulang string versi lama ke 26.4.1 di
  smali/res, dan GAGAL keras kalau sisa versi lama masih ada di
  nama file, teks tree, nama entry APK, atau string dex.
- Play pertama download data resmi Mojang 26.4.1 (streaming,
  resumable: file lengkap + `.part` parsial dari download yang
  terputus dipakai lagi, tidak ulang dari nol), folder
  `/storage/emulated/0/ZaRust/`. UI download karangan DILARANG
  (Ben 2027-01-01, layar download font pixel sisa project lain
  dibuang total): selama download yang tampil tema game original
  ZaRust (background loading Mojang, fullscreen immersive, notch
  kepakai), sesudahnya loading screen Mojang original engine.
  GAP jujur: tidak ada mekanisme original ZaRust/Horizon untuk
  progress bar/logo selama download data engine yang diganti, jadi
  tidak dikarang pengganti; progress cuma tercatat di log.
- Campuran project lain dibuang total dan dijaga guard: workflow
  audit + verify APK gagal keras kalau string/UI campuran
  (nama project lain, layar download karangan, file progress,
  log shell) muncul lagi di payload atau APK.
- Workflow sendiri `.github/workflows/zarust-nightly.yml`,
  artifact saja `ZaRust-nightly-<nomor>.apk`, TIDAK publish,
  server tidak disentuh, workflow ZaRust lama tidak diubah.
- Signing: WAJIB pakai key ZaRust asli yang sudah ada
  (`scrcpy-remote-mod/zarust/zarust.jks.b64` di branch `zarust`,
  alias `zarust`, cert SHA-256 `BE:D0:9B:5F…7B:60:A8`), diambil
  sparse-checkout dari branch itu karena workflow ini jalan di
  `main`. Key TIDAK pernah diregenerasi. Password dari secret
  `ZARUST_KEYSTORE_PASSWORD` kalau ada; kalau tidak, diekstrak
  runtime dari patch build ZaRust yang sudah ada di branch
  `zarust` ke file temp privat (tidak dicetak, tidak ditulis di
  project ini). Tidak ada unsigned fallback: signing gagal =
  build gagal, artifact tidak terbit.
- Jujur belum terbukti: tombol overlay in-game (kontrol sentuh
  ZaRust lama ada di engine lama, engine nightly original punya
  touch upstream sendiri yang di patch 0001 dibuat inert demi
  0% port pihak lain), login akun ZaRust ke engine baru, masuk
  world, katalog/mod lama. Tes HP Ben yang membuktikan.
