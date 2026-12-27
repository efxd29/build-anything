# Akun + download pertama (Jalur C)

Modul: `src/account.rs` (Microsoft / Ely.by / offline) dan
`src/download.rs` (download pertama + state layar pertama). Menu shell
(Jalur B) yang menggambar layarnya; modul ini menyediakan state dan
alur-nya. Wiring di `lib.rs` sengaja tipis: template config Azure dibuat,
store akun dibuka, state pertama dicatat di `shell.log`, akun terpilih
diserahkan ke engine. **Tidak ada download otomatis** — download hanya
mulai dari menu, supaya data seluler Ben tidak terpakai tanpa diminta.

## Batas sah (sudah disampaikan ke Ben, ditegakkan di kode)

- File Mojang hanya diunduh untuk akun **Microsoft yang baru saja
  dinyatakan Minecraft services memiliki Java Edition**
  (`download_first_time` memanggil `verify_owns_java` sebelum fetch
  apa pun; gerbangnya di modul, bukan cuma di menu).
- Sumbernya hanya server resmi Mojang: version file terpin SHA-1 dari
  `piston-meta.mojang.com`, client jar + asset index dari URL di version
  file itu, asset objects dari `resources.download.minecraft.net`.
  URL non-HTTPS / host di luar allowlist Mojang ditolak. Tiap file
  diverifikasi ukuran + SHA-1 yang Mojang cantumkan; client jar dan
  version file memakai pin `research-lock.json` nightly `0342a42`
  (manifest `2e78ccd2…`, client `c51ee711…`).
- **Ely.by dan offline tidak membuka download aset Mojang.** Jalur aset
  mereka: import file Java Edition milik sendiri lewat `input/`
  (jalur assemble yang sudah ada).
- Sesudah aset sah ada di HP (download pemilik Microsoft atau import
  sendiri), tiga jenis akun main identik tanpa download ulang:
  `FirstRunState::Ready` tidak menawarkan download lagi ke siapa pun.

## Microsoft (device-code, pola launcher desktop Horizon resmi)

Mengikuti `docs/microsoft-account.md` + `launcher/src/account.rs` di pin
`0342a42`, ditulis ulang untuk shell ini (bukan port Android orang):

1. `POST login.microsoftonline.com/consumers/oauth2/v2.0/devicecode`
   (`client_id` Ben, scope `XboxLive.signin offline_access`) → menu
   menampilkan `user_code` + `verification_uri` (microsoft.com/link).
2. Polling `…/oauth2/v2.0/token` grant device_code sesuai `interval`;
   `authorization_pending` menunggu, `slow_down` +5 detik,
   unreachable/busy back-off sampai 60 detik, kedaluwarsa/batal berhenti
   dengan pesan jelas.
3. Xbox Live (`user.auth.xboxlive.com`, RPS `d=<token>`) → XSTS
   (`xsts.auth.xboxlive.com`, relying party Minecraft services; kode
   `XErr` dipetakan ke pesan) → token Minecraft (`launcher/login`,
   fallback `authentication/login_with_xbox`; 403 = app belum disetujui
   Mojang) → entitlements `entitlements/mcstore`
   (`game_minecraft`/`product_minecraft` = punya Java Edition) →
   profil `minecraft/profile`.
4. Refresh: token Minecraft diperbarui dari refresh token Microsoft
   bila sisa < 1 jam sebelum Play/download; rotasi refresh token
   disimpan walau langkah sesudahnya gagal.
5. Session ke engine: file sekali-baca persis format launcher desktop
   (`{"name","uuid","access_token","user_type":"msa","xuid"}`, mode
   0600, folder 0700 di storage internal, file basi >2 menit disapu),
   diserahkan sebagai `--session-file`. Token tidak pernah masuk log,
   error, atau `accounts.json`.

### Yang dibutuhkan dari Ben: Azure app id (belum diberikan)

Tidak dikarang dan tidak ditulis di repo. Cara Ben mengisinya, pilih
satu:

- **Di HP (paling sederhana):** buka
  `0/games/com.mojang/config/microsoft-client-id.txt` (dibuat otomatis
  berisi instruksi), tulis GUID Application (client) ID milik Ben pada
  satu baris sendiri, buka lagi app-nya.
- **Saat build:** variabel compile-time `MINECRAFT_MSA_CLIENT_ID`
  (mis. GitHub Actions variable) — tetap tidak masuk repo.

