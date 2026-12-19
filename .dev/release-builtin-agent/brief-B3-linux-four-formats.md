# Brief B3: assemble the Linux tar/DEB/RPM/AppImage package inputs (implementation)

English in code, comments, commits. Commit locally only: no push, PR, merge, workflow dispatch, or delegation.
Read the root `AGENTS.md` of the worktree first. Test-first: run the new tests red before the implementation
and say so in the report. Edit no other worktree.

## Workspace
Worktree `/home/hyjing/Code/intgral/intcad-client-rel-main`, new branch `release/package-assemble-linux`
created from `release/package-tools` (`2f6a758a`). Baseline: release-drafts suite 497 OK (17 skipped).
Read-only references: develop source `/home/hyjing/Code/intgral/intcad-client-rel-agent` (`ee4c57f9`);
local agent build `/home/hyjing/Code/intgral/.dev/release-builtin-agent/agent-linux-x64`; the v0.1.3 legacy
repository `/home/hyjing/Code/intgral/intcad` (tag `v0.1.3`) for how the published packages were laid out.

## Context
Design: `/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-package-inputs.md` — read it whole. This
is "Ordered implementer tasks" item 3, with the per-format path tables and the evidence-document paragraph.
`load_release`/`export_candidate` (`package_inputs.py`) and `build_agent`/`ToolLock` (`package_tools.py`)
exist. The four Linux lanes that consume the inputs exist on `main`: `linux_tarball_workflow.py`
(`_validate_approval`, `_check_auxiliary`, intake/produce/readback), `make_linux_tarball.py`
(`validate_format_approval`), and the DEB/RPM/AppImage producers (`linux_*_producer.py` and their tests).

Owner decisions since the design was written (2026-12-14) — follow these where they differ from the design:
- There will be no approval pause and no owner-written runtime pins. The package inputs are produced by a job
  in the same release run and handed to the lanes by artifact ID and digest. So build each lane's input
  document and kit exactly in the shape the existing validators accept today (do not change the validators
  in this task), deriving every run-bound field from `ReleaseInputs`; do not design anything around a human
  writing values. Workflow rewiring is a later task.
- No product acceptance before publication: do not produce or require acceptance records.
- Third-party licences in `share/doc`: use the Client file `desktop/THIRD-PARTY-LICENSES.txt` from the admitted
  source tree. The agent's own notice stays whatever `build_agent` emitted under `mastra-agent/licenses/`
  (a later change swaps in the generated notice).

## What to build
`assemble(kind: str, release: ReleaseInputs, agent: AgentBuild, tools: ToolLock, work: Path) -> Artifacts`
for `kind` in tar, deb, rpm, appimage (new sibling module `package_assemble.py` if that keeps files under
~1200 lines). For each kind: the complete staged file set (binaries from the verified Linux payload, the
agent tree at the location the application looks for it — find it in the develop source, do not guess —
desktop entry, icons, metainfo, docs and licences per the design's path table), the lane's input document and
kit in the exact schema its validator accepts, a full hashed inventory, and the five evidence documents
(`release-platform.json`, `client-validation.json`, `notice-disposition.json`, `agent-disposition.json`,
`toolchain.json`) whose digests the document carries. Deterministic output: fixed ordering, mtimes, owners and
modes; two runs on the same inputs give byte-identical results. Refuse: agent target not Linux x86-64, agent
inventory not equal to `AgentBuild`, a path colliding between payload and agent, anything outside the staged
root, missing licence files.

## Tests (first)
Offline fixtures. For each kind, feed the produced document and kit to the real validator
(`_validate_approval`, `_check_auxiliary`, `validate_format_approval`) and, where the lane's producer and
readback can run on Linux with locally available tools, run them on the result and read the package back
(tar always; deb/rpm/AppImage if `dpkg-deb`/`rpm`/the pinned tools are obtainable through the lock — say
which ran for real and which were validator-only). Cover the refusals above and determinism.
Then one real assembly on this host for `tar` (and any other kind whose tools run here) from the local agent
build and a Linux payload built or fixture-shaped as the brief allows; report the package's file count, size,
SHA-256, that it contains `mastra-agent/agent.json`, and, if a real `intcad` binary is available in the
payload you used, the result of running it with `--version`.

## Report
Commit(s); public signatures; where the application looks for the agent folder in each format (file:line);
which lanes ran for real; test counts; every inferred contract (file:line); what a real release run must
still prove. End with `Simpler alternatives:` if you saw one. Under ~450 words.
