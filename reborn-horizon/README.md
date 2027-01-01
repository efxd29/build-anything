# Zalith Reborn + Horizon desktop nightly

Project baru, bersih, terpisah total dari project/workflow lain mana pun.
Bukan kelanjutan, bukan campuran, bukan salinan source lama.

## Order

- Host: **Zalith Reborn original 1.4.4.0-TOWO**, package
  `com.movtery.zalithlauncher`, versionCode stok `142420`, diambil di CI
  dari `https://appteka.store/apps/d4cr285417/download` (314.77 MB).
  URL itu halaman interstitial HTML, bukan file APK; CI mengekstrak
  link APK bertanda tangan di dalam halaman
  (`…/download/285417/com.movtery.zalithlauncher_1.4.4.0-TOWO_142420.apk?e=…&s=…`)
  lalu mengunduh file itu. SHA-256 host yang terverifikasi:
  `29d9a74e65a98363aeeac7f0321841644b0cf051153e6f6148a299a229c48f8e`
  (330.065.344 byte, dibuktikan unduh langsung 2027-01-01).
  CI memverifikasi magic zip APK + hash ini setiap build dan
  **gagal keras kalau beda** — tidak plant ke host yang belum
  terverifikasi.
- Engine: **porting sendiri** Horizon desktop nightly, pin
  `fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6`, Minecraft **26.4.1**.
  Bagian original Horizon di pin itu tidak dibuang; yang ditambah hanya
  lapisan Android milik project ini (`app/src`, `app/patches`).
- Hasil: **artifact saja**, `ZalithReborn-<nomor>.apk`. Tidak publish,
  tidak release. Server tidak disentuh sama sekali.
- **0% campuran** project lain, fork lain, atau source lama. Guard di CI
  menggagalkan build kalau ada string/modul campuran di source kita
  (lihat Guard). Tidak ada UI karangan: menu, overlay kontrol, dan UI
  download adalah punya host original.

## Arsitektur

Workflow: `.github/workflows/reborn-horizon.yml`, tiga job:

1. **prepare-facts** — checkout Horizon di pin, unduh file Minecraft
   26.4.1 dari CDN resmi Mojang di CI
   (`app/tools/fetch-mojang-inputs.py`, diverifikasi ke
   `research-lock.json`), build `horizon-prepare`, lalu
   `pack-facts` menghasilkan `horizon-facts-26.4.1.zip` (tabel hasil
   hitung saja, tanpa code/asset/jar Mojang). File Mojang tetap di CI,
   tidak pernah di-upload.
2. **build-engine** — verifikasi pin + Rust 1.99.1 + target 26.4.1,
   terapkan patch Android terdaftar (`app/tools/apply-patches.sh`),
   jalankan guard anti-campuran, lalu compile `libminecraft.so`
   arm64 (`aarch64-linux-android`, NDK 27.2.12479018).
3. **plant** — unduh host Reborn original dari Appteka (retry +
   verifikasi SHA-256, gagal kalau beda), decode dengan apktool
   2.12.1, tanam engine + facts lewat
   `app/tools/plant-reborn.py --decoded --lib --facts --version-code`,
   rebuild `apktool b --no-crunch`, zipalign, sign, lalu verifikasi
   APK akhir utuh dengan `app/tools/verify-reborn.py` sebelum
   upload artifact.

`versionCode` akhir = `142420 + <nomor build>`, jadi selalu di atas
stok Reborn. Nomor build = input `build_number` saat dispatch, atau
nomor run kalau kosong.

Struktur project:

- `app/src/` — lapisan Android engine milik project ini.
- `app/patches/` — patch Android terdaftar di atas pin Horizon.
- `app/tools/` — `fetch-mojang-inputs.py`, `apply-patches.sh`,
  `plant-reborn.py`, `verify-reborn.py`.
- `app/Cargo.toml` — crate engine (`libminecraft.so`).
- `upstream/horizon/` — checkout pin Horizon di CI saja, bukan source
  kita, tidak ikut guard.

## Gap jujur (belum terbukti)

Belum ada bukti di HP untuk build project ini. Yang **belum terbukti**:

- Overlay tombol kontrol original Reborn muncul dan berfungsi di
  dalam game.
- UI download original Reborn tampil dan berjalan saat Play
  (download data resmi Mojang terlihat progresnya, bukan layar hitam
  tanpa keterangan).
- Login akun (Microsoft/offline) berfungsi end-to-end.
- Masuk world singleplayer dan join server tanpa crash.
- Layar penuh / notch / navigation bar berperilaku seperti stok.

Sampai tes HP membuktikan, jangan sebut build ini bisa dimainkan.
Compile hijau dan artifact ter-upload bukan bukti playable.

## Guard anti-campuran

Job `build-engine` menjalankan audit yang **gagal keras** sebelum
compile, dengan scope source kita saja:

- `app/src`, `app/tools`, `app/patches`, `Cargo.toml`, `README.md`.
- Upstream Horizon di pin **tidak** digrep: bagian original Horizon
  tidak boleh ditandai atau dibuang gara-gara guard.
- `app/tools/verify-reborn.py` dikecualikan dari grep source karena
  file itu sendiri memuat daftar string terlarang untuk memindai APK.
- Modul shell karangan (`menu.rs`, `account.rs`, `download.rs`,
  `build.rs`) di `app/src` menggagalkan build: UI adalah punya host
  original, bukan karangan engine.
- APK akhir tetap dipindai **utuh** oleh `verify-reborn.py` di job
  `plant` setelah signing; artifact tidak di-upload kalau verifikasi
  gagal.
- String yang memang sudah ada di host original pristine (mis.
  string persetujuan instalasi di `strings.xml` bawaan Reborn, atau
  nama item/tema bawaan host) di-baseline-diff: jumlah bawaan host
  lolos, tapi tambahan apa pun yang kita masukkan (file baru atau
  jumlah naik) tetap **gagal keras**. Guard untuk source kita tidak
  dilonggarkan: pola yang sama tetap menggagalkan grep source di job
  `build-engine`.

Satu-satunya tempat nama project/fork lain boleh muncul adalah baris
pola larangan copy di guard workflow dan daftar larangan di
`verify-reborn.py`. Di luar itu: nol.

## Signing dan uninstall stok

Key developer Reborn original tidak kita punya, jadi APK hasil plant
tidak bisa ditandatangani dengan key stok. Akibatnya:

- **Stok Reborn harus uninstall sekali** sebelum install build ini
  (package sama, key beda — Android menolak update lintas key).
  Data stok ikut hilang saat uninstall; backup dulu kalau perlu.
- Key persisten project ini hanya lewat secret GitHub Actions:
  - `REBORN_KEYSTORE_B64` — keystore project ini, base64.
  - `REBORN_KEYSTORE_PASSWORD` — password keystore = password key,
    alias key harus `reborn`.
  - Password tidak pernah ditulis di repo atau log.
  - Kalau cuma satu secret terpasang, build gagal keras.
- Kalau **kedua secret belum dipasang**, CI generate key baru sekali
  pakai dan memberi **peringatan keras** di log + summary: artifact
  itu **tidak bisa update build sebelumnya** — uninstall build lama
  dulu setiap ganti build. Pasang kedua secret supaya build
  berikutnya bisa update normal.
- Key project lain tidak dipakai di sini, apa pun alasannya.

## Acceptance (belum terbukti)

Build diterima hanya kalau semua ini terbukti di HP, bukan dari log CI:

1. Install bersih setelah uninstall stok, aplikasi terbuka dengan
   identitas/menu original Reborn.
2. Play menampilkan UI download original dan download selesai tanpa
   layar hitam menggantung.
3. Login berfungsi.
4. Masuk world singleplayer, overlay kontrol original muncul dan
   bisa dipakai bergerak/menengok.
5. Join server berhasil dan stabil.
6. Update ke build berikutnya tanpa uninstall (hanya kalau secret
   key persisten terpasang).

Status sekarang: **belum ada satu pun yang terbukti**. Workflow dan
README ini adalah fondasi build-nya; bukti acceptance menyusul dari
tes HP per build.
