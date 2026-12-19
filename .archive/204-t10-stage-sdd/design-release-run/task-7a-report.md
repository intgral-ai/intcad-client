# Task 7a report — same-run payload intake

**Status:** DONE (local implementation, tests and local commit; not pushed).
**Commit:** `582c76397fc00fad0612de052b6601677fa9a30c` on `release/same-run-inputs` (round 3 fixes; follows `468404d2e210ef09ee6d1eba009263b6e4f0f5aa`, `404b548c98f7dc2fbfff2ef6769e8a7f3c120a5c`, `55a83b3869960a5b27191d4329809ef52599405b`, base `22fb1e012336515cb0d6c566fbb7476ce08c4f5a`).
**Scope:** control-only Python intake for admission and Linux/MSI/DMG desktop payloads from one protected, in-progress `desktop-release.yml` run. No workflow files were changed, no jobs wired, no push/PR/merge/release.

## Exact API (current)

```python
def package_inputs.load_inputs(
    run_id: int,
    reader: Reader,
    work: Path,
    *,
    control: Path,
    trusted_control_sha: str,
    lane: str,                       # "linux" | "msi" | "dmg"
    locators: Mapping[str, Mapping[str, str]],
    now: datetime | None = None,
    min_lifetime: timedelta = MIN_LIFETIME,
) -> LinuxInputs | NativeInputs
```

`locators` keys and values are exact current workflow output names/strings:

- All lanes: `admission` = `release_admission.outputs` (14 keys: `approved`,
  `artifact_id`, `artifact_digest` bare upload-action hex normalized to
  `sha256:`, `binding_sha256`, `qualification_sha256`, `engine_revision`,
  `source_revision`, `source_tree`, `lock_sha256`, `workflow_sha`, `run_id`,
  `run_attempt`, `version`, `source_date_epoch`).
- Linux: additionally `linux` = `linux_build_payload.outputs` (19 keys:
  `verified`, `artifact_id`, `archive_sha256`, `archive_bytes`,
  `inventory_sha256`, `inventory_bytes`, `intcad_sha256`, `intcad_bytes`,
  `intcad_cli_sha256`, `intcad_cli_bytes`, `engine_revision`,
  `source_revision`, `source_tree`, `lock_sha256`, `workflow_sha`, `run_id`,
  `run_attempt`, `binding_sha256`, `qualification_sha256`) and `build` =
  `build.outputs` (17 keys: `artifact_id`, `archive_sha256`,
  `receipt_artifact_id`, `run_id`, `run_attempt`, `cache_handoff`,
  `workflow_sha`, `engine_revision`, `source_revision`, `source_tree`,
  `lock_sha256`, `inventory_sha256`, `inventory_bytes`, `intcad_sha256`,
  `intcad_bytes`, `intcad_cli_sha256`, `intcad_cli_bytes`).
- MSI/DMG: `msi` = `windows.outputs` / `dmg` = `macos.outputs` (4 keys:
  `package_payload_id`, `package_payload_sha256`, `package_binary_pins`,
  `cache_handoff`).

Return types:

```python
@dataclass(frozen=True)
class ArtifactPin:
    name: str
    artifact_id: int
    digest: str
    size: int

@dataclass(frozen=True)
class SharedInputs:
    run_id: int
    run_attempt: int
    workflow_sha: str
    created_at: str
    binding: dict[str, object]
    binding_sha256: str
    admission: dict[str, object]
    admission_artifact: ArtifactPin
    version: str
    source_date_epoch: str

@dataclass(frozen=True)
class LinuxInputs:
    shared: SharedInputs
    payload: Path
    payload_artifact: ArtifactPin      # added in review fix
    facts: dict[str, object]
    build_info: tuple[dict[str, object], ...]
    receipt: ArtifactPin

@dataclass(frozen=True)
class NativeInputs:
    shared: SharedInputs
    kind: str                          # "msi" or "dmg"
    payload: Path
    payload_artifact: ArtifactPin      # added in review fix
    facts: dict[str, dict[str, object]]
    build_info: tuple[dict[str, object], ...]
    receipt: ArtifactPin
```

