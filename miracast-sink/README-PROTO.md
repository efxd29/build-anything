# Miracast Receiver (Proto) — WFD Sink Prototype

Prototype penerima Miracast / Wi-Fi Display (WFD) sink generik untuk HP Android,
gerbang pertama menuju **Wireless DeX asli Samsung**. Mengikuti riset di
`~/workspace/scrcpy-remote-mod/MIRACAST-SINK-RESEARCH.md` (Fase 1 + awal Fase 2)
dan, untuk v2, `SHELL-WFD-RESEARCH.md` di direktori ini.

> **Koreksi arah (2026-12-04, perintah user):** app ini dipakai di BANYAK device
> berbeda, jadi tidak ada asumsi/branding khusus perangkat tertentu di dalam app:
> nama tampil netral "Miracast Receiver (Proto)" (bukan "DeX Receiver" — Wireless DeX
> Samsung hanya target tes pertama, sink ini penerima Miracast umum); nama perangkat
> P2P yang diiklankan diambil dari sistem (Settings.Global device name / Build.MODEL),
> bukan nama hardcode; tidak ada logika khusus merk/model — kemampuan dideteksi saat
> runtime, dan perangkat sumber boleh merk apa pun. Jalur helper v2 memakai Wireless
> Debugging standar Android 11+, bukan fitur khusus merk.

- Package: `id.hirara.wfdsink`
- Nama tampil: **Miracast Receiver (Proto)**
- Versi: **0.3-proto (versionCode 3)**
- minSdk 26, targetSdk 36, compileSdk 36
- AGP 8.13.2 / Kotlin 2.4.20 / Gradle 8.14.5 — sama persis dengan project
  scrcpy-remote-mod, jadi CI tidak perlu penyesuaian.

## Yang berubah di v2 — setWfdInfo pindah ke helper ber-UID shell

Di v1, app memanggil `WifiP2pManager.setWfdInfo()` sendiri. Di perangkat tes
Android 13 (API 33) itu mental:

```
setWfdInfo melempar SecurityException: Wifi Display Permission denied for uid = 11101
```

Sebabnya (dibuktikan dari source AOSP di `SHELL-WFD-RESEARCH.md`): service
menggerbang `setWfdInfo` dengan izin `CONFIGURE_WIFI_DISPLAY` yang dicek per-UID.
App biasa tidak memegangnya; **UID shell (2000) memegangnya secara eksplisit di
AOSP** (manifest `com.android.shell` + whitelist privapp, dengan komentar CTS
`ConcurrencyTest#testP2pSetWfdInfo`).

Arsitektur v2:

1. **Helper** (`helper/`, satu file Java `WfdSinkHelper.java`) dikompilasi ke
   `wfd-helper.dex` (javac + d8, tanpa Gradle) dan dibundel sebagai aset APK
   `assets/wfd-helper.dex`. Helper memakai `WifiP2pManager` asli dari system
   context (pola scrcpy-server) dan hidup sebagai daemon selama sesi.
2. **App** membuka koneksi ADB ke **perangkatnya sendiri** (127.0.0.1) lewat
   Wireless Debugging, mendorong dex ke `/data/local/tmp/wfd-helper.dex`, lalu
   menjalankannya:
   `CLASSPATH=/data/local/tmp/wfd-helper.dex app_process /system/bin id.hirara.wfdsink.helper.WfdSinkHelper --port 7236 --throughput 50`
   Kontrolnya teks per baris lewat stdin/stdout stream shell yang sama
   (protokol lengkap: `helper/README.md`).
3. **Pembagian kerja:** helper = satu-satunya pemegang `setWfdInfo`;
   app = discovery P2P + listener RTSP + UI. Iklan display dianggap **AKTIF
   hanya setelah helper melaporkan `WFD_SET_RESULT OK`** — bukan sejak tombol
   Start ditekan.
