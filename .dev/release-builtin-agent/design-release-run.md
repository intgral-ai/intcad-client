# Protected release run: build, package and publish in one dispatch (design W, revision 2)

**Status:** design only; nothing has run in CI. This revision applies the review "APPROVE WITH CHANGES": B1–B2, I1–I6, minor 1–5 and the residual risk. It supersedes the owner pins, the acceptance gate and the two-run flow in `design-package-inputs.md`, including its tasks 5 and 6.

**Sources.** Control: `client-204-release-control` at `54ee19cf8b4d9671888b4f56a32c38a470c080ec`. Abbreviations:
- `build` is `.github/workflows/desktop-build.yml`.
- `D/` is `.github/release-drafts/`, and `S/` is `.github/scripts/`.
- `C/` is develop's `desktop/` at `ee4c57f90fd68714b79f6968f1ea3aad4720c34d`.
- `L:` is the legacy `intcad@v0.1.3`.

## 1. Outcome

**Release hold (2026-12-15, https://github.com/intgral-ai/intcad-client/issues/204#issuecomment-7753866872).** Supersedes the no-product-acceptance decision only for Work Items 0.1.4. Require #268, #266 and #273 merged in that order and a subsequent R5 installed real-window Work Items pass on both Linux and Windows before approving a release candidate. Keep #263 wording. This is a pre-dispatch condition, not a pause during publication. R4 is not accepted. No Mac manual gate added.

One dispatch of `desktop-release.yml` on protected `main` (actor 61653609, attempt 1; `desktop-release.yml:18–24`) runs without stopping:
1. It cold-builds the three release payloads (section 4).
2. It builds the three agents (section 5).
3. It assembles the package inputs in the same run and hands them on by artifact ID and digest.
4. It produces the eight packages and reads each one back.
5. It signs the checksum list and publishes `v<version>` to `intgral-ai/intcad-releases` as the latest release.

The owner keeps two controls: merging to protected `main` and dispatching the run. This replaces the nine approval-environment jobs (`build:1006–2025`) and `release_readiness` (`build:2068–2096`).

## 2. Job graph

These rules apply to every job:
- The existing guard: event, `workflow_ref`, repository and ID, protected `main`, actor, and `run_attempt == '1'`.
- `contents: read` permission.
- The control is checked out at `github.workflow_sha` with `persist-credentials: false`; the candidate is checked out separately, as data.
- Each handoff is an artifact ID and `sha256:` digest in `needs.<job>.outputs`. The consumer downloads by ID and checks the digest and the exact members.

**Cand.** marks a job that runs candidate code (rule R, section 3).

| Job | Runner | Needs | Grants | Hands over |
|---|---|---|---|---|
| `publish_preflight` (release root) | ubuntu-22.04 | — | `actions: read`; `github.token` and anonymous public reads only, no App key (ruling 2026-12-16) | checks (section 6) |
| `admit`, `control_tests` | ubuntu-22.04 | — / admit | — | `source_commit`; test gate |
| `release_admission` | ubuntu-22.04 | control_tests | `PLATFORM_EVIDENCE_TOKEN` | `intcad-release-admission` |
| `build` **Cand.** | ubuntu-22.04 | release_admission | — | Linux payload + receipt |
| `windows`, `macos` **Cand.** | windows-2025, macos-15 | release_admission | — | native payloads |
| `linux_build_payload` | ubuntu-22.04 | build | `actions: read` | verified facts, build-info check |
| `vc_runtime` | windows-2025 (Q1) | release_admission | — | `intcad-vc-runtime-x64` |
| `agent_linux`, `agent_macos` **Cand.** | ubuntu-22.04, macos-15 | release_admission | — | agent tree ZIP + record |
| `agent_windows` **Cand.** | ubuntu-22.04 | vc_runtime | — | Windows agent tree ZIP |
| `agent_windows_smoke` **Cand.** | windows-2025 | agent_windows | — | self-attested smoke/DLL record |
| `inputs_linux` | ubuntu-22.04 | linux_build_payload, agent_linux | `actions: read` | tar/DEB/RPM/AppImage/Arch approvals, auxiliary archives, staged tree; `pins` |
| `flatpak_runtime_check` **Cand.** | ubuntu-22.04 | inputs_linux | `actions: read` | self-attested runtime record |
| `inputs_flatpak` | ubuntu-22.04 | flatpak_runtime_check | `actions: read` | Flatpak approval (includes the Git tree); `intcad-git-source`; `pins` |
| `inputs_windows`, `inputs_macos` | ubuntu-22.04, macos-15 (Q3) | payload + agent jobs | `actions: read` | MSI/DMG approval, build-info check; `pins` |
| `payload_record` | ubuntu-22.04 | linux_build_payload, inputs_windows, inputs_macos | `actions: read` | `intcad-payload-record` (90 days) |
| eight lanes | as today | their `inputs_*` | `actions: read`; no environment | packages; AppImage adds `.zsync` |
| `linux_tar` smoke **Cand.** (bwrap) | ubuntu-22.04 | linux_tar_input | `actions: read` | self-attested record |
| `release_stage` | ubuntu-22.04 | lanes, linux_tar | `actions: read` | `intcad-release-manifest` |
| `publish` (`release-publish.yml`) | ubuntu-22.04 | qualify, publish_preflight | `actions: read`; `release-signing` | release; `intcad-release-record` |

**Removed:**
- Every `intcad-linux-tarball-approval` environment, the `_ENVIRONMENT_PIN` secrets, `INTCAD_RELEASE_ACCEPTANCE_PIN` and `release_readiness`.
- `check_product_records` and the acceptance download (`D/active_release_aggregate.py:72–90,120–138`).
- `_pending_environments` and `_require_gate` in `package_inputs.py`.
- The policy and pin `environment` field (`D/linux_tarball_workflow.py:113,376–427`).
- Cache restore in release runs.

## 3. Trust rules

**Rule R. After a candidate step, a job emits nothing that control code trusts.** Candidate code can rewrite `$GITHUB_ENV`, `$GITHUB_PATH` and `$GITHUB_OUTPUT`, leave processes running, and edit files under `control/`. So the output of a **Cand.** job only locates bytes, and a later control-only job measures every property it relies on. Smoke and DLL-load records are self-attested evidence: a failing record stops the run, but a passing record is checked only for its binding to the digest of the tree it names. The release-variable proof runs only in control jobs (section 4).

No secret, key or write token exists in a **Cand.** job. Their read token is residual risk: it can read this private repository's runs and artifacts.

| Credential | Held by | Reaches |
|---|---|---|
| `PLATFORM_EVIDENCE_TOKEN` | `release_admission` | read-only Platform evidence |
| OIDC `id-token: write` | `cache_restore_*`, `cache_save_*` in direct `desktop-build.yml` dispatches only (T4); `desktop-release.yml` keeps `id-token: write` only because GitHub checks called jobs' permissions against the caller | Client cache role, session policy scoped to the exact key |
| `github.token` (read) and anonymous reads (ruling 2026-12-16, replaces the read-only App token) | `publish_preflight` | public `intcad-releases` facts; the Client `release-signing` branch policy |
| Minisign key and password | `publish`, signing step only | signing |
| App key + `vars.RELEASE_APP_CLIENT_ID` → `contents: write` on `intcad-releases` | `publish`, after signing | releases there |

**`release-signing` references.** Exactly two jobs reference the environment, and a control test enforces it:
- `publish` in `release-publish.yml`, which can be called only from `desktop-release.yml` and `desktop-repackage.yml`;
- `verify` in `verify-release-secrets.yml:24`.

**Removed protections:**
- **Approval pause:** nothing replaces it. GitHub Team private repositories cannot require reviewers ([environments](https://docs.github.com/en/actions/reference/workflows-and-actions/deployments-and-environments)). Control stays with the reviewed merge of the candidate pins (`S/desktop_build_policy.py:22–31`, `D/platform_eligibility_approvals.json`) and of `enabled`.
- **Nine owner pins:** replaced by the `inputs_*` outputs. The lanes still bind them to this run, attempt, `workflowSha` and `bindingSha256` (`D/linux_tarball_workflow.py:397–427`).
- **Product acceptance:** nothing replaces it (owner decision 2).

## 4. Release builds

`release_env()` in `desktop_build_policy.py` derives every value from the admitted policy. It is merged into the Linux sandbox environment (`S/desktop_build_run.py:34–40`) and the native child environment (`S/desktop_build_native.py:134–172`). Today neither environment sets these values, so `release_build()` is false (`C/crates/ui-egui/src/update.rs:133–139`).

| Variable | Value | Read at |
|---|---|---|
| `SOLIDCRAFT_RELEASE` | `1` | `C/crates/ui-egui/build.rs:83` |
| `SOLIDCRAFT_VERSION` | `PRODUCT_VERSION` (`S/desktop_build_policy.py:37`) = `binding.version` | `update.rs:133–139` |
| `SOLIDCRAFT_GIT_REVISION_OVERRIDE` | the admitted commit. The Linux sandbox has no `.git` (`desktop_build_run.py:368–371`). | `build.rs:85–109` |
| `SOLIDCRAFT_WITH_MASTRA` | `0` (`L:.github/workflows/release.yml:42–45`) | `build.rs:83` |
| The three `INTCAD_*` account values | `D/production_account_config.json` (below) | `C/apps/solidcraft/src/account.rs:380–382`; `C/apps/solidcraft-cli/src/account.rs:51,64`; `C/apps/solidcraft/build.rs:26–39` |
| `SOURCE_DATE_EPOCH` | the admitted commit's committer time | T2 |

The account values go in a committed, reviewed file, copied from the legacy `INTCAD_PRODUCTION_ACCOUNT_CONFIG` (still current, per the owner on 2026-12-15) and validated like `L:scripts/ci/staging_account_config.py:44–90`. A committed file needs a reviewed merge to change and is bound to `workflow_sha`; a repository variable is neither.

**Build stamps are not settable today.** A scratch crate (cargo 1.98.1) showed that a build script's `cargo:rustc-env` value overrides the same variable set from outside. `build.rs:27–32` sets `SOLIDCRAFT_COMMIT` (`unknown` on Linux, a short SHA on native builds) and `SOLIDCRAFT_BUILD_DATE` (the host clock) that way, so setting them externally does nothing.

**Build-info record (B1, develop task T2).** `build.rs` writes `OUT_DIR/build-info-v1`, in the same style as `macos-account-v1` (`C/apps/solidcraft/build.rs:26–39`):

`INTCAD_BUILD_INFO_V1\0release=<0|1>\0version=…\0commit=<40 hex or empty>\0date=<YYYY-MM-DD>\0account=<none|sha256:64hex>\0\x1e` (as implemented in develop T2, `C/crates/ui-egui/src/build_info.rs`; `account` is the SHA-256 of the same bytes as the macOS account record, not the legacy `tuple_sha256`)

- `release` is computed exactly as in `release_build()`.
- `intcad` keeps the record through `std::hint::black_box`.
- `linux_build_payload`, `inputs_windows` and `inputs_macos` require exactly one record per architecture slice in the shipped `intcad` binary, matching the binding and `release_env()`.
- `SOURCE_DATE_EPOCH` is read only when `SOLIDCRAFT_RELEASE=1`, so local builds keep the host date.

**Cache (I1).** A publishing run restores no cache, so every build is cold.
- Only direct `desktop-build.yml` dispatches restore or save (T4). Rehearsal and release runs do neither; a release run that is handed a cache receipt or a cache variable stops before candidate code runs.
- The key is (platform, source commit, `Cargo.lock` SHA-256, toolchain); a save creates the object only if absent, enforced by an S3 session policy with `s3:if-none-match`.
- A control test bans `actions/cache` in trusted jobs.

**Measured 2026-12-15 (from past runs; supersedes the estimates below for planning):** cold `cargo build` took 81 min on windows-2025 (job 147198746760; other cold runs 57 and 61 min), 9 min 45 s on macos-15 (job 147198622942, no cache), and the Linux cold proof job took 30 min (job 143231603867). Windows is the long pole; macOS compile is about 10 minutes, not 70. Timeouts stay as set in T4.

**Owner decision 2026-12-15 (macOS minutes):** `agent_macos` cross-builds on ubuntu-22.04 like `agent_windows` (`agent-package.mjs` supports `aarch64-apple-darwin` with `--node`), with a short `agent_macos_smoke` on macos-15; `inputs_macos` runs on ubuntu-22.04, and the `hdiutil`/`codesign` trust check (Q3) moves into `macos_dmg`. The rehearsal compares the cross-built tree with a native one once.

**Owner decision 2026-12-15 (Windows compile time; all three approved):**
1. Move the Windows candidate build job (no secrets, no tokens) to a larger Blacksmith runner. SKUs read 2026-12-15: `blacksmith-8vcpu-windows-2025` $0.032/min, `blacksmith-16vcpu-windows-2025` $0.064/min (GitHub `windows-2025` is $0.010/min). `desktop_build_native.runner_facts` requires `RUNNER_ENVIRONMENT == github-hosted`, so the runner label and environment become reviewed policy values. To be proven in the `msi` rehearsal (T12) after the January quota reset: time, cost, and that the MSI passes the R3 checks.
2. Keep real-time protection enabled with no exclusions. Discard variant B as a comparison: its settings changed during the build. Evaluate the linker separately with default protection; a linker change needs the R3 install and start checks again. Local baseline A (`.dev/release-builtin-agent/compile-timing/A/`, 95ec4065, 8 vCPUs): 2,502 s, 494 Cargo units. The final GUI binary unit took 91 s including code generation, not 12 minutes of linking. CLI compilation overlapped the UI library. Do not extrapolate the local timings to hosted runners.
3. `reuse_run_id` (section 7) already avoids recompiling after a packaging failure; implement with T11.

Estimated cold builds, which are inferred and will be measured by T12:
- Linux: about 60 minutes; job timeout 150 (was 90); sandbox build timeout 7,200 s (was 3,900 s).
- Windows: about 100 minutes; timeout 180.
- macOS: about 70 minutes; timeout 150.

## 5. Agents and the VC++ runtime

**Update 2026-12-15 (supersedes the `vc_runtime` job below):** the reviewed `VCRUNTIME140.dll` 14.52.37029 is downloaded byte-for-byte from Microsoft's Visual Studio package server (`Microsoft.VC.14.52.CRT.Redist.X64.base`, a measured lock entry since #231), so no Windows exporter job exists; `build_agent` takes it from the lock. The paragraph below is kept for history.

`vc_runtime` locates Visual Studio with `vswhere` and reads `VC\Redist\MSVC\<redistVersion>\x64\Microsoft.VC145.CRT\VCRUNTIME140.dll`, never System32.
- It runs the checks of `vc-runtime.ps1 -Action Stage`, ported into control code: digest, file and product version, and Authenticode signer.
- It checks the size against 176,488 bytes (`C/packaging/windows/vc-runtime-compliance.md:34`), because the receipt has no size.
- It writes `export.json` with every value found, and fails closed with one line naming the expected and found versions and digest.
- The artifact contract is the same whatever the source (Q1).

The agent jobs:
- `agent_linux` and `agent_macos` build, check and smoke natively.
- `agent_windows` cross-builds on Jammy. It takes the DLL through a new lock kind, `handed`: bytes produced by a named job, accepted by digest only.
- `agent_windows_smoke` smokes the exact tree, checked by digest, with its own `node.exe`. It loads both addons, and fails unless the only `VCRUNTIME140.dll` loaded is in the agent folder (B4b's probe, for example `process.report` `sharedObjects`; inferred).

**Git in the Flatpak (owner decision 2026-12-15; branch `release/flatpak-bundled-git`).** The Flatpak lane takes an approved extra tree of Git files from the tool lock, verified by digest like the other kit members.
- The Flatpak metadata gains only `--env=` entries for Git, for example `GIT_EXEC_PATH` (inferred names; that branch fixes them). It gains no new permission.
- Git is GPL-2.0. `inputs_flatpak` therefore fetches the exact corresponding-source archive, which the lock pins by URL and digest, and hands it over as `intcad-git-source` for publication (Q7).
- `flatpak_runtime_check` runs `git --version` inside the runtime. This record is self-attested, like the other smoke records.

In packaging jobs, `INTCAD_REQUIRE_REAL_TOOLS=1` turns the real-tool skips (`D/test_linux_real_tools.py:96–107,276,283`) into failures.

## 6. Stage and publish

**Ruling 2026-12-16 (T11a review).** `publish_preflight` must not read the App private key: the same key mints `contents: write` tokens, and a repository-level copy would bypass the `release-signing` environment. The preflight reads the public `intcad-releases` facts (visibility, default branch, published releases, tags, `releases/latest`) anonymously or with `github.token`. It reads the Client's own `release-signing` environment and branch policy with `github.token`; GitHub's REST reference says anyone with read access can list deployment branch policies. The immutable-releases setting needs admin read, so the preflight records it as `unknown` and the owner confirms it is off (Q8). The App key stays only in `publish`, which repeats every check, drafts included. `publish` proves the App installation's scope with a second token: unrestricted by repository and limited to `metadata: read`. It lists `/installation/repositories` and requires exactly `intcad-releases`. A token restricted to one repository cannot show this.

**`publish_preflight`** runs before `qualify`, so that a doomed release costs no build minutes. It requires all of the following:
- `intcad-releases` is public and its default branch is `main`;
- no published release and no tag `v<version>` exists;
- `releases/latest` is older than `<version>`;
- the `release-signing` branch policy is exactly the branch `main` (port of `L:scripts/ci/release_handoff.py:561–564`).

It also records the immutable-releases setting, which needs admin read access (Q8). It cannot see drafts, which are listed only to callers with push access ([REST: list releases](https://docs.github.com/en/rest/releases/releases#list-releases)), so `publish` repeats all the checks, drafts included.

**`release_stage`** (control code only):
- runs `check_formats` and downloads the eight packages, the `.zsync` and `intcad-git-source`. It checks the Git archive's digest against the lock;
- writes five alias byte copies (`release_handoff.py:328–334`): `intcad-linux-x86_64.{AppImage,deb,rpm,flatpak}` and `intcad-windows-x64.msi`. The ARM64 DMG gets no alias (owner decision 6);
- writes identical `SHA256SUMS.txt` and `SHA256SUMS` over 15 files: eight packages, five aliases, the `.zsync` and Git's source archive under its upstream file name (`L:packaging/checksums.sh`; `release_handoff.py:337–347`);
- reads `docs/release-notes-<version>.md` from the admitted tree as a Git blob. It refuses notes that are untracked, empty, over 64 KiB (`update.rs:58`), name `intgral-ai/intcad-client`, or contain an `@mention`. The notes name the platforms that get no package this time.

**`.zsync`.** The AppImage lane runs the pinned `zsyncmake` on the read-back bytes, with the file time fixed to `SOURCE_DATE_EPOCH`. It then checks `Length`, `SHA-1` and the ELF `.upd_info` section against `UPDATE_INFO` (`D/linux_appimage_producer.py:19`), without executing anything. The legacy `solidcraft-*`/`solvecraft-*` `.zsync` copies (`L:.github/workflows/release.yml:253`) are dropped, so AppImages from before the rename lose zsync updates.

**`publish`** runs in concurrency group `intcad-releases-publish`. Network fetches retry three times with backoff on timeouts and 5xx responses, never on 4xx responses or digest mismatches.
1. It downloads by ID and digest and rebuilds the folder. Both checksum lists must equal the staged ones byte for byte.
2. It signs with the locked `minisign` (`verify-release-secrets.yml:31–34` stops using apt), with `-t "Intcad v<version>"`. It accepts the signature only if all of these hold:
   - signature line 2 decodes to 74 bytes beginning `ED`;
   - the key ID is that of the embedded key, and the embedded key equals the control constant (`verify-release-secrets.yml:27`);
   - the trusted comment is exact (`C/crates/ui-egui/src/update/install.rs:5–7,169`);
   - `minisign -V` passes.
3. It gets a token from `create-github-app-token@f418cff` (v3.4.0) with `client-id`, `repositories: intcad-releases` and `contents: write`. The installation must list only that repository.
4. It repeats the preflight, drafts included.
5. It creates a draft (tag `v<version>` on `main`, name `Intcad <version>`) from a JSON body file that Python writes. The notes never pass through `${{ }}`.
6. It uploads the 18 assets (the 15 listed files, both lists and `.minisig`), then reads each one back by metadata and by its bytes, and verifies the signature again (`release_handoff.py:365–398`).
7. It sends `PATCH draft:false, make_latest:"true"`, then reads back the release, `releases/latest` and the tag.
8. It uploads `intcad-release-record`, which lists the release and asset IDs and every input ID and digest.

Payloads, agents, the DLL and inputs get 90-day retention when they are uploaded.

## 7. Failures, reruns, reuse and repackaging

**Cleanup.** A step that runs `if: failure() || cancelled()` deletes the draft this job created, by its ID, while it is still a draft. If that deletion fails, the next `publish` refuses and names the draft. Nothing is rolled back after the `PATCH`.

**No double publication.** A rerun is attempt 2, so `publish` is skipped. The checks refuse an existing tag, release or draft, and any version that is not newer. The concurrency group serializes publishers.

**Reusing payloads of a failed run.** `desktop-release.yml` gains one optional input, `reuse_run_id`. A run that sets it skips `build`, `windows` and `macos` and takes the payloads from that run's `intcad-payload-record`. All of these must hold:
- the earlier run is `desktop-release.yml@main`, attempt 1, by the same actor, and its `payload_record` succeeded;
- it has the same source commit, `Cargo.lock`, toolchain and `release_env()` digests;
- its artifacts are unexpired;
- the new run is attempt 1 and has a new binding.

The new run rebuilds the agents, inputs and packages, and the build-info checks run again.

**Repackaging one format.** `desktop-repackage.yml` takes `release_run_id` and `format` and runs on one runner:
1. It verifies the published list, its signature and the asset's recorded digest.
2. It rebuilds the input and the lane from retained artifacts with the current control.
3. It calls `release-publish.yml`, which replaces the package, its alias and the `.zsync` first, then the two lists and `.minisig`.

The swap is not atomic but fails closed: until the new list lands, the updater sees a digest mismatch and refuses. The old signed list still matches the old bytes, so a rollback re-uploads them from the record.

Limits:
- zsync clients compare SHA-1, so they will offer a same-version repackaged AppImage; the in-app updater will not (`is_newer`).
- Repackaging covers control-side fixes only.
- It is impossible under immutable releases (Q4, Q8).

## 8. Tests, rehearsal and cost

**Tests.** `release-control-tests.yml` runs `unittest discover` over `D/` and `S/` on pull requests and pushes to `main` (ubuntu-22.04, Python 3.10).
- A `real-tools` job runs with the locked Jammy tools and `INTCAD_REQUIRE_REAL_TOOLS=1`.
- Workflow assertions check that exactly two jobs reference `release-signing` and that no trusted job uses `actions/cache`.
- `control_tests` reruns the unit suites inside every release run.

**Rehearsal (I2).** `desktop-rehearsal.yml` uses the same guard, no environment and no secrets. Its artifacts are named `rehearsal-*` and kept 3 days. `release-publish.yml` refuses its binding. Each lane builds one payload cold with `release_env()`.

| `lane` | Runs | Proves | Does not prove |
|---|---|---|---|
| `msi` | Windows payload, `vc_runtime`, Windows agent + smoke, `inputs_windows`, `windows_msi` | cold time, build-info record, DLL export and load, WiX at 10,741 files and the 16 MB decompile cap, MSI readback | other platforms, publication |
| `dmg` | macOS payload, `agent_macos`, `inputs_macos`, `macos_dmg` | cold time, ad-hoc sealing, `hdiutil`, DMG readback | same |
| `linux` | Linux payload, `agent_linux`, inputs, Flatpak check, six lanes, tar smoke | real Jammy tools, tar smoke, `.zsync`, Git in the Flatpak runtime | same |

Publication is rehearsed separately (Q6).

**Cost (inferred).** Counted in Linux-equivalent minutes, with Windows at 2× and macOS at 10×:

| Run | Linux-equivalent minutes |
|---|---|
| Full release (about 270 Linux + 135 Windows × 2 + 110 macOS × 10) | about 1,640 |
| `msi` rehearsal | about 320 |
| `dmg` rehearsal | about 1,220 |
| `linux` rehearsal | about 200 |

Storage per release:
- about 0.7 GB kept for 90 days (≈2.1 GB-months), of which the agent ZIPs are about 0.27 GB (the Linux agent ZIP measured 89.8 MB);
- packages, about 1.5 GB kept for 7 days (≈0.35 GB-months).

## 9. Residual risk (owner to accept or reject)

One merged change to `main` can add a workflow that receives the signing key and the publisher App key, including one triggered by a push, with no dispatch. With those keys anyone can sign and publish updates that every installed client will trust, and only a new client release that embeds a new key undoes that.

Mitigations that work without an approval pause:
- **The two-job control test.** It catches an extra `release-signing` job in a reviewed pull request. It does not stop a change that also edits the test, or a bypass push.
- **A ruleset on `main`:** pull request with one review, the control test required, no force push. It stops unreviewed merges. It does not stop bypass actors or administrators, and a sole maintainer cannot self-approve.
- **CODEOWNERS on `.github/` with required owner review.** The owner sees every workflow change. It does not stop the owner, or a bypass.
- **The deployment-branch rule `main`.** It keeps the keys from other branches and pull requests. It does not stop a workflow on `main`.
- **The App installed only on `intcad-releases`.** It bounds what an App key can write. It does not stop signing.

## 10. Ordered tasks

Each task is one implementer's work, test first.
1. **T1.** `release-control-tests.yml`, `control_tests`, `INTCAD_REQUIRE_REAL_TOOLS`, and the workflow assertions.
2. **T2 (develop).** In `C/crates/ui-egui/build.rs`: `SOURCE_DATE_EPOCH` (release builds only) sets the date, and the override sets the 40-hex commit. Add the build-info record kept through `black_box`, and `rerun-if-env-changed`. Test: known variables yield the expected record and `help` constants.
3. **T3.** `release_env()`, the account file and its validator, both environment merges, and the record check in `linux_build_payload`.
4. **T4.** Skip cache restore in release runs, save under the exact key, and raise the timeouts.
5. **T5.** The `handed` lock kind, the `minisign` and `zsyncmake` entries, and the ported `vc_runtime` checks.
6. **T6a.** `agent_linux`, `agent_macos`, and the tree handoff ZIP and its verifier.
7. **T6b.** `vc_runtime`, `agent_windows`, and `agent_windows_smoke` with B4b's probe.
8. **T7.** `package_inputs.load_inputs`, the `inputs_*` jobs, `flatpak_runtime_check`, the native record checks, and `payload_record`.
   - [ ] Reuse the artifact and receipt checks, not `load_release`'s waiting-run gate. Bind each input to this run, attempt, control SHA, admitted source and artifact ID/digest. Keep the old path separate until T8.
   - [ ] Split DMG staging from kit assembly. At `ecc16dbc`, `assemble_native` calls `_fetch_kit` before writing evidence. Linux can verify the payload and staged inventory but cannot supply the Apple tools. Carry the inventory digest into `macos_dmg`, verify it again there, then acquire the Apple tools and bind their digests to the final evidence before sealing. Do not accept a placeholder kit.
9. **T7b (in progress, `release/flatpak-bundled-git`).** The lock entries for the Git tree and its source archive, the Flatpak lane's extra tree, the metadata `--env=` entries, the `git --version` runtime check, and the `intcad-git-source` handoff.
10. **T8.** Lane pin kinds and policy schema; no environments.
11. **T9.** The `.zsync` step and the `.upd_info` reader.
12. **T10.** `release_stage.py` and the trimmed `active_release_aggregate.py`.
13. **T11.** `publish_preflight`, `release-publish.yml` and `release_publish.py`: cleanup, retries, `reuse_run_id`, and fake-API tests.
14. **T12.** `desktop-rehearsal.yml`, plus a draft rehearsal in `verify-release-secrets.yml` (tag `rehearsal-<run_id>`, group `intcad-releases-publish`, `client-id`, locked `minisign`).
15. **T13.** `desktop-repackage.yml` and `release_repackage.py`.

**Owner and admin actions, in order:**
1. Refresh the Platform qualification before **2026-12-17 23:40 UTC**, while the artifact is unexpired.
2. Move the candidate pin to a commit with T2 and the notes, with a new Platform approval.
3. Merge `enabled: true`.
4. Add `RELEASE_APP_CLIENT_ID`, then remove `RELEASE_APP_ID`.
5. Delete `intcad-linux-tarball-approval`, its nine pins and the acceptance pin.
6. Set the rulesets and CODEOWNERS (section 9).
7. Run T12 once per lane before the first dispatch.

### Task 7a: Same-run payload intake

First increment of T7 (#204). Base 22fb1e01. Implement and test the control-only Python API `package_inputs.load_inputs` for a protected, in-progress desktop-release.yml run. This increment handles admission and desktop payloads only. Do not wire jobs yet. Reuse the existing strict artifact, candidate, binding and receipt validators and preserve the separate waiting-run `load_release` contract unchanged. No general bypass flags. Support independently loading Linux, MSI, or DMG without waiting for unrelated builds. Use typed per-lane results (shared admission, binding and selected verified payload/facts) where a full ReleaseInputs is not possible; never substitute dummy data.

Require trusted run ID, attempt 1, workflow SHA, protected main workflow, correct actor, same control policy and binding digest, source identity and time, exact per-artifact IDs and digests from upstream locators checked independently against GitHub metadata and downloaded bytes. Artifacts must be unique, live and from this run. Recheck run identity at end. Reject changed or failed runs. No pending environment dependency on this path. Read the actual current workflow outputs; if a receipt locator isn't exported yet, use a unique same-run artifact name and record its ID and digest for later wiring. Record missing outputs for T7c.

Rule R: never execute candidate code or trust candidate-supplied measurements. Require cold receipts and independently verify shipped GUI build-info in every architecture slice against the release environment (commit, version, UTC commit date, production config, release flag). Check native payload bytes against pins; keep existing Windows static CRT checks. Use the real control code and existing bounded readers. Keep candidate execution, signing, workflows, policy changes and previous-run reuse out of this task.

Use test-driven development. Run failing tests first; cover all three valid paths and refusal of wrong run, attempt, artifact ID/digest, stale or changed binding, missing or mismatched build-info and warm cache. Use realistic workflow metadata fixtures, including actual output names. Run focused tests, then both Python suites (`python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` and equivalent for `.github/scripts`, clearing compiler wrapper and SCCACHE variables), `git diff --check`. Maintain Python 3.10 compatibility. Report exact API, test commands and results, unresolved integration gaps. No paid runs, pushes, PRs, merges or releases. Commit locally by explicit paths.

### Task 7.2: Bind assistant artifacts to same-run inputs

Implement the trusted, read-only Python interface between T7a's selected lane (`LinuxInputs` or `NativeInputs`) and T6's `agent_tree` loaders. No workflow changes or signing. Preserve `load_release`, all existing `ReleaseInputs` consumers and the local rehearsal path. Do not fabricate Linux facts for native packages.

Use the validated lane to derive the exact platform and run identity. Accept actual `desktop-build.yml` agent job outputs (`artifact_id`, `artifact_digest`, `tree_sha256`, `record_sha256`) plus native smoke outputs (`artifact_id`, `artifact_digest`, `tree_sha256`, `smoke_sha256`) only as locators. Use bounded same-run reads, match unique live artifacts to IDs, names and digests, require successful relevant jobs, verify bytes before opening. Reuse `agent_tree.read_handoff` or `fetch_handoff`, `load_tree`, `accept_smoke` and the shared T7a helpers; do not duplicate ZIP parsing. Recheck exact run ID, attempt 1, workflow SHA, sourceRevision and tool lock on the tree record; reject nullable reference-only identities. Smoke must match the run, target, tree and record, including the native image. Linux requires its in-tree PASS; native needs a separate PASS. A smoke remains self-attested, never a substitute for independent measurement. Require the tool lock from the trusted control commit, reverify the admitted candidate export before reading the Windows runtime plan. Extend `export_candidate` and `read_candidate` to the verified shared context without weakening existing checks. No candidate execution. Return a typed result with measured AgentBuild and artifact pins for later assembly.

Test first. Include realistic fixtures for all targets and mismatched IDs/digests/source/run, missing/wrong smoke, reference-only records, wrong lock, and old-path regressions. Verify `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` and `git diff --check`. Commit only named source and test files locally. No push, PR, cloud run, policy change or delegation. Report API, red/green results and integration constraints.

### Task 7.3: Per-lane assembly

Make `package_assemble`, `package_assemble_fanout` and `package_assemble_native` consume the verified lane and agent from 7.2. The earlier waiting-run `ReleaseInputs` and rehearsal fixtures must continue to work. Split `_release` into shared binding checks and Linux-specific fact checks rather than inventing dummy Linux facts. Require exactly the selected lane, matching candidate and binding, and use the measured artifact pin, never a freshly calculated digest alone. Check the GUI build-info again from staged bytes with the committed account identity before producing an approval. No `local_reference` exception on the new path. No candidate script, smoke, or untrusted executable may run in control jobs.

Linux: reuse `stage` and the shared auxiliary archive for tar, deb, rpm, AppImage and Arch; keep the existing runtime-record requirement and Git tree for Flatpak. Preserve the tar prediction check. MSI: prepare the verified WiX kit on Linux. DMG: `inputs_macos` on Linux must not call `_kit_plan`/`_fetch_kit` for Apple's binaries. Produce a measured stage manifest including the admission binding, source, payload and all staged paths/digests/modes. Verify it against the freshly reconstructed stage on macOS, then and only then acquire the real Apple kit there, emit the final approval with toolchain evidence, and retain seal/readback checks. No placeholder toolkit, artificial Linux facts, skipping identity checks or executing candidate code.

Test expected refusals for mismatched lanes/bindings, stage and payload drift, wrong GUI records, attempted local bypass, incomplete smoke evidence and changed DMG manifest. Include Linux fanout and native round trips with the existing fixture kits; mark simulated Apple behavior explicitly. Test first, run both suites, log commands/results and unresolved workflow interfaces. Local commits only, no cloud runs, secret access, PRs, push, merge or delegation.

### Task 7.4: Job wiring

Wire `inputs_*`, `flatpak_runtime_check`, Git source handoff and `payload_record` using the selected lane APIs. Keep the existing disabled policy. Bind trusted UTC epoch directly to `needs.release_admission.outputs.source_date_epoch`. Include Linux `build.outputs.receipt_artifact_id`; explicitly bind native receipt upload IDs/digests. Test with actual T6 workflow output keys and omit no optional empty fields without checking GitHub output serialization. Never pass raw candidate expressions into a shell. Retain a stable payload record for 90 days, including source, lock, build environment, toolchain, artifact IDs and measured digests. T8 will migrate the packaging consumers.

### Task 8a: Policy schema and Linux lane consumers

Base: the reviewed T7.4 branch head. Remove `environment` from `linux_tarball_policy.json` and `POLICY_FIELDS` with a schema version bump; `enabled` stays `false`. Make `linux_tar_input`, `linux_deb`, `linux_rpm` and `linux_appimage` depend on `inputs_linux` and read only `needs.inputs_linux.outputs.pins` plus the existing payload and admission outputs through explicit env, never `toJSON(needs)` or shell interpolation. Drop the `authorize` step, `secrets[...]`, the `environment:` key and the runtime-pin kind for these jobs. Validate the pins document strictly (schema, lane, this run, attempt 1, workflow SHA, binding, source, upload ID and digest) before any download.

Transport (`progress.md` “7.4b→8 archive contract”): download the outer `intcad-package-inputs-linux` artifact once by ID, verify the GitHub metadata, size and outer digest, then extract exactly the expected inner member (`approval-<kind>.zip`, `auxiliary.zip`), compare it with the inner digest from the pins, and hand those original bytes to the existing `_read_zip_entries`, `_validate_approval`, `_check_auxiliary` path. Never recompress or infer modes from the outer ZIP. Keep the old direct environment path only in tests that still need it until 8d removes it. The tar smoke (`linux_tar`) stays a candidate job and keeps its self-attested record rules.

From the T7 final review: first add one shared pins parser (canonical JSON, exact fields, `PINS_KIND`, upload identity measured by ID, handoff conversion, run binding) and use it in `flatpak_inputs_workflow.py` and `payload_record_workflow.py` as well; move Flatpak's outer limit and member reads to `member_limits("linux")`/`upload_limit("linux")` with streamed digests; make the remaining identity integers strict (`package_inputs.py` native receipt `run_attempt`, Flatpak handoff schema and run identity). Add direct refusal tests for encrypted, symlink, CRC, descriptor and ZIP64 members in `_measure_zip_entries`. Packaging stays disabled until 8d: before then, enabling would run the old approval consumers beside the new jobs.

Test first with the actual 7.4b pins and member names. Cover wrong run, binding, upload or inner digest, missing or extra members, an outer artifact substituted by name, and a disabled policy. Run both suites, caller lint and `git diff --check`. Local commits only.

### Task 8b: Arch and Flatpak consumers

Same pattern for `linux_arch` (pins from `inputs_linux`, predicted tarball identity must equal `linux_tar_input`'s read-back tarball) and `linux_flatpak` (pins from `inputs_flatpak`, Git tree member and runtime record identity from 7.4c). Remove their `environment:` keys and `FORMAT_PIN_NAME` secrets. The Flatpak lane must take the Git tree only from the verified `inputs_flatpak` upload.

### Task 8c: MSI and DMG consumers

`windows_msi` reads `inputs_windows` pins and the inner `approval-msi.zip` with the same outer/inner checks; keep the static CRT and build-info checks. `macos_dmg` on macos-15 downloads `intcad-package-inputs-dmg`, verifies the manifest member, runs `package_assemble_native.assemble_dmg` (reconstruct, byte-compare, only then the Apple kit through `apple-platform` trust), then the existing seal and readback. Real `hdiutil`/`codesign` identifiers stay unverified until T12; tests mark simulated Apple behaviour. Remove `NATIVE_PIN_NAME`, `select_approval`'s secret input and the environment keys.

### Task 8d: Remove the approval environment

Delete every remaining `intcad-linux-tarball-approval` reference, the nine `*_ENVIRONMENT_PIN` names, `INTCAD_RELEASE_ACCEPTANCE_PIN`, `release_readiness` (replaced by `release_stage` in T10), `check_product_records` and the acceptance download, and `_pending_environments`/`_require_gate` in `package_inputs.py` once no caller remains (the waiting-run `load_release` path goes with them; keep the rehearsal fixtures that still apply). Add a control test: no job in `desktop-build.yml` or `desktop-release.yml` declares an `environment`, and no workflow other than `release-publish.yml` and `verify-release-secrets.yml` references `release-signing`. No GitHub settings change here; the owner deletes the environment after merge (§10 owner action 5).

## 11. Owner questions

**Answered 2026-12-15:**
- The legacy account values are current.
- Platforms without a package are named in the notes.
- The notes live at `docs/release-notes-<version>.md`.
- Git is bundled in the Flatpak (section 5), so Work Items works there; this replaces documenting it as a known limitation.

1. **Q1. DLL source.** The reviewed record is VS 18.12.12412.261, redist 14.52.37025, file 14.52.37029.0. [runner-images#15373](https://github.com/actions/runner-images/issues/15373) began deprecating `windows-2025-vs2026` on 1 December 2026 and **gives no removal date**. A comment of 3 December says the "2027" rebrand is paused, and a report of 25 November shows `windows-2025` with MSVC 14.52.37025 (inferred match). Options:
   - (a) use the `vs2026` label while it lasts;
   - (b) PP supplies the reviewed file, committed and pinned by digest;
   - (c) adopt a newer redistributable: new `vc-runtime-files.json`, PP's re-confirmation, and a clean-Windows smoke.

   **Recommendation:** plain `windows-2025` with the fail-closed check, with (b) prepared now as the fallback.
2. **Q2. Residual risk (section 9).** **Recommendation:** accept, with all mitigations in place before the first dispatch.
3. **Q3. Trusting `hdiutil`.** **Recommendation:** check Apple's platform signature and record the digest. A byte pin would break with every weekly image.
4. **Q4. Repackage in place, or ship a patch version?** **Recommendation:** repackage in place for control-side fixes; ship a patch version when installed users need the fix.
5. **Q5. 90-day retention (section 8).** **Recommendation:** yes.
6. **Q6. A `rehearsal-<run_id>` draft created, read back and deleted.** **Recommendation:** yes.
7. **Q7. How do we meet Git's GPL-2.0 source obligation?** Either attach Git's exact corresponding-source archive to each release, listed in `SHA256SUMS.txt`, or include a three-year written offer. **Recommendation:** attach the archive. It is pinned in the lock, so it is verifiable and needs no follow-up.
8. **Q8. Rulesets and immutable releases on `intcad-releases`.** Confirm that the rulesets let the App create `v*` tags. **Recommendation:** keep immutable releases off for now, because they block repackaging in place. Grant the App `administration: read` so the preflight can record the setting.

**Writing basis.** I read the Docs navigability standard at `3eebfde3f5a97bfb67eb681359e4502affd5c09d` (`repository-workflow.md:277–363`). I did not re-read the Google writing guides (gap).