`SharedInputs.source_date_epoch` is explicitly sourced only from the same
reusable workflow's protected `needs.release_admission` outputs. The shipped
GUI build-info record independently proves only the UTC date (`YYYY-MM-DD`),
not the exact commit second. `load_release` and its `ReleaseInputs` contract
remain unchanged.

## Review-fix round implemented in `404b548c`

1. **Static target verification for GUI and CLI (same-run path).**
   - Added `linux_build_payload.verify_linux_binary_formats` and strict ELF64
     little-endian x86_64 executable checks for both `intcad` and `intcad-cli`:
     ELF magic/class/version, `ET_EXEC`/`ET_DYN`, `EM_X86_64`, nonzero entry,
     valid/truncated program-header bounds and at least one executable `PT_LOAD`.
     Rejects wrong machine, ELF32, forged/short headers, non-executable types
     and non-ELF bytes.
   - Added `native_package_readback.verify_native_binary_formats` used by
     same-run intake for both staged programs:
     - MSI: `intcad.exe` and `intcad-cli.exe` must be PE32+ AMD64 executable
       images with the executable flag and not DLL, then the existing
       `windows_crt_imports` / static-CRT validator is reused.
     - DMG: `intcad` and `intcad-cli` must be 64-bit ARM64 `MH_EXECUTE` Mach-O
       images; structural slicing reuses `build_info_record.slices`, rejecting
       wrong CPU (including x86_64 fat slices), 32-bit/short headers,
       non-executable file types and non-Mach-O bytes.
   - Build-info validation remains GUI-only (`intcad` / `intcad.exe`) per
     lane; CLI is only format/architecture verified.

2. **Receipt binding and cache semantics.**
   - Linux receipt artifact is now required by `build.outputs.receipt_artifact_id`
     (`_located_artifact` checks the exact ID against the run listing and
     by-ID metadata). Its digest is not an upstream output: it is measured from
     by-ID metadata and downloaded bytes (`_download_checked`) and returned in
     `LinuxInputs.receipt`.
   - `desktop_build_native.receipt(..., package_pins=None)` writes top-level
     `package_binary_pins` only for packaging receipts (`INTCAD_NATIVE_PACKAGE_PAYLOAD=true`),
     using the pins computed from the built binaries before receipt emission.
     Non-packaging receipts omit it. Old `load_release` receipt validation is
     unchanged and still accepts legacy receipts without the field.
   - Same-run native intake requires `package_binary_pins` in the receipt,
     validates its exact shape/digests/sizes, and requires equality with the
     independently re-measured staged payload facts (and thus the payload
     locator pins). Missing/wrong pins are refused.
   - Cache declarations (`build.cache`, inventory `build.cache`, Linux `build.cache_handoff`,
     native `cache_handoff`) are refusal vetoes only; comments/docstrings state
     the cold-build guarantee comes from preceding policy refusing a cache
     before candidate code runs, not from receipt proof.
   - Raw uploaded ZIP digest and receipt upload IDs are intentionally not added
     to the producer receipt; those remain for T7c jobs as directed.

3. **Jobs metadata attempt compatibility.**
   - `_require_job` now accepts an omitted `run_attempt` (`"run_attempt" not in row`)
     and, when present, requires `type(...) is int and == 1`; values `2`, `True`,
     `"1"`, `None` are refused. Run record start/end validation remains strict
     int attempt 1.

4. **Payload pin and provenance documentation.**
   - Both `LinuxInputs` and `NativeInputs` return verified `payload_artifact:
     ArtifactPin` from actual checked metadata (`_artifact_pin(payload_actual)`).
   - `SharedInputs` and `load_inputs` docstrings and admission parsing comment
     state `source_date_epoch` provenance from protected admission outputs and
     the binary's UTC-day-only proof.

## Validation behavior summary

- Protected in-progress run (`status == "in_progress"`, `conclusion is None`,
  workflow path/event/protected `main`/attempt 1/repository/actor/referenced
  workflow/exact SHA), selected lane jobs only (Linux: admission, build,
  `linux_build_payload`; MSI: admission, windows; DMG: admission, macos), no
  pending-environment call; end recheck of run identity/state.
- Control policy/approvals/qualification/contract/production account read from
  trusted control commit with replacement objects refused; binding equality,
  binding/qualification/engine/source/version/run cross-checks; admission
  outputs only accepted from the protected workflow contract.
