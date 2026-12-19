#!/usr/bin/env bash
set -u
tag=$1
shift
test -z "$(git status --porcelain)" || exit 1
export CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-r22-target CARGO_BUILD_JOBS=4
log="/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/f2-$tag.log"
code=0
{
    git rev-parse HEAD
    printf '%q ' "$@"
    printf '\n'
    "$@" || code=$?
    printf 'EXIT=%d\n' "$code"
} >"$log" 2>&1
grep -A3 -E '^test .*FAILED|^test result:|panicked at|^error|^EXIT=' "$log" | cut -c1-400 || true
exit "$code"