4. **Stack ADB divendor dari project scrcpy-remote-mod** (bukan ditulis ulang):
   modul `:libadb` (libadb-android 3.1.1 + patch lokal, lihat
   `libadb/PATCHES.txt`) dan paket `id.hirara.wfdsink.adb` — `AdbIdentity`
   (kunci RSA + sertifikat persisten, pairing cukup sekali), `AdbDeviceConnection`
   (koneksi TLS + stream shell berbatas waktu), `AdbSync` + `SyncChannel`
   (protokol `sync:` untuk mendorong dex), `NsdConnectionPortDiscovery` +
   `ConnectionPortDiscovery` (discovery port koneksi via mDNS
   `_adb-tls-connect._tcp`, dicocokkan ke alamat perangkat sendiri), dan
   `SelfAdbWfdController` (pengendali alur self-ADB + helper; realisasi dari
   sketsa di `helper/integration/`).
5. **Bila ADB-diri belum tersambung**, Start tetap menjalankan discovery + RTSP
   seperti v1 (plus percobaan setWfdInfo langsung, yang hanya lolos di
   Android 14+ tempat API itu publik), tapi status di layar **menyatakan iklan
   display BELUM aktif dan alasannya**. Saat Stop dengan helper aktif, app
   mengirim `QUIT` — helper membersihkan iklan WFD (enabled=false) sebelum keluar.

## Yang berubah di v3 — Diagnostik Izin WFD

Hasil tes v2 di perangkat nyata (Samsung API 33 dan OPPO/ColorOS API 33):
helper boot benar sebagai uid=2000, tapi `setWfdInfo` **tetap** ditolak
(`Wifi Display Permission denied for uid = 2000`) — jadi whitelist privapp
AOSP untuk shell ternyata tidak berlaku apa adanya di firmware OEM. Sebelum
memutuskan langkah berikutnya, v3 memetakan **siapa saja sebenarnya pemegang
`CONFIGURE_WIFI_DISPLAY` di perangkat tempat app terpasang**, dari dalam
perangkat itu sendiri.

- Satu tombol baru **"Diagnostik Izin WFD"** di panel ADB-diri, aktif setelah
  ADB-diri tersambung. Sekali tap, app menjalankan **satu skrip shell
  gabungan** lewat stream shell baru di koneksi ADB-diri yang sama
  (`SelfAdbWfdController.runPermissionDiagnostic` — stream helper daemon
  tidak diganggu) dan mencetak **semua keluarannya apa adanya** ke log UI
  (scroll, monospace) dan ke logcat tag **`WfdDiag`**.
- Skripnya berjalan berurutan, tiap bagian dibungkus penanda
  `===BAGIAN n: ...===` … `===AKHIR n===`, dan perintah berat dibatasi
  `timeout` per bagian (30/60 detik, bila biner `timeout` tersedia) supaya
  satu bagian yang menggantung tidak menghentikan sisanya; ada juga watchdog
  keseluruhan 180 detik di sisi app:
  1. `grep -rn 'CONFIGURE_WIFI_DISPLAY'` di `/system/etc/permissions/`,
     `/product/etc/permissions/`, `/vendor/etc/permissions/`,
     `/odm/etc/permissions/` — allowlist/deny XML privapp perangkat ini.
  2. `dumpsys package com.android.shell | grep -i 'wifi_display'` (plus
     varian konteks `-C 4`) — grant shell di perangkat ini.
  3. `dumpsys package | grep -E 'Package \[|CONFIGURE_WIFI_DISPLAY'` —
     header paket + baris izin berurutan, terbaca paket mana yang memegangnya.
  4. Varian `granted=true` dari langkah 3.
  5. `cmd wifi help` (100 baris) + `cmd wifip2p help` (50 baris) — cek
     subcommand terkait WFD/sink.
  6. `settings list global | grep -iE 'wifi_display|wfd|cast|miracast'` +
     `dumpsys wifip2p` (60 baris).
- Buffer log UI dinaikkan 300 → **5000 baris** (`MAX_LOG_LINES`) khusus supaya
  keluaran diagnostik (daftar semua paket bisa >1000 baris) tidak terpotong.
- Sisanya identik v2: pairing/connect/helper/discovery/RTSP tidak berubah.

