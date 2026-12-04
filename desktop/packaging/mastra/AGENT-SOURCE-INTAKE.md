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

## Entry-point hold

These are the direct entry points. The later [private Linux x64 construction
decision](../../packages/mastra-runtime/private-linux/README.md) uses the
recorded donor digests without changing these files.

- `stage-agent.sh` exits silently with status 78 before inspecting arguments,
  reading paths or invoking a command. The donor body is unchanged after the
  inserted hold; removing the hold and its separator after the shebang
  reconstructs the donor bytes.
- `agent-package.mjs`, `remove-enterprise.mjs` and `agent-smoke.mjs` have only
  a silent status-78 exit as executable code. A guard above live ESM imports
  would be too late: imports are resolved and dependencies evaluated before
  the module body. The donor bodies are archived as line comments at the
  approved paths, so the history is retained without a second executable
  copy. Retain the shebang and strip exactly the first `//` from each line
  after the archive header to reconstruct the donor bytes.

The hold has no flags or environment opt-out. The smoke runner and pruning
helper are also held because they can be invoked independently of the
builder. This does not change Agent behavior or resolve the historical
builder's references to the excluded checking files and existing skill docs.
Any producer wiring, skill allowlist or distribution use requires a separate
decision.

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
