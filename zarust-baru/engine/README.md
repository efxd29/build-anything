# ZaRust Baru — engine

Bagian engine project ZaRust Baru. Host-nya Zalith Launcher 2
original 2.9.3 (bagian lain), workflow/fork baru total (bagian
lain). Folder ini hanya engine: nol campuran project lain, 0%
UI/flow karangan.

- Engine = port sendiri Horizon desktop original langsung, pin
  `0632bb989214233e82dcd837950a521c15d97d02` (nightly 2027-01-01,
  Minecraft 26.4.1), plus patch Android terdaftar
  `patches/0001-0005`. Upstream di-checkout CI ke
  `../upstream/horizon` (relatif folder ini), patch diterapkan
  `tools/apply-patches.sh`.
- Crate `zarust-baru`, lib name `minecraft` (hasil
  `libminecraft.so`; manifest host menunjuknya lewat
  `android.app.lib_name`). Entry `android_main` di `src/lib.rs`:
  Play dari host langsung boot engine di NativeActivity, tanpa
  menu/akun/layar download karangan.
- Argumen launch (`--game-dir`, `--home`, `--resources`,
  `--fullscreen`) disuntik lewat env `ZARUST_BARU_ARGS` (satu
  argumen per baris), dibaca patch 0002. Folder `.minecraft`
  launcher bisa ditunjuk eksplisit host lewat env opsional
  `ZARUST_BARU_MINECRAFT_DIR`.
- Storage user `/storage/emulated/0/ZaRust/` (fallback folder
  eksternal app-specific kalau Android menolak): `logs/`
  (log engine `logs/zarust-baru.log`), `crash-reports/`,
  `resourcepacks/`, `hmods/`, `config/`. Data besar
  (download/assemble) di internal app storage.
- Facts bundled: APK wajib membawa asset
  `assets/horizon-facts-26.4.1.zip` (dibuat CI dari pin yang sama
  lewat `tools/fetch-mojang-inputs.py` + horizon-prepare; file
  Mojang tidak pernah masuk repo/artifact). Engine mengekstraknya
  ke internal storage saat Play pertama.
- Prepared-first: resources yang sudah ter-assemble dipakai lagi;
  kalau belum, file game yang sudah disiapkan launcher di folder
  `.minecraft`-nya (probe berurutan: env
  `ZARUST_BARU_MINECRAFT_DIR`, `/storage/emulated/0/ZaRust/.minecraft`,
  `<internal>/.minecraft`, `<external-data>/.minecraft`,
  `<external-data>/ZaRust/.minecraft`) di-assemble Java-free
  langsung. Hanya kalau itu tidak ada/tidak lengkap, data resmi
  Mojang 26.4.1 di-download dari CDN resmi (streaming, resumable
  `.part` + HTTP Range, file lengkap dipertahankan) lalu
  di-assemble. Progress download hanya tercatat di log; tidak ada
  UI progress karangan.
- Fullscreen JNI di `src/lib.rs`: immersive system bars, layout
  masuk cutout, keep screen on, di window NativeActivity.
- Input kontrol original host: simbol JNI `CallbackBridge`
  (`Java_org_lwjgl_glfw_CallbackBridge_*`) tetap persis — itu API
  host Zalith Launcher 2 original — dan diteruskan ke antrian
  input engine (patch 0005). Tampilan/layout/default kontrol
  tidak diubah.
- Guard anti-campuran: `tools/guard-no-mixing.py` gagal keras
  kalau string project lain / layar download karangan muncul di
  source kita (seluruh folder ini + baris tambahan patch; baris
  hapus/konteks patch adalah teks upstream yang dibuang/dijangkar,
  bukan source kita). Jalankan di CI sebelum build.
- Patch apply toleran rebase kecil: `git apply --check` dulu,
  fallback satu kali `git apply --3way`, konflik nyata = gagal
  keras dan tree upstream di-reset bersih ke pin. Jalur `--3way`
  butuh blob asli di checkout, jadi CI wajib fetch full history
  (`fetch-depth: 0`), bukan shallow clone.

Belum terbukti (jujur): patch 0001-0005 ditulis dari konteks pin
sebelumnya dan belum pernah di-apply ke pin `0632bb9` di sini
(tidak ada checkout upstream di folder ini); apply pertama di CI
yang membuktikan, dengan toleransi `--3way` untuk drift kecil.
Boot, tombol overlay in-game, login, dan masuk world juga belum
terbukti sampai build pertama dites di HP.
