# Rencana Port Tahap 1 — Minecraft (Zalith Reborn + Horizon)

Tanggal audit: 2026-12-27. Acuan: `PRD.md` di folder ini (sha256
`882ad5c2000e7caae1db33ddf24663ecadf3d840aa3d961f3d1b6da967c6c050`).
Sumber mesin satu-satunya: repo resmi https://github.com/horizon-rust/horizon
(LGPL-3.0-or-later, `Cargo.toml:98-101` workspace package; README lisensi di
`README.md` bagian bawah). Tidak ada kode diambil dari ZaRust, port Android
orang lain, atau project Minecraft lama — folder-folder itu tidak dibuka.

Path bukti di bawah relatif terhadap clone
`upstream/horizon/` kecuali disebut lain. Clone: partial clone
(`--filter=blob:none`), 455 MB di disk, ruang bebas saat clone 138 GB.
Checkout clone adalah `main` HEAD
`d586e2fccfb674c6a275b197afe5a36ec8d92580` (2026-12-27T09:43Z) — **bukan**
pin nightly (lihat §1). Audit arsitektur membaca tree main itu; sebelum
Tahap 2 dimulai, pin nightly harus dibekukan dan selisih main↔pin untuk
file-file yang disentuh rencana ini diverifikasi ulang di CI (di mesin ini
clone hanya dibaca sebagai teks; tidak ada git/build/test dijalankan di
dalamnya karena security notice runtime atas konten clone).

---

## 1. Pin nightly 26.4.1

- Nightly resmi terbaru per 2026-12-27: **Nightly 2026-12-25 · 0342a42**,
  commit penuh `0342a42bd8279d6d5ba4b06ef6f3271b797f5667`.
  Bukti: halaman rilis resmi `releases/tag/nightly` berjudul
  "Nightly 2026-12-25 · 0342a42", menyatakan source-nya commit `0342a42`
  yang disimpan permanen sebagai tag `nightly-source/2026-12-25-0342a42`;
  `git ls-remote` mengonfirmasi `refs/tags/nightly` dan
  `refs/tags/nightly-source/2026-12-25-0342a42` sama-sama menunjuk commit
  itu, dan tidak ada tag `nightly-source/*` yang lebih baru.
- Pemetaan "26.4.1" ke pin itu: repo pada era ini menargetkan Minecraft
  **26.4.1** — `README.md:9` "Minecraft 26.4.1, rewritten from scratch in
  Rust"; konstanta `VERSION_ID/VANILLA_VERSION = "26.4.1"`,
  `PROTOCOL_VERSION = 779`, `DATA_VERSION = 5141`, `JAVA_VERSION = 25`
  (`crates/horizon-core/src/version.rs:1-21`); pin prepare
  `research-lock.json:3` `"version": "26.4.1"`, `java_major: 25`
  (`research-lock.json:10`); tabel packet "protocol 779 (26.4.1)"
  (`crates/horizon-protocol/src/ids.rs:1`). Catatan: sebagian docs basi
  masih menyebut 26.3 sebagai pin (`docs/version-ports.md:12`,
  `docs/status.md:7`) dan `docs/native-client.md` menyebut protokol 778
  untuk 26.4 — kode (779) yang menang.
- Mekanisme nightly: sejak 2026-10-28 hanya ada rilis Nightly, tidak ada
  tag `vX.Y.Z` (`docs/versioning.md:10-13`); isi nightly = commit main
  terpilih plus PR pilihan reviewer yang digabung berurutan
  (`.github/workflows/nightly-build.yml:3-9`); publish men-tag commit-nya
  `nightly-source/<date>-<short>` dan tag itu **tidak pernah di-prune**
  (`docs/release-flow.md:845-848`, `nightly-build.yml:29-31`). Sejak
  2026-11-15 pemicunya **manual saja**, tidak ada jadwal
  (`nightly-build.yml:37-39`) — jadi pantauan 10 menit PRD §4 memang perlu,
  nightly baru muncul tidak menentu. Jangkar pantauan: tag
  `refs/tags/nightly` + tag `nightly-source/*` terbaru.
- **26.3 (untuk Tahap 7):** 26.3 bukan pin lagi. Ia hidup di main hanya
  sebagai adapter protokol server lama (protocol 777,
  `crates/horizon-protocol/src/adapter/v26_3.rs:1-7`; client 26.4.1 bisa
  masuk server 26.3, `docs/native-client.md:229-236`) dan pengecualian
  paket mod 26.3 → 26.4.1 dengan catatan "26.4 never shipped as a nightly,
  so 26.3 players move straight to 26.4.1"
  (`docs/modding/src/reference/registry-index.md:11-19`). Entri 26.3 PRD
  karena itu harus diambil dari commit nightly era 26.3 lewat tag
  `nightly-source/*` lama. **Tag/tanggal nightly 26.3 terakhir belum
  terverifikasi di Tahap 1** (tidak ada di teks repo; menentukannya perlu
  memeriksa `research-lock.json`/`version.rs` per tag — dikerjakan di
  Tahap 7, bukan ditebak sekarang).

## 2. Arsitektur desktop (dari source)

### Workspace / crate map
Workspace root `Cargo.toml:3-95` berisi ±80 crate; `launcher/` dan
`crates/horizon-telemetry-server` workspace terpisah (`Cargo.toml:2`).
Edition 2024, `rust-version = "1.95"` (`Cargo.toml:98-101`); CI memakai
Rust 1.99.1 (`tools/ci/rust-version`). Peta crate resmi:
`docs/architecture.md:91-176`. Yang menentukan port:

| Crate | Peran (bukti) |
|---|---|
| `horizon-game` | Entry platform; `[[bin]] name="horizon-client"` (`crates/horizon-game/Cargo.toml:25-27`), `main` tipis (`src/main.rs:9-14`) → `horizon_game::main()` (`src/lib.rs:54-65`) |
| `horizon-official` | Executable resmi; register hook lalu `horizon_game::main()` (`crates/horizon-official/src/main.rs:7-13`). Discord presence hanya dari sini |
| `horizon-client` | Gameplay + startup, library saja (`Cargo.toml:7-8`); `entry::prepare()` membaca argv (`src/entry.rs:24-51`) |
| `horizon-client-lib` | Sistem client reusable; sumbernya file di dalam horizon-client (`Cargo.toml:15-16`) |
| `horizon-client-render` | World data, rendering, layar/HUD/menu (`Cargo.toml:7`) — termasuk modul Starling, lihat §3.0 |
| `horizon-client-input` | Keybind, mouse, clipboard, window options (`Cargo.toml:7`) |
| `horizon-client-core` | Lapisan bawah: teks/lang/NBT/registry (`Cargo.toml:7`) |
| `horizon-world`, `horizon-gameplay`, `horizon-items`, `horizon-command` | Simulasi/logika vanilla |
| `horizon-protocol` | Protokol 779: codec, framing, enkripsi (`docs/architecture.md` tabel crate) |
| `horizon-assets` | Dekode resource: model, baking, atlas |
| `horizon-prepare` | Membangun resources dari instalasi Minecraft pemain (§2.5) |
| `horizon-mod-*` | Mod API/host/wasm/package (§2.9) |
| `horizon-threads` | Pool job bersama + allocator mimalloc |
| `horizon-platform`/`horizon-hooks` | Seam platform↔engine (`docs/layers.md`) |
| `launcher/` | Launcher desktop GPUI, **bukan** bagian build game (`launcher/README.md:5-6`); tidak dibutuhkan client (§2.8) |

