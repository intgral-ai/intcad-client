# Isolated three-platform sccache snapshot cache implementation plan

Base: `d2f1984a567ad78d211beb2a2c54e74f246db9be` on `int1510/private-package-rollout` (local only, never pushed as part of this task). The user approved the bounded-snapshot model and the credential separation. This slice implements that model for real, default off, and verifies it offline.

## Goal

Three platform-specific sccache snapshots in the existing same-repo S3 bucket, with AWS credentials confined to separate fresh trusted jobs and every candidate-capable build job capability-free.

## Structure (do not deviate)

For each platform `linux-x64` (ubuntu-22.04), `windows-x64` (windows-2025), `macos-arm64` (macos-15):

- `cache_restore_<platform>`: fresh trusted job. `needs: admit`; `permissions: {contents: read, id-token: write}`; checks out only the pinned `control` revision; assumes the existing Client role once, downloads exactly one bounded snapshot object with a bounded HTTPS request, verifies it is a complete regular file inside the byte cap; uploads the verified snapshot file as run-scoped artifact `intcad-sccache-snapshot-<platform>` (`retention-days: 1`) only when available. Every failure prints one fixed fallback line and leaves `available=false`; steps are `continue-on-error: true` so a cache failure never blocks or reddens the run. Gate: exact protected release caller root, repository/id, protected `main`, actor, attempt 1, and `vars.<switch> == 'true'`.
- Existing `<platform>` build job: keeps the shared `build_gate` anchor unchanged, adds the platform's restore job to its `needs` list only. It must have **no** `id-token`, no OIDC request, no AWS variable, no cloud step, and no credential-bearing process. New pre-build steps, both `continue-on-error: true` and gated on the restore job's `available == 'true'`: download the snapshot artifact to a fixed runner-temp path (pinned `actions/download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093`), then `materialize` local cache + wrapper and write the four local client variables to `GITHUB_ENV`. After the existing build/evidence steps succeed, a `package` step (`continue-on-error: true`, gated on the materialize step's `enabled == 'true'` and build success) creates one bounded snapshot tarball; an upload step gated on `packed == 'true'` uploads artifact `intcad-sccache-save-<platform>` (`retention-days: 1`, `continue-on-error: true`).
- `cache_save_<platform>`: fresh trusted job. `needs: [<platform> build]`; same protected predicates; `permissions: {contents: read, id-token: write}`; gate `!cancelled() && needs.<platform>.result == 'success' && needs.<platform>.outputs.cache_materialized == 'true'`; checks out only `control`; downloads the save artifact; validates bounds and tarball structure (no links, absolute or `..` paths, duplicates, unexpected members); assumes the role once and performs one bounded PutObject at the fixed per-platform key; then discards credentials. Failure is one fixed fallback line; `continue-on-error: true` so it never fails the run. No listing, delete, HEAD-only dependency or key discovery.

Existing constants stay authoritative: bucket `intgral-intcad-ci-cache-568714296605-eu-west-2`, region `eu-west-2`, prefixes `client-private/d2/sccache/release-v1/<platform>/snapshot.tar.gz`, switches `INTCAD_DESKTOP_CACHE_LINUX`/`_WINDOWS`/`_MACOS` matching the literal string `true`, role ARNs already in the helper, SSE-S3/AES256, no IAM or bucket changes.

## Cloud I/O without a CLI

Replace the AWS CLI dependency with a small in-repo SigV4 HTTPS client (stdlib `http.client`/`ssl`/`hmac`/`hashlib`, default TLS verification, 30 s socket timeouts, per-phase wall-clock caps): ranged GET with an explicit byte budget, PutObject with a bounded streamed body and explicit `Content-Length`, `x-amz-security-token` for the session, virtual-host TLS endpoint for the existing bucket/region. 404 means "no snapshot" and normal fallback. No subprocess on any credentialed path, no credentials in argv, environment of a child, files, logs, outputs or GITHUB_ENV.

## Transfer channel ruling (record and document in the report)

The snapshot crosses jobs only as a run-scoped GitHub artifact in the private repository, pinned to `retention-days: 1`. Repository artifact access requires repository read access, the same boundary as the private source the cache is derived from; nothing crosses to ordinary or fork PRs, other runs or other repositories. The cost if wrong: a repository reader could download compiled objects; the alternative (a decryption key or AWS credentials inside candidate-capable jobs) is worse. Documented residual: a dependency that runs during the build can still poison the local cache and the saved snapshot; writes are limited to protected-main release builds, keys are per platform, and the prefix can be rotated by the owner. Do not claim poisoning is solved.

## Helper changes (`desktop_build_cache.py`)

Commands, all with `--platform`:

- `restore`: trusted-job only. Exchange OIDC→STS, GET the snapshot with the byte budget, validate regular/complete, write `available`, `snapshot`, `sha256`, `bytes` outputs. Any failure → fixed fallback line, `available=false`, exit 0.
- `materialize`: build-job only, no credentials. Verify the snapshot's size/digest from step env, extract into a fresh private cache directory under `RUNNER_TEMP` with the existing validators (no absolute/`..`/link/hardlink/duplicate/extra/oversize/Windows-reserved members, bounded member count, total and per-member bytes, wall-clock cap), provision the pinned wrapper and verify its version, write only the four local client variables to `GITHUB_ENV`. Any failure → empty cache, fallback line, no env, exit 0.
- `package`: build-job only, no credentials. Validate the cache directory under `RUNNER_TEMP` and existing cap; refuse an empty cache; write one tar.gz into a private temp directory with a hard byte cap and wall-clock cap; write `packed`, `path`, `bytes`.
- `save`: trusted-job only. Validate the artifact file (absolute, regular, not a link, within cap), validate its member structure with the same tar rules without extracting, SigV4 PutObject once, then discard credentials. Failure → fixed fallback line, exit 0.

Keep `provision`/`verify_version`, the pinned official-asset values, `CLIENT_KEYS` (the same four credential-free keys), `CACHE_SIZE`, existing limits, and the existing HTTP/OIDC/STS parsers. Remove the daemon/socket layers if any remain and the entire AWS CLI path (`_aws`, `_aws_environment`, `AWS_CLI`).

## Tests (offline, behavior-first, must fail if the property breaks)

- SigV4: pinned literal AWS documentation canonical-request and signature vectors for GET and PUT, plus session-token header presence; a changed header/body must change the signature.
- Restore: 404 → fallback with `available=false`; oversize/truncated/short body refused; successful GET writes `available=true` and the exact sha256/bytes; no credential written to outputs, files, argv or GITHUB_ENV.
- Materialize: bad digest, oversize, truncated, swapped or unsafe tar refused with empty cache and no client env; a snapshot path outside `RUNNER_TEMP` or a pre-existing cache refused; success writes exactly the four keys and extracts only validated members.
- Package: empty cache → `packed=false`; caps enforced on members/bytes; produced tarball passes the same structural validator.
- Save: unsafe/oversize/non-regular artifact refused before any HTTP request; successful PUT sends the exact body and one request; fallback line on any failure and exit 0.
- Workflow: build/windows/macos contain no `id-token`, no OIDC request, no AWS/`SCCACHE_BUCKET`, no restore/save invocation, and no credential-bearing step env; restore/save jobs check out only `control` (never `candidate`), carry `id-token: write`, and are gated on the protected release caller root, actor, attempt 1 and the literal-`true` switch; with switches unset no cache job runs and ordinary direct dispatch is unchanged; one platform's restore/save never references another platform's jobs, keys or switches; save is impossible when the build failed or cache was not materialized; artifact names/retention and the `actions/upload-artifact` / `actions/download-artifact` pins are exact; no artifact is uploaded with a credential-bearing step; `queue: max` and the shared `build_gate` anchor stay intact.
- Every new test must be shown to fail against the pre-change code where a test can be written first (TDD); state the red evidence.

## Verification

Focused cache/native/workflow tests, the pinned-SDK `.github/scripts` suite (`PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1`), the network-disabled Jammy `.github/release-drafts` suite on image `2371f85261e55a41932d6688de49cb84b943ca755491f892316b1c93165e5e8b`, plain `actionlint` plus the local compatibility checker with a working `SHELLCHECK` (plain actionlint still rejects `queue: max`; never suppress globally), `git diff --check`, and `py_compile`. No AWS, STS, OIDC or GitHub network writes; no dispatch, deploy, signing, packaging, push, merge or delegation. Keep the pre-existing untracked `.github/scripts/__pycache__/`.

Write commit(s) locally and report to `task-cache-isolation-report.md` with the exact commits, red/green evidence, the transfer ruling, and the residual risks.
