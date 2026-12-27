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

## C. Resources jalur B (facts + file Ben, assemble di HP)

Isi `input/` sesuai READ-ME: `horizon-facts-26.4.1.zip`,
`26.4.1.jar`, `assets/indexes/26.json`, `assets/objects/...`.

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