## Cakupan prototype (gerbang 1 + 2 saja — TANPA decode video)

1. **Gerbang 1 — Discovery.** Perangkat mengiklankan diri sebagai WFD
   **PRIMARY_SINK** (control port 7236, max throughput 50 Mbps) lalu menjalankan
   `discoverPeers()` terus-menerus.
   - **Lolos bila:** nama perangkat ini muncul di pemilih wireless display
     perangkat sumber (tes pertama: Wireless DeX Samsung) dan log app/helper
     menampilkan `WFD_SET_RESULT OK`.
   - **Gagal bila:** tidak muncul setelah 2–3 kali scan → jalur ini mati, berhenti.
2. **Gerbang 2 — Bukti negosiasi.** ServerSocket TCP di port **7236** (port RTSP
   WFD) menerima koneksi dan **mencatat semua bytes mentah** yang masuk (teks +
   hexdump ringkas) ke layar dan logcat. Prototype ini sengaja **tidak membalas
   protokol apa pun** — balasan RTSP M1–M7 dirancang di fase berikutnya dari log
   yang terkumpul, sesuai riset.

## Cara kerja app

Satu Activity (`MainActivity`), UI dibangun dari kode (tanpa XML layout):

- **Status text besar** di atas: status sink + keadaan iklan display + nama P2P.
- **Panel ADB-diri:** status koneksi ADB; kolom **kode pairing** + **port
  pairing** + tombol **Pair**; kolom **port koneksi** (boleh kosong — dicari
  via mDNS) + tombol **Connect**; tombol **Diagnostik Izin WFD** (v3, aktif
  setelah tersambung — menjalankan skrip pemetaan pemegang
  `CONFIGURE_WIFI_DISPLAY`, lihat bagian v3 di atas).
- **Tombol Start:** minta izin P2P yang dibutuhkan Android modern
  (`NEARBY_WIFI_DEVICES` di API 33+, `ACCESS_FINE_LOCATION` di API ≤32), lalu:
  1. Mencoba menyetel nama perangkat P2P ke **nama perangkat dari sistem** via
     refleksi `setDeviceName` (bila ditolak, dicatat dan lanjut nama bawaan).
  2. Menyalakan RTSP listener di port 7236 dan `discoverPeers()`.
  3. Bila ADB-diri tersambung: mendorong (bila perlu) + menjalankan helper;
     iklan WFD disetel helper. Bila tidak: percobaan setWfdInfo langsung dari
     app seperti v1, dengan status jujur bahwa iklan belum aktif.
- **Tombol Stop:** `stopPeerDiscovery()`, matikan listener, dan akhiri iklan —
  lewat `QUIT` ke helper bila helper aktif, atau setWfdInfo langsung
  (sessionAvailable=false) bila tidak.
- **BroadcastReceiver** untuk `WIFI_P2P_STATE_CHANGED / PEERS_CHANGED /
  CONNECTION_CHANGED / THIS_DEVICE_CHANGED` — semua dicatat.
- Setiap peer yang terlihat dicatat lengkap (nama, alamat MAC P2P, status, info
  WFD) dan pembentukan grup P2P dicatat (group owner + alamatnya).
- Semua kejadian penting ganda: **logcat** (tag `WfdSink`; baris helper dengan
  tag terpisah `WfdHelper`, di UI diawali "helper ▸"; keluaran diagnostik izin
  dengan tag `WfdDiag`) + log scroll di layar (maks 5000 baris terakhir —
  dinaikkan di v3 supaya keluaran diagnostik tidak terpotong).

## Struktur file project

