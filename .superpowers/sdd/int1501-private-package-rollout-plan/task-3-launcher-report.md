# Task 3 launcher report — tracked tar smoke protocol 1

Status: **PASS (code and real Jammy Bubblewrap boundary only)** for the
self-contained trusted launcher slice. A real candidate, a real approved tar,
a provisioned runner control, candidate installation and lifecycle/release
acceptance remain **NOT_RUN / BLOCKED**. No workflow registration or YAML was
edited.

## Identity

- Repository: `intgral-ai/intcad-client`
- Worktree: `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/private-package-rollout`
- Base: `d561a33bfefbb4abd4747300ce655f88750ce168`
  (`ci: publish offline tar smoke output atomically`)
- Initial local commit: `5261468c10fc72e222abed6553e8f3f8c9c14a74`
  (`ci: add tracked tar smoke launcher protocol 1`)
- Scoped fix commit: `403939b5daca3cb0575099c76948ec8537df293b`
  (`ci: harden tar smoke launcher review boundaries`)
- Working tree after commit: only the pre-existing untracked
  `.github/scripts/__pycache__/`, left untouched. Local commit only; no push,
  dispatch, workflow registration, real candidate, package, credential, cloud
  write, Cargo, GUI/CAD run or delegation.

## Scope

Added two tracked files and one controller-docstring clarification:

- `.github/release-drafts/linux_tar_smoke_runner.py` (new, mode `0755`):
  the self-contained launcher implementing protocol 1.
- `.github/release-drafts/test_linux_tar_smoke_runner.py` (new): contract and
  real-boundary tests with synthetic install trees and harmless fixtures.
- `.github/release-drafts/linux_tarball_workflow.py`: only the `smoke` mode
  docstring now names the tracked protocol-1 launcher. No executable
  controller behavior changed.

There is no new authorization system, no new isolation design, no workflow
YAML edit, no `desktop-build.yml` change, no caller registration, and no
candidate or package execution. The launcher reuses the reviewed Jammy
Bubblewrap shape and the exact cBPF filter from
`.github/scripts/desktop_build_isolation.py`; the test asserts both stay
identical rather than introducing a second isolation definition.

## Launcher contract

Exact accepted invocation:

```text
RUNNER --protocol 1 --root INSTALL_ROOT --work WORK -- RELATIVE_BINARY [ARG...]
```

Accepted target/argument pairs are only:

- `bin/intcad --version`
- `bin/intcad-cli --version`
- `bin/intcad-cli run box.json --save part.solidcraft --json-out first.json`
- `bin/intcad-cli eval part.solidcraft --json-out reopened.json`

The launcher additionally requires the controller's canonical layout:

- `INSTALL_ROOT` is `<runner_temp>/intcad-linux-tar-install`;
- `WORK` is `<runner_temp>/intcad-linux-tar-smoke/work` or `version-work`;
- `WORK/home` and `WORK/tmp` exist;
- both installed binaries are regular, single-link, mode `0755` files;
- no path component is a symlink; root/work and installed binaries are
  canonical.

Refusals happen before any isolation command is started for a bad protocol,
path, layout, target or argument.

### Isolation and bounds

- The launcher must run on x86-64 (`os.uname().machine == "x86_64"`) because
  the embedded cBPF syscall table and the control target are x86-64 specific;
  another architecture refuses before isolation starts.
- `/usr/bin/bwrap` must be a regular executable and must report Bubblewrap
  `>= 0.6.0`; missing, malformed or older isolation refuses. There is no
  direct-execution fallback.
- The launcher is self-contained: only Python standard-library imports, no
  checkout/candidate imports, no `PYTHONPATH`, `python3 -I` shebang. The test
  parses imports and runs the file after `consumer._write_runner_copy` copies
  it to a private `0700` path.
- Bubblewrap flags: `--unshare-all --unshare-user --unshare-cgroup`,
  `--seccomp <memfd>`, `--uid/--gid 65532`, `--cap-drop ALL`,
  `--as-pid-1 --die-with-parent --new-session --clearenv`,
  `--proc /proc --dev /dev --tmpfs /tmp`.
- The install prefix is `--ro-bind` at `/install`; only the controller-created
  work tree is `--bind` writable at `/work`; system mounts are read-only.
