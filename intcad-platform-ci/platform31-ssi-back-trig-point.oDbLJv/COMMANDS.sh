#!/usr/bin/env bash
# Durable reproduction for the composed checked POINT evaluator and the shared
# uniform q interval-input policy.  Four RED mutations (scalar, composed branch/
# order, composed outward bound, unshared point q policy) must fail with distinct
# markers (exit 101 each), then GREEN, fmt and clippy.  Every run restores the exact
# 555eeb08 baseline and re-verifies it.  Test-only; no production edit, CCI/Platform/
# pins/Docs/commit/push/delegation or full suite.
set -Eeuo pipefail
WT=${WT:-/tmp/opencode/platform31-native-red.tgdMzJ/solidcore}
TC=/nix/store/cvbcq06h2vh5x7dnqchs02sqfwgn5rgp-rust-default-1.99.1/bin
CC=/nix/store/ifybrwbk9v444cbc1nw2w40l7dfkxpjd-gcc-wrapper-16.2.0/bin
EV=$(cd "$(dirname "$0")" && pwd)
P=crates/solidcore/src/blend/fillet_geom/p1.rs
BASE_P1=7d9e5a6ebc9413559de422a27cae2d7ad9dcfa357fecc3efab21f599d059f673
BASE_DIFF=555eeb08a8042b92d78b8cf64d2c7445153c056ab3fb212629471bc32ef7de6a
BASE_COMMIT=b8847093a112c576a5da026969be3a409e37cc39
TEST=blend::fillet_geom::p1::back_trig_rigor::checked_trig_whole_span_enclosure_and_native_order_composition
cd "$WT"

test "$(git rev-parse HEAD)" = "$BASE_COMMIT"
test "$(git diff | sha256sum | cut -d' ' -f1)" = "$BASE_DIFF"
test "$(sha256sum "$P" | cut -d' ' -f1)" = "$BASE_P1"
( cd "$EV" && sha256sum --check test_module.sha256 )
( cd "$EV" && sha256sum --check test_module_red_scalar.sha256 )
( cd "$EV" && sha256sum --check test_module_red_branch.sha256 )
( cd "$EV" && sha256sum --check test_module_red_bound.sha256 )
( cd "$EV" && sha256sum --check test_module_red_point.sha256 )
( cd "$EV" && sha256sum --check q_reviewed.sha256 )

BASE=$(mktemp)
cp -- "$P" "$BASE"
restore() { cp -- "$BASE" "$P"; }
trap restore EXIT

export PATH="$TC:$CC:$PATH" RUSTC="$TC/rustc" RUSTDOC="$TC/rustdoc"
export CARGO_HOME=/tmp/opencode/platform31-native-red.tgdMzJ/cargo-home
export CARGO_TARGET_DIR=/tmp/opencode/platform31-native-red.tgdMzJ/target-rigor
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=4
unset RUSTC_WRAPPER

run_red() { # module marker name
  local module=$1 marker=$2 name=$3
  cat -- "$EV/q_reviewed.rs" >> "$P"
  cat -- "$EV/$module" >> "$P"
  set +e
  cargo test --locked --offline -p solidcore --lib "$TEST" -- --exact --nocapture >"$EV/$name.log" 2>&1
  local rc=$?
  set -e
  echo "$rc" >"$EV/$name.exit"
  restore
  test "$(sha256sum "$P" | cut -d' ' -f1)" = "$BASE_P1"
  test "$rc" -eq 101
  grep -Fq -- "$marker" "$EV/$name.log"
}

run_red test_module_red_scalar.rs 'sin reference' red_scalar
run_red test_module_red_branch.rs 'composed generator branch/order' red_branch
run_red test_module_red_bound.rs 'composed cos(90) bound' red_bound
run_red test_module_red_point.rs 'point q policy inclusion' red_point

cat -- "$EV/q_reviewed.rs" >> "$P"
cat -- "$EV/test_module.rs" >> "$P"
set +e
cargo test --locked --offline -p solidcore --lib "$TEST" -- --exact --nocapture >"$EV/test.log" 2>&1
green_rc=$?
echo "$green_rc" >"$EV/test.exit"
cargo fmt --all --check >"$EV/fmt.log" 2>&1
fmt_rc=$?
echo "$fmt_rc" >"$EV/fmt.exit"
cargo clippy --locked --offline -p solidcore --lib --tests >"$EV/clippy.log" 2>&1
clippy_rc=$?
set -e
echo "$clippy_rc" >"$EV/clippy.exit"

restore
trap - EXIT
rm -f "$BASE"
test "$(git diff | sha256sum | cut -d' ' -f1)" = "$BASE_DIFF"
test "$(sha256sum "$P" | cut -d' ' -f1)" = "$BASE_P1"
test -z "$(git status --porcelain=v1 | grep '??' || true)"
test "$green_rc" -eq 0
test "$fmt_rc" -eq 0
test "$clippy_rc" -eq 0
echo "RED scalar/branch/bound/point=101 (markers present) GREEN=$green_rc fmt=$fmt_rc clippy=$clippy_rc; 555eeb08 baseline and p1 restored"