- Exact artifact ID/digest locators for admission and payload; Linux receipt ID
  from `build`; native receipt selected by unique same-run name and its checked
  pin returned. Unique IDs/names, live expiry/min lifetime, same run/repository/
  branch/head SHA, by-ID metadata re-read, downloaded byte digest and size.
- Linux payload verifier (producer receipt, inventory, release evidence, cold
  cache, pins) + both binary formats/architectures + GUI build-info.
- Native receipt validator + binary pins in receipt + pin/digest/size staging +
  PE static-CRT + both binary formats/architectures + GUI per-slice build-info.

## Tests, commands and results

All Python runs used `python3 -B`; local suites cleared
`RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER SCCACHE_DIR SCCACHE_SERVER_PORT SCCACHE_CONF SCCACHE_CACHE_SIZE SCCACHE_NO_DAEMON`.

### TDD red evidence

New/modified tests were added before production changes and run red:
`test_package_inputs.py -k LoadInputsTests` reported failures including
`upstream locators do not name this lane` (build locator not yet accepted),
`Refused not raised` for native receipt pin binding/missing receipt pins, and
format refusals; `test_desktop_build_native.py` new tests failed with missing
`package_binary_pins` (`KeyError` / unexpected keyword until receipt support).
Implementation then made them green.

### Coverage test names

`test_package_inputs.py::LoadInputsTests` (29 tests, covering all requirements):

- Valid/independent paths: `test_linux_inputs_load_independently_without_other_lanes_or_gate`,
  `test_msi_inputs_load_independently`, `test_dmg_inputs_load_independently`.
- Formats/architectures: `test_linux_binary_formats_are_static_x86_64_elf_executables`,
  `test_native_binary_formats_are_static_target_executables`,
  `test_dmg_universal_program_must_contain_only_the_arm64_target`.
- Receipts/build locators/pins: `test_linux_build_outputs_must_match_the_verified_payload`,
  `test_linux_receipt_artifact_id_and_digest_are_checked`,
  `test_native_receipt_must_bind_the_measured_binary_pins`,
  `test_native_pins_must_match_payload_bytes`,
  `test_msi_payload_keeps_the_windows_static_crt_check`,
  `test_by_id_metadata_and_downloaded_bytes_are_checked`,
  `test_duplicate_or_missing_or_expired_artifact_is_refused`,
  `test_upstream_artifact_id_and_digest_must_match_github_metadata`,
  `test_output_names_must_be_the_current_workflow_outputs`,
  `test_unknown_lane_or_locator_sections_are_refused`.
- Run/admission/binding/jobs: `test_wrong_run_and_attempt_are_refused`,
  `test_admission_output_run_and_attempt_must_match`,
  `test_changed_or_failed_run_at_the_end_is_refused`,
  `test_stale_or_changed_binding_is_refused`,
  `test_linux_locator_must_match_verified_payload_facts`,
  `test_job_run_attempt_may_be_omitted_or_must_be_int_one`,
  `test_run_record_attempt_stays_strict_at_start_and_end`,
  `test_completed_selected_job_is_required_but_unrelated_jobs_are_not`.
- Build-info/cache/platform: `test_missing_or_mismatched_linux_build_info_is_refused`,
  `test_missing_or_mismatched_native_build_info_is_refused`,
  `test_source_date_epoch_locator_changes_the_build_info_expectation`,
  `test_warm_cache_is_refused`, `test_loading_refuses_a_windows_runner`.
- Baseline waiting-run/export/read tests remain in the same file (66 baseline
  tests; total file 95 tests).

`test_desktop_build_native.py` (35 tests), new/updated coverage:

- `test_a_packaging_receipt_carries_the_known_binary_pins`
- `test_main_writes_the_packaging_receipt_with_the_exact_binary_pins`
- `test_native_release_invocation_and_receipt_scope` (asserts non-packaging
  receipts omit `package_binary_pins`)
- Existing `test_a_release_payload_is_never_built_with_a_cache` kept.

Test utility addition: `build_info_fixture.elf_executable` synthesizes valid
ELF64 x86_64 executables with build-info records/CLI bytes for the same-run
tests.

### Commands and outputs

