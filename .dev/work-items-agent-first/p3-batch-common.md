# Common rules for every small Plan 3 batch (read first)

You implement ONE small batch (one or two items) in a Rust + React desktop CAD app ("Work Items").
You have no earlier context. Do only your batch, then return — the controller checks it and sends the
next batch to a fresh session.

## Where and how
- Checkout `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`, branch
  `feat/work-items-agent-first-p2t3`. Start from a clean tree; finish with a clean tree. No push, CI,
  GUI, intcad-e2e, other checkouts, subagents.
- `bash` at the checkout root:
  `export CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4`
  `t() { cargo test --manifest-path desktop/Cargo.toml --locked --offline "$@"; }`
  `export CHROMIUM=/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell`
  `b() { bash desktop/packages/assistant-web/tools/work-items-browser/run-browser.sh "$PWD" "$@"; }`
  No native `--target`. Never hand-edit `desktop/packages/assistant-web/dist/`: rebuild with
  `M=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra; node desktop/packages/assistant-web/tools/build.mjs --write --mastra "$M"`
  and check with `--check`. New EN + ZH strings only in `desktop/assets/locales/pending/work-items-*.json`;
  update `desktop/SOURCES.tsv` working hashes for changed inventory files.
- **Test first:** one `test:` commit, run it on that clean commit and keep the failing output (RED);
  then the `fix:` commit; rerun on the committed SHA (GREEN).
- **Logs** in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/` named in your batch
  brief: first line the full tested SHA, last line exactly `EXIT=<n>`, run on a clean tree at that SHA.
  Never amend a commit a log names.

- **Before you return, always run** `python3 -B tests/test_product_attribution.py` at the checkout
  root (source inventory + attribution); it must pass. Any file you changed that is listed in
  `desktop/SOURCES.tsv` needs its working hash updated in the same commit.

## Product floor (must keep)
The assistant never weakens / removes a requirement, never chooses for the person, never closes or
delivers without app-measured passes or a person's waiver for the exact candidate. Signed out, nothing
is written. No Git terms, ids, refs, hashes, paths or raw errors in normal text (EN + ZH) — technical
values only in collapsed, copyable details. Never claim "nothing changed" or "done" without proof.

## Simplicity
Prefer the simplest change that closes the item; reuse existing mechanisms. If an item needs a new
mechanism or new stored state, stop and say so instead.

## Return (short)
Status; commits; RED and GREEN in one line each; which checks you ran and their result; "Simpler
alternatives:"; anything you could not do.
