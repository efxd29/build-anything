# Pelican Native — paket siap push (satu commit ke efxd29/build-anything)
PRD: workspace/user/files/prdpelican_12_tlri.md. Pin panel v1.0.1
(22397aad69be53a0502bdeec0a27112663b2d080), Wings v1.0.0-rc.4
(507dbeed6988daf83e0725c18cc73ef240d07d8c).

## File dalam satu commit
- `.github/workflows/pelican-build.yml` — 3 job: wings android/arm64,
  panel bundle (composer+asset), java8 bionic. Satu push = satu run.
- `pelican/patches/wings-native-backend.patch` — backend native Wings.
- `pelican/install/install.sh` — install device (panel 2927, Wings 8080,
  SFTP 2022), gate php -m + java -version, service termux-services.
- `pelican/MANIFEST.md` — file ini.

## Patch Wings (dicatat, PRD §2.3)
- W1 `environment/native/environment.go` (baru, 523 baris): implementasi
  `environment.ProcessEnvironment` — grup proses (setsid) + folder data per
  server, console stdin/stdout pipe, log file, stop command/signal, kill
  grup proses, statistik /proc (CPU/RAM), event Docker image pull tetap
  dipancarkan. Type() tetap "docker", nama/istilah tidak berubah.
- W2 Image yolk -> Java native: nama image java_8/17/21/25 dipetakan ke
  bin dir Java lewat env PELICAN_JAVA_<v> (diisi service script), default
  layout paket Termux $PREFIX/lib/jvm/java-<v>-openjdk/bin. STARTUP
  invocation dari panel dijalankan shell Termux di folder data server.
- W3 `server/install_native.go` (baru): installer egg jalan shell Termux
  di folder data; /mnt/server -> folder data, baris apt/apk dilewati
  (paket Termux sudah terpasang), output ke InstallOutputEvent + log file.
- W4 `server/environment.go`: NativeEnvironmentFactory + assertion
  interface native. Factory Docker lama tetap ada, tidak dipakai.
- W5 `cmd/root.go`: NewManager memakai WithEnvironmentFactory(native) +
  WithInstaller(native); ConfigureDocker dilewati (tidak ada daemon
  Docker di Termux).
- Belum: buang dependency Docker dari go.mod (W6 audit) — ditunda sampai
  purwarupa terbukti, supaya patch minimal.

## Verifikasi lokal (2026-12-26, sebelum push)
- Patch apply bersih di clone fresh pin 507dbeed (git apply --check OK).
- go vet ./environment/native/ ./server/ ./cmd/ bersih.
- Build android/arm64 lokal SUKSES: 44.106.022 B, ELF AArch64, /system/bin/linker64.
- install.sh bash -n OK. Belum dijalankan di device.

## Risiko
- Java 17/21/25 paket Termux mirror: openjdk-17 terbukti segfault di
  com.terminal 2026-12-26. PRD §4 tetap paket Termux; gate di install.sh
  melaporkan apa adanya. Kalau segfault, server era itu tidak jalan
  sampai Ben memutuskan rute lain — tidak diganti diam-diam.
- Extension php mirror belum terbukti (php -m gate di install.sh).
- Wings rc.4 belum 1.0.0 final; pin dikunci, update manual.
- Limit CPU/isolasi tidak ditegakkan tanpa root (PRD §5 diakui).
- Panel bundle: npm run build diasumsikan ada di package.json panel;
  workflow melewatinya kalau tidak ada — asset wajib dicek di run pertama.
