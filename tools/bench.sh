#!/bin/bash
# Compares viewers: tools/bench.sh <runs> <photoview.exe> [picture...]
cd "$(dirname "$0")/.."
runs=$1; other=$2; shift 2
for p in "$@"; do for app in photos "$other" target/release/rustview.exe; do target/release/examples/bench_open.exe $runs "$p" "$app" 2>&1 | tail -2; done; done
