#!/bin/sh
# Benchmark Flint with N tabs (optionally split), each pane streaming output like an agent session.
# Usage: scripts/bench.sh TABS [SECONDS] [split]
#   scripts/bench.sh 1 20          one tab
#   scripts/bench.sh 15 30         fifteen tabs
#   scripts/bench.sh 15 30 split   fifteen tabs, each split in two (30 panes)
# Writes the profile to a scratch folder and prints the summary. Stops only the PID it started.
set -eu
TABS="${1:?usage: scripts/bench.sh TABS [SECONDS] [split]}"
SECS="${2:-20}"
SPLIT="${3:-}"
cd "$(dirname "$0")/.."
cargo build --release --quiet
OUT="${BENCH_OUT:-$(mktemp -d "${TMPDIR:-/tmp}/flint-bench.XXXXXX")}"
CFG="$OUT/config"
mkdir -p "$CFG"

if [ -n "$SPLIT" ]; then export FLINT_BENCH_SPLIT=1; fi
FLINT_PROFILE=1 FLINT_BENCH="$TABS" FLINT_CONFIG_DIR="$CFG" FLINT_NO_TELEMETRY=1 \
  ./target/release/flint 2> "$OUT/profile.log" &
PID=$!
echo "$PID" > "$OUT/pid"

: > "$OUT/resources.log"
i=0
while [ "$i" -lt "$SECS" ]; do
  sleep 2
  i=$((i + 2))
  if ! kill -0 "$PID" 2>/dev/null; then echo "flint exited early"; break; fi
  ps -o rss=,%cpu= -p "$PID" >> "$OUT/resources.log" 2>/dev/null || true
done
kill "$(cat "$OUT/pid")" 2>/dev/null || true
wait "$PID" 2>/dev/null || true

echo "== tabs=$TABS split=${SPLIT:-no} seconds=$SECS =="
echo "-- profile windows (first 2, last 2):"
grep '^\[profile\]' "$OUT/profile.log" | sed -n '1,2p'
grep '^\[profile\]' "$OUT/profile.log" | tail -2
echo "-- resources (RSS KB, CPU %) samples:"
awk '{rss+=$1; cpu+=$2; n++; if($1>maxr)maxr=$1; if($2>maxc)maxc=$2} END {if(n) printf "rss avg=%.0f max=%.0f KB   cpu avg=%.1f max=%.1f %%  (n=%d)\n", rss/n, maxr, cpu/n, maxc, n}' "$OUT/resources.log"
echo "logs: $OUT"