Syarat Azure app-nya (dari docs upstream): registrasi di Microsoft
Entra ID, *personal Microsoft accounts only*, Authentication → *Allow
public client flows: Yes*, tanpa client secret, tanpa redirect URI.
Sesudah itu app wajib lolos review Mojang untuk Minecraft API
(https://aka.ms/mce-reviewappid); sebelum disetujui, login berhenti di
langkah Minecraft dengan pesan persis itu. Jangan pernah memakai client
id aplikasi lain.

Selama id belum diisi, state-nya `MicrosoftNotConfigured` dan menu
menampilkan keadaan itu — bukan tombol login yang pasti gagal.

## Ely.by

API resmi Ely.by (https://docs.ely.by/en/minecraft-auth.html):
`POST https://authserver.ely.by/auth/authenticate`
(`username`, `password`, `clientToken` stabil per install,
`requestUser`), `refresh`, `validate`-setara lewat refresh, dan
`invalidate` saat sign-out. Password hanya untuk request itu, tidak
pernah disimpan. Akun 2FA menjawab 401 "Account protected with two
factor auth." → modul mengembalikan `ElyError::TwoFactorRequired`, menu
minta kode TOTP, retry memakai kombinasi terdokumentasi
`password:token`.

**Batas yang dinyatakan terbuka:** session Ely.by tidak diserahkan ke
engine sebagai session Microsoft. Parser session engine menolak
`user_type` selain `"msa"` dan join online-mode engine pergi ke discovery
Mojang (auth.rs di pin), jadi token Ely.by yang didandani jadi session
Microsoft akan salah. Ely.by/offline launch dengan `--name` (identitas
offline engine). Server online-mode Ely.by masih butuh session service
Ely.by di sisi engine — **belum diimplementasikan**, bukan diklaim bisa.

## Offline

Username 3–16 karakter `[A-Za-z0-9_]` (aturan vanilla), disimpan sebagai
akun, launch `--name`. Tanpa token, tanpa jaringan.

## Penyimpanan token

Semua di storage internal app (bukan folder eksternal bersama):
`accounts/accounts.json` hanya data publik (jenis, nama, uuid, terpilih);
token di `accounts/secrets.bin` tersegel ChaCha20-Poly1305 di bawah
secret acak 32 byte per install (`accounts/secrets.key`), keduanya mode
0600, tulis atomik temp+rename — pola fallback launcher desktop saat
keychain OS tidak menjawab. Storage internal Android memang privat per
app; penyegelan membuat salinan file secrets saja tidak berguna. Android
Keystore tidak bisa diakses NativeActivity `hasCode="false"` tanpa Java,
jadi itu tidak diklaim.

## Download pertama: progres + resume

Layout resmi launcher di storage internal (`minecraft/versions/26.4.1/`,
`minecraft/assets/indexes/`, `minecraft/assets/objects/`):

- version file terpin → client jar terpin → asset index → asset objects
  (8 paralel, retry 3× per file).
- Scope `Essential` (default menu): hanya objek yang assemble salin
  (panorama, font, built-in packs, bahasa — terukur jalur paralel
  159 objek/~100 MB) supaya cepat sampai title dan hemat data. Scope
  `Full`: semua objek termasuk sounds (~485 MB) untuk tahap audio;
  yang sudah utuh tidak diunduh ulang.
- Libraries/logging Java **tidak** diunduh: tidak ada Java yang jalan di
  app ini dan assemble tidak membacanya (hemat ~85 MB).
- Resume: file mendarat sebagai `.part`, dilanjutkan dengan HTTP
  `Range` (server menjawab 200 = file itu mulai dari nol), rename hanya
  sesudah SHA-1 cocok. File utuh dari run sebelumnya dilewati. Batal /
  jaringan putus / proses mati tidak merusak store dan tidak mengunduh
  ulang yang sudah utuh. Marker `.download-complete` hanya ditulis run
  yang selesai penuh, jadi interupsi di tengah objek tetap terbaca
  resumable.
- Progres untuk layar: fase, file selesai/total, byte selesai/total,
  `fraction()` (`download::Progress`, callback maks. tiap 200 ms).
- Facts Horizon (`horizon-facts-26.4.1.zip`, tabel hitungan, bukan file
  Mojang) dibundel CI di dalam APK sebagai asset dan diekstrak shell ke
  internal storage sebelum menu; pemain tidak pernah memegangnya.
  `input/` hanya fallback tes manual. Sesudah download selesai state-nya
  `ReadyToAssemble` (atau `DownloadedNeedsFacts` hanya bila asset facts
  rusak/tidak ada di build itu), lalu assemble berjalan dari jar+index
  hasil download (file import `input/` tetap menang bila ada).
- Alur final pengguna: install -> layar login (Microsoft/Ely.by/offline)
  -> login Microsoft pemilik memicu download otomatis di layar download
  (fase/file/byte, resume) -> selesai langsung assemble + masuk game.
  Ely.by/offline saja tidak membuka download Mojang; mereka diarahkan
  tambah Microsoft pemilik atau import file Java Edition sendiri.

State layar pertama (`download::FirstRunState`): `Ready`,
`NeedsAccount`, `MicrosoftNotConfigured`, `NeedsOwnership`,
`ReadyToDownload{resumable}`, `DownloadedNeedsFacts`, `ReadyToAssemble`.
Kepemilikan di state hanya jawaban terakhir untuk tampilan; memulai
download selalu bertanya ulang ke Minecraft services.

## Belum terbukti

- **Belum compile sama sekali** (compile hanya GitHub Actions Ben; modul
  ini belum masuk run mana pun). Dependency baru (`ureq`, `serde`,
  `serde_json`, `sha1`, `sha2`, `chacha20poly1305`, `getrandom`) dipilih
  dari versi yang sudah diresolusi workspace upstream di pin supaya seed
  lockfile CI tidak menarik unduhan baru — tetap harus dibuktikan run CI.
- Login Microsoft nyata: menunggu Azure app id Ben + persetujuan Mojang;
  belum pernah jalan melawan layanan asli dari HP.
- Login Ely.by nyata (termasuk 2FA) dan refresh-nya: belum dites akun
  asli.
- Download nyata dari Mojang di HP (Range/resume melawan piston-data,
  kecepatan, data terpakai): belum dites; logika mengikuti
  `launcher/src/mojang.rs` upstream + resume Range yang upstream desktop
  tidak punya (upstream menulis file utuh per file).
- Session file diterima engine di HP dan join server online-mode:
  belum dites (format persis launcher desktop + parser engine di pin).
- Menu Jalur B menggambar state ini dan memicu download otomatis
  sesudah login; belum terbukti compile/HP (lihat STATUS.md).
