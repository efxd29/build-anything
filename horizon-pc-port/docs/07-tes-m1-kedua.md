# Tes M1 kedua Ben — 20 Des 2026 19.15 WITA

APK: release run #16 (`horizon-launcher-m1.apk`, 17 MB), sesudah perbaikan
tes pertama (landscape, skala, crash log, ikon).

## Hasil di HP Ben (video)

- Ikon Horizon tampil, tapi kecil di tengah dengan background putih.
- Aplikasi kebuka landscape, splash HORIZON utuh di tengah.
- **Stuck di splash** — tidak masuk Home, tidak force close.

## Diagnosis

### Ikon putih
Ikon official (`basis/packaging/icons/hicolor/512x512/apps/horizon.png`)
adalah rounded-square dengan sudut transparan. Sebagai ikon legacy biasa,
launcher Android menaruhnya di atas background putih dan mengecilkannya.
Perbaikan: adaptive icon sejati —
`res/mipmap-anydpi-v26/ic_launcher.xml` dengan background warna latar
official `#16181F` (full-bleed) dan foreground artwork official diskala
72/108 (huruf H di safe zone), foreground PNG per densitas 108dp.
Ikon legacy mipmap juga dibuat full-bleed (sudut diisi warna latar
official, tanpa transparansi/putih). Validasi `aapt2 compile --dir res`
lulus, 12 resource terkompilasi.

### Stuck di splash
Splash official maju lewat `opening_phase`: tiap render memanggil
`window.request_animation_frame()` sampai reveal selesai (hold 1,4 dtk,
maks 2,5 dtk, reveal 0,8 dtk) — tidak menunggu jaringan/timer eksternal.
Jadi stuck berarti frame berhenti atau frame panic berulang.

Celah terbukti dari kode di `guard()` (catch_unwind yang ditambahkan
sesudah tes pertama): hitungan panic beruntun bersifat global dan
direset keberhasilan callback mana pun. Urutan loop tiap iterasi adalah
drain foreground (sukses → reset) lalu frame. Frame yang panic setiap
kali tidak akan pernah mencapai ambang 3, jadi aplikasi tidak mati dan
tidak maju — menggantung di splash selamanya. Ini konsisten dengan
gejala: tes pertama force close (panic yang sama, belum ada guard),
tes kedua stuck (panic tertelan berulang).

Perbaikan: hitungan panic per nama callback; reset hanya oleh
keberhasilan callback yang sama. Frame panic 3x beruntun → berhenti
rapi via finish activity dengan log lengkap. Ditambah milestone
frame ke-60/180/600 di log untuk membedakan render-jalan-tapi-splash-
tidak-maju vs frame berhenti total.

Penyebab panic aslinya sendiri masih belum terbukti — itu ada di
`Android/data/dev.playhorizon.launcher.personal/files/horizon-launcher.log`
di HP Ben (baris PANIC). Minta file itu bila build berikutnya masih
gagal masuk Home; sekarang aplikasi akan keluar rapi sesudah 3 panic
frame, bukan menggantung.

## Verifikasi lokal
`cargo check --target aarch64-linux-android`: lulus exit 0
(60 warning dead-code lama). `aapt2 compile --dir res`: lulus.