```
miracast-sink/
├── wfdsink.yml                  ← file workflow CI (lihat catatan push di bawah)
├── README-PROTO.md
├── SHELL-WFD-RESEARCH.md        ← riset + desain jalur helper (wajib dibaca)
├── .gitignore
├── settings.gradle.kts          ← include(":app") + include(":libadb")
├── build.gradle.kts
├── gradle.properties
├── gradlew, gradlew.bat
├── gradle/
│   ├── libs.versions.toml
│   └── wrapper/
│       ├── gradle-wrapper.properties
│       ├── gradle-wrapper.jar       (lokal; ke repo dikirim sebagai .b64)
│       └── gradle-wrapper.jar.b64   (sidecar base64 untuk push)
├── helper/
│   ├── README.md                ← protokol helper (stdin/stdout)
│   ├── build-helper.sh          ← javac + d8 -> wfd-helper.dex, salin ke app assets
│   ├── src/id/hirara/wfdsink/helper/WfdSinkHelper.java
│   └── integration/SelfAdbWfdController.kt  (sketsa awal; realisasi ada di app)
├── libadb/                      ← libadb-android 3.1.1 divendor dari scrcpy-remote-mod
│   ├── build.gradle.kts
│   ├── COPYING, LICENSES/, PATCHES.txt, upstream-manifest.json
│   └── src/main/ (22 file .java + AndroidManifest + assets lisensi)
└── app/
    ├── build.gradle.kts
    └── src/main/
        ├── AndroidManifest.xml
        ├── assets/
        │   ├── README.txt
        │   └── wfd-helper.dex   (HASIL BUILD — tidak disimpan di repo, lihat di bawah)
        └── java/id/hirara/wfdsink/
            ├── MainActivity.kt
            ├── RtspListener.kt
            └── adb/
                ├── AdbIdentity.kt, AdbDeviceConnection.kt
                ├── AdbSync.kt, SyncChannel.kt
                ├── AdbShellOutput.kt, AdbStreamEof.kt, DeadlineCall.kt
                ├── ConnectionPortDiscovery.kt, NsdConnectionPortDiscovery.kt,
                │   NsdServiceTypes.kt
                └── SelfAdbWfdController.kt
```

## Helper dex: dibangun, bukan disimpan

`wfd-helper.dex` adalah artefak build (masuk `.gitignore` di dua tempat:
`helper/wfd-helper.dex` dan `app/src/main/assets/wfd-helper.dex`).

- **CI:** workflow menjalankan `helper/build-helper.sh` (javac + d8 terhadap
  `platforms/android-36/android.jar` + build-tools) sebelum `assembleDebug`;
  skrip itu juga menyalin dex ke `app/src/main/assets/`. Langkah verifikasi
  workflow memastikan `assets/wfd-helper.dex` benar-benar ada di dalam APK.
- **Lokal:** butuh JDK + Android SDK. Jalankan `helper/build-helper.sh`
  (env `ANDROID_HOME` / `ANDROID_JAR` / `D8` bisa dioverride), lalu
  `./gradlew :app:assembleDebug`. Di VM pengembangan saat integrasi v2 ini
  ditulis **tidak ada Android SDK**, jadi kompilasi helper lokal tidak bisa
  dijalankan di sana — jalur CI di atas adalah jalur yang terverifikasi, dan
  langkahnya sengaja dibuat identik dengan lokal.
- Build tanpa langkah helper tetap lolos; app akan melaporkan di log bahwa
  aset helper tidak tersedia di build itu.

## Cara build (CI)

File `wfdsink.yml` adalah workflow GitHub Actions, meniru pola
`scrcpy-remote-mod.yml`: checkout → restore `*.b64` → JDK 17 → SDK android-36 →
**build helper dex** → `:app:assembleDebug` → verifikasi badging
`id.hirara.wfdsink` versionCode 3 / versionName 0.3-proto + keberadaan
`assets/wfd-helper.dex` → publish Release `wfdsink-build-<nomor>` berisi
**MiracastReceiverProto.apk**. Trigger: push ke path `miracast-sink/**` +
`workflow_dispatch`.

Di repo, file ini harus diletakkan sebagai `.github/workflows/wfdsink.yml`
(file workflow tidak bisa di-push lewat konektor GitHub — jalur yang sama seperti
workflow scrcpy-remote-mod sebelumnya).

## Daftar persis file yang harus di-push ke efxd29/build-anything, subfolder `miracast-sink/`

Semua path relatif terhadap subfolder `miracast-sink/` di repo (total 70 file):