- Inside the sandbox the environment is fixed to `PATH`, `HOME=/work/home`,
  `TMPDIR=/work/tmp` and `LANG=C.UTF-8`; Bubblewrap/CPython may add `PWD` or
  `LC_CTYPE`, which the test allows while rejecting any inherited sentinel,
  GITHUB/ACTIONS/AWS credential name, host sentinel file or host `/etc`.
- Streaming stdout is capped at the controller limits: `1024` bytes for
  versions, `16384` bytes for CLI run/eval. The controller also bounds the
  launcher itself; the launcher enforces its own copy while data arrives.
- Two different deadlines, both `60` seconds by default:
  - The controller's `consumer.SMOKE_TIMEOUT` deadline is the hard kill
    decision for the whole call. It is set immediately after the launcher is
    started and covers launcher startup, the launcher's Bubblewrap probe, the
    sandbox run and controller-side waiting. On expiry the controller kills
    the launcher's process group and may spend a bounded reap wait after the
    kill decision.
  - The launcher's inner `TIMEOUT_SECONDS` starts only after parsing, the
    Bubblewrap probe, memfd creation and `Popen(bwrap)`. It covers the sandbox
    stream/wait and does not include launcher startup, probe or final
    teardown. It is a backstop, not an end-to-end bound.
  The launcher starts the sandbox in its own process group, kills a
  still-running group on failure, and relies on the private PID namespace plus
  `--as-pid-1 --die-with-parent` for descendant teardown on every return,
  including success.
- The seccomp program is the exact 256-byte
  `desktop_build_isolation.seccomp_bytes()` filter (asserted by test). The
  launcher writes it to a `memfd`, so there is no trusted-filter file in a
  candidate-writable location.
- No permissions are changed on the intake workspace, install root or scratch
  directories. The test records modes before/after and confirms they are
  unchanged.
- A normalized boundary comparison builds the registered build-isolation
  command and compares it to the launcher's command. The only excluded
  differences are documented smoke-specific ones:
  - the numeric seccomp file descriptor;
  - the build sandbox's `--dir /tmp/home`, which the smoke launcher replaces
    with the controller-created `work/home` bind;
  - `HOME`/`TMPDIR` values (`/tmp/home` and `/tmp` versus `/work/home` and
    `/work/tmp`);
  - the working directory (`/` versus `/work`).
  All unshare/mount/uid/capability/PID/clearenv flags, read-only and writable
  mounts, environment names and the `PATH`/`LANG` values, and the test target
  are otherwise equal.

## TDD evidence

### RED

`/tmp/opencode/task3-launcher-red.log`:

```text
python3 -B -m unittest test_linux_tar_smoke_runner -v
Ran 1 test ... FAILED (errors=1)
ModuleNotFoundError: No module named 'linux_tar_smoke_runner'
```

The RED state was the intentionally missing tracked launcher module; the new
test module already encoded the protocol, isolation, limit, refusal and
descendant-teardown expectations.

### GREEN

All commands below exited 0.

```sh
# Host focused
cd .github/release-drafts
PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-launcher-final-focused \
  python3 -B -m unittest test_linux_tar_smoke_runner -v
# Ran 14 tests ... OK (skipped=6)

# Host full release-draft suite
PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-launcher-final-host \
  python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'
# Ran 369 tests ... OK (skipped=15)

# Network-disabled Jammy image localhost/intcad-build-jammy:int1501
podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest discover -s . -p 'test_*.py'
# Ran 369 tests ... OK (skipped=6)

# Real Jammy Bubblewrap boundary for the launcher only
podman run --rm --network none --privileged \
  -e INTCAD_TEST_BWRAP=/usr/bin/bwrap -v "$PWD":/work:ro \
  -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_tar_smoke_runner -v
# Ran 14 tests ... OK

# Existing network-disabled Jammy fan-out suite
podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/scripts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_fanout
# Ran 7 tests ... OK

actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml
# exit 0 (workflow files unchanged)

PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-launcher-final-compile2 \
  python3 -B -m py_compile \
  .github/release-drafts/linux_tar_smoke_runner.py \
  .github/release-drafts/test_linux_tar_smoke_runner.py \
  .github/release-drafts/linux_tarball_workflow.py
# exit 0

git diff --check HEAD
# exit 0
```

