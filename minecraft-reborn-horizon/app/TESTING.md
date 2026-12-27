# TESTING — Tahap 2 (title screen di HP)

Target: Galaxy Note 20 SM-N980F, Android 13 (SDK 33), arm64, Exynos 990.
Package id: `com.mojang`. APK selalu bernomor (`Minecraft-<nomor>.apk`)
supaya bisa langsung diinstall tanpa rename.

Belum ada compile sama sekali saat checklist ini ditulis. Setiap item
hanya boleh dicentang dari hasil nyata di HP Ben (screenshot/log), bukan
dari audit kode. Bug yang sudah diperbaiki masuk daftar tes ulang di
bawah dan dites lagi di setiap build berikutnya.

## A. APK dari Actions

- [ ] Workflow `build-apk` hijau: cargo check upstream lolos, build
      release arm64 lolos, packaging + verify lolos.
- [ ] Artifact bernama `Minecraft-<nomor>.apk`, nomor sama dengan
      versionCode; install langsung tanpa rename.
- [ ] Verify script membuktikan: package `com.mojang`, `hasCode=false`,
      tidak ada `.dex/.jar/.class`, NativeActivity + `lib_name=minecraft`,
      simbol `android_main` ada.
- [ ] Install menimpa build sebelumnya tanpa uninstall (keystore sama).
- [ ] Tanpa secret keystore, compile tetap jalan dan menghasilkan
      artifact `Minecraft-<nomor>-unsigned.apk` (bukti compile, belum bisa
      diinstall final); job signing dilewati dengan pesan jelas menyebut
      password belum diisi Ben, tanpa APK debug-key. Signing cukup
      SATU secret MINECRAFT_KEYSTORE_PASSWORD pilihan Ben; keystore
      dibuat sekali di CI terenkripsi asset minecraft-signing-key/
      minecraft.jks.enc, run berikut tidak generate ulang.
- [ ] Dengan 4 secret `MINECRAFT_*` terpasang, job signing menghasilkan
      `Minecraft-<nomor>.apk` signed dari keystore Ben.

## B. Buka pertama tanpa resources

- [ ] App terbuka landscape, tidak force-close.
- [ ] Layar no-resources upstream tampil jelas (bukan hitam, bukan
      crash diam).
- [ ] Folder user terbentuk di `/storage/emulated/0/games/com.mojang/`
      berisi `logs/`, `crash-reports/`, `resourcepacks/`, `hmods/`,
      `input/`; `input/READ-ME.txt` ada dan isinya sesuai path nyata.
- [ ] Log ada dan bisa diambil dari `games/com.mojang/logs/`:
      `shell.log` dan `latest.log`.
- [ ] Kalau all-files access belum diberi: app tetap terbuka (tidak
      crash), folder fallback
      `Android/data/com.mojang/files/games/com.mojang/` terbentuk dengan
      subfolder sama, dan log + READ-ME menyebut alasan fallback-nya.
- [ ] Data besar (resources hasil assemble, saves) ada di storage
      internal app, bukan di folder eksternal; folder eksternal tetap
      kecil.

## C. Resources jalur B (paket input, assemble di HP) — jalur dipilih

Facts dibuat CI dari download resmi Mojang di dalam Actions Ben
(`fetch-mojang-inputs.py`, SHA-1 cocok research-lock; tidak ada file
Mojang di-upload ke repo publik). Koordinator mengemas facts + file Ben
sendiri jadi satu paket zip (`make-input-package.py`, top-level
`input/`): `horizon-facts-26.4.1.zip`, `26.4.1.jar`,
`assets/indexes/36.json`, dan 159 objek subset yang benar-benar
disalin assemble (panorama/fonts/packs/languages, 99.813.372 byte;
sounds menyusul, audio mati Tahap 2). Ben cukup ekstrak paket itu ke
`/storage/emulated/0/games/com.mojang/` (atau folder fallback
`Android/data/com.mojang/files/games/com.mojang/` bila all-files
access belum diberi — `logs/shell.log` menyebut folder yang dipakai),
lalu buka lagi app. APK terinstall yang sudah ada (Minecraft-6) sudah
bisa jalur ini; tidak wajib install APK baru untuk title screen.

