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
- Play download data resmi Mojang 26.4.1 pertama kali (streaming,
  progress), folder `/storage/emulated/0/ZaRust/`.
- Workflow sendiri `.github/workflows/zarust-nightly.yml`,
  artifact saja `ZaRust-nightly-<nomor>.apk`, TIDAK publish,
  server tidak disentuh, workflow ZaRust lama tidak diubah.
- Signing: keystore ZaRust repo + secret
  `ZARUST_KEYSTORE_PASSWORD` kalau ada; tanpa itu artifact
  unsigned test saja, tidak bisa install menimpa ZaRust.
- Jujur belum terbukti: tombol overlay in-game (kontrol sentuh
  ZaRust lama ada di engine lama, engine nightly original punya
  touch upstream sendiri yang di patch 0001 dibuat inert demi
  0% port pihak lain), login akun ZaRust ke engine baru, masuk
  world, katalog/mod lama. Tes HP Ben yang membuktikan.
