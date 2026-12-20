# Horizon PC → Android (port full-original, pribadi)

Proyek port **Horizon Launcher PC official** ke Android untuk pemakaian pribadi Ben.
Tidak untuk distribusi publik.

## Aturan keras

1. Menu, tampilan, dan gameplay **tidak berubah** dari versi PC official.
2. Yang ditambah hanya mesin/backend Android yang **ditulis sendiri dari awal**
   (backend GPUI Android + adapter file/input/keychain/storage).
3. **Tidak** memakai Starling atau launcher Horizon port Android lain.
4. **Tidak** memakai crate `horizon-android` atau modul `android/` dari fork
   GoyDevv/Horizon-Android sebagai mesin. Bagian itu wajib dikecualikan /
   ditulis ulang sendiri.
5. Basis kode = bagian official upstream Horizon (lihat
   [docs/00-official-vs-fork.md](docs/00-official-vs-fork.md)).

## Status

Tahap 1 (audit + rencana) selesai 20 Des 2026. Belum ada kode port yang
terverifikasi jalan di HP. Milestone pertama: proof-of-concept jendela GPUI
asli launcher kebuka di Android dan menerima sentuh.

## Dokumen

- [docs/00-official-vs-fork.md](docs/00-official-vs-fork.md) — mana kode official, mana tambahan fork di snapshot.
- [docs/01-audit-launcher.md](docs/01-audit-launcher.md) — penghalang target `aarch64-linux-android` di launcher + rencana adapter.
- [docs/02-backend-gpui.md](docs/02-backend-gpui.md) — permukaan trait GPUI yang harus diimplementasikan untuk Android.
- [docs/03-audit-client.md](docs/03-audit-client.md) — kesiapan client game (winit/wgpu) tanpa mesin fork.
- [docs/04-rencana-milestone.md](docs/04-rencana-milestone.md) — rencana bertahap + estimasi jujur.
- [docs/05-matriks-paritas.md](docs/05-matriks-paritas.md) — matriks paritas fitur: semua menu/fitur PC wajib berfungsi full, acuan penerimaan tiap milestone.

## Struktur

```
crates/gpui-android/   backend GPUI Android (tulisan sendiri, scaffold)
android/               shell APK (NativeActivity), scaffold
docs/                  audit & rencana
```

Build penuh lewat GitHub Actions repo Ben `efxd29/build-anything`
(jalur utama Ben), bukan build lokal berat.