| Environment | Command | Result |
|---|---|---|
| Local (Python 3.14.7) | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py' -k LoadInputsTests` | PASS — 29 tests |
| Local | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py'` | PASS — 95 tests (66 baseline + 29) |
| Local | `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build_native.py'` | PASS — 35 tests |
| Local | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — 783 tests, OK (skipped=26), exit 0 |
| Local | `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — 560 tests, OK (skipped=11), exit 0 |
| Container `intcad-t1-jammy-py:local` (Python 3.10.12, read-only `/work`) | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py' -k LoadInputsTests` | PASS — 29 tests |
| Same container | `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build_native.py'` | PASS — 35 tests |
| Same container | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — 783 tests, OK (skipped=14), exit 0 |
| Same container (non-root uid 1000) | `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — 560 tests, OK (skipped=11), exit 0 |
| Local | `git diff --check` | PASS |

Note: the container scripts suite as root had one unrelated existing failure in
`test_desktop_cache_release_launch.py::test_controller_seed_readback_is_checked_and_fails_closed`
because root bypasses `chmod 000`; rerunning as the host non-root uid passed all
560 tests. Release-drafts suite skipped counts differ by installed tools/OS.

## Changed files (committed in `404b548c`)

- `.github/release-drafts/linux_build_payload.py` — `verify_linux_binary_formats`,
  ELF64 x86_64 executable checks, shared pinned-member reader.
- `.github/release-drafts/native_package_readback.py` — `verify_native_binary_formats`,
  PE x64 executable/DLL checks, Mach-O ARM64 executable slice checks.
- `.github/release-drafts/package_inputs.py` — `build` locator section and Linux
  receipt ID check, native receipt pin binding, payload artifact pins, optional
  job `run_attempt`, updated docs/comments.
- `.github/release-drafts/test_package_inputs.py` — valid ELF/Mach-O fixtures,
  new/updated same-run tests.
- `.github/scripts/build_info_fixture.py` — `elf_executable` test utility.
- `.github/scripts/desktop_build_native.py` — optional packaging receipt
  `package_binary_pins` field; cache-veto comment.
- `.github/scripts/test_desktop_build_native.py` — packaging/non-packaging
  receipt tests and main packaging receipt test.

Report file is intentionally uncommitted; `progress.md` and prior review diff
were not modified.

## Remaining integration gaps / notes for T7c

1. **No workflow wiring (by brief).** No jobs invoke `load_inputs` yet.
2. **Native receipt upload IDs / raw ZIP digest remain for T7c.** Linux now
   requires `build.outputs.receipt_artifact_id` and measures its digest from
   metadata/bytes. Native `windows`/`macos` still export no receipt upload ID or
   digest (only known after upload), so native intake selects the unique
   same-run receipt name and returns `receipt: ArtifactPin` for later wiring.
   Raw uploaded payload ZIP digests remain reserved for T7 jobs.
3. **Linux locators include the full `build` output contract.** T7c must pass
   all 17 actual `build.outputs` keys (including `receipt_artifact_id` and empty
   `cache_handoff`), not just receipt ID; missing output wiring blocks rather
   than falling back to name lookup.
4. **Native packaging receipts must include `package_binary_pins`.** A
   non-packaging/legacy receipt without the field still passes old
   `load_release`, but same-run native intake refuses it, as required.
5. **Old waiting-run workflow untouched**; removing approval environments and
   wiring same-run lanes stays in later T7/T8 work.
6. **Build-info/cache residual risk:** build-info records are checked as control
   data but are not a cryptographic proof of the compiler that produced
   candidate bytes; cache fields are refusal vetoes only (cold build guarantee
   from preceding policy). No candidate code is executed by this intake.


## Round 2 review fixes

**Commit:** `468404d2e210ef09ee6d1eba009263b6e4f0f5aa` (see `git rev-parse HEAD`), local only.

### Changes

1. **ELF load/entry validation.** `linux_build_payload._require_elf_x86_64_executable`
   now checks every file-backed `PT_LOAD` (`p_memsz >= p_filesz`, file range
   within the file) and requires the nonzero `e_entry` to fall inside an
   executable (`PF_X`, file-backed `p_filesz > 0`) load segment's
   `[p_vaddr, p_vaddr + p_filesz)` range. Both `ET_EXEC` and `ET_DYN` PIE are
   accepted; wrong entry/segment mappings are refused. Fixture
   `build_info_fixture.elf_executable` is now a structurally loadable PIE
   (`ET_DYN`, one `PT_LOAD`, entry inside the executable file-backed segment).
2. **Mach-O load/entry validation.** `native_package_readback._require_macho_executable_slice`
   validates every slice: 32-byte header, CPU ARM64, `MH_EXECUTE`, bounded
   `ncmds`/`sizeofcmds`, every load command `>=8`/4-byte aligned/inside the
   command region, exact command region consumption, `LC_SEGMENT_64` command
   size covers `nsects`, `vmaddr+vmsize` bounded to 64-bit, segment
   `fileoff/filesize` inside the slice and `filesize <= vmsize`, at least one
   executable (`maxprot` and `initprot` `VM_PROT_EXECUTE`, file-backed)
   segment, exactly one `LC_MAIN` with entry past the headers and inside an
   executable file-backed mapping. `build_info_fixture.macho` now emits a
   loadable thin ARM64 executable with `__TEXT`/`__text` section segment and
   `LC_MAIN`; this only statically validates load structure, not a full system
   loader and does not claim the binary is bootable.
3. **Shared Mach-O parser length checks.** `build_info_record.slices` now
   requires the fat header's 8 bytes before reading slice count and validates
   thin 64-bit header length (32 bytes; 28 for 32-bit) and inner fat-slice
   header lengths before unpacking. Truncated fat input now raises
   `BuildInfoError` instead of raw `struct.error`; intake converts it to
   `Refused`.

### TDD red evidence

New tests were written before production changes and failed red:
`LoadInputsTests` reported 18 failures / 8 errors including ELF entry/segment
refusals not firing, Mach-O zero-load/entry/command-size cases not refused, and
truncated fat-header inputs raising raw `struct.error`; `test_build_info_record`
new truncated-header tests failed with raw `struct.error` before the shared
parser fix. All passed after implementation.

### Round 2 test names, commands and outputs

New/updated tests:
- `test_package_inputs.py::LoadInputsTests`:
  - `test_linux_binary_formats_are_static_x86_64_elf_executables` (expanded:
    entry outside load segment, non-executable load segment)
  - `test_linux_pie_entrypoint_inside_executable_load_segment_is_accepted`
  - `test_macho_load_commands_and_entry_are_bounded_and_executable`
  - `test_macho_truncated_fat_header_is_refused_without_struct_error`
- `test_build_info_record.py::FatMachOTests`:
  - `test_truncated_universal_macho_headers_are_refused_not_struct_errors`
  - `test_truncated_thin_macho_headers_are_refused`
- `build_info_fixture.py` positive fixtures updated (`macho` loadable __TEXT +
  LC_MAIN; `elf_executable` loadable PIE with executable entry mapping).
- Existing tests in `test_linux_build_payload.py`, `test_native_package_readback.py`,
  `test_desktop_build_native.py` and `test_build_info_record.py` continue to
  use updated fixtures.

Commands / results (all `python3 -B`, compiler cache env vars cleared for local
suites):

| Environment | Command | Result |
|---|---|---|
| Local (Python 3.14.7) | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py' -k LoadInputsTests` | PASS — 32 tests |
| Local | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py'` | PASS — 98 tests, exit 0 |
| Local | `python3 -B -m unittest discover -s .github/scripts -p 'test_build_info_record.py'` | PASS — 26 tests |
| Local | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_linux_build_payload.py'` | PASS — 35 tests |
| Local | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_native_package_readback.py'` | PASS — 42 tests |
| Local | `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build_native.py'` | PASS — 35 tests |
| Local | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — 786 tests, OK (skipped=26), exit 0 |
| Local | `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — 562 tests, OK (skipped=11), exit 0 |
| Python 3.10.12 container, read-only `/work` | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — 786 tests, OK (skipped=14), exit 0 |
| Python 3.10.12 container, non-root uid 1000, read-only `/work` | `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — 562 tests, OK (skipped=11), exit 0 |
| Local | `git diff --check` | PASS |

