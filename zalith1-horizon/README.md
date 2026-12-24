# Minecraft (Zalith 1 + Horizon Rust)

Label aplikasi: **Minecraft**.

- Shell/UI/fitur **Zalith 1 utuh persis** (1.4.1.4, archived upstream
  `ZalithLauncher/ZalithLauncher`), supaya Ben bisa modifikasi tampilannya
  sendiri nanti. Yang diubah hanya yang diperintah Ben di bawah.
- Mesin Java/JVM **dihapus total**: JRE 8/17/21/25, Caciocavallo, LWJGL,
  `jre_lwjgl3glfw`, jni JVM launcher, renderer GL4ES/OSMesa/ANGLE/VirGL.
  Tidak ada sisa mesin Java di hasil akhir.
- Mesin game: **Horizon Rust desktop asli original**, Nightly paling baru
  saat mulai: **Nightly 2026-12-23 `4d72ee1`**
  (commit `4d72ee15124290ff73153c4e6ae696e730b69484`), **Minecraft 26.4.1**.
  Engine **tertanam di APK** (`libhorizon_android.so`), bukan download lagi.
  Yang diunduh belakangan hanya data hasil prepare dari file Minecraft
  milik Ben sesudah login Microsoft resmi. File Mojang tidak pernah
  diunggah ke GitHub.
- **Satu versi saja 26.4.1**: menu *Install new version* dihapus
  (`InstallGameFragment` + `VersionSelectorFragment` dicabut, tombolnya
  disembunyikan di Version Management). Tidak ada pilihan versi lain.
- Fokus Nightly dulu. Job pantau versi Horizon terbaru + port ulang tiap
  update (Nightly, nanti stable) adalah pekerjaan lanjutan terpisah.
- Signing tetap alias `efxd29`. Workflow proyek ini sendiri:
  `ci/zalith1-horizon.yml`. Zip source menyertai tiap APK.
- Jangan kirim APK percobaan ke Ben; buktikan dulu title/world di sisi kita.

Status jujur: lihat `docs/01-audit-status.md`. Belum bisa dimainkan.
