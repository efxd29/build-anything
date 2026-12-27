#!/data/data/com.terminal/files/usr/bin/bash
# Pelican Panel + Wings Native di Termux (com.terminal) — install satu perintah.
# Pakai: bash install.sh [folder-artefak] [IP system_ips Wings ...]
# Artefak dari GitHub Actions (compile TIDAK di Termux): wings-android-arm64,
# panel.tar.gz, JRE bionic jre8/17/21/25-android*-release.tar.xz.
#
# Keadaan di bawah = keadaan terbukti di device 2026-12-26/27 (panel 2927
# lokal+Tailscale, Wings 9090, SFTP 2027, enam tipe MC Done/console/SLP/stop).
# BELUM TERBUKTI: clean-install dari nol memakai script ini belum pernah
# dites; script disusun idempotent-ish dari keadaan final device, bukan
# bukti install bersih. Reboot auto-start juga belum terbukti (lihat boot).
#
# Deviasi PRD yang disengaja (keputusan Ben, dicatat apa adanya):
# - Port Wings 9090 + SFTP 2027, menyimpang dari PRD 8080/2022, karena port
#   8080/2022 di device sudah dipegang Wings lain — JANGAN disentuh.
# - Java 17/21/25 BUKAN paket Termux: openjdk Termux terbukti segfault
#   exit 139 di com.terminal (17/21/25 semua, env bersih sama). Java
#   8/17/21/25 semuanya JRE bionic dari artifact Actions.
set -eu
ART="${1:-$HOME/pelican-artifacts}"
if [ $# -gt 0 ]; then shift; fi
SYSTEM_IPS="$*"   # opsional: IP LAN/Tailscale untuk docker.system_ips Wings
ROOT="$HOME/pelican"
PANEL_PORT=2927
WINGS_PORT=9090   # deviasi PRD 8080 (dipegang Wings lain, jangan disentuh)
SFTP_PORT=2027    # deviasi PRD 2022 (idem)
ADMIN_EMAIL="${ADMIN_EMAIL:-admin@localhost}"
NODE_FQDN="${NODE_FQDN:-127.0.0.1}"
PANEL_REMOTE="${PANEL_REMOTE:-http://127.0.0.1:$PANEL_PORT}"
# Catatan heap server MC terbukti: -Xmx1536M di startup server (satu server
# aktif), RAM avail terendah teramati ~1,57GB. Bukan setting Wings/panel.

echo "[install] RAM:"; grep MemAvailable /proc/meminfo
AVAIL=$(awk '/MemAvailable/{print $2}' /proc/meminfo)
if [ "$AVAIL" -lt 1048576 ]; then echo "[install] RAM bebas <1GB, berhenti"; exit 1; fi

echo "[install] paket Termux (tanpa openjdk Termux: segfault 139 terbukti)"
pkg install -y php php-fpm php-gd composer nginx sqlite cronie jq wget curl \
  unzip termux-services mariadb

echo "[install] gate php -m"
php -v | head -1
for ext in gd mysql mbstring bcmath xml curl zip intl sqlite3; do
  if php -m | grep -qi "^$ext$"; then echo "  ext $ext OK"; else echo "  ext $ext TIDAK ADA"; fi
done

mkdir -p "$ROOT"/panel "$ROOT"/wings/passwd "$ROOT"/wings/machine-id \
  "$ROOT"/wings/archives "$ROOT"/wings/backups "$ROOT"/servers \
  "$ROOT"/logs "$ROOT"/tmp

# --- Java 8/17/21/25: JRE bionic artifact Actions, wrapper bin/java ---------
# Wrapper wajib: launcher JLI menentukan path dari nama binary, jadi binary
# asli di libexec/bin/java dan bin/java script yang set JAVA_HOME +
# LD_LIBRARY_PATH. $PREFIX/lib WAJIB sesudah dir JRE (fix libz 2026-12-27:
# deflate libz bionic bikin hash Forge processor beda; libz Termux yang
# benar, java -version keempatnya exit 0 sesudah fix).
install_jre() {
  v="$1"; dest="$ROOT/java$v"
  if [ ! -x "$dest/libexec/bin/java" ]; then
    tarball=""
    for f in "$ART"/jre"$v"-android*-release.tar.xz "$ART"/jre"$v"-android*.tar.xz \
             "$ART"/jre"$v"*.tar.xz "$ART"/jre"$v"*.tar.gz; do
      if [ -f "$f" ]; then tarball="$f"; break; fi
    done
    if [ -z "$tarball" ]; then
      echo "[install] artifact JRE $v tidak ketemu di $ART, berhenti"; exit 1
    fi
    echo "[install] ekstrak JRE $v: $tarball"
    mkdir -p "$dest"
    tar -xf "$tarball" -C "$dest" --strip-components=1 2>/dev/null \
      || tar -xf "$tarball" -C "$dest"
    # Tarball bisa membungkus satu folder; ratakan bila bin/java belum ada.
    if [ ! -e "$dest/bin/java" ]; then
      for d in "$dest"/*/; do
        if [ -e "${d}bin/java" ]; then cp -a "$d". "$dest"/; rm -rf "$d"; break; fi
      done
    fi
  fi
  if [ ! -x "$dest/libexec/bin/java" ]; then
    if [ ! -x "$dest/bin/java" ]; then
      echo "[install] JRE $v: bin/java tidak ada sesudah ekstrak, berhenti"; exit 1
    fi
    mkdir -p "$dest/libexec/bin"
    mv "$dest/bin/java" "$dest/libexec/bin/java"
    ln -sfn ../lib "$dest/libexec/lib"
  fi
  cat > "$dest/bin/java" <<EOF
#!/data/data/com.terminal/files/usr/bin/bash
export JAVA_HOME="$dest"
export LD_LIBRARY_PATH="$dest/lib:$dest/lib/server:$dest/lib/aarch64:$dest/lib/aarch64/server:$dest/lib/aarch64/jli:$PREFIX/lib:\${LD_LIBRARY_PATH:-}"
exec "$dest/libexec/bin/java" "\$@"
EOF
  chmod +x "$dest/bin/java"
  echo "[install] gate java $v"
  "$dest/bin/java" -version   # set -e: exit != 0 menghentikan install
}
for v in 8 17 21 25; do install_jre "$v"; done

# --- Panel + Wings -----------------------------------------------------------
if [ ! -f "$ROOT/panel/artisan" ]; then
  echo "[install] ekstrak panel"
  tar -xzf "$ART/panel.tar.gz" -C "$ROOT/panel"
fi
echo "[install] pasang wings"
if ! cmp -s "$ART/wings-android-arm64" "$ROOT/wings/wings" 2>/dev/null; then
  install -m 0755 "$ART/wings-android-arm64" "$ROOT/wings/wings"
fi
# fd0guard javaagent: wajib di samping binary wings, Wings memuatnya
# hanya untuk image java_8 (network init Java 8 Android menutup fd 0,
# nashorn.jar menempati fd 0, console membaca byte jar).
if [ -f "$ART/fd0guard.jar" ]; then
  install -m 0644 "$ART/fd0guard.jar" "$ROOT/wings/fd0guard.jar"
else
  echo "[install] PERINGATAN: fd0guard.jar tidak ada di artefak, console java_8 akan rusak"
fi

cd "$ROOT/panel"
if [ ! -f .env ]; then
  cp .env.example .env
  php artisan key:generate --force
fi
set_env() {
  if grep -q "^$1=" .env; then
    sed -i "s|^$1=.*|$1=$2|" .env
  else
    echo "$1=$2" >> .env
  fi
}
# APP_URL kosong terbukti: redirect mengikuti host yang dipakai, panel
# terjangkau lokal DAN Tailscale (APP_URL terisi memaksa satu host).
set_env APP_URL ""
set_env DB_CONNECTION sqlite
set_env DB_DATABASE "$ROOT/panel/database/database.sqlite"
set_env QUEUE_CONNECTION database
set_env CACHE_STORE file
set_env CACHE_DRIVER file
set_env SESSION_DRIVER file
# Tanpa Redis: SQLite + queue database + cache/session file (terbukti).
touch database/database.sqlite
php artisan migrate --force
php artisan storage:link || true

# --- Admin + node Note20 (idempotent: yang sudah ada tidak dibuat ulang) -----
PW_FILE="$ROOT/admin-password.txt"
if [ ! -f "$PW_FILE" ]; then
  (umask 077; head -c 24 /dev/urandom | base64 | tr -d '\n' > "$PW_FILE")
fi
chmod 600 "$PW_FILE"
NODE_CRED="$ROOT/wings/node-credentials.json"
MEM_TOTAL_MB=$(awk '/MemTotal/{print int($2/1024)}' /proc/meminfo)
DISK_AVAIL_MB=$(df -m "$ROOT" | awk 'NR==2{print $4}')
cat > "$ROOT/panel/pelican-install-helper.php" <<'PHP'
<?php
// Buat admin + node Note20 bila belum ada; kolom diisi hanya yang ada di
// skema panel terpasang. Password/token TIDAK dicetak ke stdout.
require __DIR__ . '/vendor/autoload.php';
$app = require __DIR__ . '/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
use Illuminate\Support\Facades\Hash;
use Illuminate\Support\Facades\Schema;
use Illuminate\Support\Str;

function fill_existing($model, array $values) {
    $cols = Schema::getColumnListing($model->getTable());
    foreach ($values as $k => $v) {
        if (in_array($k, $cols, true)) { $model->$k = $v; }
    }
    return $model;
}

$email = getenv('ADMIN_EMAIL');
$user = App\Models\User::where('email', $email)->first();
if (!$user) {
    $user = fill_existing(new App\Models\User(), [
        'email' => $email,
        'username' => 'admin',
        'name_first' => 'Admin',
        'name_last' => 'Pelican',
        'password' => Hash::make(trim(file_get_contents(getenv('PW_FILE')))),
        'root_admin' => true,
        'language' => 'en',
    ]);
    $user->save();
    echo "[install] admin dibuat: $email\n";
} else {
    echo "[install] admin sudah ada: $email (password file tidak diubah)\n";
}

$node = App\Models\Node::where('name', 'Note20')->first();
if (!$node) {
    $locationId = null;
    if (class_exists('App\Models\Location')) {
        $loc = App\Models\Location::first();
        if (!$loc) {
            $loc = fill_existing(new App\Models\Location(), [
                'short' => 'local', 'long' => 'Local',
            ]);
            $loc->save();
        }
        $locationId = $loc->id;
    }
    $node = fill_existing(new App\Models\Node(), [
        'name' => 'Note20',
        'description' => 'Pelican Wings native di Termux',
        'location_id' => $locationId,
        'fqdn' => getenv('NODE_FQDN'),
        'scheme' => 'http',
        'behind_proxy' => false,
        'maintenance_mode' => false,
        'memory' => (int) getenv('MEM_TOTAL_MB'),
        'memory_overallocate' => -1,
        'disk' => (int) getenv('DISK_AVAIL_MB'),
        'disk_overallocate' => -1,
        'upload_size' => 100,
        'daemon_token_id' => Str::random(16),
        'daemon_token' => Str::random(64),
        'daemon_listen' => (int) getenv('WINGS_PORT'),
        'daemon_sftp' => (int) getenv('SFTP_PORT'),
    ]);
    $node->save();
    echo "[install] node Note20 dibuat\n";
} else {
    echo "[install] node Note20 sudah ada\n";
}
file_put_contents(getenv('NODE_CRED'), json_encode([
    'token_id' => $node->daemon_token_id,
    'token' => $node->daemon_token,
]));
chmod(getenv('NODE_CRED'), 0600);
PHP
ADMIN_EMAIL="$ADMIN_EMAIL" PW_FILE="$PW_FILE" NODE_CRED="$NODE_CRED" \
  NODE_FQDN="$NODE_FQDN" WINGS_PORT="$WINGS_PORT" SFTP_PORT="$SFTP_PORT" \
  MEM_TOTAL_MB="$MEM_TOTAL_MB" DISK_AVAIL_MB="$DISK_AVAIL_MB" \
  php pelican-install-helper.php
rm -f pelican-install-helper.php
set_env APP_INSTALLED true
php artisan config:clear || true
echo "[install] password admin ada di $PW_FILE (chmod 600, tidak dicetak)"

# --- config.yml Wings: path device, bukan /etc/pelican -----------------------
TOKEN_ID=$(jq -r .token_id "$NODE_CRED")
TOKEN=$(jq -r .token "$NODE_CRED")
{
  echo "debug: false"
  echo "token_id: $TOKEN_ID"
  echo "token: $TOKEN"
  echo "remote: $PANEL_REMOTE"
  echo "api:"
  echo "  host: 0.0.0.0"
  echo "  port: $WINGS_PORT"
  echo "  ssl:"
  echo "    enabled: false"
  echo "    cert: $ROOT/wings/cert.pem"
  echo "    key: $ROOT/wings/key.pem"
  echo "  upload_limit: 100"
  echo "system:"
  echo "  root_directory: $ROOT/wings"
  echo "  log_directory: $ROOT/logs"
  echo "  data: $ROOT/servers"
  echo "  archive_directory: $ROOT/wings/archives"
  echo "  backup_directory: $ROOT/wings/backups"
  echo "  tmp_directory: $ROOT/tmp"
  echo "  passwd:"
  echo "    directory: $ROOT/wings/passwd"
  echo "  machine_id:"
  echo "    directory: $ROOT/wings/machine-id"
  echo "  enable_log_rotate: false"
  echo "  rootless:"
  echo "    enabled: true"
  echo "  detect_clean_exit_as_crash: false"
  echo "  sftp:"
  echo "    bind_port: $SFTP_PORT"
  echo "docker:"
  if [ -n "$SYSTEM_IPS" ]; then
    echo "  system_ips:"
    for ip in $SYSTEM_IPS; do echo "    - $ip"; done
  else
    # Kosong = GET /api/system/ips menjawab [] di Android tanpa root
    # (discovery netlink ditolak); isi IP LAN/Tailscale lewat argumen
    # install.sh bila daftar non-kosong diinginkan.
    echo "  system_ips: []"
  fi
  # CORS Wings untuk cek Reachable dari browser panel (klik bug #10):
  # origin panel Tailscale/lokal; tambah origin LAN lain bila dipakai.
  echo "allowed_origins:"
  echo "- http://100.100.10.10:$PANEL_PORT"
  echo "- http://127.0.0.1:$PANEL_PORT"
  echo "allow_cors_private_network: true"
} > "$ROOT/wings/config.yml"
chmod 600 "$ROOT/wings/config.yml"

# --- nginx panel 2927 + php-fpm ----------------------------------------------
echo "[install] nginx $PANEL_PORT + php-fpm"
mkdir -p "$PREFIX/etc/nginx" "$PREFIX/var/log/nginx" "$PREFIX/var/run"
cat > "$PREFIX/etc/nginx/pelican.conf" <<EOF
server {
    listen 0.0.0.0:$PANEL_PORT;
    server_name _;
    root $ROOT/panel/public;
    index index.php;
    client_max_body_size 100m;
    # Same-origin console websocket proxy: Wings rejects browser Origins it
    # was not started with (LAN IP/tunnel), restart would disturb servers.
    location ~ ^/wings-ws(/api/servers/[^/]+/ws)\$ {
        proxy_pass http://127.0.0.1:$WINGS_PORT\$1;
        proxy_http_version 1.1;
        proxy_set_header Upgrade \$http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Origin http://100.100.10.10:$PANEL_PORT;
        proxy_set_header Host 127.0.0.1:$WINGS_PORT;
        proxy_read_timeout 3600s;
        proxy_send_timeout 3600s;
    }
    # Same-origin Wings health proxy for the node Reachable check:
    # browser on https tunnel cannot fetch the node FQDN over http.
    # Wings /api/system requires auth, so this only ever relays its 401.
    location = /wings-health {
        proxy_pass http://127.0.0.1:$WINGS_PORT/api/system;
        proxy_http_version 1.1;
        proxy_set_header Origin http://100.100.10.10:$PANEL_PORT;
        proxy_set_header Host 127.0.0.1:$WINGS_PORT;
        proxy_connect_timeout 5s;
        proxy_read_timeout 5s;
    }
    # Same-origin Wings file transfer proxy (upload/download/backup):
    # browser-direct node FQDN URLs are Tailscale-only and CORS-blocked
    # from a local-IP origin, so route them through the panel host.
    # NOTE: rewrite+proxy_pass without URI; the $1 capture form breaks
    # the signed token query (Wings 401), proven on device 2026-12-27.
    location ~ ^/wings-file/(upload/file|download/file|download/backup)\$ {
        rewrite ^/wings-file/(.*)\$ /\$1 break;
        proxy_pass http://127.0.0.1:$WINGS_PORT;
        proxy_http_version 1.1;
        proxy_set_header Origin http://100.100.10.10:$PANEL_PORT;
        proxy_set_header Host 100.100.10.10:$WINGS_PORT;
        client_max_body_size 512m;
        proxy_request_buffering off;
        proxy_buffering off;
        proxy_connect_timeout 10s;
        proxy_send_timeout 3600s;
        proxy_read_timeout 3600s;
    }
    location / { try_files \$uri \$uri/ /index.php?\$query_string; }
    location ~ \.php\$ {
        include fastcgi_params;
        fastcgi_param SCRIPT_FILENAME \$document_root\$fastcgi_script_name;
        fastcgi_pass 127.0.0.1:9000;
    }
    location ~ /\.(?!well-known).* { deny all; }
}
EOF
grep -q pelican.conf "$PREFIX/etc/nginx/nginx.conf" || \
  sed -i "s|http {|http {\n    include $PREFIX/etc/nginx/pelican.conf;|" "$PREFIX/etc/nginx/nginx.conf"

# --- Service termux-services + cron + boot -----------------------------------
echo "[install] service termux-services"
svc() {
  mkdir -p "$PREFIX/var/service/$1/log"
  cat > "$PREFIX/var/service/$1/run" <<EOF
#!/data/data/com.terminal/files/usr/bin/bash
exec 2>&1
$2
EOF
  chmod +x "$PREFIX/var/service/$1/run"
  ln -sf "$PREFIX/share/termux-services/svlogger" "$PREFIX/var/service/$1/log/run" 2>/dev/null || true
}
svc pelican-php-fpm "exec php-fpm -F"
svc pelican-nginx "exec nginx -g 'daemon off;'"
svc pelican-queue "cd $ROOT/panel && exec php artisan queue:work --sleep=3 --tries=3"
svc pelican-cron "exec crond -f"
svc pelican-mariadb "exec mariadbd --defaults-file=$ROOT/mariadb/my.cnf"
# PATH didahului java21/bin (java Termux segfault, installer egg memanggil
# `java` polos) + JAVA_TOOL_OPTIONS tmpdir device (terbukti Fabric).
svc pelican-wings "export PELICAN_JAVA_8=$ROOT/java8/bin
export PELICAN_JAVA_17=$ROOT/java17/bin
export PELICAN_JAVA_21=$ROOT/java21/bin
export PELICAN_JAVA_25=$ROOT/java25/bin
export JAVA_TOOL_OPTIONS=-Djava.io.tmpdir=$ROOT/tmp
export PATH=$ROOT/java21/bin:\$PATH
cd $ROOT/wings && exec ./wings --config $ROOT/wings/config.yml"
# cron schedule panel tiap menit
(crontab -l 2>/dev/null | grep -v 'schedule:run'; echo "* * * * * cd $ROOT/panel && php artisan schedule:run >> /dev/null 2>&1") | crontab -

# Boot script. BELUM TERBUKTI reboot: Termux:Boot menargetkan com.termux,
# device ini com.terminal — apakah script ini terpanggil sesudah reboot
# belum pernah dites. Isi script sendiri: runsvdir + sv up semua service.
mkdir -p "$HOME/.termux/boot"
cat > "$HOME/.termux/boot/pelican.sh" <<EOF
#!/data/data/com.terminal/files/usr/bin/bash
export PREFIX="$PREFIX"
export PATH="\$PREFIX/bin:\$PATH"
if ! pgrep -f "runsvdir \$PREFIX/var/service" >/dev/null 2>&1; then
  runsvdir "\$PREFIX/var/service" >/dev/null 2>&1 &
fi
sleep 2
sv up pelican-php-fpm pelican-nginx pelican-queue pelican-cron pelican-wings pelican-mariadb
EOF
chmod +x "$HOME/.termux/boot/pelican.sh"

# --- MariaDB native + Database Host + fix data klik 2026-12-27 ---------------
# Bug #2: tanpa MariaDB/host, fitur Databases panel mati. Bind loopback
# saja, buffer pool kecil (RSS teramati ~98MB), password file 600.
echo "[install] MariaDB 127.0.0.1:3306"
mkdir -p "$ROOT/mariadb/data" "$ROOT/mariadb/run"
cat > "$ROOT/mariadb/my.cnf" <<EOF2
[mysqld]
datadir=$ROOT/mariadb/data
socket=$ROOT/mariadb/run/mysqld.sock
pid-file=$ROOT/mariadb/run/mysqld.pid
bind-address=127.0.0.1
port=3306
skip-name-resolve
innodb_buffer_pool_size=64M
key_buffer_size=16M
max_connections=50
performance_schema=OFF
tmp_table_size=16M
max_heap_table_size=16M
table_open_cache=64
thread_cache_size=8
character-set-server=utf8mb4
collation-server=utf8mb4_unicode_ci
log-error=$ROOT/mariadb/mariadb.log
[client]
socket=$ROOT/mariadb/run/mysqld.sock
port=3306
EOF2
# JANGAN tulis basedir= di my.cnf: mariadb-install-db menggandakannya.
if [ ! -d "$ROOT/mariadb/data/mysql" ]; then
  mariadb-install-db --defaults-file="$ROOT/mariadb/my.cnf" \
    --datadir="$ROOT/mariadb/data" --auth-root-authentication-method=normal \
    > "$ROOT/mariadb/install-db.log" 2>&1
fi
for f in root-password.txt dbhost-password.txt; do
  if [ ! -f "$ROOT/mariadb/$f" ]; then
    (umask 077; head -c 24 /dev/urandom | base64 | tr -d '\n/+=' > "$ROOT/mariadb/$f")
  fi
  chmod 600 "$ROOT/mariadb/$f"
done
sv up pelican-mariadb 2>/dev/null || true
for i in 1 2 3 4 5 6 7 8 9 10; do
  mariadb-admin --defaults-file="$ROOT/mariadb/my.cnf" ping >/dev/null 2>&1 && break
  sleep 2
done
mariadb-admin --defaults-file="$ROOT/mariadb/my.cnf" ping
# User pelican + root password; idempotent, password tidak dicetak.
# Root tanpa password hanya pada init pertama; sesudah itu pakai file.
ROOTPW="$(cat "$ROOT/mariadb/root-password.txt")"
DBPW="$(cat "$ROOT/mariadb/dbhost-password.txt")"
if mariadb --defaults-file="$ROOT/mariadb/my.cnf" -u root -e "SELECT 1" >/dev/null 2>&1; then
  mariadb --defaults-file="$ROOT/mariadb/my.cnf" -u root <<SQL
ALTER USER 'root'@'localhost' IDENTIFIED BY '$ROOTPW';
CREATE USER IF NOT EXISTS 'pelican'@'127.0.0.1' IDENTIFIED BY '$DBPW';
ALTER USER 'pelican'@'127.0.0.1' IDENTIFIED BY '$DBPW';
CREATE USER IF NOT EXISTS 'pelican'@'localhost' IDENTIFIED BY '$DBPW';
ALTER USER 'pelican'@'localhost' IDENTIFIED BY '$DBPW';
GRANT ALL PRIVILEGES ON *.* TO 'pelican'@'127.0.0.1' WITH GRANT OPTION;
GRANT ALL PRIVILEGES ON *.* TO 'pelican'@'localhost' WITH GRANT OPTION;
DELETE FROM mysql.user WHERE User='';
DROP DATABASE IF EXISTS test;
FLUSH PRIVILEGES;
SQL
fi
# Database Host di panel + fix data: alias SFTP NULL (bug #1, fallback
# fqdn), Paper USER_AGENT default (bug #5), daemon_config origins (#10).
cat > "$ROOT/panel/pelican-devicefix-helper.php" <<'PHP'
<?php
require __DIR__ . '/vendor/autoload.php';
$app = require __DIR__ . '/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
App\Models\Node::query()->update(['daemon_sftp_alias' => null]);
foreach (App\Models\Node::all() as $node) {
    $cfg = $node->daemon_config ?? [];
    $cfg['allowed_origins'] = ['http://100.100.10.10:2927', 'http://127.0.0.1:2927'];
    $cfg['allow_cors_private_network'] = true;
    $node->daemon_config = $cfg;
    $node->save();
}
App\Models\EggVariable::where('env_variable', 'USER_AGENT')
    ->where(fn ($q) => $q->whereNull('default_value')->orWhere('default_value', ''))
    ->update(['default_value' => 'PelicanPanel/1.0 (contact: admin@localhost)']);
if (!App\Models\DatabaseHost::where('host', '127.0.0.1')->where('port', 3306)->exists()) {
    app(App\Services\Databases\Hosts\HostCreationService::class)->handle([
        'name' => 'MariaDB Note20', 'host' => '127.0.0.1', 'port' => 3306,
        'username' => 'pelican',
        'password' => trim(file_get_contents(getenv('HOME') . '/pelican/mariadb/dbhost-password.txt')),
        'max_databases' => null,
        'node_ids' => App\Models\Node::pluck('id')->all(),
    ]);
    echo "[install] Database Host MariaDB Note20 dibuat\n";
}
PHP
php "$ROOT/panel/pelican-devicefix-helper.php"
rm -f "$ROOT/panel/pelican-devicefix-helper.php"
# Patch panel device (bug #3 disk base_path, #9 icon URL absolut,
# #16 FQDN loopback): build/pelican/patches/panel-device-fixes.patch
# wajib masuk bundle panel; install.sh tidak mengedit kode panel.

cat <<EOF
[install] Selesai tahap file (clean-install dari nol BELUM terbukti).
1. sv up pelican-php-fpm pelican-nginx pelican-queue pelican-cron pelican-wings pelican-mariadb
2. Panel: http://<IP-lokal-atau-Tailscale>:$PANEL_PORT (APP_URL kosong,
   ikut host yang dipakai). Login admin $ADMIN_EMAIL, password di $PW_FILE.
3. Node Note20 + $ROOT/wings/config.yml sudah dibuat (Wings $WINGS_PORT,
   SFTP $SFTP_PORT). Heap server MC terbukti -Xmx1536M, satu server aktif.
EOF
grep MemAvailable /proc/meminfo