### Real-boundary coverage

The opt-in Jammy class runs the copied launcher with real Bubblewrap and
synthetic installed fixtures only:

- `consumer._installed_version` for `intcad` and `intcad-cli`, and the real
  controller `consumer._cli_save_reopen` flow, proving the exact protocol and
  controller call shape;
- inside the sandbox: UID/GID `65532`, `Seccomp: 2`, `NoNewPrivs: 1`, only
  loopback networking and failed external connect, read-only `/install`, failed
  `/install` write, writable `/work`/HOME/TMPDIR, closed stdin, no inherited
  sentinel, no host sentinel, no host `/etc`, and no GITHUB/ACTIONS/AWS names;
- an ordinary background fixture process dropped by the sandbox must not write
  its post-return marker after a successful launcher return;
- a streaming overflow is rejected with at most 1024 bytes emitted;
- a shortened test-only deadline kills the sandbox and its background fixture;
- the copied launcher refuses a disallowed argument (`--help`) without output;
- modes on the install tree and scratch directories are unchanged.

The controller-level `smoke` tests (369-test suite) still use the pinned fake
runner boundary; this new class is the only real-launcher execution and uses
synthetic fixture scripts, never a candidate binary.

## Not run / blockers

1. **No real approved tar or candidate.** No owner tar approval, auxiliary
   snapshot, authoritative tar bytes or real package was available in this
   task. The launcher was not run against a product binary, so real dynamic
   library, CLI, save/reopen and package behavior remain **NOT_RUN**.
2. **No provisioned runner control.** The repository contains the tracked
   launcher, but no external control document pins its absolute path, digest
   and size. Creating or enabling that owner input is outside this slice.
3. **No workflow activation.** No YAML or registration changed; `smoke` is not
   called by any workflow. GUI, login, Agent, update/recovery, signing,
   publication and formal acceptance remain **NOT_RUN**.
4. **Local podman capability.** The real Bubblewrap test needed
   `--privileged` in this local podman container because the default container
   capability set cannot mount `/proc` inside Bubblewrap. The target GitHub
   `ubuntu-22.04` runner is a VM, not this container; the launcher still refuses
   if Bubblewrap cannot start. This is a local harness limitation, not a
   launcher mock pass.
5. **Launcher runtime dependencies.** The copied script depends on the host
   `/usr/bin/python3` (Jammy 3.10.12 here) and `/usr/bin/bwrap` (version-probed);
   the control pins the launcher bytes, not those host tools. The test asserts
   only standard-library imports and proves the copied file runs. If an owner
   later needs a fully self-contained ELF or a different interpreter pin, that
   is a control/provisioning change, not a behavior change in this launcher.

## Diff summary

```text
 .github/release-drafts/linux_tar_smoke_runner.py   | 357 ++++++++++++
 .github/release-drafts/linux_tarball_workflow.py   |  10 +-
 .github/release-drafts/test_linux_tar_smoke_runner.py | 637 +++++++++++++++++++++
 3 files changed
```

---

# Scoped fix round 1 — reviewer findings

Status: **PASS (code, contract tests and real Jammy Bubblewrap fixtures)** for
the five reviewer changes. Real package/candidate execution remains
**NOT_RUN / BLOCKED**; no runtime image is provisioned or pinned for production.

## Fix identity

- Base for this round: `5261468c10fc72e222abed6553e8f3f8c9c14a74`
  (`ci: add tracked tar smoke launcher protocol 1`)
- Fix commit: `403939b5daca3cb0575099c76948ec8537df293b`
  (`ci: harden tar smoke launcher review boundaries`)
- Working tree after commit: only the pre-existing untracked
  `.github/scripts/__pycache__/`, untouched. Local commit only; no push, merge,
  dispatch, workflow/YAML registration, package run, signing, AWS, cloud write,
  network access, Cargo, GUI/CAD run, credential or delegation.

## 1. Launcher pin is not a runtime pin

The control document and launcher bytes are the only thing pinned for the
smoke runner. `/usr/bin/python3` and the Bubblewrap `>= 0.6.0` probe are
compatibility checks, not provenance pins. The launcher docstring now states
that explicitly and records the production requirement: **before smoke
registration, the owner must provision a reviewed, digest-pinned runtime image
(including the interpreter and Bubblewrap or equivalent provenance).** No
second authorization/config system, download, registry write or cloud
provisioning was added.