### Entry point & argumen
`horizon_game::main()` → `horizon_client::entry::prepare()` (parse argv
lewat `LaunchArguments::for_command`, validasi `game::Options`) →
`horizon_mod_host::main_with(...)` (`crates/horizon-game/src/lib.rs:54-65`,
`crates/horizon-client/src/entry.rs:24-51`). Holder mode hanya
linux/macos/windows (`entry.rs:25,42-45`).
Argumen penting (help di
`crates/horizon-client/src/game/runtime/launch_options.rs:273`):
`--game-dir` (saves/options/packs/mods; default cwd), `--resources`
(hasil prepare), `--home` (logs/crash; default `$HORIZON_HOME` lalu folder
data platform), `--player-dir`, `--width/--height` (1280×720),
`--fullscreen`, `--render-distance`, `--world`, `--seed`,
`--server HOST[:PORT]`, `--name`, `--session-file`/`--session-stdin`,
`--creative`, `--headless`, `--offscreen`, `--control`.
**Di Android tidak ada argv proses** — nilai-nilai ini harus disuntikkan
dari dalam app (mekanismenya belum ada di upstream; pekerjaan Tahap 2).

### Window / event loop
**winit 0.30.13** di semua crate client (`crates/horizon-client/Cargo.toml:63`,
render `:72`, input `:14`); tidak ada glfw. SDL3 0.23 + gilrs 0.11 hanya
controller (feature `controllers`, `horizon-client/Cargo.toml:91-92`).
Model `ApplicationHandler`: `EventLoop::new()?.run_app(&mut app)`
(`crates/horizon-client/src/game/runtime/resource_loader.rs:440`), window
dibuat di `resumed()` (`window_handler.rs:631,675-678`; loading screen
`loading_screen.rs:129-147`), min size 320×240 logical
(`crates/horizon-client-input/src/window.rs:807`). Control flow campuran
Poll/WaitUntil(16 ms)/Wait (`game/runtime/event_loop.rs:14-21`).
Fullscreen borderless/exclusive state machine sendiri
(`horizon-client-input/src/window.rs:388-478`). Resize →
`renderer.resize` (`startup_menu.rs:1273-1276`).
**`WindowEvent::ScaleFactorChanged` tidak ketemu** di `crates/` — DPI
hanya lewat ukuran fisik Resized; risiko saat rotasi/fold.

### Grafis
**wgpu 31.0.1** `default-features=false`, feature
`std,vulkan,metal,wgsl,naga-ir` (`horizon-client/Cargo.toml:62`); Windows
tambah `dx12` (`:113`), non-Apple tambah `gles` (`:128`). Urutan Auto
non-Windows/non-Apple: **Vulkan → GL**
(`crates/horizon-client-render/src/gfx/device.rs:97-127`). Surface dari
`Arc<Window>` winit langsung (`device.rs:941`). Shader utama **WGSL**
(`gfx.rs:52,89,126`); GLSL hanya shader pack eksternal diterjemahkan naga
(`crates/horizon-shaders/src/glsl.rs:6`). Patch vendored wajib ikut:
`third_party/wgpu-hal`, `naga`, `pp-rs`, `libmimalloc-sys`
(`Cargo.toml:116-141`) — termasuk blit depth/stencil GLES dan error Vulkan
device. Graphics benchmark/title options menyebut API per OS
(`docs/native-client.md:15-19`).

### Input keyboard/mouse
Semua lewat winit: `KeyboardInput` physical+logical key
(`window_handler.rs:53-64,747-762`), binding default `KeyCode` winit
(`crates/horizon-client-input/src/actions.rs:38-77`), raw mouse motion
`DeviceEvent::MouseMotion` (`window_handler.rs:786,803`), grab
Locked→Confined→None + cursor hide
(`game/interface/pointer_capture.rs:316-361`). IME ditangani
(`window_handler.rs:93,129,266`; `set_ime_allowed` hanya saat field fokus,
`game/interface/ime.rs:48-63`) — tapi NativeActivity tanpa Java tidak
menyediakan keyboard layar; PRD memang menyuruh membuat sendiri.
Clipboard **arboard 3.6.1** hanya non-Android/iOS
(`horizon-client-input/Cargo.toml:18-20`); di Android fallback-nya
clipboard internal game saja (`src/clipboard.rs:7,155`).

### Audio
**cpal 0.16** opsional feature `audio`
(`crates/horizon-client-render/Cargo.toml:49,86`); mixer sendiri meniru
OpenAL (`src/audio.rs:1-7`), output `cpal::default_host()` +
`build_output_stream` (`audio.rs:2319,2359`). Backend desktop: ALSA/
CoreAudio/WASAPI. **Backend Android tidak disebut/dibuktikan di repo**,
dan CI Android memakai `--no-default-features` sehingga audio tidak ikut
dicek (§3.0). Format: Ogg/Vorbis saja (symphonia,
`horizon-client-render/Cargo.toml:68`). `HORIZON_NO_AUDIO` mematikan
output (`audio.rs:2400-2407`).

### Filesystem / aset / prepare
- Game dir default = cwd (`launch_options.rs:92-94,168-172,273`);
  `HORIZON_HOME`/`--home` hanya logs+crash, urutan `--home` >
  `HORIZON_HOME` > `data_dir()/horizon`
  (`crates/horizon-client-render/src/logging.rs:92-101`). Data dir dihitung
  manual tanpa crate dirs di game: Windows APPDATA, macOS Application
  Support, selain itu XDG/`~/.local/share`, fallback temp
  (`crates/horizon-mod-package/src/selection/context.rs:9-26`) — **di
  Android cabang terakhir jatuh ke temp_dir; wajib override**.
