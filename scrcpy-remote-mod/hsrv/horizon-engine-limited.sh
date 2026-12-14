#!/data/data/com.termux/files/usr/bin/bash
# RAM-capped launcher for Ben's mods engine. engine.path points HERE.
# Hard limits so the engine can never exhaust the phone:
#  - watchdog polls RSS + MemAvailable every 1s; over cap or below
#    floor -> kill ONLY the mods engine, fall back to ORIGINAL engine
#    (server stays up, Termux/phone survive)
#  - MIMALLOC_ALLOW_THP=0 (engine allocator is mimalloc; glibc MALLOC_*
#    tunables are dead on Android), worker thread caps
# No ulimit -v: engine VSZ ~13.8 GB reservations, cap kills instantly.
# ulimit -m is ignored on Linux/Android.
set -u
DIR="$(cd "$(dirname "$0")" && pwd)"
ENGINE="$DIR/horizon-engine"
ORIGINAL="/data/data/com.termux/files/usr/bin/horizon-engine"
CAP_KB=921600            # 900 MB RSS hard cap
FLOOR_KB=1572864         # keep >=1.5 GB MemAvailable for the phone
LOG="$DIR/ram-limit.log"
export MIMALLOC_ALLOW_THP=0
export HORIZON_WORKER_THREADS=3
export HORIZON_JOB_THREADS=2
ulimit -s 2048 2>/dev/null || true

echo "$(date '+%F %T') start mods engine cap=${CAP_KB}KB floor=${FLOOR_KB}KB" >> "$LOG"
"$ENGINE" "$@" &
PID=$!
trap 'kill -TERM $PID 2>/dev/null' TERM INT
PEAK=0
while kill -0 "$PID" 2>/dev/null; do
  RSS=0
  for P in $PID $(pgrep -P "$PID" 2>/dev/null); do
    R=$(awk '/VmRSS/{print $2}' "/proc/$P/status" 2>/dev/null || echo 0)
    RSS=$((RSS + ${R:-0}))
  done
  [ "$RSS" -gt "$PEAK" ] && PEAK=$RSS
  AVAIL=$(awk '/MemAvailable/{print $2}' /proc/meminfo 2>/dev/null || echo 99999999)
  if [ "${RSS:-0}" -gt "$CAP_KB" ] || [ "${AVAIL:-99999999}" -lt "$FLOOR_KB" ]; then
    echo "$(date '+%F %T') RSS ${RSS}KB peak ${PEAK}KB avail ${AVAIL}KB over limit, killing mods engine, falling back to original" >> "$LOG"
    pkill -9 -P "$PID" 2>/dev/null; kill -9 "$PID" 2>/dev/null
    wait "$PID" 2>/dev/null
    exec "$ORIGINAL" "$@"
  fi
  sleep 1
done
wait "$PID"; CODE=$?
echo "$(date '+%F %T') mods engine exited code=$CODE peakRSS=${PEAK}KB" >> "$LOG"
exit $CODE