Root & Gradle:
1. `settings.gradle.kts`
2. `build.gradle.kts`
3. `gradle.properties`
4. `.gitignore`
5. `README-PROTO.md`
6. `SHELL-WFD-RESEARCH.md`
7. `gradlew`
8. `gradlew.bat`
9. `gradle/libs.versions.toml`
10. `gradle/wrapper/gradle-wrapper.properties`
11. `gradle/wrapper/gradle-wrapper.jar.b64` — **bukan** file `.jar`-nya langsung;
    langkah "Restore binary files from base64 sidecars" di workflow akan
    merekonstruksinya menjadi `gradle-wrapper.jar` sebelum build.

Helper:
12. `helper/README.md`
13. `helper/build-helper.sh`
14. `helper/src/id/hirara/wfdsink/helper/WfdSinkHelper.java`
15. `helper/integration/SelfAdbWfdController.kt`

libadb (modul vendored):
16. `libadb/build.gradle.kts`
17. `libadb/COPYING`
18. `libadb/PATCHES.txt`
19. `libadb/upstream-manifest.json`
20. `libadb/LICENSES/Apache-2.0`
21. `libadb/LICENSES/BSD-3-Clause`
22. `libadb/LICENSES/GPL-3.0-or-later`
23. `libadb/LICENSES/MIT`
24. `libadb/src/main/AndroidManifest.xml`
25. `libadb/src/main/assets/open-source/libadb/COPYING`
26. `libadb/src/main/assets/open-source/libadb/PATCHES.txt`
27. `libadb/src/main/assets/open-source/libadb/upstream-manifest.json`
28. `libadb/src/main/assets/open-source/libadb/LICENSES/Apache-2.0`
29. `libadb/src/main/assets/open-source/libadb/LICENSES/BSD-3-Clause`
30. `libadb/src/main/assets/open-source/libadb/LICENSES/GPL-3.0-or-later`
31. `libadb/src/main/assets/open-source/libadb/LICENSES/MIT`
32. `libadb/src/main/java/io/github/muntashirakon/adb/AbsAdbConnectionManager.java`
33. `libadb/src/main/java/io/github/muntashirakon/adb/AdbAuthenticationFailedException.java`
34. `libadb/src/main/java/io/github/muntashirakon/adb/AdbConnection.java`
35. `libadb/src/main/java/io/github/muntashirakon/adb/AdbInputStream.java`
36. `libadb/src/main/java/io/github/muntashirakon/adb/AdbOutputStream.java`
37. `libadb/src/main/java/io/github/muntashirakon/adb/AdbPairingRequiredException.java`
38. `libadb/src/main/java/io/github/muntashirakon/adb/AdbProtocol.java`
39. `libadb/src/main/java/io/github/muntashirakon/adb/AdbStream.java`
40. `libadb/src/main/java/io/github/muntashirakon/adb/AdbTransportException.java`
41. `libadb/src/main/java/io/github/muntashirakon/adb/AdbTrustManager.java`
42. `libadb/src/main/java/io/github/muntashirakon/adb/AndroidPubkey.java`
43. `libadb/src/main/java/io/github/muntashirakon/adb/ByteArrayNoThrowOutputStream.java`
44. `libadb/src/main/java/io/github/muntashirakon/adb/KeyPair.java`
45. `libadb/src/main/java/io/github/muntashirakon/adb/LocalServices.java`
46. `libadb/src/main/java/io/github/muntashirakon/adb/PRNGFixes.java`
47. `libadb/src/main/java/io/github/muntashirakon/adb/PairingAuthCtx.java`
48. `libadb/src/main/java/io/github/muntashirakon/adb/PairingConnectionCtx.java`
49. `libadb/src/main/java/io/github/muntashirakon/adb/Spake2.java`
50. `libadb/src/main/java/io/github/muntashirakon/adb/SslUtils.java`
51. `libadb/src/main/java/io/github/muntashirakon/adb/StringCompat.java`
52. `libadb/src/main/java/io/github/muntashirakon/adb/android/AdbMdns.java`
53. `libadb/src/main/java/io/github/muntashirakon/adb/android/AndroidUtils.java`
54. `libadb/src/main/java/io/github/muntashirakon/adb/android/package.html`

