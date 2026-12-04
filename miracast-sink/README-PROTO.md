# Miracast Receiver (Proto) — WFD Sink Prototype

Prototype penerima Miracast / Wi-Fi Display (WFD) sink generik untuk HP Android,
gerbang pertama menuju **Wireless DeX asli Samsung**. Mengikuti riset di
`~/workspace/scrcpy-remote-mod/MIRACAST-SINK-RESEARCH.md` (Fase 1 + awal Fase 2).

> **Koreksi arah (2026-12-04, perintah user):** app ini dipakai di BANYAK device
> berbeda, jadi tidak ada asumsi/branding khusus perangkat tertentu di dalam app:
> nama tampil netral "Miracast Receiver (Proto)" (bukan "DeX Receiver" — Wireless DeX
> Samsung hanya target tes pertama, sink ini penerima Miracast umum); nama perangkat
> P2P yang diiklankan diambil dari sistem (Settings.Global device name / Build.MODEL),
> bukan nama hardcode; tidak ada logika khusus merk/model — kemampuan dideteksi saat
> runtime (WFD info tersedia atau tidak), dan perangkat sumber boleh merk apa pun.

- Package: `id.hirara.wfdsink`
- Nama tampil: **Miracast Receiver (Proto)**
- Versi: 0.1-proto (versionCode 1)
- minSdk 26, targetSdk 36, compileSdk 36
- AGP 8.13.2 / Kotlin 2.4.20 / Gradle 8.14.5 — sama persis dengan project
  scrcpy-remote-mod, jadi CI tidak perlu penyesuaian.
- **Dependency: nol.** Semua API yang dipakai adalah API framework Android.

## Cakupan prototype (gerbang 1 + 2 saja — TANPA decode video)

1. **Gerbang 1 — Discovery.** App mengiklankan diri sebagai WFD **PRIMARY_SINK** lewat
   API publik `WifiP2pWfdInfo` + `WifiP2pManager.setWfdInfo()` (enabled, session
   available, control port 7236, max throughput 50 Mbps), lalu menjalankan
   `discoverPeers()` terus-menerus.
   - **Lolos bila:** nama perangkat ini muncul di pemilih wireless display perangkat
     sumber (tes pertama: Wireless DeX Samsung).
   - **Gagal bila:** tidak muncul setelah 2–3 kali scan → jalur ini mati, berhenti.
2. **Gerbang 2 — Bukti negosiasi.** ServerSocket TCP di port **7236** (port RTSP WFD)
   menerima koneksi dan **mencatat semua bytes mentah** yang masuk (teks + hexdump
   ringkas) ke layar dan logcat. Prototype ini sengaja **tidak membalas protokol apa
   pun** — balasan RTSP M1–M7 dirancang di fase berikutnya dari log yang terkumpul,
   sesuai riset (mengarang respons setengah benar hanya mengaburkan bukti).

## Cara kerja app

Satu Activity (`MainActivity`), UI dibangun dari kode (tanpa XML layout):

- **Status text besar** di atas: status sink + nama P2P perangkat sendiri.
- **Tombol Start:** minta izin yang dibutuhkan Android modern
  (`NEARBY_WIFI_DEVICES` di API 33+, `ACCESS_FINE_LOCATION` di API ≤32), lalu:
  1. Mencoba menyetel nama perangkat P2P ke **nama perangkat dari sistem**
     (Settings.Global device name, fallback Build.MODEL) via refleksi `setDeviceName`.
     API itu tersembunyi (khusus sistem); bila ditolak framework, kegagalannya
     **dicatat di log UI** dan app lanjut dengan nama bawaan perangkat —
     nama bawaan tetap sah untuk gerbang discovery.
  2. `setWfdInfo()` dengan profil sink di atas.
  3. Menyalakan RTSP listener di port 7236.
  4. `discoverPeers()`.
- **Tombol Stop:** `stopPeerDiscovery()`, matikan listener, set WFD
  `sessionAvailable=false`.
- **BroadcastReceiver** untuk `WIFI_P2P_STATE_CHANGED / PEERS_CHANGED /
  CONNECTION_CHANGED / THIS_DEVICE_CHANGED` — semua dicatat.
- Setiap peer yang terlihat dicatat lengkap: nama, alamat MAC P2P, status, dan info
  WFD-nya (tipe source/sink, control port) — dari sini terlihat perangkat sumber
  muncul sebagai `WFD_SOURCE` atau tidak.
- Saat grup P2P terbentuk, dicatat: `groupFormed`, siapa group owner, dan alamat
  group owner — alamat inilah yang akan dipakai source untuk membuka RTSP.
- Semua kejadian penting ganda: **logcat tag `WfdSink`** + log scroll di layar
  (maks 300 baris terakhir).

File kode hanya dua:

| File | Isi |
|---|---|
| `app/src/main/java/id/hirara/wfdsink/MainActivity.kt` | UI, izin, receiver P2P, setWfdInfo, discovery, logging |
| `app/src/main/java/id/hirara/wfdsink/RtspListener.kt` | ServerSocket 7236, catat bytes masuk (teks + hexdump), tanpa balasan |

## Struktur file project

```
miracast-sink/
├── wfdsink.yml                  ← file workflow CI (lihat catatan push di bawah)
├── README-PROTO.md
├── .gitignore
├── settings.gradle.kts
├── build.gradle.kts
├── gradle.properties
├── gradlew, gradlew.bat
├── gradle/
│   ├── libs.versions.toml
│   └── wrapper/
│       ├── gradle-wrapper.properties
│       ├── gradle-wrapper.jar       (lokal; ke repo dikirim sebagai .b64)
│       └── gradle-wrapper.jar.b64   (sidecar base64 untuk push)
└── app/
    ├── build.gradle.kts
    └── src/main/
        ├── AndroidManifest.xml
        └── java/id/hirara/wfdsink/
            ├── MainActivity.kt
            └── RtspListener.kt
```

## Cara build (CI)

File `wfdsink.yml` adalah workflow GitHub Actions siap pakai, meniru pola
`scrcpy-remote-mod.yml`: checkout → restore `*.b64` → JDK 17 → SDK android-36 →
`:app:assembleDebug` → verifikasi badging `id.hirara.wfdsink` → publish Release
`wfdsink-build-<nomor>` berisi **MiracastReceiverProto.apk**. Trigger: push ke path
`miracast-sink/**` + `workflow_dispatch`.

Di repo, file ini harus diletakkan sebagai `.github/workflows/wfdsink.yml`
(file workflow tidak bisa di-push lewat konektor GitHub — jalur yang sama seperti
workflow scrcpy-remote-mod sebelumnya).

## Daftar persis file yang harus di-push ke efxd29/build-anything, subfolder `miracast-sink/`

Semua path relatif terhadap subfolder `miracast-sink/` di repo:

1. `settings.gradle.kts`
2. `build.gradle.kts`
3. `gradle.properties`
4. `.gitignore`
5. `README-PROTO.md`
6. `gradlew`
7. `gradlew.bat`
8. `gradle/libs.versions.toml`
9. `gradle/wrapper/gradle-wrapper.properties`
10. `gradle/wrapper/gradle-wrapper.jar.b64` — **bukan** file `.jar`-nya langsung;
    langkah "Restore binary files from base64 sidecars" di workflow akan
    merekonstruksinya menjadi `gradle-wrapper.jar` sebelum build.
11. `app/build.gradle.kts`
12. `app/src/main/AndroidManifest.xml`
13. `app/src/main/java/id/hirara/wfdsink/MainActivity.kt`
14. `app/src/main/java/id/hirara/wfdsink/RtspListener.kt`

Dan satu file di luar subfolder itu: `wfdsink.yml` →
`.github/workflows/wfdsink.yml` di root repo (jalur web GitHub, seperti sebelumnya).

## Prosedur tes gerbang (ringkas, dari riset Fase 0–2)

Skenario tes pertama memakai HP user saat ini (sink di Reno, sumber Wireless DeX di
Galaxy Note 20) — tapi app-nya sendiri generik dan tes yang sama berlaku untuk
pasangan perangkat Android/Miracast lain.

1. Install MiracastReceiverProto.apk di HP sink, buka, tekan **Start**, berikan izin.
2. Di HP sumber: matikan hotspot sementara (SoftAP bisa bentrok dengan P2P), buka
   pemilih wireless display (di Samsung: Quick Settings → **DeX** → mode TV/monitor).
3. Lihat daftar display di HP sumber: apakah nama HP sink (nama P2P perangkat dari
   sistem) muncul?
4. Bila muncul dan dipilih: pantau log di HP sink — grup P2P terbentuk? Ada koneksi
   TCP masuk di 7236? Isi request pertamanya apa? Log itu menentukan desain fase RTSP.
5. Ambil log lengkap bila perlu: `adb logcat -s WfdSink` dari HP sink.

## Catatan batas prototype

- `setWfdInfo()` adalah API publik mulai **Android 14 (API 34)**. Di bawah itu,
  pemanggilan bisa ditolak framework — app menangkap dan mencatatnya di log, jadi
  hasil tes di perangkat nyata tetap terbaca jelas.
- Belum ada foreground service: selama tes gerbang, biarkan app di foreground dan
  layar HP menyala (beberapa ROM agresif mematikan background — itu urusan Fase 4
  riset).
- Tidak ada UIBC (input balik) — sesuai riset, Wireless DeX memang tidak memakai
  layar sentuh penerima; kontrol via touchpad di HP sumber atau mouse/keyboard BT.
