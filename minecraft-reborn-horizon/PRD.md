# PRD: Minecraft (Zalith Reborn + Horizon)

Pemakaian pribadi, tidak dipublikasikan.

## 1. Tujuan
Main **Horizon desktop resmi** (Minecraft ditulis ulang dengan Rust) di Android, dengan menu yang sama persis seperti Zalith Reborn. Lancar, mulus, bisa masuk game.

## 2. Sumber (hanya ini)
- Mesin: repo resmi https://github.com/horizon-rust/horizon (LGPL-3.0). Belum ada target Android resmi, jadi porting dikerjakan sendiri.
- Launcher: Zalith Reborn 1.4.4.0-TOWO (https://appteka.store/app/d4cr285417). Source tidak tersedia; APK hanya dipakai sebagai acuan tampilan dan fitur; app dibangun ulang dari nol.
- **Dilarang** mengambil atau menyalin apa pun dari ZaRust atau port Android buatan orang lain (0%).

## 3. Syarat produk
### Game
- Perilaku, tampilan, dan aset 100% sama dengan Horizon desktop. Yang boleh berubah hanya backend agar jalan di Android.
- Aset dibangun dari Minecraft Java Edition milik Ben. Tidak ada aset pengganti.
- **Nol Java dan Kotlin di seluruh app**, termasuk menu: tanpa JRE, JVM, LWJGL, jar, dex, atau smali.
- Satu-satunya yang berasal dari Java Edition adalah file game milik Ben sebagai bahan aset. File itu tidak pernah dijalankan.
- Kontrol sentuh memakai tombol bawaan Zalith Reborn yang mengirim input keyboard/mouse.

### Launcher
- Semua menu dan fitur Zalith Reborn dibangun ulang tanpa Java/Kotlin, lengkap, dengan tampilan sama persis (dicocokkan per layar lewat screenshot). Hanya dihapus kalau Ben yang menyuruh.
- Memakai NativeActivity bawaan Android (`hasCode="false"`). Keyboard layar tidak didukung bawaan, jadi dibuat sendiri.
- Verifikasi tiap build: APK tidak boleh berisi file .dex, .jar, atau .class.
- **Dibuang (perintah Ben):** Fabric, Forge, NeoForge, Quilt, OptiFine, installer mod loader, pemilih server software/loader, mod .jar, dan pengelola JRE/Java (termasuk argumen JVM). Menu, tombol, dan kodenya tidak dibuat sama sekali.
- Pilihan versi hanya berisi entri nightly Horizon.

### Identitas
- Nama app: **Minecraft**
- Package id: milik Ben (diisi Ben)
- Login Microsoft: Azure app id milik Ben (diberikan terpisah, jangan ditulis di repo)

## 4. Versi dan update
- Utama: nightly terbaru 26.4.1 dan versi seterusnya (misal 27.1).
- 26.3 (nightly terakhirnya) ditambahkan belakangan.
- Daftar versi: **satu entri per versi**. Update mengganti isi entri, bukan menambah entri.
- AI memantau sumber resmi sendiri tiap 10 menit (tidak lewat jadwal GitHub).
- Ada nightly baru: langsung porting, build, tes. Kalau gagal, perbaiki sampai lolos.
- Build lama tetap dipakai sampai yang baru terbukti bisa masuk game.

## 5. Aturan kerja AI
1. **Dilarang menebak.** Setiap perbaikan harus didasari bukti dari log, crash trace, atau kode.
2. **Compile hanya lewat GitHub Actions milik Ben.** Jangan compile di Termux.
3. Jangan compile untuk tiap fix kecil. Kumpulkan perbaikan yang sudah terbukti, cek lokal yang bisa dicek, baru build.
4. Gagal 3 kali di titik yang sama: berhenti mengulang, cari akar masalah, ganti pendekatan, laporkan.
5. Inisiatif sendiri. Jangan diam menunggu kalau masih ada yang bisa dikerjakan.
6. Lapor tiap 30 menit: sedang apa, hasil terakhir, hambatan.
7. Kalau butuh tes di HP Ben, minta sekali dengan jelas (APK + langkah + log yang dikirim).
8. Kalau ada yang mustahil secara teknis, bilang terus terang beserta buktinya. Jangan klaim berhasil tanpa tes.

## 6. Urutan kerja
| Tahap | Selesai kalau |
|---|---|
| 1. Riset dan rencana port | Daftar bagian desktop yang harus diganti untuk Android (window, grafis, input, audio, file) |
| 2. Boot | Horizon 26.4.1 tampil sampai title screen di HP |
| 3. In-game | Bisa buat/masuk world; sentuh, keyboard, suara jalan |
| 4. Bangun ulang menu Reborn | Semua layar cocok dengan aslinya; tombol Play menjalankan Horizon; APK tanpa dex |
| 5. Stabilisasi | Lolos kriteria di bagian 7 |
| 6. Auto-update | Nightly baru masuk ke entri versinya |
| 7. Versi 26.3 | Muncul sebagai entri terpisah dan bisa dimainkan |

Tahap berikutnya tidak dimulai sebelum tahap sebelumnya terbukti.

## 7. Definisi "mulus"
- Buka app, pilih versi, Play, masuk world tanpa crash atau layar hitam.
- Main 30 menit tanpa crash atau force close.
- Tidak ada patah-patah yang mengganggu; FPS rata-rata dan suhu dicatat.
- Keluar dan masuk lagi: world tetap tersimpan.
- Download yang terputus dilanjutkan, tidak membuat layar hitam.
- Server multiplayer bisa dimasuki.

## 8. Stabilitas (bug seminimal mungkin)
- Stabilitas lebih penting daripada cepat rilis.
- Tidak boleh rilis kalau masih ada crash, ANR, layar hitam, atau data world rusak.
- Tiap build dites ulang penuh sesuai bagian 7 dan semua layar menu, bukan cuma bagian yang diubah.
- Tiap bug yang sudah diperbaiki masuk daftar tes ulang supaya tidak muncul lagi.
- Simpan log dan crash trace otomatis, bisa dibagikan dari dalam app.
- World dicadangkan sebelum ganti ke nightly baru.
- Nightly baru yang tidak lolos tes tidak menggantikan build lama. Ben bisa kembali ke build stabil terakhir.
- Bug yang belum selesai dicatat terbuka di daftar bug, jangan disembunyikan.

## 9. Port mod Fabric ke .hmod (setelah game stabil)
- Sumber: mod asli yang dipakai Ben. Target: .hmod memakai mod API Horizon.
- 1:1: fitur, menu, tampilan, config, dan perilaku sama dengan mod asli di Fabric.
- Aset (tekstur, suara, model, teks) disalin utuh dari mod asli. Tidak boleh ada aset buatan AI atau pengganti.
- Mod dibangun ulang dari awal dengan Rust. Yang berubah hanya porting sisi client ke Horizon.
- Server Fabric memakai **mod official asli tanpa modifikasi**. Mod di server tidak boleh diubah.
- .hmod harus berkomunikasi langsung dengan mod Java asli di server: nama channel, format paket, urutan handshake, ID registry, dan versi protokol sama persis. Server tidak boleh bisa membedakan perilakunya dari client Fabric.
- Sinkron 100% lewat mod Horizon Bridge milik Ben. Dites per mod di server asli.
- Jangan ubah server atau Horizon Bridge tanpa izin Ben.
- Kerjakan satu mod per satu. Selesai = dibandingkan berdampingan dengan versi Fabric (daftar fitur) dan lolos tes di server.
- Kalau ada bagian yang tidak bisa 1:1 (mod API Horizon tidak mendukung), berhenti dan laporkan dengan bukti. Jangan diam-diam disederhanakan.
- Menu pengelola .hmod di app diperbolehkan (pengganti menu mod .jar yang dibuang).
- Perlu dari Ben: daftar mod beserta versi dan file-nya, source Horizon Bridge, dan versi server.
