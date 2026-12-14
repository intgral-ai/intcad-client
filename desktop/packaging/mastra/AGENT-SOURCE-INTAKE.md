# INT-1501: Bundled Agent source intake

Task 1 admits only the 24 `source-intake` rows of `bundled-agent-intake.tsv`
(SHA-256 `074c2654d7b5bc127b3a9e4fc01c246e3e30f250c49bb0fc97774e0915ee8110`)
from the private Intcad donor at `70e6855475aa55906128f8b7fd022259fbf062a4`.
The Client baseline is `6cafa812d22876e485fc65fb9c33f51e7e80b887`.
[`agent-source-intake.tsv`](agent-source-intake.tsv) records the donor paths,
Git blobs and SHA-256 digests, plus the intake paths, digests and handling.
All Git modes are preserved.

This is private source intake only. The standalone manifest and lock are
unchanged from the donor and are not added to any workspace. The Agent
modules are unchanged and are not wired into desktop dispatch. The eight
`checking-skills-intake` files are excluded; existing skill docs and `.nvmrc`
are unchanged. The newly admitted `intcad-context` source is not approved
for distribution. No Node/npm binaries, installed dependencies, generated
payloads or receipts are included. `policy.json` retains `approvals: []`;
neither it nor the legacy workflow source records are an Agent authorization.

## Entry points

On 2026-12-14 the owner lifted the INT-1501 entry-point hold for the Linux,
Windows and macOS Agent builds, so that release packages can carry the
built-in Agent (intcad-client#204). The three scripts are the donor bytes
again; each digest equals its `source_sha256_70e6855` in `SOURCES.tsv`.
`stage-agent.sh` is the donor bytes plus one guard, described below.

| Entry point | SHA-256 | Disposition |
|---|---|---|
| `scripts/agent-package.mjs` | `ea34acc1fc4769ebdcd0c7249202bd4fbfc3f0ad900a29b5449e355488ce69e1` | verbatim |
| `scripts/remove-enterprise.mjs` | `d89612eca2799726e5d876cafb5785f3774110b343b0e75e3f3f28fec32c62ab` | verbatim |
| `scripts/agent-smoke.mjs` | `77f252e2edf08e7d65bc1bd24e044bb0501f0568d92198630c0bad943c9f5c36` | verbatim |
| `packaging/mastra/stage-agent.sh` | `a12492db71c07e127f9e44ecc54b0130dc9e809ff97c2a15972a31aa1baf817b` | derived |

The held versions are in Git history, and their intake digests stay in
`agent-source-intake.tsv` as the record of what was admitted. They were
restored by the recipe they recorded: for the three scripts, keep the
shebang and strip the first `//` from each line after the archive header;
for `stage-agent.sh`, remove the hold and its separator after the shebang
(donor SHA-256 `d6b05e3cd51df7e5163c6b86cb03f0e41af80bd49f82b645aa4d16f02be0eb55`).

The donor `stage-agent.sh` removes its destination before copying, so a
destination that was the built folder, held it, or lay inside it deleted the
folder or part of it. The restored script resolves `--from` and `--dest` as
the filesystem walks them and refuses an overlap with the folder or a link
to it before it creates or removes anything; the check and the copy use the
resolved paths. `tests/test_stage_agent.py` covers the cases.

Lifting the hold does not change Agent behavior, desktop dispatch, or the
Mastra workflow runtime gate: `policy.json` still has `approvals: []`.
Distribution still needs the notice reconciliation that the owner signs off
before a package is called releasable, including the `intcad-context` skill
set, which the builder carries. This change does not wire the entry points
into a release workflow.

## Attribution

- `agent/session.mjs`: Mastra AI and contributors; adapted by Intcad
  contributors under Apache-2.0. The frozen donor attribution record is
  `attribution/pending/mastra-agent-session.md`. It identifies
  `mastracode/sdk/src/acp/runtime.ts` in
  [mastra-ai/mastra](https://github.com/mastra-ai/mastra), published as
  `dist/acp/runtime.js` in `@mastra/code-sdk` `1.19.1`. The adaptation
  makes the session without a vector store.
  The unchanged `agent-package/adapted-from.json` pins the published file
  SHA-256 to `fc06abe4d93c8062ae4e60ec41455d0312b45b39e0a6d7e52e43c2add669f22f`.
  This records the frozen pin, not a fresh verification of the SDK artifact.
- [`NODE-LICENSE.txt`](NODE-LICENSE.txt) is the exact frozen Node.js notice,
  beginning with the Node.js contributors' copyright and MIT terms;
  it also records bundled-component terms. No Node binary was obtained or
  verified against the notice.

These notes record source attribution, not redistribution rights or
approval of any retained Node/npm/dependency payload. Payload inventory,
licence and notice review, artifact approval, and installed validation
remain separate.
