#!/usr/bin/env bash
set -u
tag=$1
shift
test "$(git branch --show-current)" = integration/develop-c85706d && test -z "$(git status --porcelain)" || exit 1
export CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-botfix-target CARGO_BUILD_JOBS=4
log="/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/sync-develop-$tag.log"
code=0
{
    git rev-parse HEAD
    printf '%q ' "$@"
    printf '\n'
    "$@" || code=$?
    printf 'EXIT=%d\n' "$code"
} >"$log" 2>&1
grep -E '^test .*FAILED|^test result:|panicked at|^error|^EXIT=' "$log" | cut -c1-400 || true
exit "$code"