App:
55. `app/build.gradle.kts`
56. `app/src/main/AndroidManifest.xml`
57. `app/src/main/assets/README.txt`
58. `app/src/main/java/id/hirara/wfdsink/MainActivity.kt`
59. `app/src/main/java/id/hirara/wfdsink/RtspListener.kt`
60. `app/src/main/java/id/hirara/wfdsink/adb/AdbDeviceConnection.kt`
61. `app/src/main/java/id/hirara/wfdsink/adb/AdbIdentity.kt`
62. `app/src/main/java/id/hirara/wfdsink/adb/AdbShellOutput.kt`
63. `app/src/main/java/id/hirara/wfdsink/adb/AdbStreamEof.kt`
64. `app/src/main/java/id/hirara/wfdsink/adb/AdbSync.kt`
65. `app/src/main/java/id/hirara/wfdsink/adb/ConnectionPortDiscovery.kt`
66. `app/src/main/java/id/hirara/wfdsink/adb/DeadlineCall.kt`
67. `app/src/main/java/id/hirara/wfdsink/adb/NsdConnectionPortDiscovery.kt`
68. `app/src/main/java/id/hirara/wfdsink/adb/NsdServiceTypes.kt`
69. `app/src/main/java/id/hirara/wfdsink/adb/SelfAdbWfdController.kt`
70. `app/src/main/java/id/hirara/wfdsink/adb/SyncChannel.kt`

Yang **tidak** di-push (hasil build, dibangkitkan CI): `helper/wfd-helper.dex`,
`app/src/main/assets/wfd-helper.dex`.

Dan satu file di luar subfolder itu: `wfdsink.yml` →
`.github/workflows/wfdsink.yml` di root repo (jalur web GitHub, seperti sebelumnya).

### File yang berubah di v3 (untuk push pembaruan dari v2, cukup file ini)

Relatif terhadap subfolder `miracast-sink/`:

1. `README-PROTO.md` — catatan v3 ini.
2. `app/build.gradle.kts` — versionCode 3, versionName "0.3-proto".
3. `app/src/main/java/id/hirara/wfdsink/MainActivity.kt` — tombol Diagnostik
   Izin WFD + wiring-nya, tag logcat `WfdDiag`, buffer log UI 5000 baris.
4. `app/src/main/java/id/hirara/wfdsink/adb/SelfAdbWfdController.kt` —
   `runPermissionDiagnostic()` + skrip shell gabungannya.

Di luar subfolder: `wfdsink.yml` (verifikasi badging versionCode 3 /
0.3-proto; juga memuat perbaikan `chmod +x build-helper.sh` di langkah build
helper) → `.github/workflows/wfdsink.yml` lewat jalur web GitHub.

## Prosedur tes v2 (gerbang 1–2)

Skenario tes pertama memakai HP user saat ini (sink di Reno, sumber Wireless DeX di
Galaxy Note 20) — tapi app-nya sendiri generik dan tes yang sama berlaku untuk
pasangan perangkat Android/Miracast lain.

1. Install MiracastReceiverProto.apk di HP sink.
2. **Sekali saja:** di HP sink buka Pengaturan → Opsi pengembang → nyalakan
   **Debugging nirkabel** (Wireless Debugging).
3. **Sekali saja (pairing):** di menu Debugging nirkabel, buka "Pair device with
   pairing code" — layar menampilkan kode 6 digit + port pairing. Di app: isi
   **kode pairing** dan **port pairing**, tap **Pair**. Log harus menyatakan
   pairing berhasil. (Dialog pairing di Pengaturan harus tetap terbuka selama
   proses ini.)
4. Kembali ke layar utama Debugging nirkabel: di sana tertera **port koneksi**
   saat ini. Di app: isi port koneksi (atau kosongkan untuk pencarian mDNS),
   tap **Connect**. Status ADB-diri harus menjadi "tersambung". Bila muncul
   dialog "Allow wireless debugging?" di HP, izinkan (centang selalu izinkan).