Logs are machine-local under `/tmp/opencode/t7a-r2-*.log`.

### Round 2 files changed (committed)

- `.github/release-drafts/linux_build_payload.py`
- `.github/release-drafts/native_package_readback.py`
- `.github/release-drafts/test_package_inputs.py`
- `.github/scripts/build_info_fixture.py`
- `.github/scripts/build_info_record.py`
- `.github/scripts/test_build_info_record.py`

Remaining gaps unchanged from above: no workflow wiring, no full loader/boot
claim, native receipt upload IDs/raw ZIP digest reserved for T7c, old
waiting-run workflow untouched. Report remains uncommitted.


## Round 3 review fixes

**Commit:** `582c76397fc00fad0612de052b6601677fa9a30c` (local only; based on `468404d2e210ef09ee6d1eba009263b6e4f0f5aa`).

### Changes

1. **Mach-O entry now uses `__TEXT` header mapping `vmaddr`.**
   `native_package_readback._require_macho_executable_slice` records each
   `LC_SEGMENT_64` name and requires exactly one header-mapping `__TEXT`
   segment (`fileoff == 0`, `filesize > 0`, `filesize >= 32 + sizeofcmds`).
   `LC_MAIN.entryoff` must be past the headers and the virtual entry address
   `header.__TEXT.vmaddr + entryoff` must not overflow `uint64`; it is then
   checked against executable (`maxprot` and `initprot` `VM_PROT_EXECUTE`)
   segments' file-backed virtual ranges `[vmaddr, vmaddr + filesize)`, so a
   file offset in another segment, wrong base, or zero-fill (`vmsize >
   filesize`) is refused. This is static load-structure validation for the
   conventional ARM64 macOS 15 Rust executable layout, not a full loader or a
   bootability proof.
