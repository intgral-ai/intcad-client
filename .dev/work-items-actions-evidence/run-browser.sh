#!/usr/bin/env bash
# Run the six Work Items browser fixtures three times each against a built dist.
# Prints one "EXIT <fixture> run<N>=<node exit status>" line per run and exits non-zero if any run failed.
# Usage: run-browser.sh <worktree>
set -u
wt=${1:?worktree}
export CHROMIUM="${CHROMIUM:-/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell}"
# WI_BROWSER_FIXTURES=<dir> runs a private copy of the fixtures (a task that changes them works on
# a copy so that other checkouts keep running the shared ones).
a=${WI_BROWSER_FIXTURES:-/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser}
echo "FIXTURES=$a"
# WI_TICKETS_FIXTURES=<dir> does the same for the second fixture set.
t=${WI_TICKETS_FIXTURES:-/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/browser}
echo "TICKETS_FIXTURES=$t"
git -C "$wt" rev-parse HEAD
fail=0
for f in "$a"/check-{panel,record,checkout,contribution,requirement}.mjs "$t"/check-panel.mjs; do
  for n in 1 2 3; do
    node "$f" "$wt/desktop/packages/assistant-web/dist"
    status=$?
    echo "EXIT $f run$n=$status"
    [ "$status" -eq 0 ] || fail=1
  done
done
echo "FAILED_RUNS=$fail"
exit "$fail"
