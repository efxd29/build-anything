# Rencana bertahap + milestone yang bisa dites Ben

Estimasi = kasar, untuk satu jalur kerja agent + build GitHub Actions +
tes di HP Ben. Bukan janji tanggal. Tiap milestone menghasilkan APK yang
Ben pasang dan nilai sendiri; lanjut hanya kalau milestone sebelumnya
benar-benar jalan di HP-nya.

## M0 — Basis official bersih (fondasi, belum ada APK)
- Ambil tree upstream official (atau bersihkan snapshot dari semua bagian
  fork sesuai docs/00), verifikasi launcher desktop tetap build dari basis itu.
- Siapkan repo kerja + workflow GitHub Actions (NDK, target
  aarch64-linux-android, APK debug) di jalur `efxd29/build-anything`.
- Estimasi: 1–3 hari kerja. Risiko: akses tree upstream.

## M1 — PoC GPUI Android ⭐ milestone pertama
- Crate `gpui-android` minimal: NativeActivity, satu window fullscreen,
  `WgpuRenderer` + cosmic-text dari gpui-fast-wgpu, sentuh→klik/scroll,
  resize/rotate, pause/resume.
- Isi jendela = UI launcher official apa adanya (halaman Home tampil,
  tombol bisa diklik, scroll jalan), data dummy/lokal dulu.
- Tes Ben: APK kebuka, tampilan persis PC, sentuh responsif, tidak crash
  saat home/rotate.
- Estimasi: 1–3 minggu. Ini penentu realistis/tidaknya seluruh proyek.

## M2 — Launcher berfungsi tanpa game
- Adapter: folder data, keychain Keystore, clipboard, open_url, locale,
  trash privat, file picker SAF.
- Login Microsoft device-code asli, daftar versi/nightly, download artefak
  + verifikasi tanda tangan, halaman Mods/Servers/Worlds membaca data lokal.
- Tes Ben: login akunnya, unduh nightly, jelajahi semua halaman.
- Estimasi: 2–4 minggu sesudah M1.

## M3 — Prepare (keputusan besar)
- Jalur awal: hasil prepare dari PC/VPS disalin ke HP, launcher mengenalinya.
- Audit opsi prepare on-device (exporter Rust murni vs bundel Java ARM64)
  sebelum menjanjikan apa pun.
- Estimasi jalur salin: beberapa hari. On-device: belum bisa diestimasi
  jujur sebelum audit exporter.

## M4 — Game official masuk APK yang sama
- Entry Android client sendiri, surface lifecycle, audio, storage,
  token in-process dari launcher; Play meluncurkan game tanpa proses anak.
- Input: keyboard/mouse/gamepad dulu; lapisan sentuh menyusul M5.
- Tes Ben: dari launcher klik Play → title screen official → masuk world.
- Estimasi: 3–6 minggu. Risiko: performa GPU HP, audio cpal Android.

## M5 — Lapisan sentuh + IME
- Kontrol virtual tulisan sendiri sesuai aturan Ben (digital 8-arah gaya
  Zalith, editor layout), soft keyboard untuk chat/sign/search.
- Estimasi: 3–6 minggu. Ini bagian yang paling terasa di gameplay;
  gameplay/menu di bawahnya tidak berubah.

## M6 — Mod & poles
- Content mod `.hmod`, resource/shader pack dari halaman Mods official;
  native mod dari artefak ARM64 hasil build GitHub/PC (bukan compile di HP).
- Server list, join server, LAN; poles performa/baterai.
- Estimasi: 2–4 minggu.

## Total kasar

Sampai bisa main dari launcher official di HP (M4): ±2–4 bulan kerja
paruh waktu yang konsisten. Sampai nyaman disentuh (M5–M6): tambah
±1–2 bulan. Angka ini bisa meleset jauh kalau M1 menemukan masalah
performa GPUI/wgpu di HP Ben — makanya M1 duluan sebelum komitmen besar.

## Blocker terbesar (urut)

1. Backend GPUI Android belum ada — harus ditulis; performa/rasa sentuh
   belum terbukti (M1).
2. Prepare butuh Java 25 desktop — on-device belum ada jalur terverifikasi (M3).
3. Model proses desktop → satu APK in-process launcher+game (M4).
4. Basis official bersih vs kontaminasi fork di snapshot (M0).
5. Native mod compile di HP tidak realistis → artefak ARM64 dari luar (M6).
