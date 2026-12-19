#!/usr/bin/env bash
set -Eeuo pipefail
umask 077
export LC_ALL=C CARGO_TERM_COLOR=never
C=$HOME/.cache/intcad-platform-ci
PC=$HOME/Code/intgral/platform-014-wire
NC=$HOME/.cargo/git/checkouts/solidcore-dc12a82712643b63/b884709
R=$HOME/.cargo/git/checkouts/solidcore-a854643c1e2d477c/f5e8e9a
B=$C/platform31-unsuppressed-wire.Y6tGV7
PRIOR=$C/platform31-clean-cci.KRXv4A
D=$(cd "$(dirname "$0")" && pwd)
P=$D/platform N=$D/native E=$D/evidence T=$D/target
PS=764435cc61758ad89d38c46ae6faaf14e82cc5ed
PT=e6e6448c639ea297b71a8ecaa99d4823a1cf2a90
NS=b8847093a112c576a5da026969be3a409e37cc39
NT=6122ae3dec673d392b16722a1653ce0acf8f9628
RS=f5e8e9a29e0c9b7cf6c4040a5bc8878382b3c62f
RT=55b64aa11884d4d11d28c82c20f4dec1326797a1
triple=x86_64-unknown-linux-gnu
config="paths=[\"$N/crates/solidcore\"]"
testpath=crates/kernel/src/curvecorner_tests.rs
toolchain=/nix/store/cvbcq06h2vh5x7dnqchs02sqfwgn5rgp-rust-default-1.99.1
invoked=0

mkdir -p "$E" "$T"
exec >"$E/driver.log" 2>&1

identity() {
    printf '%s\n' "$1"
    GIT_OPTIONAL_LOCKS=0 git -C "$1" remote -v &&
    GIT_OPTIONAL_LOCKS=0 git -C "$1" log -1 --format='%H %T %s' &&
    GIT_OPTIONAL_LOCKS=0 git -C "$1" status --short --branch --untracked-files=all "${@:2}"
}
origins() {
    for repo in "$PC" "$NC" "$R"; do identity "$repo" || return; done
    sha256sum "$PC/Cargo.lock" "$NC/Cargo.lock" "$R/Cargo.lock" "$R/crates/solidcore-record/Cargo.toml"
}
checkid() { test "$(git -C "$1" rev-parse HEAD 'HEAD^{tree}')" = "$2"$'\n'"$3"; }
clean() { test -z "$(GIT_OPTIONAL_LOCKS=0 git -C "$1" status --porcelain=v1 --untracked-files=all --ignored)"; }
scratch_status() {
    identity "$P" --ignored && clean "$P" && identity "$N" --ignored && clean "$N"
}
rollback() {
    local repo name
    for name in native platform; do
        repo=$D/$name
        test -f "$E/observer.$name.tree" || continue
        test "$(git -C "$repo" write-tree)" = "$(cat "$E/observer.$name.tree")" || return
        git -C "$repo" diff --quiet || return
        test -z "$(git -C "$repo" ls-files --others)" || return
        sha256sum --quiet -c "$E/observer.$name.checksum" || return
        git -C "$repo" apply --index --reverse --check "$E/observer.$name.patch" || return
        git -C "$repo" apply --index --reverse "$E/observer.$name.patch" || return
        test "$(git -C "$repo" write-tree)" = "$(git -C "$repo" rev-parse 'HEAD^{tree}')" || return
        printf 'Reversed exact %s patch to %s\n' "$name" "$(git -C "$repo" write-tree)"
    done
}
manifest() {
    local f
    for f in run.sh $(cd "$D" && find evidence helpers -maxdepth 1 -type f ! -name manifest.verify.log ! -name manifest.verify.exit | sort) \
        seed/evidence/observer.platform.patch seed/helpers/p31-cci-observe.py; do
        sha256sum "$D/$f"
    done >"$D/SHA256SUMS"
    sha256sum "$D/SHA256SUMS" >"$D/SHA256SUMS.sha256"
    (cd "$D" && sha256sum --quiet -c SHA256SUMS >"$E/manifest.verify.log" 2>&1)
    printf '%s\n' "$?" >"$E/manifest.verify.exit"
}
finish() {
    local rc=$? r=0 s=0 i=0 d=0 c=0 o=0 m=0
    set +e +x
    trap - EXIT
    if ((!invoked)); then tail -40 "$E/driver.log" >"$E/pretest-abort.log"; fi
    if ((invoked)); then
        sha256sum --quiet -c "$E/source-tested.sha256" >"$E/source-readback.log" 2>&1 || d=$?
        identity "$P" >"$E/platform-post-test.status" || d=$?
        identity "$N" >"$E/native-post-test.status" || d=$?
        if [[ -f "$E/cci.raw" && -f "$PRIOR/evidence/cci.raw" ]]; then
            cmp "$E/cci.raw" "$PRIOR/evidence/cci.raw" >"$E/cci.compare.log" 2>&1 || c=$?
        fi
        if [[ -f "$E/failure.raw" && -f "$B/test.log" ]]; then
            grep '^at 0\.01x:' "$B/test.log" >"$E/baseline-failure.raw" || true
            cmp "$E/failure.raw" "$E/baseline-failure.raw" >"$E/failure.compare.log" 2>&1 || o=$?
        fi
        if grep -q '^\[uv31\] scale=[0-9.]* face phase=post-face-classify-snapshot' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* face phase=post-face-classify-live' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* face phase=p9-before-contact' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* face phase=p9-after-contact' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* face phase=merge-before-linked' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* face phase=merge-after-linked' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* face phase=post-insert-rib' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* face phase=pre-trim' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* slot phase=' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* probe phase=' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* witness phase=pre-trim' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* walk phase=pre-trim' "$E/test.log" \
            && grep -q '^\[uv31\] scale=[0-9.]* walk exit=' "$E/test.log"; then :; else m=9; fi
        rollback >"$E/rollback.log" 2>&1 || r=$?
        if [[ -f "$E/clean-before.log" ]]; then
            scratch_status >"$E/clean-after.log" 2>&1 && cmp "$E/clean-before.log" "$E/clean-after.log" || s=$?
        fi
        if [[ -f "$E/origins-before.log" ]]; then
            origins >"$E/origins-after.log" 2>&1 && cmp "$E/origins-before.log" "$E/origins-after.log" || i=$?
        fi
        printf 'source_readback=%s rollback=%s scratch_status=%s original_identity=%s cci_compare=%s failure_compare=%s phase=%s\n' \
            "$d" "$r" "$s" "$i" "$c" "$o" "$m" >"$E/restore.exit"
        if ((r || s || i || d || c || o || m)); then rc=125; fi
    fi
    printf '%s\n' "$rc" >"$E/driver.exit"
    date -Is
    manifest || true
    exec 1>&- 2>&-
    exit "$rc"
}
trap finish EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
set -x
date -Is
printf '%s\n' "D=$D" "P=$P" "N=$N" "T=$T" >"$E/paths.log"
sha256sum "$D/helpers/p31-clean-observe.py" "$D/helpers/compare-closure.py" \
    "$D/seed/evidence/observer.platform.patch" "$D/seed/helpers/p31-cci-observe.py" >"$E/input.sha256"