Test-runtime evidence rechecked at the fix commit:

```sh
podman image inspect localhost/intcad-build-jammy:int1501 --format '{{.Id}}'
# 2371f85261e55a41932d6688de49cb84b943ca755491f892316b1c93165e5e8b
podman image inspect localhost/intcad-build-jammy:int1501 --format '{{.Digest}}'
# sha256:4a7ba9decc08ee3b0e9a649c3dfd4ff4bacd179c8bf0b62afe886a732b872578
```

The content-addressed image ID is the immutable local test runtime used for the
Jammy evidence below. The tag alone is not a production pin, and the image is
not provisioned as release infrastructure by this task.

## 2. Controller owns the end-to-end hard cutoff

The exact split is now documented in both the launcher and
`linux_tarball_workflow._bounded_runner`:

- Controller: `SMOKE_TIMEOUT` is the hard kill decision for the whole call. It
  is set immediately after the launcher is started and covers launcher startup,
  the launcher's isolation probe, the sandbox run and controller-side waiting.
  On expiry the controller kills the launcher's process group and may spend a
  bounded reap wait after the kill decision.
- Launcher: `TIMEOUT_SECONDS` starts after parsing, the Bubblewrap probe,
  memfd creation and `Popen(bwrap)`. It covers only the sandbox stream/wait; it
  does not include launcher startup, probe or final teardown.

The launcher therefore does **not** claim that its inner limit alone enforces an
end-to-end 60-second bound. The controller-first test proves the outer cutoff
can win while the inner deadline remains at its production value.

## 3. Malformed-layout tests execute before restore; fake isolator logs probes

- The fake Bubblewrap records every invocation with a `version` boolean before
  returning, so tests can distinguish a parse-time refusal from a probe or
  sandbox attempt.
- Each malformed root/work/binary layout is now executed and asserted
  immediately, before the fixture mutation is restored: root symlink, work
  symlink, missing `work/home`, wrong binary mode, binary symlink.
- Those refusals assert that the isolator log is absent, proving the launcher
  rejects before even its version probe. The protocol-variant and non-x86-64
  tests make the same assertion.
- The unsupported-Bubblewrap test asserts one probe record and no sandbox
  record; the broken-isolator test asserts a probe record followed by a
  sandbox record. Both assert that a direct-execution marker was never written.

## 4. Ordinary child-start marker and controller-first cutoff

- The harmless background fixture now writes `/work/started` from the child
  before sleeping, and the parent waits for that marker before continuing.
  Cleanup assertions require the marker to exist, so they cannot pass merely
  because a child never started.
- Success and launcher-inner-timeout tests assert `started` exists and the
  delayed `/work/late` marker does not.
- A new real-Jammy test patches the **test-only** controller budget to one
  second while the launcher inner deadline remains 60 seconds. It starts a
  harmless fixture and a background child, expects `consumer._bounded_runner`
  to raise `Refused`, requires `started`, and requires `late` to remain absent
  after the sandbox had time to write it. This proves the controller-first
  kill path plus Bubblewrap `--die-with-parent`/PID-namespace teardown under
  actual bwrap.
- Limitation: this test does not wait the production 60 seconds. It exercises
  the same controller timeout branch with a shortened test budget. The
  controller's bounded reap after the kill decision is not a second hard
  cutoff; it is cleanup time after the decision.

## 5. Normalized boundary comparison to build isolation

The new comparison test constructs the registered
`desktop_build_isolation.Sandbox` command with `subprocess.run` replaced by a
capturing mock, slices from `/usr/bin/bwrap`, and compares it with
`linux_tar_smoke_runner._sandbox_command`. It normalizes only the documented
smoke-specific differences:

- numeric seccomp descriptor;
- build isolation's `--dir /tmp/home` (smoke uses the controller-created
  `work/home` bind instead);
- `HOME`/`TMPDIR` values (`/tmp/home`, `/tmp` versus `/work/home`, `/work/tmp`);
- working directory (`/` versus `/work`).

