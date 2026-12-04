# Riset: Jalan Privileged (UID Shell) untuk `setWfdInfo` di Android 13

**Tanggal:** 2026-12-04
**Pertanyaan:** Di Android 13 (API 33), app biasa (`id.hirara.wfdsink`, uid 11101 di perangkat tes OPPO CPH2235) memanggil `WifiP2pManager.setWfdInfo(Channel, WifiP2pWfdInfo PRIMARY_SINK, …)` dan mental:

```
setWfdInfo melempar SecurityException: Wifi Display Permission denied for uid = 11101
```

Bisakah pekerjaan yang sama dilakukan oleh kode yang berjalan sebagai **UID shell (2000)** lewat `app_process` dari adb shell — dan bisakah app penerima meluncurkan helper semacam itu ke perangkatnya sendiri lewat Wireless Debugging?

**Verdict: LAYAK.** Izin yang dicek service adalah `CONFIGURE_WIFI_DISPLAY`, dan AOSP secara eksplisit memberikan izin itu ke `com.android.shell` — bahkan ada entri whitelist yang komentarnya menyebut persis skenario ini (CTS `ConcurrencyTest#testP2pSetWfdInfo`). Helper `app_process` yang memakai `WifiP2pManager` asli dari system context adalah jalur yang direkomendasikan; app meluncurkannya lewat koneksi ADB ke diri sendiri (pola klien ADB + pairing yang sudah terbukti di project `scrcpy-remote-mod`).

---

## 1. Izin apa yang sebenarnya dicek `setWfdInfo`