(cd "$PRIOR" && sha256sum --quiet -c SHA256SUMS) >"$E/prior-archive-check.log" 2>&1
(cd "$B" && sha256sum --quiet -c SHA256SUMS) >"$E/baseline-check.log" 2>&1
origins >"$E/origins-before.log"
checkid "$PC" "$PS" "$PT"
test -z "$(GIT_OPTIONAL_LOCKS=0 git -C "$PC" status --porcelain=v1 --untracked-files=all)"
checkid "$NC" "$NS" "$NT"
checkid "$R" "$RS" "$RT"
for repo in "$NC" "$R"; do
    test "$(GIT_OPTIONAL_LOCKS=0 git -C "$repo" status --porcelain=v1 --untracked-files=all --ignored)" = '?? .cargo-ok'
done
test -d "$toolchain/bin"
git clone --no-local --no-checkout "$PC" "$P"
git clone --no-local --no-checkout "$NC" "$N"
git -C "$P" switch --detach "$PS"
git -C "$N" switch --detach "$NS"
git -C "$P" remote set-url origin https://github.com/intgral-ai/intcad-platform.git
git -C "$N" remote set-url origin https://github.com/intgral-ai/solidcore
checkid "$P" "$PS" "$PT"
checkid "$N" "$NS" "$NT"
for repo in "$P" "$N"; do
    test "$(git -C "$repo" rev-parse --absolute-git-dir)" = "$repo/.git"
    test ! -e "$repo/.git/objects/info/alternates"
done
scratch_status >"$E/clean-before.log"
python3 "$D/helpers/p31-clean-observe.py" "$P" "$N" "$D/seed"

git -C "$P" add -- crates/smlib/src/core/{blend,history}.rs
git -C "$N" add -- crates/solidcore/src/{p31_observer,lib,kernel,boolean/merge/p4/kernel_adapter}.rs \
    crates/solidcore/src/{query/face/p2,query/loop,curve/curve/p8,intersect/curve_class/p9,intersect/point_class}.rs \
    crates/solidcore/src/{blend/fillet_executive/session/insertion/live,blend/fillet_geom/p6,topology/topology_traverser}.rs
for name in platform native; do
    repo=$D/$name
    git -C "$repo" diff --cached --check HEAD
    git -C "$repo" diff --cached --binary --full-index HEAD >"$E/observer.$name.patch"
    git -C "$repo" diff --cached --raw --no-abbrev HEAD >"$E/observer.$name.raw"
    git -C "$repo" write-tree >"$E/observer.$name.tree"
    sha256sum "$E/observer.$name.patch" >"$E/observer.$name.checksum"
    git -C "$repo" apply --index --reverse --check "$E/observer.$name.patch"
    git -C "$repo" diff --quiet
    test -z "$(git -C "$repo" ls-files --others)"