- [ ] CI `assemble-check` hijau dengan input persis paket HP
      (check hijau kecuali sounds) sebelum paket dikirim ke Ben.
- [ ] Assemble jalan di HP, progress tercatat di `shell.log`, selesai
      tanpa error; resources hasil ada di storage internal app.
- [ ] Buka app lagi: tidak assemble ulang, langsung loading.
- [ ] Title screen tampil: panorama, logo, tombol — screenshot bukti.
- [ ] Catat waktu dari tap ikon sampai title, FPS title, suhu awal.

## D. Resources jalur A (pre-assembled)

- [ ] `input/resources/horizon-resources.json` terdeteksi, title screen
      tampil tanpa assemble.
- [ ] Resources rusak/kurang: log menyebut persis yang hilang, layar
      no-resources tampil, tidak crash loop.

## E. Sentuh dan lifecycle (jembatan Tahap 2, bukan kontrol sentuh Minecraft)

- [ ] Sentuh tombol title bekerja sebagai klik mouse (jari pertama).
- [ ] Seret jari menggerakkan cursor; lepas jari melepas klik.
- [ ] Jari kedua tidak mengacaukan klik jari pertama.
- [ ] Tombol Home lalu kembali ke app: tidak hitam, surface pulih,
      title tampil lagi.
- [ ] Layar dikunci lalu dibuka saat app di depan: pulih seperti di atas.
- [ ] Putar HP: tetap landscape, tidak crash, ukuran benar.
- [ ] Keluar app (back/tutup) lalu buka lagi: proses baru start bersih.
- [ ] Suspend saat loading (sebelum title): resume melanjutkan, tidak
      macet di layar hitam.

## F. Dicatat, bukan lolos

- Audio mati di build Tahap 2 default (feature `audio` off; cpal Android
  belum terbukti). Diamnya game bukan bug Tahap 2 dan bukan bukti audio
  jalan. Build dengan input `audio=true` dites terpisah.
- Keyboard layar, kontrol sentuh Minecraft, login Microsoft, multiplayer: belum
  ada, bukan kriteria Tahap 2.
- Splitscreen di HP: belum ditangani.

## Daftar tes ulang permanen

Setiap bug yang diperbaiki ditambah ke sini dengan nomor build yang
memperbaikinya, lalu dites ulang di build berikutnya sebelum build itu
dinyatakan beres.

- (belum ada — Tahap 2 belum pernah compile/tes HP)

## G. Akun + download pertama (Jalur C, sesudah menu Jalur B ada)

- [ ] Tanpa Azure app id: state MicrosoftNotConfigured tampil, bukan
      tombol login yang gagal; `config/microsoft-client-id.txt` ada
      berisi instruksi dan tidak tertimpa sesudah Ben mengisi.
- [ ] Login Microsoft device-code: kode tampil, selesai di browser,
      akun+profil muncul; akun tanpa Java Edition ditolak download
      dengan pesan kepemilikan.
- [ ] Download pertama (pemilik): progres file/byte jalan, putus
      jaringan di tengah lalu lanjut tanpa mengunduh ulang yang utuh,
      batal lalu resume, selesai → assemble → title.
- [ ] Ely.by: login benar, password salah ditolak, akun 2FA diminta
      kode; Ely.by tidak bisa memulai download Mojang (pesan import).
- [ ] Offline: nama tidak valid ditolak, nama valid masuk game.
- [ ] Sesudah aset ada: tiga jenis akun Play tanpa download ulang;
      Microsoft join server online-mode, Ely.by/offline server offline.
- [ ] Token tidak ada di log/accounts.json; sign-out menghapus akun.


## H. Menu launcher (Jalur B, inventaris 314 item)