- `options.txt` format vanilla `key:value` di player dir
  (`horizon-client-render/src/options_file.rs:1-4`); setting Horizon di
  file samping (`horizon-extras.txt`, `horizon-graphics.txt`,
  `horizon-controller.txt`, `horizon-touch.json`, `horizon-player.txt`).
- Saves `saves/<world>/` format **Anvil vanilla 26.4** default
  (`crates/horizon-client/src/save.rs:1-9`); format native hanya opt-in
  `HORIZON_NATIVE_CHUNKS=1`. Resource pack `resourcepacks/`, shader pack
  `shaderpacks/`. Logs `logs/latest.log` format log4j vanilla, arsip
  maks 7/hari (`logging.rs:1-18`); crash
  `crash-reports/crash-<tgl>-client.txt` (`crates/horizon-client-render/src/crash.rs:130,156-158`).
- Resources dicari di `resources/` sebelah executable atau
  `.local/horizon-client/<versi>` (`launch_options.rs:215-220`) — di
  Android `--resources` wajib menunjuk folder data app.
- **horizon-prepare**: input = instalasi Minecraft Java Edition 26.4.1
  pemain yang sudah dimainkan sekali + server jar 26.4.1 yang diunduh
  pemain sendiri (preparer tidak pernah mengunduhnya,
  `docs/native-client.md:159-161`), atau file dinamai satu-satu
  (`--version-json/--client-jar/--libraries-dir/--assets-dir`,
  `docs/native-client.md:153-157`), semua diverifikasi pin
  `research-lock.json`. Mode normal menjalankan data generator vanilla +
  exporter Java kecil → butuh **Java 25 runtime** (JDK hanya untuk
  development/exporter berubah, `crates/horizon-prepare/src/main.rs:69-70`);
  beban prepare segar ±1,06 GB RAM, 5 JVM (`docs/launcher-preparation.md:40-69`)
  — jelas bukan untuk HP. Output folder file lepas
  `.local/horizon-client/26.4.1/` (assets+data ekstrak jar, tabel
  exporter, `horizon-resources.json`, stamp `horizon-prepare.json`),
  23.204 file resource per run (`docs/launcher-preparation.md:84`);
  **ukuran total output tidak dinyatakan di repo** — diukur saat prepare
  pertama di CI. Sounds terpisah ±380 MB dari asset store
  (`docs/native-client.md:114-121`).
- **Jalur tanpa Java ada dan memang untuk HP**: `pack-facts` sekali per
  versi di mesin ber-Java (CI) → `horizon-facts-26.4.1.zip` (tabel saja,
  tanpa kode/aset/jar Mojang); di HP `assemble` menggabungkannya dengan
  client jar + asset index pemain, tanpa Java
  (`docs/prepare-without-java.md:3-32`). Tetapi arsip facts resmi
  **belum dipublikasikan** (keputusan maintainer,
  `docs/prepare-without-java.md:65-67`) — facts harus dibuat sendiri di
  CI Ben dari copy Minecraft milik Ben. Ini konsisten PRD: file Java
  Edition hanya bahan aset, tidak pernah dijalankan di app; exporter
  jalan di CI, di luar app.
- **Client tidak bisa boot tanpa hasil prepare**: tanpa manifest
  `horizon-resources.json` client berhenti sebelum window dibuat
  (`game/runtime/loading_screen.rs:808-831`); manifest rusak/
  `registries.json` hilang ditolak (`:845-866`). Title screen butuh
  panorama: jar hanya placeholder abu-abu 1×1, prepare menggantinya dari
  asset store; `--check` menuntut 6 wajah panorama + overlay non-placeholder
  (`crates/horizon-prepare/src/check.rs:92,104-130`) plus Unifont, packs
  bawaan, languages, sounds (`check.rs:76-93,133-146`). Tanpa asset store
  lengkap title tetap tampil dengan panorama placeholder, tapi `--check`
  melaporkannya kurang.

### Jaringan / multiplayer
Protokol Java 26.4.1 **779** (`crates/horizon-core/src/version.rs:7-9`).
**Tanpa tokio di game**; network thread khusus client
(`crates/horizon-client/src/net.rs:1-8`), pool mio sisi server/LAN
(`crates/horizon-client/src/lan/io_pool.rs:1-9`). Enkripsi AES/CFB8
vanilla (`crates/horizon-protocol/src/crypto.rs:1-5`), login 26.4 X25519 +
HKDF (`horizon-protocol/Cargo.toml:24-28`). Compression zlib murni Rust
`flate2/zlib-rs` (`horizon-protocol/Cargo.toml:13`). LAN discovery
multicast UDP `224.0.2.60:4445` (`lan/discovery.rs:1-17`). Play with
Friends: invite code + PCP/NAT-PMP/UPnP + STUN + relay
(`crates/horizon-friends/src/lib.rs:1-10`), feature `friends` default
nyala lewat `horizon-extras`. DNS SRV `_minecraft._tcp` ditulis tangan
(`crates/horizon-protocol/src/resolver.rs:1-4,102`); **tidak ada cabang
Android di resolver** — DNS server sistem Android tidak bisa dibaca cara
Linux desktop, SRV berisiko gagal diam-diam ke fallback. Server list ping
vanilla (`horizon-protocol/src/server_status.rs:1-12`). TLS rustls, bukan
OpenSSL (ureq `tls`, tungstenite `rustls-tls-webpki-roots`,
`horizon-client/Cargo.toml:97-98`).

### Threading
Render/client di main thread event loop winit; integrated server di
"Server thread" sendiri, window join lewat memori
(`game/world/integrated.rs:1-10`, `docs/architecture.md:213-222`).
Pool latar bersama chunk/light/mesh (`crates/horizon-threads/src/jobs.rs:1-9`),
rayon untuk fase paralel tick (`horizon-client-lib/Cargo.toml:44-45`).
Ukuran pool dari `available_parallelism`, cap env
`HORIZON_WORKER_THREADS` (`horizon-threads/src/lib.rs:52-64`); tabel
sizing (`sizing.rs:28-42`) di HP 8 core berarti puluhan thread — tuning
panas/baterai, bukan penghalang boot. Allocator mimalloc global
(`crates/horizon-client/src/lib.rs:20-21`), feature `system-allocator`
jalan keluar resmi (`horizon-client/Cargo.toml:175-177`).

