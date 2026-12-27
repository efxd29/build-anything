# Pelican Native — paket build (satu commit ke efxd29/build-anything)
PRD terbaru: prdpelicanbaru_16_f6sj.md (yang lama superseded). Pin panel
v1.0.1 (22397aad69be53a0502bdeec0a27112663b2d080), Wings v1.0.0-rc.4
(507dbeed6988daf83e0725c18cc73ef240d07d8c). Compile semua di GitHub
Actions, tidak di Termux.

## File dalam satu commit
- `.github/workflows/pelican-build.yml` — job wings android/arm64, panel
  bundle (stamp versi 1.0.1 + composer + asset), JRE bionic. Satu push =
  satu run.
- `pelican/patches/wings-native-backend.patch` — backend native Wings
  (10 file, +896/-57 per FAILURE-FIX-2026-12-27; apply-check bersih di pin).
- `pelican/patches/panel-click-fixes.patch` — fix panel bug klik
  4/7/8/11/12/13/14/15/18 (25 file, +158/-89; apply-check bersih di pin
  22397aad; detail PATCHES.md 2026-12-27). Workflow panel job
  menerapkannya sebelum stamp versi/composer/asset. Belum push/CI/device;
  install.sh tidak mengupdate panel yang sudah terpasang (ekstrak hanya
  bila artisan belum ada).
- `pelican/install/install.sh` — install device keadaan final terbukti
  (di bawah). `bash -n` lolos; clean-install dari nol BELUM dites.
- `pelican/MANIFEST.md` — file ini.

## Keadaan final terbukti di device (2026-12-26/27)
- Port: panel 2927 (lokal + Tailscale, APP_URL kosong ikut host), Wings
  9090, SFTP 2027. Deviasi PRD 8080/2022 keputusan Ben: port lama dipegang
  Wings lain di device, jangan disentuh.
- Paket Termux: php php-fpm php-gd composer nginx sqlite cronie jq wget
  curl unzip termux-services. SQLite + queue database + cache/session
  file, tanpa Redis. APP_INSTALLED=true.
- Java 8/17/21/25 = JRE bionic artifact Actions, BUKAN openjdk Termux
  (terbukti segfault exit 139 di com.terminal). Wrapper bin/java ->
  libexec/bin/java, JAVA_HOME + LD_LIBRARY_PATH dengan $PREFIX/lib
  SESUDAH dir JRE (fix libz Forge 2026-12-27), gate java -version
  keempatnya exit 0. Service Wings: PELICAN_JAVA_8/17/21/25,
  JAVA_TOOL_OPTIONS tmpdir device, PATH didahului java21/bin.
- Admin + node Note20 dibuat install.sh; password admin di file chmod 600
  (path saja yang dicetak, password tidak ke log). config.yml Wings path
  device: root/log/archive/backup/tmp/data, passwd + machine-id di
  ~/pelican/wings, enable_log_rotate false, rootless,
  detect_clean_exit_as_crash false, docker.system_ips kosong (argumen
  install.sh mengisinya; kosong = /api/system/ips menjawab []).
- Heap server MC terbukti -Xmx1536M, satu server aktif. Enam tipe
  (Vanilla/Fabric/Forge/NeoForge/Paper/Quilt) Done/console/SLP dua
  jalur/stop bersih pada versi teruji.
- Service termux-services (php-fpm/nginx/queue/cron/wings) + cron
  schedule:run tiap menit + boot script ~/.termux/boot/pelican.sh
  (runsvdir + sv up).

## Patch Wings (dicatat, PRD §2.3; detail PATCHES.md + FAILURE-FIX-2026-12-27)
Backend native di belakang API asli: environment/native (proses grup,
console pipe, statistik /proc, event pull tetap), image yolk java_8/17/21/25
-> Java native via PELICAN_JAVA_<v>, installer egg shell Termux, factory
native + ConfigureDocker dilewati, chmod tanpa fchmodat2 (seccomp Android),
stop/console-stop paritas Docker, transfer-cancel 204 no-op, docker
disk/prune nol-kosong tanpa daemon, system ips/utilization fallback tanpa
root. Nama route/API/Docker/image/egg tidak berubah. Dependency Docker di
go.mod belum dibuang (W6 ditunda).

## Belum terbukti / risiko
- Clean-install dari nol pakai install.sh belum pernah dites; script
  idempotent-ish dari keadaan final, bukan bukti install bersih.
- Reboot auto-start belum terbukti: Termux:Boot menargetkan com.termux,
  device com.terminal.
- Fix 8 gagal checklist (transfer/plugin/docker/system) siap lokal,
  belum push/CI/install/retest device saat catatan ini ditulis.
- Limit CPU/isolasi/disk keras tidak ditegakkan tanpa root (diakui PRD).
- Join Minecraft asli belum dibuktikan (SLP status ping dua jalur saja);
  EULA diset manual, feature prompt panel belum terbukti.
- Wings rc.4 belum 1.0.0 final; pin dikunci, update manual.
