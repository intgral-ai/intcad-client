# Draft Linux tarball producer

This tool packages a prepared Linux x86_64 stage for a private release
validation run. It does not build the desktop, stage the Agent, upload an
artifact, sign anything, or permit publication. It is not called by any
workflow.

## Trusted inputs

Supply five arguments to `make_linux_tarball.py`:

- `--stage`: an isolated directory containing the approved `bin/`, `lib/`,
  and `share/` trees, with no other writers.
- `--expected-binding`: the protected caller's exact current release
  binding, using the same field names as `verify_linux_fanout.py`.
- `--approval`: a JSON object with `schemaVersion: 1`,
  `kind: "intcad-client-linux-tarball-approval"`,
  `scope: "private-linux-tarball"`, and the identical `binding`.
- `--approval-sha256`: the independently authorized digest of the approval
  JSON bytes (`sha256:` plus 64 lowercase hex digits).
- `--output`: a new directory in an isolated workspace. The tool exposes
  both verified files together using Jammy's atomic no-replace rename. It
  refuses an existing path, including one created during packaging.

The approval also contains:

| Field | Required values |
|---|---|
| `evidence` | SHA-256 references named `releasePlatform`, `clientValidation`, `noticeDisposition`, `agentDisposition`, and `toolchain`. |
| `tools` | The exact `tar` and `gzip` SHA-256 values from the tested Jammy recipe. The tool independently checks both local executables. |
| `files` | An object keyed by staged relative path. Every entry has `size` in bytes, `mode` (`"0644"` or `"0755"`), and `sha256`. List every file, not just the required subset. Links and extra files or directories are refused. |

The caller must verify the cited evidence and obtain the approval digest
independently of the offered stage and approval file. A self-computed digest
of downloaded JSON does not grant authority. These local checks do not prove
the caller is protected, validate the release input rights, or authenticate a
GitHub artifact.

## Verified output

The producer snapshots approved bytes into a private directory, archives them
with deterministic metadata, and checks each member without extracting it.
On success it returns `intcad-<version>-linux-x86_64.tar.gz` and
`tar-handoff.json`. The existing Arch and Flatpak verifier reads that
handoff. The future workflow must provide independent expected binding and
digest values to the consumers and bind actual transport to the same run
attempt. A local output is not lifecycle or publishing evidence.
