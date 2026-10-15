#!/bin/sh
# Runs every test and prints pass / fail.
# Usage: tests/run_all.sh   (run from the project root)

STATUS=0
echo "== cargo test (unit + http integration tests)"
if cargo test -q; then echo "PASS: cargo test"; else echo "FAIL: cargo test"; STATUS=1; fi

echo "== stress test (10 s)"
if sh tests/stress.sh 10; then echo "PASS: stress"; else echo "FAIL: stress"; STATUS=1; fi

[ $STATUS -eq 0 ] && echo "ALL PASSED" || echo "SOME TESTS FAILED"
exit $STATUS
