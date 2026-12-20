# Tes M1 pertama di HP Ben (20 Des 2026 18.40 WITA) + perbaikan

APK yang dites: build release+strip 17 MB, GitHub Actions run
50613179836. Video layar Ben (1080x2400, 9,8 detik) menunjukkan:

1. Aplikasi dibuka; splash sistem Android tampil dengan ikon Android
   hijau bawaan (bukan ikon Horizon).
2. Layar hitam ±5,5 detik (frame video detik ±2,5–8,0 nyaris hitam).
3. Splash "HORIZON" official tampil ±1 detik, raksasa dan terpotong
   kiri-kanan, dalam mode **portrait**.
4. Force close: kembali ke home screen.

Protes Ben: "force close sama masa portrait".

## Diagnosis

### Portrait + wordmark terpotong — terbukti dari kode, bukan density salah

- Metadata cargo-apk tidak mengunci orientasi, jadi activity mengikuti
  orientasi HP (portrait).
- Wordmark splash official: `theme::WORDMARK.px * 0.5` = 110 piksel
  logis (`basis/launcher/src/main.rs`, opening). Tujuh huruf pada
  ukuran itu lebarnya ±770 piksel logis.
- Density HP Ben benar: tinggi huruf di video ±225 piksel fisik
  ≈ 110 × 0,7 (cap height) × scale 2,75 (≈440 dpi). Lebar logis
  portrait hanya 1080/2,75 ≈ 393 — wordmark memang tidak muat.
  Di landscape lebar logis ±873 (scale dp murni) dan wordmark muat.
- Tambahan: scale dp murni di landscape 2400x1080 memberi tinggi logis
  hanya ±393, jauh di bawah jendela minimum PC 960x600. Layout PC akan
  sesak/terpotong vertikal walau orientasinya benar.

Perbaikan:
- `crates/launcher-android/Cargo.toml`: `orientation =
  "sensorLandscape"` pada activity.
- `crates/gpui-android/src/state.rs` (`refresh_config`): scale factor
  dibatasi agar tinggi logis landscape tidak di bawah 600 (minimum PC).
  Untuk HP Ben: scale 1080/600 = 1,8, ukuran logis 1333x600 — proporsi
  seperti jendela PC. Density/surface/scale/logis kini dicatat ke log.
- `event_loop.rs`: urutan InitWindow diperbaiki (ukuran surface dulu,
  baru density) dan WindowResized menghitung ulang scale.

### Force close sesudah splash — penyebab pasti belum terbukti, kini tercatat

Audit kode tidak menemukan satu penyebab yang bisa dibuktikan tanpa
log perangkat, dan memang tidak ada log sama sekali: backend belum
memasang logger (`log::` jadi no-op) dan panic Rust hanya masuk logcat
yang tidak bisa diambil Ben tanpa ADB.

Kandidat terkuat dari urutan kejadian (crash ±1 detik sesudah splash
tampil, saat reveal menuju Home): panic saat render Home pertama
(sky/art/consent/owner screen), panic di tugas foreground/drain pesan
latar (releases, keychain/owner, telemetry), atau panic input.
Keychain sendiri aman (fallback MemoryStore di Android).

Perbaikan agar iterasi berikutnya tidak buta:
- `crates/gpui-android/src/crash_log.rs` (baru): logger file +
  panic hook (pesan, lokasi file:baris, thread, backtrace) menulis ke
  `Android/data/dev.playhorizon.launcher.personal/files/horizon-launcher.log`
  — bisa dibuka Ben dari file manager tanpa ADB. Log dirotasi pada
  512 KiB.
- `crates/launcher-android/src/lib.rs`: memasang crash log di awal
  `android_main` + milestone tahap.
- `event_loop.rs`: milestone (InitWindow, renderer siap, launching,
  frame pertama) dan `catch_unwind` di launching/frame/tugas
  foreground/input. Panic tercatat; panic beruntun ≥3 berhenti rapi
  lewat finish activity, bukan force close misterius.

### Layar hitam ±5,5 detik — inisialisasi berat sebelum frame pertama

Semua ini berjalan di thread `android_main` sebelum frame pertama
dipresentasikan, dan splash official adalah bagian dari frame pertama
yang sama dengan Home (render membangun seluruh UI di belakang
opening), jadi tidak ada yang tampil sampai semuanya selesai:

- `CosmicTextSystem::new` memindai font sistem (`/system/fonts`).
- Pembuatan adapter/device wgpu + surface (`attach_surface`).
- `Launcher::new` official: settings/accounts/collection, spawn
  thread keychain/releases/telemetry, dll.
- Render pertama: bake sprite sky, decode art, layout seluruh Home.

Perbaikan tahap ini: milestone berpenanda waktu di log untuk mengukur
tahap mana yang memakan waktu di HP Ben (font sistem, renderer,
launching, frame pertama). Ikon splash sistem kini ikon Horizon
(lihat bawah), jadi masa tunggu tidak lagi menampilkan robot hijau.
Optimasi lanjutan (mis. frame pembuka lebih awal) menunggu angka log.

### Ikon aplikasi

APK belum punya ikon (`icon` tidak diset di metadata), jadi Android
memakai ikon hijau bawaan — terlihat di splash sistem dan drawer.

Perbaikan: ikon Horizon official
`basis/packaging/icons/hicolor/512x512/apps/horizon.png` di-resize ke
mipmap standar di `crates/launcher-android/res/mipmap-*/ic_launcher.png`
(48/72/96/144/192), metadata `res = "res"` +
`icon = "@mipmap/ic_launcher"`.

## Yang harus dites Ben pada build berikutnya

1. Aplikasi membuka langsung landscape, splash HORIZON utuh tidak
   terpotong, lalu Home tampil proporsi seperti PC.
2. Bila masih force close: buka file manager →
   `Android/data/dev.playhorizon.launcher.personal/files/horizon-launcher.log`,
   kirim isinya. Baris `PANIC` + milestone terakhir menunjukkan
   penyebab persisnya.
3. Lama layar hitam sebelum splash, dan apakah sentuh/scroll jalan.
