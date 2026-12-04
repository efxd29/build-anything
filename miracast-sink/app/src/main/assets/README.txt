Direktori aset app Miracast Receiver (Proto).

wfd-helper.dex TIDAK disimpan di direktori ini di repo. File itu dihasilkan
dari source Java di helper/ (WfdSinkHelper.java) oleh helper/build-helper.sh
(javac + d8 terhadap android.jar) dan disalin ke sini sebelum assembleDebug:

- Di CI: langkah "Build WFD helper dex" di workflow wfdsink menjalankan
  build-helper.sh, yang menyalin hasilnya ke app/src/main/assets/.
- Di lokal: jalankan helper/build-helper.sh (butuh JDK + Android SDK), lalu
  ./gradlew :app:assembleDebug seperti biasa.

Saat runtime, app membaca aset wfd-helper.dex, mendorongnya ke
/data/local/tmp/wfd-helper.dex di perangkat lewat koneksi ADB ke perangkat
sendiri, dan menjalankannya dengan app_process sebagai UID shell.
Lihat helper/README.md dan SHELL-WFD-RESEARCH.md.
