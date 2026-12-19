#!/usr/bin/env bash
# Reproduction for platform31-ssi-back-verifier.O7Qukx.
# TEST-ONLY: writes only crates/solidcore/src/blend/fillet_geom/p1.rs from the
# archived baseline + module files, runs the named test, and restores baseline.
set -u
V=$(cd "$(dirname "$0")" && pwd)
WORKTREE=${WORKTREE:-/tmp/opencode/platform31-native-red.tgdMzJ/solidcore}
P1="$WORKTREE/crates/solidcore/src/blend/fillet_geom/p1.rs"
BASE_LINES=$(wc -l < "$V/p1.baseline.rs")
mkdir -p "$V/logs"
export PATH=/nix/store/cvbcq06h2vh5x7dnqchs02sqfwgn5rgp-rust-default-1.99.1/bin:/nix/store/ifybrwbk9v444cbc1nw2w40l7dfkxpjd-gcc-wrapper-16.2.0/bin:$PATH
export RUSTC=/nix/store/cvbcq06h2vh5x7dnqchs02sqfwgn5rgp-rust-default-1.99.1/bin/rustc
export RUSTDOC=/nix/store/cvbcq06h2vh5x7dnqchs02sqfwgn5rgp-rust-default-1.99.1/bin/rustdoc
export CARGO_HOME=${CARGO_HOME:-/tmp/opencode/platform31-native-red.tgdMzJ/cargo-home}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/tmp/opencode/platform31-native-red.tgdMzJ/target-rigor}
export CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
unset RUSTC_WRAPPER

fail=0
check() { # name expected_exit log marker
  local name=$1 want=$2 log=$3 marker=$4
  if [ "$want" = 0 ]; then
    if grep -Fq "test result: ok. 1 passed; 0 failed" "$log"; then
      echo "$name exit=$want marker=green-ok PASS"
    else
      echo "$name exit=$want marker=MISSING PASS=FAIL"; fail=1
    fi
  else
    if [ "$want" = 101 ] && grep -Fq "$marker" "$log"; then
      echo "$name exit=$want marker=$marker PASS"
    else
      echo "$name exit=$want marker=MISSING($marker) PASS=FAIL"; fail=1
    fi
  fi
}

run_case() { # name module expected_exit marker
  local name=$1 module=$2 want=$3 marker=${4:-}
  local log="$V/logs/commands-$name.log"
  cp "$V/p1.baseline.rs" "$P1"
  cat "$V/q_reviewed.rs" "$module" >> "$P1"
  ( cd "$WORKTREE" && cargo test --locked --offline -p solidcore --lib \
      blend::fillet_geom::p1::back_trig_rigor::checked_trig_whole_span_enclosure_and_native_order_composition \
      -- --exact --nocapture ) > "$log" 2>&1
  local got=$?
  check "$name" "$got" "$log" "$marker"
}

trap 'cp "$V/p1.baseline.rs" "$P1"' EXIT

run_case green "$V/test_module.rs" 0
run_case red_scalar "$V/test_module_red_scalar.rs" 101 "sin reference"
run_case red_branch "$V/test_module_red_branch.rs" 101 "composed generator branch/order"
run_case red_bound "$V/test_module_red_bound.rs" 101 "composed cos(90) bound"
run_case red_point "$V/test_module_red_point.rs" 101 "point q policy inclusion"
run_case red_clamp "$V/test_module_red_clamp.rs" 101 "inside_band: STEP domain containment not proven"
run_case red_end_only "$V/test_module_red_end_only.rs" 101 "verifier stage inflation"
run_case red_k_mismatch "$V/test_module_red_k_mismatch.rs" 101 "point k mismatch"

# fmt on the archived module sources
/nix/store/cvbcq06h2vh5x7dnqchs02sqfwgn5rgp-rust-default-1.99.1/bin/rustfmt \
  --check --edition 2021 --config-path "$WORKTREE/rustfmt.toml" \
  "$V/test_module.rs" "$V/q_reviewed.rs" > "$V/logs/commands-fmt.log" 2>&1
fmt_got=$?
[ "$fmt_got" = 0 ] && echo "fmt exit=0 PASS" || { echo "fmt exit=$fmt_got PASS=FAIL"; fail=1; }

# clippy on the green state; no diagnostic may point into the appended region.
cp "$V/p1.baseline.rs" "$P1"
cat "$V/q_reviewed.rs" "$V/test_module.rs" >> "$P1"
( cd "$WORKTREE" && cargo clippy --locked --offline -p solidcore --lib --tests ) \
  > "$V/logs/commands-clippy.log" 2>&1
clippy_got=$?
awk -v base="$BASE_LINES" '
  /--> crates\/solidcore\/src\/blend\/fillet_geom\/p1.rs:/ {
    split($0, a, ":"); if (a[2] + 0 >= base) bad++
  }
  END { exit bad > 0 }
' "$V/logs/commands-clippy.log"
region_bad=$?
if [ "$clippy_got" = 0 ] && [ "$region_bad" = 0 ]; then
  echo "clippy exit=0 region_warnings=0 PASS"
else
  echo "clippy exit=$clippy_got region_warnings=$([ "$region_bad" = 0 ] && echo 0 || echo '>0') PASS=FAIL"
  fail=1
fi

# Patch reproduction: each archived patch applied to the baseline must hash to
# the exact archived green/red file.
REL=crates/solidcore/src/blend/fillet_geom/p1.rs
for name in test red_scalar red_branch red_bound red_point red_clamp red_end_only red_k_mismatch; do
  if [ "$name" = test ]; then tgt="$V/p1.green.rs"; else tgt="$V/p1.red_${name#red_}.rs"; fi
  d="$V/verify-$name/$REL"
  mkdir -p "$(dirname "$d")"
  cp "$V/p1.baseline.rs" "$d"
  patch -p1 --silent -d "$V/verify-$name" < "$V/patches/$name.patch"
  if [ "$(sha256sum "$d" | cut -d' ' -f1)" = "$(sha256sum "$tgt" | cut -d' ' -f1)" ]; then
    echo "patch $name reproduce=OK"
  else
    echo "patch $name reproduce=FAIL"; fail=1
  fi
done
rm -rf "$V"/verify-*

cp "$V/p1.baseline.rs" "$P1"
exit "$fail"
