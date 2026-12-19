# Brief B2: tool lock and `build_agent` (implementation)

English in code, comments, commits. Commit locally only: no push, PR, merge, workflow dispatch, or delegation.
Read the root `AGENTS.md` of the worktree first and follow it. Do not edit any other worktree.

## Workspace
Worktree `/home/hyjing/Code/intgral/intcad-client-rel-main`, branch `release/package-tools` (stacked on
`release/package-inputs` `36f2bc1d`, PR #219; release control plane of intgral-ai/intcad-client `main`).
Baseline: `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` -> 463 OK (17 skipped).
Read-only source reference (Client `develop` `ee4c57f9`, has `desktop/`):
`/home/hyjing/Code/intgral/intcad-client-rel-agent`. Local reference builds and tools (read-only):
`/home/hyjing/Code/intgral/.dev/release-builtin-agent/{toolchain,agent-linux-x64,agent-win-x64,agent-macos-arm64,*.log}`.

## Context
Design: `/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-package-inputs.md` — read it whole. This
task is "Ordered implementer tasks" item 2 and the "Read / inferred toolchain" and "Measured" paragraphs
(Node 22.23.4 archive digests, npm 11.19.0, Jammy snapshot tool table, nfpm 2.47.0, appimagetool 1.9.1 +
type2-runtime 20251108, WiX 5.0.2 nupkgs, VC++ DLL, hdiutil). `load_release`/`export_candidate` already exist
in `.github/release-drafts/package_inputs.py`; the source tree `build_agent` receives is the tree
`export_candidate` wrote.

## What to build
1. `.github/release-drafts/package_tools.lock.json`: every tool the eight-format producer will use, each with
   name, version, exact URL, archive SHA-256 and byte length, and, where the design lists one, the extracted
   executable SHA-256 and the runner it applies to. Take values from the design tables; for any value the
   design does not give, measure it from the official source (download into your scratch directory, hash,
   record the URL) or, if it can only be measured on a GitHub runner (VC++ redist DLL on windows-2025, hdiutil
   on macOS), add the entry with an explicit `"measured": false` marker that the loader refuses to use for
   that tool. Do not invent digests. The VC++ pin already reviewed is in the develop reference at
   `desktop/packaging/windows/vc-runtime-files.json` — reuse those values.
2. In `package_inputs.py` (or a sibling module if it keeps files under ~1200 lines; say which):
   `ToolLock` (frozen dataclass) with `load_tool_lock(path) -> ToolLock` (strict schema: unknown keys,
   duplicate names, non-https URLs, malformed digests, unmeasured entries used -> refused) and
   `fetch_tool(lock, name, work, opener) -> Path` (download with the existing redirect/limit helpers, verify
   length and digest before any extraction, safe extraction: no absolute paths, `..`, links escaping the
   root, device nodes).
3. `build_agent(target: str, source: Path, tools: ToolLock, work: Path, runner=subprocess_runner) -> AgentBuild`
   for the three targets (`x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `aarch64-apple-darwin`):
   run the pinned Node + npm (controlled PATH and environment, npm lifecycle scripts off, no ambient npm
   config, no credentials) on `desktop/packages/mastra-runtime/scripts/agent-package.mjs build --target ...
   --out ... --node ...`, then `check --target ...`, then, only when the target matches the host, the smoke
   (`agent-smoke.mjs`) on a disposable copy. Never call `stage-agent.sh` (it deletes its destination). The
   output goes to a new empty directory under `work`; refuse a non-empty one.
   `AgentBuild`: target, root path, `agent.json` parsed + its SHA-256, full inventory (path, size, mode,
   SHA-256; sorted), file count, check and smoke results with log paths and log SHA-256.
   Preflight the inventory: paths relative and inside the root, no links leaving the root, the path/size rules
   the native lanes apply (`native_package_workflow.py`, with the B0 relaxation on PR #215: empty files and `$`
   allowed only inside the agent folder), expected counts sane (the local reference builds hold 10,741 files
   for Windows and macOS).
   Windows only: place `VCRUNTIME140.dll` (from the lock) beside `@libsql/win32-x64-msvc` and
   `@ast-grep/napi-win32-x64-msvc` native modules and put `VC-RUNTIME-TERMS.txt` and
   `vc-runtime-receipt.json` in the agent root exactly as `desktop/packaging/windows/vc-runtime.ps1` and
   `vc-runtime-files.json` in the develop reference specify (read them; port the placement and receipt
   format faithfully, do not redesign). Record that the Windows smoke must pass on a host without the VC++
   redistributable installed; that run is not possible here, so report it as NOT_RUN.

## Tests (write first)
Extend `.github/release-drafts/test_package_inputs.py` or add `test_package_tools.py`, offline (fake opener,
fake runner, fixture archives built in the test). Cover: lock schema refusals; digest/length mismatch;
unsafe archive members; unmeasured tool refused; `build_agent` command lines, environment (no inherited
`NPM_*`/`NODE_*`/token variables) and ordering per target; smoke skipped off-host and recorded as such;
non-empty output refused; inventory preflight refusals (escaping link, empty file outside the agent rules);
Windows DLL placement and receipt; a failing check or smoke fails the build.
Then one real run on this Linux host for the Linux target using the lock (network allowed for the pinned
URLs only) and compare its inventory with `.dev/release-builtin-agent/agent-linux-x64` (report equal or the
exact differences; `agent-build-linux.log` shows how the reference was built).

## Report
Commit SHA(s); public signatures; lock entries with `measured: false` and why; test counts (new + full
suite); result of the real Linux build and the inventory comparison; every inferred contract with file:line.
End with `Simpler alternatives:` if you saw one.
