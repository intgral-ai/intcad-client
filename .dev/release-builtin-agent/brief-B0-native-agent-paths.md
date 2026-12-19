# Brief B0: let the native package lanes carry the built-in agent tree (implementation)

English in code, comments, commits. Commit locally only: no push, PR, merge, workflow dispatch, or delegation.
Read the root `AGENTS.md` of the worktree first and follow it.

## Workspace
`git -C /home/hyjing/Code/intgral/intcad-client-rel-main worktree add -b release/native-agent-paths /home/hyjing/Code/intgral/intcad-client-rel-native origin/main`
(origin/main = `e74d5282`, the release control plane of intgral-ai/intcad-client). Baseline:
`python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` → 402 OK (17 skipped).

## Problem
The MSI and DMG lanes validate their approval `files` inventory in
`.github/release-drafts/native_package_workflow.py:110-126`: every path must match
`NAME = r"[A-Za-z0-9_.@+ -]+(?:/[A-Za-z0-9_.@+ -]+)*"` and every size must be positive. The built-in
agent folder that must ship inside both packages (`mastra-agent/` in the MSI install folder;
`Intcad.app/Contents/Resources/mastra-agent/` in the DMG) contains, for every target, 19 empty files that
Node requires at run time (e.g. `node_modules/@mastra/core/dist/editor/index.cjs`,
`node_modules/@standard-schema/spec/dist/index.js`, `node_modules/hono/dist/cjs/utils/headers.js`) and one file
whose name contains `$`: `node_modules/vscode-languageserver-protocol/lib/common/protocol.$.js`. Deleting or
renaming them would break the agent. Local trees for reference:
`/home/hyjing/Code/intgral/.dev/release-builtin-agent/agent-{win-x64,macos-arm64}` (list them with
`find … -type f -empty` and `find … -name '*$*'`).

The owner decided (2026-12-14): relax the native validator **only inside the agent folder**, keeping every
other rule and the byte-for-byte readback.

## Required change
1. In the native approval validation (and anything downstream that re-validates member names or sizes:
   check `native_package_readback.py`, `msi_database_readback.py`, the ZIP extraction in
   `native_package_workflow.py`, and `verify_release_bytes.check_zip_members` if it is used on these
   archives), accept, for `files` entries whose path starts with the lane's agent prefix
   (`mastra-agent/` for msi; `Intcad.app/Contents/Resources/mastra-agent/` for dmg):
   - `size == 0` (still `sha256` of the empty string, mode `0644`), and
   - `$` in a path component.
   Everything else stays as is: other characters, `.`/`..`/empty components, trailing space/dot, reserved
   names, case-fold uniqueness, the `kit` inventory, size limits, modes, and outside the prefix both rules
   unchanged. Empty files must still be read back and compared (exists, regular, size 0, digest).
2. If the MSI builder or its readback cannot represent an empty file (WiX can install zero-byte files;
   verify how `produce_msi`/cabinet readback treat them), make the readback compare them correctly rather
   than skipping them.
3. Tests first (`test_native_package_readback.py` or the closest existing test module): accepted empty file
   and `$` name inside the prefix for msi and dmg; the same rejected outside the prefix and in `kit`; a
   mismatched empty-file digest rejected; existing tests still pass.

## Report
Commit SHA(s); the exact functions and lines changed; test counts before/after; anything you found that
would still stop the agent tree (run the validator over the real local inventories of
`agent-win-x64`/`agent-macos-arm64` under the right prefix in a throwaway script and report the result).
End with `Simpler alternatives:` if you saw one.
