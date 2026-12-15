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
built-in Agent (intcad-client#204). The four entry points are the donor bytes
again; each digest equals its `source_sha256_70e6855` in `SOURCES.tsv`:

| Entry point | SHA-256 |
|---|---|
| `scripts/agent-package.mjs` | `ea34acc1fc4769ebdcd0c7249202bd4fbfc3f0ad900a29b5449e355488ce69e1` |
| `scripts/remove-enterprise.mjs` | `d89612eca2799726e5d876cafb5785f3774110b343b0e75e3f3f28fec32c62ab` |
| `scripts/agent-smoke.mjs` | `77f252e2edf08e7d65bc1bd24e044bb0501f0568d92198630c0bad943c9f5c36` |
| `packaging/mastra/stage-agent.sh` | `d6b05e3cd51df7e5163c6b86cb03f0e41af80bd49f82b645aa4d16f02be0eb55` |

The held versions are in Git history, and their intake digests stay in
`agent-source-intake.tsv` as the record of what was admitted. They were
restored by the recipe they recorded: for the three scripts, keep the shebang and strip the first `//`
from each line after the archive header; for `stage-agent.sh`, remove the
hold and its separator after the shebang.

The table records the restored donor bytes. On the owner's decision of
2026-12-15, `scripts/agent-package.mjs` was then changed to leave out
`hono-openapi` (`AGENT-LICENCE-REVIEW.md`); its row in `SOURCES.tsv` is
`derived` and carries its current digest. The private Linux controller
(`packages/mastra-runtime/private-linux/inputs.json`) still pins the donor
digest above, so a real `admit.py build` now stops with a digest mismatch on
this file. No workflow runs that controller; the release pipeline builds the
Agent with its own pinned tools.

On 2026-12-15, `agent/session.mjs` was changed so an ordinary chat is told
how to answer a refused tool and how a Work Items goal starts (Tickets › New
goal → Hand to the assistant, then a New chat and Open Assistant on the saved
goal). Its row in `SOURCES.tsv` is `derived` and carries its current digest;
`agent-source-intake.tsv` keeps its original intake digest, the record of what
was admitted.

`stage-agent.sh` removes its destination before copying, as the donor did.
Pass it a new destination outside the built folder: a destination that is
the built folder, holds it or a link on its path, or lies inside it deletes
the folder or part of it. Its only caller, `packaging/linux/package.sh`, is
still held; a release workflow that stages the Agent should check the folder
with `agent-package.mjs check` and copy it into a new, isolated tree itself.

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