Sumber: AOSP `packages/modules/Wifi`, `service/java/com/android/server/wifi/p2p/WifiP2pServiceImpl.java`
(https://android.googlesource.com/platform/packages/modules/Wifi/+/519be9bc6d/service/java/com/android/server/wifi/p2p/WifiP2pServiceImpl.java)

Ada **dua titik penegakan**, keduanya memakai fungsi cek yang sama.

### 1a. Cek binder langsung — asal persis SecurityException yang teramati

```java
@Override
public void checkConfigureWifiDisplayPermission() {
    if (!getWfdPermission(Binder.getCallingUid())) {
        throw new SecurityException("Wifi Display Permission denied for uid = "
                + Binder.getCallingUid());
    }
}

private boolean getWfdPermission(int uid) {
    WifiPermissionsWrapper wifiPermissionsWrapper = mWifiInjector.getWifiPermissionsWrapper();
    return wifiPermissionsWrapper.getUidPermission(
            android.Manifest.permission.CONFIGURE_WIFI_DISPLAY, uid)
            != PackageManager.PERMISSION_DENIED;
}
```

- Izinnya adalah **`android.permission.CONFIGURE_WIFI_DISPLAY`** — bukan `NETWORK_SETTINGS`, bukan `NETWORK_STACK`.
- Ceknya adalah **status grant izin per-UID di PackageManager**, bukan whitelist UID di kode: `WifiPermissionsWrapper` mendelegasikan ke `IPackageManager.checkUidPermission(permission, uid)` (pola yang sama terlihat verbatim pada getter-getter saudaranya di `WifiPermissionsWrapper.java`, mis. `getAccessWifiStatePermission`: `return AppGlobals.getPackageManager().checkUidPermission(Manifest.permission.ACCESS_WIFI_STATE, uid);` — https://android.googlesource.com/platform/packages/modules/Wifi/+/b9b5dcd53d322c774cde1d3937623b178535381d/service/java/com/android/server/wifi/util/WifiPermissionsUtil.java).
- Method binder yang sama juga mengawal `setMiracastMode(int)`:

```java
@Override
public void setMiracastMode(int mode) {
    checkConfigureWifiDisplayPermission();
    mP2pStateMachine.sendMessage(SET_MIRACAST_MODE, mode);
}
```

### 1b. Cek di state machine untuk pesan `SET_WFD_INFO`

Pesan AsyncChannel `SET_WFD_INFO` diteruskan `ClientHandler` ke `P2pStateMachine`, dan di state aktif (mis. `InactiveState`) dicek lagi terhadap **UID pengirim pesan**:

```java
case WifiP2pManager.SET_WFD_INFO: {
    WifiP2pWfdInfo d = (WifiP2pWfdInfo) message.obj;
    if (!getWfdPermission(message.sendingUid)) {
        replyToMessage(message, WifiP2pManager.SET_WFD_INFO_FAILED,
                WifiP2pManager.ERROR);
    } else if (d != null && setWfdInfo(d)) {
        replyToMessage(message, WifiP2pManager.SET_WFD_INFO_SUCCEEDED);
    } else {
        replyToMessage(message, WifiP2pManager.SET_WFD_INFO_FAILED,
                WifiP2pManager.ERROR);
    }
    break;
}
```

(`DefaultState` melakukan cek yang sama dan menjawab `SET_WFD_INFO_FAILED`/`ERROR` bila izin tidak ada.) Konsekuensinya penting untuk desain helper: **yang dinilai adalah UID proses yang mengirim pesan** (`message.sendingUid`, diisi lapisan binder dari proses pengirim). Jadi helper harus *sendiri* yang membuka channel dan mengirim `SET_WFD_INFO` dari proses ber-UID 2000 — tidak bisa dititipkan lewat app.

### 1c. Syarat membuka channel-nya sendiri ringan

```java
@Override
public Messenger getMessenger(final IBinder binder) {
    enforceAccessPermission();   // ACCESS_WIFI_STATE
    enforceChangePermission();   // CHANGE_WIFI_STATE
    synchronized (mLock) {
        final Messenger messenger = new Messenger(mClientHandler);
        ...
        binder.linkToDeath(dr, 0);
        mDeathDataByBinder.put(binder, new DeathHandlerData(dr, messenger));
        ...
        mP2pStateMachine.sendMessage(ENABLE_P2P);
        return messenger;
    }
}
```

`getMessenger` hanya menuntut `ACCESS_WIFI_STATE` + `CHANGE_WIFI_STATE` (keduanya protection level *normal*) dan sebuah `IBinder` token milik klien yang di-`linkToDeath` — kematian token itulah yang memicu cleanup service (`close(binder)`).

---

## 2. Apakah UID shell (2000) lolos?

**Ya — dan ini bukan inferensi, melainkan konfigurasi eksplisit AOSP.**

### 2a. Shell mendeklarasikan izinnya

`frameworks/base/packages/Shell/AndroidManifest.xml` (paket `com.android.shell`, `android:sharedUserId="android.uid.shell"` → UID 2000) memuat, di antara uses-permission-nya:

```xml
<uses-permission android:name="android.permission.ACCESS_WIFI_STATE" />
...
<uses-permission android:name="android.permission.NETWORK_SETTINGS" />
<uses-permission android:name="android.permission.CHANGE_WIFI_STATE" />
...
<uses-permission android:name="android.permission.CONFIGURE_WIFI_DISPLAY" />
```

Sumber: https://cs.android.com/android/platform/superproject/main/+/main:frameworks/base/packages/Shell/AndroidManifest.xml;l=178

### 2b. Shell di-whitelist untuk izin signature|privileged itu

`CONFIGURE_WIFI_DISPLAY` ber-protectionLevel `signature|privileged`, jadi app privileged pun butuh whitelist. `frameworks/base/data/etc/privapp-permissions-platform.xml` memuat di dalam blok `<privapp-permissions package="com.android.shell">`:

```xml
<!-- Permission needed for CTS test - ConcurrencyTest#testP2pSetWfdInfo -->
<permission name="android.permission.CONFIGURE_WIFI_DISPLAY" />
```

Sumber: https://android.googlesource.com/platform/frameworks/base/+/refs/tags/aml_cbr_341311010/data/etc/privapp-permissions-platform.xml (blok `com.android.shell` mulai baris ~476; entri di atas ~baris 882–884; entri yang sama ada di `master`).

Komentar itu adalah bukti terkuat yang bisa diminta: **AOSP memberi `CONFIGURE_WIFI_DISPLAY` ke shell secara khusus supaya kode beridentitas shell dapat menjalankan skenario `setWfdInfo`** (CTS `ConcurrencyTest#testP2pSetWfdInfo` berjalan dengan identitas shell). Ditambah fakta bahwa `com.android.shell` ditandatangani platform key (sisi `signature` terpenuhi) dan terpasang sebagai priv-app (sisi `privileged` terpenuhi lewat whitelist di atas), maka `checkUidPermission(CONFIGURE_WIFI_DISPLAY, 2000)` = `PERMISSION_GRANTED`.

### 2c. Relevansinya ke `app_process` dari adb shell

Proses yang dijalankan adbd lewat `shell:` (termasuk `app_process`) berjalan dengan **UID 2000** dan identitas binder UID 2000. Cek service di §1 murni berbasis UID pemanggil/pengirim — tidak ada cek paket, signature file, atau argv. Jadi kode yang sama yang dari app biasa mental, dari proses `app_process` ber-UID shell akan lolos di kedua titik penegakan (§1a dan §1b). Pola menjalankan kode framework sebagai shell lewat `app_process` + `ServiceManager` sudah terbukti di perangkat user sendiri: scrcpy-server (`com.genymobile.scrcpy`) dijalankan persis dengan cara ini oleh app `scrcpy-remote-mod` dan mengakses API-API privileged (display, input, audio) tanpa masalah.

### 2d. Catatan kejujuran versi

- File service yang dikutip adalah `packages/modules/Wifi` AOSP (modul Mainline Wifi). Modul ini yang mengimplementasikan `WifiP2pServiceImpl` sejak Android 12; logika cek `CONFIGURE_WIFI_DISPLAY` + pengecualian persis `"Wifi Display Permission denied for uid = "` adalah kode yang sama yang menghasilkan error teramati di perangkat API 33 user — string errornya identik kata per kata.
- ColorOS adalah build OEM; modul Wifi Mainline pada perangkat Google-services umumnya kode AOSP yang dapat di-update lewat APEX, tapi tambalan OEM tidak bisa disingkirkan 100% dari dokumen. **Tes empiris satu kali di perangkat tetap wajib** — dan memang itulah fungsi helper di §3: membuktikannya, bukan mengasumsikannya.

---

## 3. Rancangan helper

Kode siap integrasi ada di `helper/` (lihat `helper/README.md`).

### 3a. Bentuk

Satu file Java tanpa dependensi selain framework: `id.hirara.wfdsink.helper.WfdSinkHelper`, di-compile ke `wfd-helper.dex`, didorong ke `/data/local/tmp/` dan dijalankan:

```
CLASSPATH=/data/local/tmp/wfd-helper.dex app_process /system/bin \
    id.hirara.wfdsink.helper.WfdSinkHelper --port 7236 --throughput 50
```

### 3b. Plumbing: pakai `WifiP2pManager` asli, jangan rakit protokol sendiri

Di dalam helper:

1. Ambil **system Context** dengan pola scrcpy-server:
   `ActivityThread.systemMain().getSystemContext()` (refleksi — API tersembunyi, dapat diakses dari `app_process` karena proses itu tidak tunduk pada hidden-API enforcement ala app).
2. `WifiP2pManager mgr = (WifiP2pManager) ctx.getSystemService(Context.WIFI_P2P_SERVICE)` — registry framework mengambil binder `IWifiP2pManager` dari `ServiceManager` ("wifip2p") untuk kita.
3. `Looper.prepareMainLooper()` lalu `Channel ch = mgr.initialize(ctx, Looper.getMainLooper(), listener)`.
4. Bangun `WifiP2pWfdInfo` (kelas publik): `setEnabled(true)`, `setDeviceType(DEVICE_TYPE_PRIMARY_SINK)`, `setSessionAvailable(true)`, `setControlPort(7236)`, `setMaxThroughput(50)`.
5. Panggil `mgr.setWfdInfo(ch, info, actionListener)` **via refleksi** — method ini `@SystemApi` (tersembunyi dari stub SDK) di API ≤33 dan publik mulai API 34; refleksi membuat satu binary jalan di keduanya.
6. `Looper.loop()` — helper **tetap hidup** selama sesi sink.

**Kenapa bukan binder mentah / Messenger rakitan sendiri?** Jalur itu mengharuskan meniru persis protokol `AsyncChannel` (handshake `CMD_CHANNEL_HALF_CONNECTED`/`FULLY_CONNECTED`, pesan `UPDATE_CHANNEL_INFO` berisi paket/feature-id/binder pemanggil, format `obj` pesan `SET_WFD_INFO`, kunci listener di `arg2`) — semua detail internal yang bisa bergeser antar versi framework dan antar OEM. Dengan memakai `WifiP2pManager` dari framework perangkat itu sendiri, klien dan service selalu versi yang sama persis; seluruh plumbing (termasuk `getMessenger(binder)` + `linkToDeath`) diurus kode yang memang ditulis untuk service tersebut. Jalur binder langsung **tidak lebih kuat** — gerbang izinnya sama — hanya lebih rapuh. Dinilai: **tidak dipilih**.

**Kenapa bukan sekadar memanggil method binder `checkConfigureWifiDisplayPermission()`?** Karena itu hanya *cek*, bukan *set*. Pekerjaan `setWfdInfo` yang sesungguhnya tetap terjadi lewat pesan channel (§1b) — dan pesan itu harus berasal dari proses ber-UID 2000, yang dipenuhi helper ini secara alami.

### 3c. Siklus hidup (penting)

- Service meng-`linkToDeath` binder channel helper (§1c). Bila helper mati, service menjalankan cleanup untuk klien itu; dan WFD info di `wpa_supplicant` tidak dibersihkan otomatis hanya karena klien mati. Karena itu helper **tidak boleh one-shot**: ia daemon selama sesi, dan saat menerima perintah `QUIT` (atau EOF di stdin karena koneksi ADB putus) ia lebih dulu mengirim `setWfdInfo` dengan `setEnabled(false)` untuk membersihkan iklan WFD, baru keluar.
- Protokol kontrolnya teks per baris lewat stdin/stdout dari stream `shell:` yang sama:
  - stdout helper: `WFDHELPER BOOT uid=2000`, `WFD_SET_RESULT OK`, `WFD_SET_RESULT FAIL reason=<n>`, `WFDHELPER BYE`.
  - stdin dari app: `SET_AVAILABLE`, `SET_UNAVAILABLE`, `QUIT`.
- App penerima tetap membuka channel-nya sendiri untuk discovery (`discoverPeers` adalah API publik yang tidak digerbang izin ini — terbukti dari log prototype: discovery OK, hanya `setWfdInfo` yang mental). Pembagian kerja akhir: **app = discovery + RTSP + UI; helper = satu-satunya pemegang `setWfdInfo`.**

### 3d. Risiko yang tersisa (dicatat, bukan disembunyikan)

1. **Tambalan ColorOS pada modul Wifi** — dimitigasi hanya oleh tes nyata (§2d).
2. **`getSystemService(WIFI_P2P_SERVICE)` dari system context di `app_process`** — pola ini dipakai luas (Shizuku, scrcpy memakai variannya); bila registry menolak di build tertentu, fallback-nya adalah mengambil `IWifiP2pManager` dari `ServiceManager` langsung dan membangun `WifiP2pManager` via konstruktornya — tetap tanpa merakit protokol Messenger manual.
3. **Wireless Debugging mati setelah reboot di sebagian build OEM** — app harus mendeteksi koneksi ADB gagal dan meminta user menyalakan ulang toggle-nya (lihat §4).
4. Helper berjalan selama sesi → konsumsi daya sebanding proses shell idle yang menunggu di `Looper.loop()` (negligible), dan ia mati otomatis bila stream ADB ditutup app.

---

## 4. App meluncurkan helper ke perangkatnya sendiri (ADB self-connection)

### 4a. Kelayakan: terbukti oleh codebase yang sudah ada

Project `~/workspace/scrcpy-remote-mod/src` sudah berisi klien ADB lengkap berbasis **libadb-android** (`third_party/libadb`, vendored) yang melakukan persis blok-blok yang dibutuhkan:

- **Pairing SPAKE2 dengan pairing code**: `AbsAdbConnectionManager.pair(int port, String pairingCode)` dan `pair(String host, int port, String pairingCode)` (`third_party/libadb/src/main/java/io/github/muntashirakon/adb/AbsAdbConnectionManager.java`).
- **Identitas persisten**: `app/.../adb/AdbIdentity.kt` — pasangan kunci RSA + sertifikat self-signed disimpan di penyimpanan privat app, sehingga pairing cukup **sekali**; koneksi berikutnya tinggal TLS connect (`A_STLS`, Android 11+ wireless debugging).
- **Koneksi + stream shell**: `app/.../adb/AdbDeviceConnection.kt` (`AbsAdbConnectionManager` subclass) dengan `openStream("shell:<command>")` / `runShellCommand(...)`, plus `openSync()`/`AdbSync.kt` untuk mendorong file (mekanisme yang sama yang dipakai app itu mendorong scrcpy-server ke perangkat target).
- **Penemuan port koneksi**: `NsdConnectionPortDiscovery.kt` — mDNS `_adb-tls-connect._tcp`, karena port wireless debugging berubah tiap kali diaktifkan.

Satu-satunya perbedaan dari pemakaian yang sudah terbukti itu: **targetnya adalah perangkat yang sama dengan app** (`127.0.0.1`). Itu pun pola yang dikenal luas (kelas app "local ADB" seperti LADB bekerja persis begini di Android 11+ stok): adbd perangkat mendengarkan di loopback juga, dan app menelpon dirinya sendiri. Tidak ada root, tidak ada PC, tidak ada perangkat kedua.

Alur teknis di app penerima (`helper/integration/SelfAdbWfdController.kt` adalah sketsa integrasinya):

1. Pastikan Wireless Debugging aktif; temukan port koneksi via mDNS (`_adb-tls-connect._tcp`) — bila belum pernah pairing, minta port pairing + kode dari user.
2. `pair(127.0.0.1, pairingPort, code)` (sekali saja), lalu `connect(127.0.0.1, connectPort)` (TLS).
3. Dorong `wfd-helper.dex` (aset APK) ke `/data/local/tmp/wfd-helper.dex` via sync.
4. Buka stream `shell:CLASSPATH=/data/local/tmp/wfd-helper.dex app_process /system/bin id.hirara.wfdsink.helper.WfdSinkHelper --port 7236 --throughput 50`, tahan stream tetap terbuka; baca baris status helper, tulis perintah (`SET_AVAILABLE`/`QUIT`) ke stdin-nya.

### 4b. Alur UX untuk user (5 langkah)

1. **Sekali saja:** buka Pengaturan → Opsi pengembang → nyalakan **Debugging nirkabel** di HP penerima.
2. **Sekali saja:** di app Miracast Receiver tap "Aktifkan helper" → app menampilkan kolom kode; buka menu Debugging nirkabel → "Pair device with pairing code", ketik 6 digit yang tampil ke app.
3. App tersambung ke ADB HP-nya sendiri, mendorong + menjalankan helper; status app menunjukkan "Helper shell aktif (uid 2000)".
4. Tap **Start** seperti biasa — kali ini iklan WFD PRIMARY_SINK disetel oleh helper dan lolos; discovery dan RTSP berjalan dari app.
5. Tap **Stop** — app memerintahkan helper membersihkan WFD info lalu keluar; pairing tetap tersimpan untuk sesi berikutnya (paling banter user hanya menyalakan ulang toggle Debugging nirkabel bila OS mematikannya setelah reboot).

---

## 5. Rekomendasi

**LAYAK — bangun sesuai rancangan §3 + §4.** Alasannya bertumpu pada source, bukan harapan:

1. Gerbangnya satu izin bernama (`CONFIGURE_WIFI_DISPLAY`), dicek per-UID terhadap PackageManager — tidak ada whitelist UID/merk di kode service.
2. UID 2000 memilikinya secara eksplisit dari AOSP (manifest Shell + whitelist privapp, dengan komentar CTS yang menyebut `testP2pSetWfdInfo`).
3. Seluruh plumbing klien tidak perlu dirakit: `WifiP2pManager` asli dari system context di `app_process` (pola scrcpy-server, terbukti di perangkat user).
4. Peluncurannya tidak butuh perangkat lain: klien ADB + pairing di `scrcpy-remote-mod` sudah membuktikan semua blok bangunannya; target loopback adalah variasi yang dikenal dari pola yang sama.

Langkah integrasi berikutnya: (a) build `wfd-helper.dex` di CI yang sama dengan APK; (b) jadikan `SelfAdbWfdController.kt` modul sungguhan di app (salin `third_party/libadb` + pola `AdbIdentity`/`AdbDeviceConnection` dari scrcpy-remote-mod); (c) tes empiris satu putaran di OPPO API 33 user: kriterium lolos = log app menampilkan `WFD_SET_RESULT OK` dari helper dan nama perangkat muncul di pemilih wireless display perangkat sumber.

## Referensi

- WifiP2pServiceImpl (AOSP packages/modules/Wifi): https://android.googlesource.com/platform/packages/modules/Wifi/+/519be9bc6d/service/java/com/android/server/wifi/p2p/WifiP2pServiceImpl.java
- WifiPermissionsUtil / WifiPermissionsWrapper (AOSP packages/modules/Wifi): https://android.googlesource.com/platform/packages/modules/Wifi/+/b9b5dcd53d322c774cde1d3937623b178535381d/service/java/com/android/server/wifi/util/WifiPermissionsUtil.java
- Manifest com.android.shell (AOSP frameworks/base): https://cs.android.com/android/platform/superproject/main/+/main:frameworks/base/packages/Shell/AndroidManifest.xml;l=178
- privapp-permissions-platform.xml (AOSP frameworks/base): https://android.googlesource.com/platform/frameworks/base/+/refs/tags/aml_cbr_341311010/data/etc/privapp-permissions-platform.xml
- Riset induk (konteks Miracast/Wireless DeX): `~/workspace/scrcpy-remote-mod/MIRACAST-SINK-RESEARCH.md`
- Kode helper: `helper/` di direktori ini.
