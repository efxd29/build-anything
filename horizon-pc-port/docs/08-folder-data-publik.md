# Folder data publik `/storage/emulated/0/Horizon/`

Keputusan Ben (20 Des 2026, sesudah tes M1 kedua): folder data **jangan**
di `Android/data/` — di Android sekarang folder itu susah ditembus file
manager. Taruh di `/storage/emulated/0/` seperti folder ZaRust-nya
(`/storage/emulated/0/ZaRust/.minecraft/versions/26.3-rust/` berisi
assets, config, controls, horizon-mods, horizon-native-mods,
resourcepacks, saves, shaderpacks, logs), supaya mod, resource pack,
log, world, dll gampang diakses dari file manager.

## Struktur final

Nama akarnya `Horizon` — itu nama game home official-nya sendiri
(`~/.local/share/horizon` di Linux), jadi isinya persis struktur
official PC, hanya lokasinya yang dipindah ke penyimpanan publik.
Bukan `.minecraft` dan bukan meniru nama ZaRust, karena isinya bukan
folder Minecraft Java melainkan home Horizon official.

```
/storage/emulated/0/Horizon/     <- HORIZON_HOME (game home official)
  saves/            world
  mods/             mod
  resourcepacks/    resource pack
  shaderpacks/      shader pack
  screenshots/
  config/
  instances/        instance buatan launcher (instances/<slug>/)
  logs/             log game + horizon-launcher.log (crash log port ini)
  crash-reports/
  options.txt       (dibuat game/launcher)
  launcher/         <- HORIZON_LAUNCHER_HOME (data_dir official PC)
    versions/       build Horizon terinstal
    minecraft/      salinan Minecraft hasil prepare/download
    trash/          yang "dihapus" launcher pindah ke sini
    settings.json
    accounts.json
```

Seam-nya env override official yang memang disediakan launcher
(`HORIZON_HOME`, `HORIZON_LAUNCHER_HOME` di `basis/launcher/src/backend.rs`),
jadi UI/kode official tidak diubah sama sekali. `HOME` diarahkan ke akar
yang sama; cache/config XDG tetap di folder privat aplikasi (tidak perlu
diakses Ben, dan tidak mengotori folder publik dengan `.cache`/`.config`).
Semua subfolder di atas dibuat di awal agar Ben langsung melihat tempat
menaruh file dari file manager.

Crash log port ini sekarang di
`/storage/emulated/0/Horizon/logs/horizon-launcher.log` — tinggal buka
dari file manager untuk dikirim, tidak perlu menembus `Android/data` lagi.

## Izin: yang Ben lihat di HP

Menulis bebas di `/storage/emulated/0/` pada Android modern (API 30+)
butuh **All files access** (`MANAGE_EXTERNAL_STORAGE`). Izin ini tidak
punya dialog runtime; hanya bisa diberikan lewat layar Settings khusus.
Alurnya dari sisi Ben:

1. **Run pertama** (izin belum ada): aplikasi membuka layar Settings
   "All files access" khusus Horizon Launcher. Ben menyalakan
   toggle-nya, lalu kembali (Back) ke aplikasi. Aplikasi menunggu
   selama Ben di layar itu (maks ~90 detik), mendeteksi izinnya, lalu
   lanjut membuka launcher dengan folder publik. Tidak perlu restart.
2. **Run berikutnya**: izin sudah ada, folder publik langsung dipakai,
   tidak ada layar izin lagi.
3. **Bila izin ditolak** (kembali tanpa menyalakan toggle): aplikasi
   **tetap jalan penuh** untuk run itu dengan struktur folder yang sama
   di folder privat aplikasi, dan alasan fallback-nya tercatat jelas di
   log. Tidak stuck, tidak crash. Run berikutnya mencoba meminta lagi.
4. API di bawah 30: dialog izin penyimpanan runtime biasa
   (`WRITE_EXTERNAL_STORAGE`), sisanya sama.

Keputusan akhir selalu dari **uji tulis nyata** (buat folder + tulis/
hapus file probe), bukan sekadar status izin tercatat — izin granted di
beberapa OEM belum tentu berarti folder benar-benar bisa ditulis.

Deklarasi manifest di `crates/launcher-android/Cargo.toml`:
`MANAGE_EXTERNAL_STORAGE`, plus `WRITE_EXTERNAL_STORAGE`
(maxSdk 29) dan `READ_EXTERNAL_STORAGE` (maxSdk 32) untuk API lama.
Permintaan izinnya via JNI di `crates/gpui-android/src/jni_bridge.rs`
(`request_all_files_access`, `is_external_storage_manager`,
`request_legacy_storage_permission`, `has_window_focus`), logika
pemilihan akarnya di `crates/launcher-android/src/public_data.rs`.

## Catatan

- Data yang sudah terlanjur ada di folder privat dari run sebelumnya
  **tidak dimigrasi otomatis** — sejauh ini isinya baru log/setting awal
  M1, belum ada world/mod. Bila nanti sudah ada data berharga di
  fallback, migrasi perlu dipikirkan terpisah.
- `MANAGE_EXTERNAL_STORAGE` adalah izin sensitif di Play Store, tetapi
  port ini khusus pribadi Ben dan tidak didistribusikan publik, jadi
  tidak ada persoalan policy di sini.