### Login Microsoft
Ada di **launcher**, bukan client (`docs/microsoft-account.md:3-7`):
OAuth **device-code flow** scope `XboxLive.signin offline_access`,
tampil `user_code` + microsoft.com/link, polling token → Xbox Live →
XSTS → `login_with_xbox` → entitlements → profile
(`docs/microsoft-account.md:48-75`). Client ID = Azure app milik proyek,
disalurkan via repo variable `HORIZON_MSA_CLIENT_ID` dibaca `option_env!`,
env runtime menimpa (`docs/microsoft-account.md:35-39`,
`launcher/src/account.rs:52-54`); app baru wajib lolos review Mojang
sebelum `login_with_xbox` menerima (`docs/microsoft-account.md:15-34`).
Larangan eksplisit memakai client ID aplikasi lain / fork memakai ID
Horizon (`docs/microsoft-account.md:41-42`) — cocok PRD (Azure app id
milik Ben). Token disimpan OS keychain / file terenkripsi ChaCha20-Poly1305
(`docs/microsoft-account.md:157-186`); **tidak ada implementasi Android**.
Session diserahkan ke game lewat file sekali-baca `--session-file`
(0600, >2 menit ditolak, `docs/microsoft-account.md:267-279`); tanpa
session game offline. Implementasi ditulis sendiri di launcher memakai
ureq 2 (`launcher/Cargo.toml:20`, `launcher/src/account.rs:1-7,487`).
Untuk port ini: menu Reborn yang login + menyerahkan session, engine
tidak login sendiri.

### Mod API `.hmod` (gambaran PRD §9)
Satu mod = file `.hmod` zip berisi `horizon-mod.toml`, `assets/`,
`data/`, dan untuk code mod source Rust atau `mod.wasm`
(`docs/modding/src/introduction.md:12-13`,
`docs/modding/src/reference/manifest.md:14-32`). Tiga runtime satu API
`mod_api` (`horizon-mod-api`): content (tanpa kode), **native** (crate
Rust dikompilasi launcher di mesin pemain melawan commit nightly persis —
manifest mengikat `game`/`horizon` commit 40 hex/`mixins`,
`manifest.md:44-52`), **wasm** sandbox wasmtime 50
(`crates/horizon-mod-wasm/Cargo.toml:7,21`). Model: Hooks/Parts/Host/
Registrar/attachments/capabilities (`docs/modding/src/concepts/hooks-and-the-host.md:3-20`);
typed payload channel terdaftar dengan encoding vanilla tanpa pembungkus
(`docs/modding/src/how-to/client/networking.md:7-51`) — permukaan API-nya
mendukung tuntutan PRD §9 (channel + format paket persis), 1:1 per mod
tetap harus dibuktikan per mod. Titik berat §9 di Android: jalur native
mengasumsikan compiler Rust di mesin pemain dan terikat commit nightly;
wasmtime/Cranelift JIT berisiko W^X Android (feature `pulley` interpreter
sudah terdaftar tapi belum terbukti dipilih otomatis).

### Launcher Horizon
App desktop GPUI terpisah, workspace sendiri, bukan bagian build game
(`launcher/README.md:3-6`, `launcher/Cargo.toml:17-19`). **Client tidak
bergantung kode ke launcher untuk boot** — semua yang launcher berikan
lewat argv/env. Yang harus diambil alih menu Reborn adalah tugasnya:
(a) siapkan resources, (b) login + session, (c) pilih game dir/home/
resources. Tanpa resources client menampilkan layar no-resources, bukan
crash (`crates/horizon-client/src/no_resources.rs:1-8`).

## 3. Daftar penggantian desktop → Android

### 3.0 Kode Android yang sudah ada di repo resmi — penilaian PRD
PRD menyatakan belum ada target Android resmi dan porting dikerjakan
sendiri, melarang mengambil dari port Android orang lain 0%. Keadaan
main saat audit sudah berubah sebagian, dilaporkan apa adanya:

1. **CI Android ada, hanya `cargo check`**: `.github/workflows/android-arm64.yml:1-40`
   jalan di push main, target `aarch64-linux-android`, NDK clang API 21,
   `cargo check --locked --target aarch64-linux-android --no-default-features
   -p horizon-threads -p horizon-system -p horizon-client-input
   -p horizon-client-render -p horizon-client`. Sengaja dipisah agar
   kegagalan Android tidak memblokir rilis desktop (komentar baris 2).
   Karena `--no-default-features`, **audio dan controllers tidak dicek**.
2. **Backend window dipilih resmi**: winit feature
   `android-native-activity` khusus target Android
   (`crates/horizon-client/Cargo.toml:122-123`).
3. **Belum ada entry point Android**: `android_main`, `AndroidManifest.xml`,
   `crate-type=["cdylib"]` untuk game — tidak ketemu. Belum ada APK/
   library yang bisa jalan; yang ada kode yang lolos `cargo check`.
4. Sebaran cfg Android: ±93 baris `target_os="android"` di `crates/`
   (threads, client, input, render, system, core): suspend/resume surface
   (`crates/horizon-client-render/src/gfx.rs:6737-6755`, dipanggil
   `window_handler.rs:635-641,716-722`), pause saat suspend, touch event
   winit (`game.rs:10500-10504`), clipboard in-memory, sizing thread
   Android (`horizon-threads/src/lib.rs:90-92`), /proc/meminfo
   (`horizon-system/src/lib.rs:313-315`). Bagian ini tidak berheader
   pihak lain.
5. **Bagian input sentuh adalah adaptasi Starling (port Android pihak
   lain), tertulis di header**: "Adapted from Starling
   (github.com/starling-client/starling, android branch…), written by
   Vasysik and the Starling contributors" di
   `crates/horizon-client-render/src/android_runtime.rs:1-4`,
   `android_gamepad.rs:1-5`, `keypad.rs:1-4`, `touch.rs:1-4`,
   `touch/aim.rs:1-4`, `touch/custom.rs:1-4`, `touch/draw.rs:1-4`,
   `touch/layout.rs:1-4` (+ tests). Modul terdaftar publik
   (`horizon-client-render/src/lib.rs:4-5,73,173`) dan dipakai gameplay
   (`game.rs:1855,12592`, `game/native_hooks/touch_buttons.rs:2`).
   **Menurut PRD bagian ini tidak boleh dipakai/dijadikan dasar** walaupun
   sudah di dalam repo resmi. Rencana ini memperlakukannya sebagai
   terlarang: modul-modul itu dikeluarkan/diganti implementasi sendiri
   (kontrol Reborn mengirim keyboard/mouse, PRD §3), bukan diandalkan
   diam-diam. Keputusan lain hanya dari Ben.