All other boundary flags, read-only/writable mounts, environment names,
`PATH`/`LANG` values and the test target are compared exactly. The initial RED
showed the comparison catching the not-yet-documented `--dir /tmp/home`
difference and a Path/string mount normalization defect; both were corrected in
the test, and the final comparison passes on both host and Jammy.

## TDD and verification

### RED

`/tmp/opencode/task3-launcher-fix-red.log`:

```text
python3 -B -m unittest test_linux_tar_smoke_runner -v
test_boundary_args_match_build_isolation_except_smoke_specific ... FAIL
Lists differ: [..., '--tmpfs', '/tmp', '--dir', '/tmp/home']
            != [..., '--tmpfs', '/tmp']
```

The first comparison failure exposed the undocumented `--dir /tmp/home`
build-sandbox-only element. A second RED
(`/tmp/opencode/task3-launcher-fix-red2.log`) exposed Path-versus-string mount
normalization; after fixing the test normalization, the comparison passed.

### GREEN at `403939b`

All commands exited 0:

```sh
# Host focused
cd .github/release-drafts
PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-launcher-fix-green1 \
  python3 -B -m unittest test_linux_tar_smoke_runner -v
# Ran 16 tests ... OK (skipped=7)

# Host full release-draft suite
PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-launcher-fix-final-host \
  python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'
# Ran 371 tests ... OK (skipped=16)

# Jammy image 2371f852... (localhost/intcad-build-jammy:int1501)
podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest discover -s . -p 'test_*.py'
# Ran 371 tests ... OK (skipped=7)

# Real Jammy Bubblewrap fixtures, same immutable image
podman run --rm --network none --privileged \
  -e INTCAD_TEST_BWRAP=/usr/bin/bwrap -v "$PWD":/work:ro \
  -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_tar_smoke_runner -v
# Ran 16 tests ... OK

# Existing network-disabled Jammy fan-out suite
podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/scripts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_fanout
# Ran 7 tests ... OK

actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml
# exit 0 (workflow files unchanged)

PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-launcher-fix-final-compile \
  python3 -B -m py_compile \
  .github/release-drafts/linux_tar_smoke_runner.py \
  .github/release-drafts/test_linux_tar_smoke_runner.py \
  .github/release-drafts/linux_tarball_workflow.py
# exit 0

git diff --check HEAD
# exit 0
```

The real Jammy run covers the new child-start marker, controller-first cutoff,
launcher-inner timeout, output overflow, read-only install, writable scratch,
no inherited sentinel/host file/network, clean descendant teardown, copyability,
and the controller version/save-reopen protocol.

## Remaining limitations / NOT_RUN

1. **No production runtime pin.** The local Jammy image ID is test evidence,
   not a provisioned and reviewed digest-pinned runtime. Smoke registration
   remains blocked until the owner provides that runtime image and the external
   runner control.
2. **No real tar, candidate or package.** No product binary was installed or
   run; real dynamic-library, GUI, login, Agent, update/recovery, signing and
   formal acceptance remain **NOT_RUN**.
3. **Local container capability.** The real bwrap tests need `--privileged` in
   this local podman environment because the default capability set cannot
   mount `/proc` inside Bubblewrap. The target GitHub `ubuntu-22.04` runner is a
   VM; the launcher refuses if the boundary cannot be created. This is a local
   harness limitation, not a mock pass.
4. **Test-only timeout patch.** The controller-first test shortens
   `consumer.SMOKE_TIMEOUT` in the test process; production remains 60 seconds.
   The production timing itself was not waited out.
5. **Launcher-only mount layout.** The smoke-specific `--dir /tmp/home` removal
   is intentional: HOME/TMPDIR are inside the controller-created writable work
   bind. The comparison test documents this rather than silently ignoring it.

## Fix diff summary

```text
 .github/release-drafts/linux_tar_smoke_runner.py       |  14 ++
 .github/release-drafts/linux_tarball_workflow.py       |   9 +
 .github/release-drafts/test_linux_tar_smoke_runner.py  | 183 +++++++++++++++----
 3 files changed, 184 insertions(+), 22 deletions(-)
```

The boundary comparison filters system mounts to paths present on the test host
so the host contract test can run; the Jammy image has every standard mount
present, so no mount is excluded there. The launcher's runtime filtering of
missing system mounts is unchanged from the initial implementation.
