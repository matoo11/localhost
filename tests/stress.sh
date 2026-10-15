#!/bin/sh
# siege + memory leak check.
# Usage: tests/stress.sh [seconds]   (run from the project root)
# Needs siege (sudo apt install siege). Falls back to ab if siege is missing.

DURATION=${1:-30}
URL=http://127.0.0.1:8080/empty.html

cargo build --release -q || exit 1
./target/release/localhost config/server.conf > /dev/null 2>&1 &
PID=$!
trap 'kill $PID 2>/dev/null' EXIT
sleep 1

fds() { ls /proc/$PID/fd | wc -l; }
mem() { awk '/VmRSS/ {print $2}' /proc/$PID/status; }

FDS_BEFORE=$(fds)
MEM_BEFORE=$(mem)
echo "before: $FDS_BEFORE open fds, ${MEM_BEFORE} kB memory"

if command -v siege > /dev/null; then
    siege -b -t"${DURATION}"S "$URL" 2>&1 | tee /tmp/localhost_siege.txt
    AVAILABILITY=$(awk '/Availability/ {print $2}' /tmp/localhost_siege.txt)
else
    echo "siege not found, using ab instead"
    ab -t "$DURATION" -n 10000000 -c 50 -k "$URL" 2>&1 | tee /tmp/localhost_ab.txt
    DONE=$(awk '/Complete requests/ {print $3}' /tmp/localhost_ab.txt)
    FAILED=$(awk '/Failed requests/ {print $3}' /tmp/localhost_ab.txt)
    AVAILABILITY=$(awk "BEGIN {printf \"%.2f\", 100 * ($DONE - $FAILED) / $DONE}")
fi

sleep 2
FDS_AFTER=$(fds)
MEM_AFTER=$(mem)
echo "after:  $FDS_AFTER open fds, ${MEM_AFTER} kB memory"
echo "availability: $AVAILABILITY %"

OK=0
if ! kill -0 $PID 2>/dev/null; then echo "FAIL: the server died"; OK=1; fi
if awk "BEGIN {exit !($AVAILABILITY < 99.5)}"; then echo "FAIL: availability below 99.5 %"; OK=1; fi
if [ "$FDS_AFTER" -gt "$FDS_BEFORE" ]; then echo "FAIL: file descriptors leaked"; OK=1; fi
[ $OK -eq 0 ] && echo "PASS"
exit $OK