6. Docs menyebut Android port kelas desktop di atas platform
   (`docs/layers.md:27-29`) — arah upstream, bukan target resmi yang
   dirilis (README hanya Windows/macOS/Linux, `README.md:56`).

### 3.1 Tabel penggantian

| # | Bagian desktop (file) | Pengganti Android (NativeActivity + Rust) | Risiko / bukti kelayakan |
|---|---|---|---|
| 1 | Entry `fn main` + argv (`horizon-game/src/main.rs:9-14`, `entry.rs:24-51`) | Crate app baru `cdylib`, `android_main` dari winit `android-native-activity` (feature sudah dipilih upstream, `horizon-client/Cargo.toml:122-123`); argv disuntikkan programatis (game-dir/home/resources/session) sebelum `entry::prepare` | Belum ada entry upstream; `prepare()` membaca `env::args_os` — perlu jalur injeksi argumen sendiri tanpa mengubah perilaku desktop. Risiko sedang |
| 2 | Window winit desktop, fullscreen borderless/exclusive (`window_handler.rs:631-678`, `window.rs:388-478`) | Window = surface NativeActivity fullscreen landscape; fullscreen state machine desktop dimatikan di Android (selalu fullscreen) | winit NativeActivity resmi; exclusive fullscreen tidak relevan. Risiko rendah |
| 3 | Event loop Poll/Wait (`event_loop.rs:14-21`) | Loop yang sama di thread NativeActivity; saat surface hilang → Wait/suspend, jangan render | Suspend/resume surface sudah ada upstream (`gfx.rs:6737-6755`). Risiko sedang (lifecycle) |
| 4 | Grafis wgpu Vulkan→DX12→GL/Metal (`device.rs:97-127`) | wgpu Vulkan dulu, GLES fallback (urutan Auto non-Windows sudah Vulkan→GL); surface dibuat ulang tiap resume | Patch wgpu-hal ikut (`Cargo.toml:116-141`). GPU HP lama Vulkan lemah → GLES harus benar-benar jalan, belum terbukti. Risiko **tinggi** (driver) |
| 5 | Resize/DPI logical size (`window.rs:807,844`) | Ukuran fisik surface; GUI scale dari density Android; tangani rotasi sebagai Resized | `ScaleFactorChanged` tidak ditangani upstream. Risiko sedang |
| 6 | Keyboard fisik + binding KeyCode (`actions.rs:38-77`) | Tombol sentuh Reborn mengirim event keyboard/mouse sintetis ke jalur input yang sama (PRD §3); keyboard fisik Bluetooth tetap lewat winit | Jalur event sama; yang dibangun overlay-nya (Tahap 3/4), bukan Starling touch. Risiko sedang |
| 7 | Mouse grab Locked + raw motion (`pointer_capture.rs:316-361`) | Tidak ada grab di Android: look dari drag sentuh → delta mouse sintetis; pointer capture dimatikan saat touch mode | Perilaku menu (kursor) vs in-game harus dibedakan sendiri. Risiko sedang |
| 8 | IME desktop (`ime.rs:48-63`) | Keyboard layar buatan sendiri (PRD §3) menggambar di atas game, mengirim text event ke field fokus | NativeActivity `hasCode=false` tidak menyediakan IME. Risiko sedang; Tahap 3 |
| 9 | Clipboard arboard (`clipboard.rs:125-190`) | Awal: clipboard internal yang sudah ada di Android; clipboard sistem butuh JNI — dilarang nol-Java, jadi ditunda/keputusan Ben | Copy/paste antar-app tidak jalan. Risiko rendah (fitur) |
| 10 | Audio cpal ALSA/CoreAudio/WASAPI (`audio.rs:2319,2359`) | cpal backend Android (AAudio) bila terbukti compile+jalan; kalau tidak, backend AAudio/OpenSL ES sendiri di belakang mixer yang sama | **Belum terbukti**: CI Android `--no-default-features`. Risiko **tinggi**; Tahap 2 boleh bisu dulu? PRD Tahap 3 menuntut suara — Tahap 2 title screen tidak mensyaratkan suara, tapi jangan diam-diam |
| 11 | Controllers gilrs+SDL3+hidapi (`horizon-client/Cargo.toml:91-92,155`; dualsense `Cargo.toml:15-20` gate `not(ios)` sehingga Android ikut kena) | Feature `controllers` dimatikan di Android; gamepad Android ditulis sendiri nanti bila Ben mau (bukan `android_gamepad.rs` Starling) | SDL3 build-from-source + hidapi tidak relevan Android. Risiko rendah bila dimatikan |
| 12 | Path desktop: cwd game dir, XDG/APPDATA home, resources sebelah exe (`launch_options.rs:168-220`, `context.rs:9-26`) | Semua path eksplisit dari shell: internal storage app untuk home/logs/crash; game folder yang bisa diakses user untuk saves/packs (keputusan Tahap 4 menu); `--resources` ke folder hasil assemble | Tanpa override jatuh ke temp_dir. Risiko sedang (storage permission) |
| 13 | Storage permission desktop bebas | App-specific storage tanpa permission untuk boot; folder eksternal bersama butuh izin akses file — NativeActivity tanpa Java tidak bisa meminta permission runtime sendiri | **Risiko tinggi** untuk folder game eksternal; Tahap 2 pakai internal storage dulu, keputusan folder final sebelum Tahap 4 |
| 14 | Prepare di mesin pemain + Java 25 (`horizon-prepare`) | `pack-facts` di CI Ben sekali per versi; `assemble` tanpa Java di HP dari client jar + asset index Ben; sounds langkah terpisah | Facts resmi belum dipublikasikan; assemble butuh file Ben masuk HP. Risiko sedang (ukuran/transfer) |
| 15 | Login launcher desktop + keychain (`docs/microsoft-account.md`) | Device-code flow yang sama di menu Reborn (Rust, ureq); token di file terenkripsi app-private (pola ChaCha20-Poly1305 upstream) atau Android Keystore via NDK bila terbukti; session file sekali-baca ke engine | Azure app id Ben + review Mojang di luar kode. Risiko sedang; bukan Tahap 2 |
| 16 | LAN multicast (`lan/discovery.rs:1-17`) | Join server biasa jalan; discovery LAN butuh `WifiManager.MulticastLock` (Java) — konflik nol-Java | Fitur LAN discovery mungkin mustahil tanpa pengecualian Ben. Risiko fitur, bukan boot |
| 17 | DNS SRV resolver manual (`resolver.rs:1-4`) | Baca DNS sistem Android cara NDK (`android_getaddrinfo`/resolv API) atau fallback; buktikan di HP | SRV bisa gagal diam-diam. Risiko sedang (multiplayer Tahap 5) |
| 18 | wasmtime/Cranelift JIT (`horizon-mod-wasm/Cargo.toml:21`) | Wasm mod: interpreter `pulley` atau matikan wasm mod di Android sampai terbukti; native mod prebuild CI per commit | W^X Android membatasi JIT. Risiko **tinggi** untuk §9, bukan boot title |
| 19 | mimalloc (`lib.rs:20-21`) | Uji mimalloc aarch64-android; fallback feature `system-allocator` | Ada jalan keluar resmi. Risiko rendah |
| 20 | Thread pool sizing desktop (`sizing.rs:28-42`) | Cap worker (`HORIZON_WORKER_THREADS`) sesuai core/panas HP; Battery Mode | Tuning. Risiko rendah |
| 21 | Discord presence, narrator TTS, tray/fontconfig | Discord/narrator ditinggalkan di Android (narrator diam tanpa cabang Android); tray/fontconfig tidak ada di game | Bukan penghalang. Risiko rendah |
| 22 | Log/crash ke home desktop (`logging.rs`, `crash.rs`) | Home = folder app; log/crash bisa dibagikan dari dalam app (PRD §8) — share sheet Android butuh Java, jadi ekspor file ke folder yang bisa diambil user + tampilkan path | Format sudah vanilla. Risiko rendah-sedang |
| 23 | Suspend/resume, proses dibunuh OS | Simpan state saat surface hilang; world autosave upstream (5 menit/quit, `docs/native-client.md` controls) + save saat pause; surface/device dibuat ulang saat resume | Device lost recovery ada upstream untuk loading screen (rilis nightly menyebutnya). Risiko **tinggi** (ANR/kill) |
| 24 | Orientasi/DPI/notch | Kunci landscape di manifest; perhitungkan cutout/insets dari surface size | Manifest sendiri. Risiko rendah |
| 25 | Update/download launcher desktop | Menu Reborn: unduh nightly baru ke entri versi yang sama, resume download, world backup dulu (PRD §4/§8) | Tahap 6. Risiko sedang |
| 26 | Modul Starling touch/keypad/android_runtime/android_gamepad | **Dikeluarkan**, diganti kontrol Reborn buatan sendiri (tombol → keyboard/mouse) | Terikat ke gameplay (`game.rs:1855`); pengganti minimal untuk Tahap 2 (title bisa disentuh sebagai mouse) lalu penuh Tahap 3/4. Risiko sedang, wajib demi PRD |

