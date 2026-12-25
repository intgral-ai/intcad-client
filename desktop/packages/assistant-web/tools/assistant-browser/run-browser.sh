#!/usr/bin/env bash
# Run each selected fixture three times against the checkout's generated bundle.
set -eu
checkout=$(realpath "${1:?checkout required}")
shift
fixtures="$checkout/desktop/packages/assistant-web/tools/assistant-browser"
evidence="$(dirname "$checkout")/.dev/assistant-browser-evidence"
export ASSISTANT_PLAYWRIGHT="${ASSISTANT_PLAYWRIGHT:-$evidence/browser/node_modules/playwright}"
export CHROMIUM="${CHROMIUM:-/nix/store/3q2whqdxzr01w80alw7j0w67i8lxaqcv-playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell}"
if [ "$#" -eq 0 ]; then
  set -- "$fixtures"/check-*.mjs
  set -- "${@##*/}"
fi
failed=0
for fixture in "$@"; do
  case "$fixture" in
    */*) echo "Expected a fixture basename: $fixture" >&2; exit 2 ;;
  esac
  for run in 1 2 3; do
    status=0
    node "$fixtures/$fixture" "$checkout/desktop/packages/assistant-web/dist" || status=$?
    printf 'EXIT %s run%s=%s\n' "$fixture" "$run" "$status"
    if [ "$status" -ne 0 ]; then failed=1; fi
  done
done
exit "$failed"
