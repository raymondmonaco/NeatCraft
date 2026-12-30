#!/usr/bin/env bash
# Temporary: opens each page in the real app and saves a picture.
exe="$1"; out="$2"; mkdir -p "$out"
export NEATCRAFT_SHOT_DELAY="${DELAY:-6}"
one() { # name page [theme]
  local t0=$SECONDS
  "$exe" --screenshot "$out/$1.png" --page "$2" --theme "${3:-dark}" > "$out/$1.log" 2>&1 &
  local pid=$! n=0
  while kill -0 $pid 2>/dev/null && [ $n -lt "${LIMIT:-60}" ]; do sleep 1; n=$((n+1)); done
  if kill -0 $pid 2>/dev/null; then echo "HUNG $1"; kill -9 $pid 2>/dev/null; fi
  wait $pid; local code=$?
  if [ -s "$out/$1.png" ]; then echo "ok   $1 ($((SECONDS-t0))s)"; else echo "FAIL $1 exit $code"; tail -5 "$out/$1.log"; fi
}
# three at a time; each picture is its own process and file
shot() { while [ "$(jobs -rp | wc -l)" -ge "${SLOTS:-3}" ]; do sleep 0.5; done; one "$@" & }
if [ -n "$ONLY" ]; then one first smartcare; exit; fi
shot smartcare smartcare; shot smartcare-light smartcare light
for p in activity tools notifications settings cleanup protection performance applications clutter; do shot "$p" "$p"; done
for p in $PAGES; do shot "$p" "$p"; done
for p in $SCANS; do NEATCRAFT_SHOT_DELAY=40 LIMIT=90 shot "scan-$p" "$p+scan"; done
for t in overview cpu memory disks network battery sensors time rules; do shot "monitor-$t" "monitor:$t"; done
export NEATCRAFT_SHOT_DELAY=25 LIMIT=80
shot weather weather; shot weather-radar weather:radar; shot flights weather:flights; shot flights-light weather:flights light
shot intel "intel:daynight,cables,quakes,satellites,disasters,alerts,military,news,fires,sites"
shot intel-weather "intel:wind,rain,aurora"
shot intel-cameras "intel:cameras,ships,livenews,aircraft@51.5,-0.12,9" light
wait