Yang **sudah didukung upstream dan boleh dipakai** (bukan Starling):
feature winit NativeActivity, cfg Android di threads/system/input/render
(suspend/resume surface, clipboard internal, sizing), CI `cargo check`
aarch64 sebagai bukti compile-check — dengan catatan audio/controllers
belum termasuk dan belum ada binary/APK.

### Risiko / kemustahilan terbesar
1. **Grafis driver HP**: Vulkan→GLES wgpu belum pernah dibuktikan jalan
   di HP dari repo ini (baru `cargo check`). Ini penentu Tahap 2.
2. **Audio Android belum terbukti** (cpal backend + feature mati di CI).
3. **wasmtime JIT vs W^X** untuk wasm mod (§9), dan native mod yang
   mengasumsikan compiler di mesin pemain.
4. **Storage/permission tanpa Java**: folder game eksternal + share
   log + MulticastLock LAN + clipboard sistem semuanya mentok di
   NativeActivity `hasCode=false`; sebagian bisa diakali internal
   storage, sebagian (LAN discovery, clipboard sistem) mungkin mustahil
   tanpa pengecualian dari Ben — dinyatakan terus terang, bukan diam-diam.
5. **Prepare**: title screen mutlak butuh hasil assemble dari file Ben;
   facts harus dibuat di CI Ben; ukuran output belum terukur.
6. **Login**: Azure app id Ben harus lolos review Mojang; di luar kode.

Tidak ditemukan kemustahilan yang membatalkan Tahap 2 (title screen):
window/grafis/input dasar punya jalur resmi winit+wgpu, resources punya
jalur assemble tanpa Java.

## 4. Rencana Tahap 2 yang bisa langsung dieksekusi

Kriteria lolos PRD §6 Tahap 2: **Horizon 26.4.1 tampil sampai title
screen di HP Ben.** Belum menu Reborn (Tahap 4), belum in-game (Tahap 3).

### 4.1 Struktur repo app dari nol
Repo kerja Ben (GitHub Actions milik Ben; compile hanya di sana, PRD §5):
```
minecraft/                      (nama repo keputusan Ben/parent)
  PRD.md  PORT-PLAN.md  STATUS.md
  upstream/horizon/             (submodule/pin nightly-source, commit persis)
  patches/                      (patch port Android di atas pin, terpisah & terdaftar)
  app/                          (crate Rust cdylib buatan sendiri)
    Cargo.toml                  (crate-type = ["cdylib"], depend horizon-game/client)
    src/lib.rs                  (android_main, injeksi argumen, path, log)
    AndroidManifest.xml         (NativeActivity, hasCode="false", landscape)
    res/                        (icon/nama Minecraft; tanpa Java/Kotlin)
  tools/
    package-apk.sh              (aapt2 + zipalign + apksigner, tanpa dex)
    verify-apk.sh               (gagal bila ada .dex/.jar/.class di APK)
  .github/workflows/build.yml
```
- Pin upstream = commit nightly terpilih (mulai
  `0342a42bd8279d6d5ba4b06ef6f3271b797f5667` bila belum ada nightly lebih
  baru saat Tahap 2 mulai; pantauan 10 menit tetap jalan, pin build yang
  sedang jalan tidak digeser di tengah).
- Patch port disimpan sebagai patch di atas pin, bukan edit diam-diam:
  daftar patch = daftar §3.1 yang dikerjakan. Modul Starling dikeluarkan
  lewat patch yang tercatat.
- Manifest: `android.app.NativeActivity`, `android:hasCode="false"`,
  meta-data `android.app.lib_name`, `screenOrientation="landscape"`,
  nama app **Minecraft**, package id **dari Ben** (belum diberikan —
  Tahap 2 tidak boleh mengarang; lihat §5).
- Verifikasi tiap build (PRD §3): `unzip -l APK` tidak boleh berisi
  `.dex/.jar/.class`; workflow gagal bila ada.