done
test "$(wc -l <"$E/observer.platform.raw")" = 2
test "$(wc -l <"$E/observer.native.raw")" = 12
git -C "$P" diff --exit-code HEAD -- "$testpath" Cargo.lock Cargo.toml .cargo rust-toolchain.toml
git -C "$N" diff --exit-code HEAD -- Cargo.lock Cargo.toml .cargo crates/solidcore/Cargo.toml
test "$(git -C "$P" rev-parse "HEAD:$testpath")" = 6cc984552c5d0f2a37c049ae852435fdc4fd5535
sha256sum "$P/$testpath" "$P/Cargo.lock" "$P/.cargo/config.toml" "$N/Cargo.lock" >"$E/unchanged-test-config.sha256"

export PATH="$toolchain/bin:/nix/store/z4c6k0mrlkwl3s4w9ysxc8vq1wylm3ms-gcc-wrapper-15.3.0/bin:$PATH"
test "$(uname -sm)" = 'Linux x86_64'
{ rustc -vV; cargo -vV; } >"$E/toolchain.log"
test "$(rustc -V | cut -d' ' -f2)" = 1.99.1
test "$(cargo -V | cut -d' ' -f2)" = 1.99.1
if env | cut -d= -f1 | grep -E '^(PROPTEST_|RUST_TEST_|RUSTFLAGS$|RUSTDOCFLAGS$|CARGO_ENCODED_|CARGO_BUILD_|RUSTC($|_)|RUSTDOC($|_)|CARGO_TARGET_|CARGO_PROFILE_|CARGO_HOME$|CARGO_PATHS$|CARGO_SOURCE_|PLATFORM31_)'; then exit 1; fi
{ df -h "$D" "$T"; test "$(df -B1 --output=avail "$T" | tail -1)" -ge $((50*1024**3)); } >"$E/disk-before.log"
test -z "$(find "$T" -mindepth 1 -print -quit)"
printf 'Fresh isolated target: %s; not shared with prior artifacts.\n' "$T" >"$E/target.log"
cd "$P"
export CARGO_TARGET_DIR="$T"
nice -n 10 cargo metadata --offline --locked --format-version 1 --filter-platform "$triple" >"$E/pinned.json" 2>"$E/pinned.stderr"
nice -n 10 cargo --config "$config" metadata --offline --locked --format-version 1 --filter-platform "$triple" >"$E/override.json" 2>"$E/override.stderr"
python3 "$D/helpers/compare-closure.py" "$E/pinned.json" "$E/override.json" "$N" >"$E/closure.log"
{
    for repo in "$P" "$N" "$R"; do
        git -C "$repo" ls-files -z | xargs -0 -r -I{} printf '%s\0' "$repo/{}"
    done
} | xargs -0 -r sha256sum >"$E/source-tested.sha256"
sha256sum --quiet -c "$E/source-tested.sha256"
cmd=(nice -n 10 cargo --config "$config" test --locked --offline --profile ci
     --target "$triple" -j 2 -p solidcraft-kernel --lib
     blend::corner_tests::corner_blends_hold_at_any_scale -- --exact --nocapture)
{
    printf 'cd %q\nPATH=%q CARGO_TARGET_DIR=%q ' "$P" "$PATH" "$T"
    printf '%q ' "${cmd[@]}"
    printf '\n'
} >"$E/test.command"
date -Is >"$E/test.start"
invoked=1
rc=0
"${cmd[@]}" >"$E/test.log" 2>&1 || rc=$?
printf '%s\n' "$rc" >"$E/test.exit"
date -Is >"$E/test.end"
df -h "$D" "$T" >"$E/disk-after.log"
grep -E 'running 1 test|^test .*corner_blends_hold_at_any_scale|^test result:|^at 0\.01x:' "$E/test.log" >"$E/test.result" || true
grep '^\[cci31\]' "$E/test.log" >"$E/cci.raw" || true
grep '^\[uv31\]' "$E/test.log" >"$E/uv.raw" || true
grep '^at 0\.01x:' "$E/test.log" >"$E/failure.raw" || true
bin=$(sed -n 's/^ *Running unittests src\/lib.rs (\(.*\))$/\1/p' "$E/test.log")
if [[ "$bin" == "$T/$triple/ci/"* ]]; then sha256sum "$bin" >"$E/test.binary.sha256"; fi
test "$rc" = 101
grep -q 'not a closed solid' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* face phase=post-face-classify-snapshot' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* face phase=post-face-classify-live' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* face phase=p9-before-contact' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* face phase=p9-after-contact' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* face phase=merge-before-linked' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* face phase=merge-after-linked' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* face phase=post-insert-rib' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* face phase=pre-trim' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* slot phase=' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* probe phase=' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* witness phase=pre-trim' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* walk phase=pre-trim' "$E/test.log"
grep -q '^\[uv31\] scale=[0-9.]* walk exit=' "$E/test.log"
printf 'phase=reached uv_lines=%s\n' "$(wc -l <"$E/uv.raw")" >"$E/phase.log"
exit "$rc"