2. **64-bit Mach-O load command alignment.**
   `cmdsize` now requires 8-byte alignment (previously only 4), rejecting
   malformed 64-bit load commands. A 4-aligned/8-misaligned counterexample was
   added.

### TDD red evidence

Before the production change, the new direct tests in
`test_native_package_readback.NativeMachOFormatTests` failed red for 8-byte
alignment, `__TEXT` vmaddr base computation and unique header mapping;
`test_package_inputs.LoadInputsTests.test_macho_load_commands_and_entry_are_bounded_and_executable`
failed red for the misaligned-command and missing-header-mapping cases (4
failures across GUI/CLI). They pass after the change.

### Round 3 test names

- `test_package_inputs.py::LoadInputsTests::test_macho_load_commands_and_entry_are_bounded_and_executable`
  (expanded cases: `misaligned 64-bit command size`, `no header mapping`,
  `entry in zero-fill`; existing command/entry cases retained).
- `test_native_package_readback.py::NativeMachOFormatTests` (new):
  - `test_valid_arm64_loadable_fixture_is_accepted`
  - `test_64bit_load_command_size_must_be_8_byte_aligned`
  - `test_entry_uses_header_text_vmaddr_not_segment_file_offset`
  - `test_header_mapping_must_be_unique_text_segment`
  - `test_entry_cannot_enter_zero_fill`
  - `test_entry_address_addition_cannot_overflow`

### Real sample verification

Validated the real ARM64 sample
`/home/hyjing/Code/intgral/.dev/release-builtin-agent/audit-2a16c393/build/aarch64-apple-darwin/mastra-agent/node`
with `native_package_readback._require_macho_arm64_executable(sample, 'node')`
from a `python3 -B` session with `.github/release-drafts` and
`.github/scripts` on `sys.path`.

Output: `PASS native_package_readback._require_macho_arm64_executable node 113002944`.

### Commands and outputs (affected suites only; unrelated full suites not rerun)

| Environment | Command | Result |
|---|---|---|
| Local (Python 3.14.7) | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py'` | PASS — 98 tests, exit 0 |
| Local | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_native_package_readback.py'` | PASS — 48 tests, exit 0 |
| Python 3.10.12 container, read-only `/work` | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_inputs.py'` | PASS — 98 tests, exit 0 |
| Python 3.10.12 container, read-only `/work` | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_native_package_readback.py'` | PASS — 48 tests, exit 0 |
| Local | `git diff --check` | PASS |

Logs: `/tmp/opencode/t7a-r3-*.log`.

### Round 3 files changed (committed)

- `.github/release-drafts/native_package_readback.py`
- `.github/release-drafts/test_native_package_readback.py`
- `.github/release-drafts/test_package_inputs.py`

Report remains uncommitted; workflows untouched.
