# Task cache report — default-off, three-platform sccache S3 wiring

Status: **PASS (code slice only; live cache path not exercised)**
Repository: `intgral-ai/intcad-client` worktree
Branch: `int1510/private-package-rollout`
Base: `9a9ca8b4e8d434ebc7620fd15d5b5ff53ce0f46a`
Head: `999ad0cf5e125ff4c44079487f9c034e8f35c7c5`
Commit: `ci: add default-off isolated sccache S3 cache`
Host: Linux (NixOS host), Python 3.14.7; Jammy validation container
`localhost/intcad-build-jammy:int1501` (bubblewrap 0.6.1, Python 3.10.12).
Working tree after commit: only the pre-existing untracked
`.github/scripts/__pycache__/` remains.

## Files changed

| File | Change |
|---|---|
| `.github/scripts/desktop_build_cache.py` | New shared helper: pinned asset provisioning, OIDC/STS session, credential-held server start, client env split, stats/stop, fixed fallback. |
| `.github/scripts/test_desktop_build_cache.py` | New 27-test suite for provisioning, archive refusal, session/env split, fallback, controller mapping, workflow contract, and opt-in real bwrap socket probe. |
| `.github/scripts/desktop_build_native.py` | Explicit Windows/macOS child-env allowlist for the credential-free sccache client fields. |
| `.github/scripts/desktop_build_run.py` | Linux controller allowlist, sandbox wrapper/socket remap, in-sandbox probe, fail-closed fallback, and cache env only on the release compile. |
| `.github/scripts/test_desktop_build_native.py` | Updated existing workflow/contract tests for the new cache steps and job-local OIDC permission. |
| `.github/workflows/desktop-build.yml` | Default-off cache start/report steps and `id-token: write` on the three existing release lanes only; no new artifacts or artifact changes. |

No other files were modified. No unrelated uncommitted state was touched. The
pre-existing `__pycache__` directory was not added, removed, or committed.

## Implementation

### Pinned provisioning

`desktop_build_cache.py` pins sccache v0.18.0 and its official assets:

| Lane | Asset | Archive SHA-256 | Member |
|---|---|---|---|
| Linux x64 | `sccache-v0.18.0-x86_64-unknown-linux-musl.tar.gz` | `45f1447fbe231e3037bde351ef70677dd212216c8d62ae7ca409fecc4d6acc89` | `sccache-v0.18.0-x86_64-unknown-linux-musl/sccache` |
| Windows x64 | `sccache-v0.18.0-x86_64-pc-windows-msvc.zip` | `dc8513133bccbd4b799c9326e541f22673c5bb0e3c85700212a6a567895d3f55` | `sccache-v0.18.0-x86_64-pc-windows-msvc/sccache.exe` |
| macOS arm64 | `sccache-v0.18.0-aarch64-apple-darwin.tar.gz` | `308184519b646f5125289e8515b36f6ca65a13a041923994aebe702348674e8e` | `sccache-v0.18.0-aarch64-apple-darwin/sccache` |

Provisioning rules enforced by code and tests:

- HTTPS only, fixed release URL, no `Authorization` header, ambient proxies
  disabled, HTTPS-only redirects, 64 MiB archive bound.
- Archive SHA-256 verified **before** any tar/zip parsing or extraction.
- Exactly one archive member, matching the platform's exact member name.
  Directories, symlinks, hardlinks, absolute paths, `..` traversal, duplicates,
  extra members, encrypted zip entries, and wrong-platform members are refused.
- Binary written into a new private runner-temp directory with mode `0700`
  (Windows has no POSIX mode; the file is still created exclusively).
- `<binary> --version` must print exactly `sccache 0.18.0`.
- Any failure removes the partial directory and prints exactly one fixed line:
  `INTCAD_SCCACHE_FALLBACK sccache 0.18.0 cache unavailable; building without compiler cache`.
  The workflow start step uses `continue-on-error`, so the build always runs.

### S3 identity, prefixes, and client split

Fixed identity (no placeholders, no new secrets):

- Bucket: `intgral-intcad-ci-cache-568714296605-eu-west-2`
- Region: `eu-west-2`
- Role: `arn:aws:iam::568714296605:role/IntCAD-Client-CI-Cache`
- OIDC audience: `sts.amazonaws.com`; session duration: `3600` seconds
- Endpoint: `https://sts.eu-west-2.amazonaws.com/`
- Encryption: bucket default SSE-S3; no SSE-KMS setting is sent.
- No delete operation and no cross-repository access are implemented.

Exact stable prefixes:

- `client-private/d2/sccache/release-v1/linux-x86_64-ubuntu2204-rust1.99.1-sccache0.18.0/`
- `client-private/d2/sccache/release-v1/windows-x86_64-windows2025-rust1.99.1-sccache0.18.0/`
- `client-private/d2/sccache/release-v1/macos-aarch64-macos15-rust1.99.1-sccache0.18.0/`

