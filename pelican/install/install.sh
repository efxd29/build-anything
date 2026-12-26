#!/data/data/com.terminal/files/usr/bin/bash
# Pelican Panel + Wings Native di Termux — install satu perintah (PRD §4/§6).
# Pakai: bash install.sh [folder-artefak]
# Artefak dari Actions pelican-build: wings-android-arm64, panel.tar.gz,
# jre8-android*-release.tar.xz. Semua compile di Actions, tidak di Termux.
set -eu
ART="${1:-$HOME/pelican-artifacts}"
ROOT="$HOME/pelican"
PANEL_PORT=2927
WINGS_PORT=8080
SFTP_PORT=2022

echo "[install] RAM:"; grep MemAvailable /proc/meminfo
AVAIL=$(awk '/MemAvailable/{print $2}' /proc/meminfo)
if [ "$AVAIL" -lt 1048576 ]; then echo "[install] RAM bebas <1GB, berhenti"; exit 1; fi

echo "[install] paket Termux (PRD §4)"
pkg install -y php php-fpm php-gd composer nginx sqlite cronie jq curl unzip \
  openjdk-17 openjdk-21 openjdk-25 termux-services

echo "[install] gate php -m"
php -v | head -1
for ext in gd mysql mbstring bcmath xml curl zip intl sqlite3; do
  if php -m | grep -qi "^$ext$"; then echo "  ext $ext OK"; else echo "  ext $ext TIDAK ADA"; fi
done
echo "[install] gate java paket Termux"
for v in 17 21 25; do
  J="$PREFIX/lib/jvm/java-$v-openjdk/bin/java"
  if [ -x "$J" ]; then "$J" -version 2>&1 | head -1 || echo "  java $v GAGAL exit $?"; else echo "  java $v tidak ketemu di $J"; fi
done

mkdir -p "$ROOT"/{panel,wings,servers,logs,tmp,java8}
echo "[install] ekstrak panel"
tar -xzf "$ART/panel.tar.gz" -C "$ROOT/panel"
echo "[install] pasang wings"
install -m 0755 "$ART/wings-android-arm64" "$ROOT/wings/wings"
echo "[install] ekstrak java8"
tar -xJf "$ART"/jre8-android*-release.tar.xz -C "$ROOT/java8" --strip-components=1 2>/dev/null \
  || tar -xJf "$ART"/jre8-android*-release.tar.xz -C "$ROOT/java8"
# Wrapper Java 8: launcher JLI menentukan path dari nama binary.
if [ -x "$ROOT/java8/bin/java" ] && [ ! -d "$ROOT/java8/libexec" ]; then
  mkdir -p "$ROOT/java8/libexec/bin"
  mv "$ROOT/java8/bin/java" "$ROOT/java8/libexec/bin/java"
  ln -sfn ../lib "$ROOT/java8/libexec/lib"
  cat > "$ROOT/java8/bin/java" <<EOF
#!/data/data/com.terminal/files/usr/bin/bash
export JAVA_HOME="$ROOT/java8"
export LD_LIBRARY_PATH="$ROOT/java8/lib/aarch64/jli:$ROOT/java8/lib/aarch64:$ROOT/java8/lib/aarch64/server:\${LD_LIBRARY_PATH:-}"
exec "$ROOT/java8/libexec/bin/java" "\$@"
EOF
  chmod +x "$ROOT/java8/bin/java"
fi
"$ROOT/java8/bin/java" -version 2>&1 | head -1 || echo "[install] java8 GAGAL"

cd "$ROOT/panel"
if [ ! -f .env ]; then
  cp .env.example .env
  php artisan key:generate --force
fi
# SQLite, queue database, cache file, tanpa Redis (PRD §4)
python3 - <<'PY' 2>/dev/null || true
import re
s = open('.env').read()
def setk(k, v):
    global s
    s = re.sub(rf'^{k}=.*$', f'{k}={v}', s, flags=re.M) if re.search(rf'^{k}=', s, re.M) else s + f'\n{k}={v}\n'
setk('APP_URL', 'http://100.100.10.10:2927')
setk('DB_CONNECTION', 'sqlite')
setk('QUEUE_CONNECTION', 'database')
setk('CACHE_STORE', 'file')
setk('SESSION_DRIVER', 'file')
open('.env', 'w').write(s)
PY
touch database/database.sqlite
php artisan migrate --force
php artisan storage:link || true

echo "[install] nginx $PANEL_PORT + php-fpm"
mkdir -p "$PREFIX/etc/nginx" "$PREFIX/var/log/nginx" "$PREFIX/var/run"
cat > "$PREFIX/etc/nginx/pelican.conf" <<EOF
server {
    listen 0.0.0.0:$PANEL_PORT;
    server_name _;
    root $ROOT/panel/public;
    index index.php;
    client_max_body_size 100m;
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
svc pelican-wings "export PELICAN_JAVA_8=$ROOT/java8/bin
export PELICAN_JAVA_17=$PREFIX/lib/jvm/java-17-openjdk/bin
export PELICAN_JAVA_21=$PREFIX/lib/jvm/java-21-openjdk/bin
export PELICAN_JAVA_25=$PREFIX/lib/jvm/java-25-openjdk/bin
cd $ROOT/wings && exec ./wings --config $ROOT/wings/config.yml"
# cron schedule panel tiap menit
(crontab -l 2>/dev/null | grep -v 'schedule:run'; echo "* * * * * cd $ROOT/panel && php artisan schedule:run >> /dev/null 2>&1") | crontab -

cat <<EOF
[install] Selesai tahap file. Berikutnya (di panel):
1. sv up pelican-php-fpm pelican-nginx pelican-queue pelican-cron
2. Buka http://100.100.10.10:$PANEL_PORT atau IP lokal:$PANEL_PORT, buat admin.
3. Buat Node: alamat 100.100.10.10, Wings port $WINGS_PORT, SFTP $SFTP_PORT,
   salin config.yml dari panel ke $ROOT/wings/config.yml
   (system.data=$ROOT/servers, root_directory=$ROOT/wings).
4. sv up pelican-wings, cek node tersambung.
EOF
grep MemAvailable /proc/meminfo
