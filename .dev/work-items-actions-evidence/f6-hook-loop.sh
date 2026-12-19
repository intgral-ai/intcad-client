#!/usr/bin/env bash
set -u
runs=${1:-30}
whole_log=${2:-}
commit=$(git rev-parse HEAD)
build=$(cargo test --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft --bin intcad --no-run 2>&1)
code=$?
printf '%s\n' "$build"
binary=$(sed -nE 's/^ *Executable.*\((.*)\)$/\1/p' <<<"$build")
if ((code != 0)) || [[ ! -x "$binary" ]]; then
    exit 1
fi
# Hold the built binary so later Cargo invocations cannot replace it between runs.
snapshot=$(mktemp -d /tmp/opencode/f6-hook-binary.XXXXXX) || exit 1
trap 'rm -f -- "$snapshot/intcad"; rmdir -- "$snapshot"' EXIT
cp --reflink=auto -- "$binary" "$snapshot/intcad" || exit 1
binary="$snapshot/intcad"
printf '%q ' "$binary" record_ recovery_archive_
printf '\n'
failed=0
injected=0
for ((run=1; run<=runs; run++)); do
    printf '\nRUN=%d\n' "$run"
    output=$("$binary" record_ recovery_archive_ 2>&1)
    code=$?
    printf '%s\n' "$output"
    if ((code != 0)); then
        ((failed+=1))
        if grep -Fq 'injected replacement failure at 1' <<<"$output"; then
            ((injected+=1))
        fi
    fi
done
printf 'RUNS=%d FAILED_RUNS=%d REPLACE_INJECTION_FAILURE_RUNS=%d\n' "$runs" "$failed" "$injected"
if [[ -n "$whole_log" ]]; then
    whole_status=0
    {
        printf '%s\n' "$commit"
        printf '%q\n' "$binary"
        "$binary" || whole_status=$?
        printf 'EXIT=%d\n' "$whole_status"
    } >"$whole_log" 2>&1
fi
((failed == 0))