All three are under `client-private/d2/`, so the owner's 7-day lifecycle applies.
A build after more than seven days without a cache write starts cold; this is an
accepted cost trade, not a defect.

Credential split:

| Environment | Receives |
|---|---|
| Dedicated start step / sccache daemon only | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`, `AWS_REGION`, `AWS_DEFAULT_REGION`, `AWS_CONFIG_FILE=/dev/null` (or Windows `nul`), `AWS_SHARED_CREDENTIALS_FILE=/dev/null`, `AWS_EC2_METADATA_DISABLED=true`, `SCCACHE_BUCKET`, `SCCACHE_REGION`, `SCCACHE_S3_USE_SSL=true`, `SCCACHE_S3_KEY_PREFIX`, `SCCACHE_S3_RW_MODE=READ_WRITE`, `SCCACHE_DIR` (local bounded 2 GiB), `SCCACHE_CACHE_SIZE=2G`, `SCCACHE_IDLE_TIMEOUT=0`, and the server address. |
| Build step (`GITHUB_ENV`, only after successful start) | `RUSTC_WRAPPER`, `SCCACHE_SERVER_UDS` (Linux/macOS) or `SCCACHE_SERVER_PORT=4226` (Windows), `SCCACHE_IDLE_TIMEOUT=0`, and `SCCACHE_CLIENT_SIDE=1`. **No** AWS, bucket, region, prefix, or `SCCACHE_DIR`. |
| Linux bwrap sandbox | Remapped `RUSTC_WRAPPER=/sccache/bin/sccache`, `SCCACHE_SERVER_UDS=/sccache/run/sccache.sock`, `SCCACHE_IDLE_TIMEOUT=0`, `SCCACHE_CLIENT_SIDE=1`; the host wrapper and socket directory are bind-mounted; host paths and all S3/AWS fields are absent. |
| Windows/macOS compiler child | The native controller's explicit allowlist forwards only the same client keys; credentials, `ACTIONS_*`, and GitHub tokens are excluded. |

`SCCACHE_CLIENT_SIDE=1` is deliberate. Without it, sccache's server-side mode
runs the compiler in the daemon process outside the Linux bwrap sandbox. In
client-side mode, the compiler runs in the build/sandbox process and the
credential-held daemon is only the S3 storage gateway. This keeps candidate
build scripts inside the sandbox on Linux and away from the daemon's AWS
credentials on all platforms. It is the only client variable added beyond the
three requested server-location/idle fields.

The start helper obtains the OIDC token and STS session in memory only. No
credential is written to `GITHUB_ENV`, `GITHUB_OUTPUT`, a file, or a build
child. The daemon inherits the session at spawn; the start helper process exits. The
report step runs with client fields only, prints one
`INTCAD_SCCACHE_STATS <compact-json>` line, then runs `--stop-server`.

### Workflow wiring

- Variables compared to the literal `'true'`:
  `vars.INTCAD_DESKTOP_CACHE_LINUX`, `..._WINDOWS`, `..._MACOS`.
- When unset/anything else: start and report steps are skipped, no OIDC token
  is requested, no server is started, and no client env is written.
- `permissions: contents: read` plus job-local `id-token: write` was added to
  exactly the `build`, `windows`, and `macos` jobs. No other job gained
  `id-token`.
- GitHub cannot make job permissions conditional on a repository variable, so
  the permission is statically present on those three lanes. No OIDC token is
  minted unless the gated start helper calls the endpoint, and the build/child
  environments never receive `ACTIONS_*`.
- No `actions/cache` step exists. No S3 save step exists; sccache writes through
  the credential-held daemon during the build.
- Artifact names, membership, retention, and the single Linux compile path are
  unchanged. The new steps add no artifact and no permission other than
  `id-token: write`.

### Linux sandbox evidence

This is **not** the fallback path. The bind-mounted socket was proven with the
pinned sccache 0.18.0 binary in the Jammy validation container:

- `bubblewrap 0.6.1`, `--unshare-all` / no loopback TCP.
- Server started outside the namespace on a Unix socket.
- Socket directory mode `0755`, socket mode `0666`, wrapper mode `0555`.
- Sandbox client ran as the unprivileged in-namespace UID and successfully
  executed `sccache --show-stats --stats-format=json
  SCCACHE_SERVER_UDS=/sccache/run/sccache.sock SCCACHE_CLIENT_SIDE=1
  SCCACHE_NO_DAEMON=1`; returned `version: 0.18.0`.
- A separate production-like probe used a runner-owned UID for the server and a
  `setpriv` unprivileged launcher for bwrap (the container has no sudo package);
  the same in-sandbox socket request returned `0.18.0`.
- A manual client-side compile attempt reached rustc inside the sandbox (stopped
  only because the minimal fixture had no `cc` linker), confirming the compiler
  is not being executed by the external daemon.

The controller still fails closed: if the wrapper, version, socket, client-side
mode, source-path permissions, or in-sandbox probe cannot be proven, it prints
the same fixed fallback line and runs the release build without `RUSTC_WRAPPER`.

## Verification

All run from the worktree. The full script suite used the already-present pinned
SDK venv at `/tmp/opencode/intcad-pinned-sdk` (`botocore 1.43.79`,
`jmespath 1.1.0`, `python-dateutil 2.9.0.post0`, `urllib3 2.7.0`,
`six 1.17.0`).

| Command | Result |
|---|---|
| `cd .github/scripts && python3 -B -m unittest test_desktop_build_cache` | **PASS**, 27 tests, 1 skipped (opt-in real bwrap test) |
| `cd .github/scripts && python3 -B -m unittest test_desktop_build_native` | **PASS**, 21 tests |
| `cd .github/scripts && python3 -B -m unittest test_desktop_build_cache test_desktop_build_native test_desktop_build_timing test_desktop_build_scratch test_desktop_build_isolation test_desktop_build_toolchain` | **PASS**, 71 tests, 3 skipped |
| `PYTHONPATH=<pinned-SDK> python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | **PASS**, 322 tests, 4 skipped |
| `PYTHONPATH=<pinned-SDK> python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | **PASS**, 322 tests, 8 skipped |
| Jammy container: `python3 -B -m unittest test_desktop_build_cache.ActualLinuxSandboxSocketTests` with `INTCAD_TEST_BWRAP=/usr/bin/bwrap`, `INTCAD_TEST_SCCACHE=<pinned binary>` | **PASS**, 1 test |
| `actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml` | **PASS**, exit 0 |
| `PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-check python3 -B -m py_compile <changed Python files>` | **PASS**, exit 0 |
| `git diff --check HEAD` | **PASS**, exit 0 |

The cache suite covers default-off (no cache steps execute and no wrapper env),
digest-before-extraction, substituted/traversal/symlink/extra/duplicate/wrong
platform archives, download/version/assumption/server fallback, credential
containment (no AWS or session token reaches the build env), exact controller
allowlists, no `actions/cache`, unchanged artifact contract, and one Linux
compile.

## Assumptions and limitations

1. **OIDC claim set.** The helper validates issuer, audience, exact `sub` for
   protected `main`, repository ID, run ID/attempt, SHA, actor, event, and
   accepts only the desktop-build or desktop-release main workflow refs. A
   future caller must update the allowed refs or it falls back.
2. **Role trust is branch-based.** The owner confirmed trust is
   `StringEquals` on `aud=sts.amazonaws.com` and the protected-main `sub`; it
   does not pin `job_workflow_ref`, and no Environment-based trust is used. The
   helper rejects any OIDC token carrying an `environment` claim. The helper's
   own claim checks plus the workflow's protected-main, fixed-actor,
   first-attempt, and variable gates are defence in depth, not a claim that the
   role is workflow-file-scoped.
3. **Permissions are static.** GitHub cannot conditionally add
   `id-token: write` per step or variable. The permission is present only on the
   three release lanes and no token is requested when the switches are off.
4. **No listing call.** The helper never lists S3. sccache 0.18.0's S3 cache is
   key-based (GET/HEAD/PUT, plus `.sccache_check` under the prefix); no
   `ListBucket` permission is required by this implementation. No AWS call was
   made locally, so the owner should still confirm the role/bucket policy; if a
   future sccache version adds prefix listing, it must be prefix-scoped.
5. **Local disk bound.** `SCCACHE_DIR` is server-only and bounded to 2 GiB; the
   S3 backend is the active cache (verified locally with a dummy bucket that
   stats reported `cache_location: s3`). Three separate runners keep local disk
   use isolated.
6. **One-hour session.** The STS session is exactly 3600 seconds as requested.
   A build exceeding one hour may see later S3 cache operations fail softly;
   the build itself is not failed by cache errors.
7. **No live cloud verification.** No AWS STS/S3 call, workflow dispatch, push,
   merge, package build, or delegation was performed. The live warm/cold proof
   remains owner/CI work.

## Remaining owner action

Only the owner-side enablement/verification remains:

1. Set repository variables to the literal `true` as desired:
   `INTCAD_DESKTOP_CACHE_LINUX`, `INTCAD_DESKTOP_CACHE_WINDOWS`,
   `INTCAD_DESKTOP_CACHE_MACOS`.
2. Confirm the role trust covers the protected-main `desktop-build.yml` dispatch
   and the release caller, and the bucket policy allows GET/HEAD/PUT under each
   exact prefix (no delete; listing only if a future client requires it).
3. On one protected main run, verify the `INTCAD_SCCACHE_STATS` line, a second
   warm run reports hits, and a deliberately unavailable cache path still runs
   the build unwrapped with exactly one fallback line.
