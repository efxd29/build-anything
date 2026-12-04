# WFD Sink Helper (app_process, UID shell)

Helper kecil yang melakukan satu hal yang tidak bisa dilakukan app penerima
di Android ≤ 13: **`WifiP2pManager.setWfdInfo()`** untuk mengiklankan
perangkat sebagai WFD PRIMARY_SINK. Dasar hukumnya ada di
`../SHELL-WFD-RESEARCH.md`: service menggerbang API itu dengan izin
`CONFIGURE_WIFI_DISPLAY` per-UID, dan UID shell (2000) memegang izin itu
secara eksplisit di AOSP — sedangkan uid app biasa tidak.

## Isi

- `src/id/hirara/wfdsink/helper/WfdSinkHelper.java` — seluruh helper (satu file,
  tanpa dependensi di luar framework).
- `build-helper.sh` — compile ke `wfd-helper.dex` (javac + d8, tanpa Gradle).
- `integration/SelfAdbWfdController.kt` — sketsa sisi app: koneksi ADB ke
  perangkat sendiri (pairing + TLS, pola libadb dari scrcpy-remote-mod),
  mendorong dex, menjalankan helper, dan mengontrolnya lewat stdin/stdout.

## Build

```bash
./build-helper.sh   # menghasilkan wfd-helper.dex + menyalinnya ke app/src/main/assets/
```

Di CI (GitHub Actions yang sama dengan APK), langkahnya identik: setup JDK +
Android SDK (platform android-36), jalankan skrip ini — skrip menyalin
`wfd-helper.dex` ke `app/src/main/assets/wfd-helper.dex` — lalu `assembleDebug`
membundelnya sebagai aset APK supaya app bisa mendorongnya ke perangkat saat
runtime. File dex itu artefak build: tidak disimpan di repo (lihat
`.gitignore`), dan workflow memverifikasi keberadaannya di dalam APK.

## Menjalankan (dilakukan app lewat stream `shell:` ADB)

```
CLASSPATH=/data/local/tmp/wfd-helper.dex app_process /system/bin \
    id.hirara.wfdsink.helper.WfdSinkHelper --port 7236 --throughput 50
```

Argumen: `--port` = control port RTSP yang diiklankan di WFD IE (harus sama
dengan port listener RTSP app, default 7236), `--throughput` = max throughput
Mbps yang diiklankan (default 50).

## Protokol (teks per baris)

Dari helper (stdout):

| Baris | Arti |
|---|---|
| `WFDHELPER BOOT uid=2000 pid=<n> port=7236 throughput=50` | helper hidup; cek uid-nya 2000 |
| `WFD_SET_RESULT OK enabled=true sessionAvailable=true` | setWfdInfo diterima service |
| `WFD_SET_RESULT FAIL reason=<n>` | service menolak di jalur pesan (0=ERROR, 1=P2P_UNSUPPORTED, 2=BUSY) |
| `WFD_SET_RESULT EXCEPTION SecurityException: Wifi Display Permission denied for uid = <n>` | gerbang izin menolak — uid proses ini bukan pemegang CONFIGURE_WIFI_DISPLAY |
| `WFDHELPER BYE` | helper selesai keluar bersih |

Ke helper (stdin):

| Perintah | Efek |
|---|---|
| `SET_AVAILABLE` | setWfdInfo: sink aktif, session available |
| `SET_UNAVAILABLE` | setWfdInfo: sink aktif, session tidak available |
| `PING` | dibalas `PONG` (cek hidup) |
| `QUIT` | matikan iklan WFD (enabled=false), lalu keluar |
| *(EOF)* | sama seperti `QUIT` — helper tidak boleh yatim saat app/koneksi mati |

## Catatan siklus hidup

- Helper **daemon selama sesi**, bukan one-shot: service meng-`linkToDeath`
  binder channel-nya, dan iklan WFD di supplicant hanya berubah lewat
  setWfdInfo berikutnya — karena itu pembersihan eksplisit saat QUIT itu wajib.
- Pembagian kerja dengan app: app tetap memegang discovery
  (`discoverPeers` — API publik, tidak digerbang izin ini), listener RTSP,
  dan UI. Helper hanya memegang `setWfdInfo`. Nama perangkat P2P tetap urusan
  app/sistem (nama bawaan perangkat sudah sah untuk discovery).
- Helper tidak menyimpan state apa pun; membunuhnya kapan pun aman selama
  app mengirim `QUIT` atau menutup stream (EOF memicu pembersihan yang sama).
