# Matriks paritas fitur — acuan penerimaan port

Syarat akhir Ben (20 Des 2026): **semua menu dan fitur berfungsi full seperti
di PC, bukan sekadar tampilan mirip.** Fitur khas desktop dicari padanan
Android-nya yang hasil akhirnya sama. Tidak ada fitur yang diam-diam dibuang:
setiap baris di bawah wajib sampai status "terverifikasi di HP Ben" sebelum
proyek dinyatakan selesai.

Inventaris dari README + source launcher official (snapshot basis
nightly-2026-11-01) dan menu yang terlihat di launcher 0.2.111 di VPS Ben
(Wardrobe/Shop ada di versi lebih baru dari snapshot — wajib diverifikasi
ulang saat basis official diperbarui, tidak boleh hilang).

Kategori jalur:
- **A — jalan apa adanya**: logika Rust portabel, UI GPUI sama.
- **B — adapter Android**: fitur sama, ujung platform diganti padanan Android.
- **C — jalur khusus**: hasil akhir sama, proses beratnya tidak di HP
  (artefak GitHub / salin hasil prepare), UI dan hasil tidak berubah.

| Fitur official PC | Jalur | Padanan / catatan Android | Milestone terima |
|---|---|---|---|
| Home/Play: halaman, animasi opening, sky, landscape | A | Backend GPUI Android (sentuh→klik/scroll) | M1 tampil+sentuh, M4 Play nyata |
| Play: start client, argumen game, play per instance/world/server | B | Game in-process satu APK, bukan spawn binary | M4 |
| Prepare dari install Minecraft sendiri | C→B | Awal: hasil prepare PC/VPS disalin; target: exporter on-device diaudit (Java 25 tidak ada di Android) | M3 |
| Download & prepare dari Mojang (piston-meta, sha1, resume, Cancel) | A/B | HTTPS sama; folder data Android; bagian Java exporter ikut baris prepare | M2/M3 |
| Versions: daftar nightly/release, install, remove, pin per instance | B | Artefak yang diinstall = build ARM64 hasil port kita, bukan binary x86_64; verifikasi tanda tangan sama | M2 |
| Update Horizon otomatis + cek berkala | B | Sama, artefak ARM64 | M2 |
| Self-update launcher | B | Download APK baru + installer Android (hasil sama: launcher terupdate, Restart) | M6 |
| Login Microsoft device-code, multi-akun, quick switch | B | HTTPS sama; buka microsoft.com/link via Intent; token di Android Keystore | M2 |
| Akun offline, nama acak, skin/cape offline (classic/slim) | B | File picker SAF untuk PNG skin/cape | M2 |
| Wardrobe (skin/cape akun Microsoft, versi baru) | A/B | Verifikasi di basis official terbaru; picker SAF | M2 |
| Shop (versi baru) | A/B | Verifikasi di basis official terbaru; pembayaran/URL via Intent bila ada | M2 |
| Instances: buat/copy/rename/icon/group/hapus, play time, versi pin | B | Folder privat aplikasi; icon dari tekstur prepared sama | M2 |
| Export instance .mrpack/.zip + Show in folder | B | Tulis ke folder ekspor + SAF/share sheet | M6 |
| Import drag-drop file (.mrpack/zip/pack/datapack) | B | Padanan: intent VIEW/SEND + picker SAF (drag-drop antar-app tidak ada di Android; hasil import sama) | M6 |
| Launch options: pre-launch command, wrapper, env, GameMode/MangoHud/GPU switch | C/B | Env diteruskan in-process; shell command via /system/bin/sh terbatas; GameMode→mode performa Android, MangoHud/GPU switch tidak ada padanan hardware — baris ini wajib keputusan eksplisit Ben bila tidak bisa 1:1, tidak boleh diam-diam hilang | M6 |
| Desktop shortcut per instance | B | App shortcut / ikon launcher Android (pinned shortcut) | M6 |
| Mods browser: registry Horizon + Modrinth, Works/Partly/Doesn't, install/update/remove, checksum | A | HTTPS + folder instance sama | M2/M6 |
| Shader packs + resource packs browser & tab | A | Sama | M6 |
| Packs di Home: on/off resource & shader, Add pack, Remove | B | Picker SAF, trash privat | M6 |
| Modpacks: import .mrpack/CurseForge zip/instance folder, coverage report | B | Picker SAF; folder instance via SAF tree | M6 |
| Modpack Port (porting content mod) + Play sebagai profile | A/C | Porting content mod Rust portabel; jar dari picker/download hash-checked sama | M6 |
| Native mod: compile toolchain Rust di mesin user | C | Compile di GitHub Actions/PC → .so ARM64 dipasang; UI Mods sama, hasil mod sama | M6 |
| GitHub mods page | A | Sama | M6 |
| Servers: create (nama/world/seed/mode/difficulty/max players/EULA), Start/Stop/Restart | B | horizon-server in-process/service Android (foreground service), bukan spawn binary | M6+ |
| Servers: Overview/Players/Settings/Backups, console, TPS/MSPT/RAM, kick/ban/op, web panel | B | Control API sama; web panel dibuka browser Android | M6+ |
| Servers: backup/restore otomatis, update + rollback | B | Folder privat + SAF ekspor backup | M6+ |
| Friends over internet (Tailscale): status, invite, ACL limit | B | Aplikasi Tailscale Android + Intent; token di Keystore | M6+ |
| Multiplayer list (servers.dat): Join/Add/Remove | A | File sama, Join in-process | M4 |
| Worlds: list, backup zip, copy, delete, open folder, Play ke world | B | Trash privat, SAF untuk folder | M4/M6 |
| Data packs per world: list/add/remove, drop zip | B | Picker SAF | M6 |
| Screenshots: list, viewer, Copy/Open/Show/Delete | B | Clipboard gambar Android, share sheet, trash privat | M6 |
| Console: log live, search, Follow, Copy, Share log mclo.gs + Delete | A/B | Clipboard Android; upload sama | M4 |
| Settings: auto-update, opening animation, while-playing, game args, proxy | B | while-playing = perilaku activity Android; proxy sama | M2 |
| Settings: tema Dark/Light/System, aksen, background Home custom | B | Appearance sistem Android; picker gambar SAF | M2 |
| Bahasa 8 bahasa, ikut sistem | B | Locale Android via JNI | M2 |
| Patch notes, link Discord/Sponsor/Website | B | Intent browser | M2 |
| Java runtimes list/install (instance Java Edition) | C | Runtime Java ARM64 bukan jalur resmi Mojang desktop; keputusan khusus, hasil akhir instance Java tetap target | M6+ |
| Instance Minecraft Java Edition | C | Bergantung baris Java di atas; tidak dibuang diam-diam | M6+ |
| CLI lengkap (versions/install/prepare/play/account/...) | B | Padanan: mode perintah di dalam APK (activity perintah/deep link) — bentuknya beda, kemampuannya sama; wajib keputusan Ben soal bentuknya | M6+ |
| MCP server untuk AI agents + No AI switch | B/C | MCP stdio tidak ada di Android; padanan socket lokal/HTTP lokal; No AI switch tetap berfungsi | M6+ |
| Data collection opt-in, bug report, benchmark | A | Sama; benchmark di HP Ben | M6 |
| Clipboard, open URL, file dialog, trash, keychain, folder data | B | ClipboardManager, Intent, SAF, trash privat, Keystore, getFilesDir | M1/M2 |
| Titlebar/window desktop (drag/resize/snap/minimize) | B | Fullscreen Android; back button, rotate, split-screen wajar | M1 |
| Gameplay + menu in-game official (title screen, pause, options, inventory) | A/B | Client official in-process; lapisan sentuh tambahan, menu tidak berubah | M4/M5 |
| Kontrol sentuh + editor layout (aturan Ben: digital 8-arah) | B | Ditulis sendiri; ini tambahan Android, bukan perubahan gameplay | M5 |
| IME/soft keyboard (chat, sign, search) | B | Input method Android ke GPUI/game | M5 |

## Aturan penerimaan

1. Milestone dinyatakan lulus hanya untuk baris yang terverifikasi di HP Ben,
   bukan karena kodenya ada.
2. Baris kategori C tetap wajib hasil akhir sama; kalau ternyata tidak bisa,
   dilaporkan sebagai blocker eksplisit ke Ben dengan opsi — bukan dihapus
   dari daftar.
3. Basis official yang lebih baru dari snapshot (mis. Wardrobe/Shop di
   0.2.111) wajib diinventaris ulang ke matriks ini sebelum M2 diterima.
