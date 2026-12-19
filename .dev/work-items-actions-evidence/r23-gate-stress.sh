#!/usr/bin/env bash
set -u
tag=${1:?log suffix}
runs=${2:-50}
evidence=../.dev/work-items-actions-evidence
export CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-r22-target CARGO_BUILD_JOBS=4
test -z "$(git status --porcelain)" || exit 1
victim=assistant_web::goal_tests::a_publication_keeps_its_admitted_root_across_a_project_switch
tests=(
  "$victim"
  assistant_web::goal_tests::a_save_waits_while_an_admitted_publication_owns_the_checkout
  assistant_web::goal_tests::tickets_goal_publication_runs_off_the_owner_after_admission_and_survives_closing_the_view
  assistant_web::goal_tests::a_publication_completes_on_the_always_run_path_on_the_assistant_page
  assistant_web::goal_tests::tickets_requirement_host_adds_the_closure_shape_and_a_goal_review_measures_it
  assistant_web::goal_tests::tickets_delivery_host_records_only_in_the_visible_post_layout_frame
  assistant_web::work_items_read_tests::tickets_signed_in_comparison_prepares_and_publishes_the_exact_candidate
  assistant_ticket_writes_tests::tickets_signed_out_tests::signed_in_definition_routes_accept_valid_page_payloads
)
log="$evidence/r23-gate-stress-$tag.log"
{
  git rev-parse HEAD
  printf 'cargo test --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft --bin intcad --no-run\n'
  build=$(cargo test --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft --bin intcad --no-run 2>&1)
  code=$?
  printf '%s\n' "$build"
  binary=$(sed -nE 's/^ *Executable.*\((.*)\)$/\1/p' <<<"$build")
  if ((code != 0)) || [[ ! -x "$binary" ]]; then
    printf 'EXIT=1\n'
    exit 1
  fi
  printf '%q ' "$binary" --exact --test-threads=8 "${tests[@]}"
  printf '\n'
  failures=0
  victim_failures=0
  assertion_failures=0
  for ((run=1; run<=runs; run++)); do
    printf '\nRUN=%d\n' "$run"
    output=$("$binary" --exact --test-threads=8 "${tests[@]}" 2>&1)
    code=$?
    printf '%s\n' "$output"
    if ((code != 0)); then
      ((failures+=1))
      if grep -Fq "test $victim ... FAILED" <<<"$output"; then ((victim_failures+=1)); fi
      if grep -Fq "Save As wrote into A while A's publication owned it after the switch" <<<"$output"; then ((assertion_failures+=1)); fi
    fi
    if ! grep -q 'running 8 tests' <<<"$output"; then
      printf 'Unexpected test selection\nEXIT=1\n'
      exit 1
    fi
  done
  printf 'RUNS=%d FAILED_RUNS=%d VICTIM_FAILED_RUNS=%d SAVE_AS_ASSERTION_FAILED_RUNS=%d\n' \
    "$runs" "$failures" "$victim_failures" "$assertion_failures"
  code=0
  if ((failures)); then code=1; fi
  printf 'EXIT=%d\n' "$code"
} >"$log" 2>&1
tail -8 "$log"
exit "$code"