5. Tap **Start**. Pantau log: helper harus boot (`WFDHELPER BOOT uid=2000`),
   lalu `WFD_SET_RESULT OK` — status app menyatakan iklan display AKTIF via
   helper shell. Bila yang muncul `WFD_SET_RESULT EXCEPTION SecurityException`,
   jalur ini mental di ROM ini dan buktinya ada di log.
6. Di HP sumber: matikan hotspot sementara (SoftAP bisa bentrok dengan P2P),
   buka pemilih wireless display (di Samsung: Quick Settings → **DeX** → mode
   TV/monitor). Lihat daftar display: apakah nama HP sink muncul?
7. Bila muncul dan dipilih: pantau log di HP sink — grup P2P terbentuk? Ada
   koneksi TCP masuk di 7236? Isi request pertamanya apa? Log itu menentukan
   desain fase RTSP.
8. Tap **Stop** untuk mengakhiri: helper membersihkan iklan WFD dan keluar.
   Pairing tetap tersimpan — sesi berikutnya cukup Connect (langkah 4–5),
   kecuali OS mematikan Debugging nirkabel setelah reboot (nyalakan lagi
   toggle-nya di langkah 2).
9. Ambil log lengkap bila perlu: `adb logcat -s WfdSink WfdHelper` dari HP sink.

## Prosedur tes v3 (Diagnostik Izin WFD)

1. Install MiracastReceiverProto.apk build v3 di HP yang mau dipetakan
   izinnya — **langsung timpa** instalasi v2 (package dan signature sama,
   tidak perlu uninstall; pairing ADB-diri dari v2 tetap tersimpan).
2. Nyalakan **Debugging nirkabel** seperti biasa, buka app, lalu **Connect**
   (pairing hanya bila belum pernah — bila sudah, langsung langkah ini).
   Tombol **Diagnostik Izin WFD** menjadi aktif begitu status ADB-diri
   "tersambung".
3. Tap **Diagnostik Izin WFD** sekali. Skrip berjalan di latar; log UI
   mengalir per bagian (`===BAGIAN 1===` sampai `===BAGIAN 6===`, ditutup
   `===DIAGNOSTIK SELESAI===` dan baris ringkasan "selesai: OK — N baris
   diterima"). Jangan tap lagi selama berjalan — tombolnya nonaktif.
4. **Screenshot seluruh log per bagian** (scroll dari atas): yang paling
   menentukan adalah BAGIAN 1 (baris XML mana yang menyebut
   `CONFIGURE_WIFI_DISPLAY`, dan di file XML mana), BAGIAN 2 (apakah
   `com.android.shell` memegangnya di perangkat ini), dan BAGIAN 3–4 (paket
   apa saja yang tercatat sebagai pemegang + yang `granted=true`).
5. Bila screenshot per bagian terlalu banyak, alternatifnya ambil logcat dari
   HP lain/PC: `adb logcat -s WfdDiag` memuat keluaran yang sama persis.
6. Selesai — diagnostik ini baca-saja; tidak ada state yang diubahnya.
   Alur sink v2 (Start/Stop) tidak terpengaruh.

## Catatan batas prototype

- `setWfdInfo()` dari app biasa adalah API publik mulai **Android 14 (API 34)**;
  di bawah itu app memakai jalur helper. Helper sendiri memanggil API yang sama
  lewat refleksi, jadi satu binary jalan di semua versi.
- Wireless Debugging adalah fitur standar Android 11+; di sebagian build OEM ia
  mati setelah reboot — app akan gagal Connect dan log menyatakannya, nyalakan
  lagi toggle-nya.
- Belum ada foreground service: selama tes gerbang, biarkan app di foreground dan
  layar HP menyala (beberapa ROM agresif mematikan background — itu urusan Fase 4
  riset).
- Tidak ada UIBC (input balik) — sesuai riset, Wireless DeX memang tidak memakai
  layar sentuh penerima; kontrol via touchpad di HP sumber atau mouse/keyboard BT.