- [ ] App terbuka ke menu Minecraft landscape, bukan langsung no-resources;
      top bar DL/SET, Home kiri, panel Play kanan, kartu akun terlihat.
- [ ] Notice pertama tampil sekali; OK menutup dan tidak muncul lagi.
- [ ] Back di Home keluar; Back di layar lain kembali; Home/lock/resume
      saat menu tidak hitam/crash; putar HP tetap landscape.
- [ ] Version row hanya satu entri 26.4.1 nightly; search, manager shortcut,
      version config, Update Game Version tidak membuat entri kedua.
- [ ] Account: Microsoft tanpa Azure id minta id; device code tampil dan
      cancel bekerja; Ely.by salah/benar/2FA; offline nama valid/tidak valid;
      pilih/hapus akun persisten sesudah restart app.
- [ ] Settings 5 tab bisa scroll, toggle/range/choice/action tersimpan
      sesudah restart; tema/opacity/background berubah; render distance +
      worker threads terbawa saat Play.
- [ ] Download: resource pack + shader search/install; world Install from
      local zip unpack ke saves; progress/cancel/error jaringan jelas.
- [ ] Files/.hmod: root, up, create folder, add dari input, search,
      multi-select/select all/delete, rename/delete, enable/disable .hmod.
- [ ] Controls: create/import/search/default long-press/delete, editor
      drag/select/add button-drawer-joystick-sub, edit field, save/load/
      share/exit unsaved warning.
- [ ] Keyboard layar: semua baris, shift/caps/backspace/space/tab/enter/
      esc/close/confirm, password masking.
- [ ] Custom background/mouse, About, controller remap capture/reset, Logs
      + Share log files menghasilkan file bundle.
- [ ] First-run final dari install bersih: app membuka layar login
      (bukan Home/paket manual); login Microsoft pemilik langsung membuka
      layar download otomatis (fase/file/byte/% bergerak, cancel lalu
      Resume melanjutkan file utuh); selesai langsung assemble + masuk
      game tanpa tekan Launch Game lagi. Restart di tengah download:
      buka app langsung resume. Ely.by/offline saja: diarahkan tambah
      Microsoft pemilik/import sendiri, tidak download file Mojang.
      Facts terbaca dari asset APK (log `bundled Horizon facts
      extracted`), bukan dari `input/`.
- [ ] Screenshot tiap layar dibandingkan inventaris; catat beda layout,
      teks kepotong, tombol tidak bisa disentuh, scroll melawan tap.

## I. Terbukti di HP + tes ulang dead-end first-run (2026-12-28)

Terbukti dari screenshot Ben (Minecraft-10, Note 20, 01:18 WITA):
- [x] Menu terbuka landscape, layar Account tampil, tombol Microsoft/
      Offline Account + Return terlihat.
- [x] Akun offline dibuat + terpilih ("SSSN", highlight hijau, Delete).
- [ ] Download Mojang / assemble / title screen: BELUM terbukti.

Tes ulang build berikutnya (bug screenshot 2026-12-28):
- [ ] Offline terpilih + resources kosong: panel permanen tampil
      (Add Microsoft Account / Import Own Files / Check Imported
      Files + path persis), tidak ada teks "LOGIN TO DOWNLOAD..."
      basi, menutup dialog tidak menghilangkan langkah berikutnya.
- [ ] Judul MINECRAFT + versi tidak bertumpuk; tombol atas terbaca
      Download/Settings; latar bukan checkerboard.
- [ ] Import file sendiri lengkap ke path yang ditampilkan, tap Check
      Imported Files: assemble jalan, masuk game sebagai akun offline
      terpilih. Copy saat app tertutup lalu buka app: langsung
      assemble + masuk game. Copy belum lengkap: pesan menyebut persis
      yang kurang.
- [ ] Tambah Microsoft pemilik saat offline terpilih: download
      otomatis jalan, sesudah selesai main sebagai akun offline itu,
      tanpa download ulang pada Play berikutnya.