### 4.2 Workflow GitHub Actions
1. Checkout repo + pin upstream persis.
2. Rust stable sesuai `tools/ci/rust-version` upstream (1.99.1 saat audit)
   + target `aarch64-linux-android`; NDK dari runner
   (`ANDROID_NDK_HOME`, clang `aarch64-linux-android21-clang` seperti
   workflow upstream `android-arm64.yml:34-40`; API level final keputusan
   Tahap 2 berdasarkan HP Ben).
3. `cargo check` dulu (samakan dengan CI upstream, `--no-default-features`)
   lalu build cdylib release. Feature awal: tanpa `controllers`, tanpa
   Discord; `audio` dicoba terpisah — hasil compile audio dilaporkan apa
   adanya, tidak diasumsikan.
4. Packaging tanpa Gradle/Java: `aapt2 link` manifest+res, masukkan
   `lib/arm64-v8a/lib<app>.so`, `zipalign`, `apksigner` dengan keystore
   Ben (secret GitHub; keystore belum ada = kebutuhan Ben, §5).
5. Artifact bernama bernomor: `Minecraft-<nomor>.apk` (nomor naik tiap
   build yang dikirim ke Ben, supaya tidak perlu rename sebelum install).
6. Verifikasi APK tanpa dex/jar/class + catat sha256, ukuran, pin nightly,
   daftar patch di ringkasan run.
7. Kumpulkan fix terbukti dulu baru build (PRD §5.3); pantau run sampai
   selesai, laporkan hasil apa adanya.

### 4.3 Aset untuk title screen
- Di CI Ben (sekali per versi): `horizon-prepare --prepare --complete`
  dari copy Minecraft 26.4.1 milik Ben + server jar milik Ben + Java 25,
  lalu `pack-facts` → `horizon-facts-26.4.1.zip` (+ sha256). Ukuran
  output prepared dan facts **diukur dan dicatat** di langkah ini.
- Di HP: app menjalankan `assemble` (Rust, tanpa Java) dari facts +
  client jar 26.4.1 Ben + asset index Ben ke folder internal app, lalu
  `--check`. Sounds (±380 MB) langkah terpisah, boleh menyusul Tahap 3;
  title screen tidak mensyaratkan sounds, tapi `--check` akan menyebutnya
  kurang — dilaporkan, bukan disembunyikan.
- Cara file Ben sampai ke HP/CI adalah keputusan Ben (§5); aset tidak
  diunduh dari sumber lain, tidak dibundel ke APK, tidak dipublikasikan.

### 4.4 Log/crash dari HP
- Home app di internal storage: `logs/latest.log` +
  `crash-reports/` format upstream.
- Shell Android menulis log awal (sebelum engine) ke file yang sama
  foldernya, termasuk alasan gagal boot (resources hilang, surface gagal,
  device wgpu gagal) — layar hitam tanpa log adalah kegagalan Tahap 2.
- Pengambilan dari HP Tahap 2: app menampilkan path folder log di layar
  error/title (teks sederhana), dan menyalin log terakhir ke folder yang
  bisa diakses user bila izin ada; share sheet menyusul Tahap 4.
  Permintaan tes ke Ben sekali, jelas: APK bernomor + langkah + file log
  yang dikirim (PRD §5.7).

### 4.5 Urutan kerja Tahap 2
1. Bekukan pin nightly; verifikasi selisih main audit ↔ pin untuk file
   §3; catat di STATUS.
2. Skeleton app cdylib + manifest + packaging + verifikasi tanpa dex;
   boot sampai layar kosong berwarna + log (bukti NativeActivity jalan).
3. Injeksi argumen/path; keluarkan modul Starling, pengganti minimal
   sentuh-sebagai-mouse untuk title.
4. Sambungkan horizon-game/client; surface wgpu Vulkan, fallback GLES;
   tangani suspend/resume surface.
5. Assemble resources di HP; boot sampai title screen Horizon 26.4.1.
6. Tes di HP Ben; perbaiki dari log/crash (PRD §5.1, §5.4: gagal 3× di
   titik sama → ganti pendekatan + lapor).

### 4.6 Daftar tes ulang awal (masuk daftar permanen PRD §8)
- Install APK bernomor di HP Ben, buka app: tidak crash/ANR/layar hitam.
- Title screen Horizon 26.4.1 tampil (panorama, logo, tombol) — screenshot.
- APK terverifikasi tanpa `.dex/.jar/.class`.
- Keluar (home/back) lalu masuk lagi: app kembali, tidak layar hitam.
- Rotasi/kunci landscape; surface dibuat ulang setelah suspend.
- Resources belum ada: pesan error jelas + log, bukan crash diam.
- Log `latest.log` ada dan bisa diambil dari HP.
- Catat FPS title + suhu awal (dasar PRD §7, bukan kriteria Tahap 2).

## 5. Kebutuhan dari Ben

### Menghalangi Tahap 2
1. **Package id** app (milik Ben; tidak dikarang). Tanpa ini manifest/APK
   final tidak bisa dibuat.
2. **File Minecraft Java Edition 26.4.1 milik Ben** untuk prepare di CI
   dan assemble di HP: instalasi yang sudah dimainkan sekali (client jar
   + libraries + asset store) dan server jar 26.4.1 yang Ben unduh
   sendiri. Cara menyerahkannya (upload ke mana) keputusan Ben; aset
   tidak diambil dari sumber lain.
3. **Keystore signing** APK (atau keputusan Ben membuatkannya di CI
   sekali dan menyimpannya sebagai secret) — supaya update bisa install
   menimpa tanpa uninstall.
4. Konfirmasi HP target Tahap 2 (model/Android) untuk API level + ABI —
   cukup yang dipakai Ben main.

### Menghalangi tahap belakangan (bukan Tahap 2)
5. **Azure app id** milik Ben + status review Mojang — untuk login
   Microsoft (menu Reborn/multiplayer online, Tahap 4/5). Jangan ditulis
   di repo.
6. **Screenshot/APK Zalith Reborn 1.4.4.0-TOWO** sebagai acuan tampilan/
   fitur per layar — Tahap 4.
7. Keputusan folder game final (internal vs folder eksternal bersama) +
   izin akses file — sebelum Tahap 4.
8. Keputusan fitur mentok nol-Java: LAN discovery (MulticastLock),
   clipboard sistem, share sheet log — terima tanpa, atau pengecualian.
9. **Daftar mod Fabric + versi + file, source Horizon Bridge, versi
   server** — PRD §9, setelah game stabil.

Tidak diminta yang lain. Nama app sudah tetap: **Minecraft**.

## 6. Batas yang dipatuhi Tahap 1
Tidak compile, tidak push, tidak mulai Tahap 2, tidak menyentuh
server/panel/RDC Ben, tidak membuka ZaRust/project lama/port Android
orang lain, tidak mengunduh aset Minecraft, tidak mengarang package id /
Azure app id. `PRD.md` tidak diubah.

## 7. Addendum verifikasi pin (persiapan Tahap 2, 2026-12-27 malam)

Audit §1–6 membaca tree main `d586e2f`. Pin nightly dibekukan ke
`0342a42bd8279d6d5ba4b06ef6f3271b797f5667` (Nightly 2026-12-25, tag
permanen `nightly-source/2026-12-25-0342a42` terkonfirmasi
`git ls-remote`) dan diff main↔pin diperiksa untuk file yang dirujuk
rencana. Pin adalah ancestor main, jarak 659 commit, 2336 file berubah.
File kunci rencana tidak berubah pin↔main (entry, Cargo horizon-game,
CI android-arm64, rust-version 1.99.1, version.rs 26.4.1/protocol 779,
research-lock, prepare/assemble, no-resources, resource_loader,
logging). Selisih yang mengubah rencana:

1. **Suspend/resume surface Android belum ada di pin.** §1 menyebutnya
   ada dari tree main; ternyata masuk sesudah pin lewat `bff84ba127`
   (fix(android): restore the render surface after app resume).
   Keputusan: tidak cherry-pick commit main (PRD nightly-only); patch
   lifecycle ditulis sendiri di atas pin (`app/patches/0004`), dan
   wajib ditinjau/dibuang saat nightly berikutnya membawa perbaikan
   upstream.
2. **Angka cfg Android**: baris `target_os = "android"` di `crates/`
   pin 53, main 93. Angka ±93 di audit adalah angka main.
3. **SDL3 belum ada di pin** (`controllers` pin hanya gilrs +
   horizon-dualsense; `sdl3 0.23` ditambah di main). Tidak mengubah
   rencana: controllers dimatikan di build Android.
4. Modul adaptasi Starling identik pin↔main; dikeluarkan lewat
   `app/patches/0001` persis seperti direncanakan.

Temuan pin lain yang menentukan scaffold Tahap 2:

- **Guest stack**: `horizon-guest-stack` mensyaratkan 128 MiB + 8 MiB
  headroom, tapi inspeksi stack di pin menolak platform selain
  Linux/Apple/Windows dan `prepare()` exit(1) — tanpa patch 0003
  (inspeksi Android via `/proc/self/maps`) + stack sendiri shell
  (128+8+16 MiB, tukar sp di thread `android_main`), game tidak start.
- **Event loop**: tiga call site `EventLoop::new()` upstream; winit
  0.30 mewajibkan `.with_android_app(app)` di Android. Patch 0002
  membuat satu `build_event_loop()` + registry `AndroidApp` + injeksi
  argv lewat env `MINECRAFT_ANDROID_ARGS`.
- **Sentuh belum terhubung di pin** (`WindowEvent::Touch` hanya update
  `last_input`). Patch 0004 memberi jembatan jari-pertama-sebagai-mouse
  untuk title screen; kontrol Reborn tetap Tahap 3/4 tulisan sendiri.
- **Audio off default Tahap 2**: CI Android upstream
  `--no-default-features`, backend Android cpal belum pernah dicek.
  Feature `audio` + input workflow untuk mencobanya terpisah.
- Folder: eksternal `Android/data/com.mojang/files/Minecraft/`
  (game/home/input, log bisa diambil Ben), resources hasil assemble di
  storage internal app. Package id keputusan Ben 2026-12-27:
  `com.mojang`, dipakai langsung.

Scaffold, patch, workflow, dan checklist ada di `app/`; status dan
kebutuhan Ben di `STATUS.md`. Belum ada compile/tes HP.


## 8. Addendum rebase nightly 050b304 (2026-12-28)

Nightly resmi berikutnya sudah keluar: `nightly-source/2026-12-27-050b304`
= `050b30414bdb49c022cc73e0bcdee6af25f6ea6a`, tetap Minecraft 26.4.1 /
protocol 779, `research-lock.json` tidak berubah. Selisih yang mengubah
rencana §7: perbaikan lifecycle Android upstream (`bff84ba127`) sekarang
**sudah di dalam nightly**, jadi patch lifecycle tulisan sendiri (bagian
patch 0004 di pin lama) dibuang dan lifecycle upstream yang dipakai;
patch 0004 tinggal sentuh-sebagai-mouse. Patch 0001–0003 tidak berubah
dan apply bersih; modul Starling sama persis dan tetap dikeluarkan.
Detail + bukti verifikasi apply: `STATUS.md` seksi rebase 2026-12-28 dan
`app/patches/README.md`. Pin lama `0342a42` tetap titik rollback sampai
build pin baru terbukti di HP.

## 9. Addendum rebase nightly 32847fd (2026-12-28)

Nightly resmi berikutnya: `nightly` dan
`nightly-source/2026-12-27-32847fd` sama-sama
`32847fd831fbc510add5a2596e3350a8df2d0790` (172 commit di depan pin
`050b304`, 616 file), tetap Minecraft 26.4.1 / protocol 779 / data
version 5141, `research-lock.json` tidak berubah. Selisih yang mengubah
rencana: upstream kini membawa wiring play-touch Android sendiri (part
11a, `game/interface/android_touch.rs`) dan touch iOS dari port pihak
lain (`game/interface/touch_input.rs`, Raymon82777), tetapi keduanya
berdiri di atas modul `touch` adaptasi Starling yang tetap dikeluarkan
patch 0001 — jadi android_touch diganti implementasi minimal tulisan
sendiri (hook inert + owner-counting `Source::Touch`), touch_input
dihapus beserta call site cfg-iOS-nya, dan submodul baru
`touch/holds.rs` ikut dikeluarkan bersama modul Starling-nya. Patch
0002 menyesuaikan injeksi argv ke helper `entry::args()` baru upstream
(set_args iOS tidak dipakai; kontrak env shell tidak berubah), patch
0003 menyesuaikan daftar cfg yang kini memuat FreeBSD. Member workspace
baru `ios/rust/horizon-ios` tidak masuk graph Android kita (app
workspace sendiri, path-dep saja; exclude `ios/rust/winit`). Detail +
bukti: `STATUS.md` seksi rebase 32847fd dan `app/patches/README.md`.
Pin lama `050b304` (Minecraft-12, compile run #12 sukses, tes HP
title-screen masih owed) adalah titik rollback; build lama tetap
dipakai sampai build pin baru terbukti masuk game.
