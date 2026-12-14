# Built-in agent: licence and attribution review material

Prepared on 2026-12-14 for the owner's distribution sign-off. Nothing here
approves distribution. It covers the agent folder `mastra-agent/` built by
`packages/mastra-runtime/scripts/agent-package.mjs` for
`x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` and
`aarch64-apple-darwin` with Node.js 22.23.4.

## Generated notice

`python3 desktop/tools/agent_licences.py --output OUT AGENT_DIR [AGENT_DIR ...]`
writes the content of `MASTRA-AGENT-THIRD-PARTY-LICENSES.txt` for one target
or for the union of several. The output is not committed, because the agent
folders it reads are build products. It differs from the builder's own
`licenses/THIRD-PARTY-LICENSES.txt` in three ways: identical texts are printed
once, packages without a licence file get the upstream text recorded in
`agent-licence-exceptions.json`, and a package with neither fails the run.
Packaging still copies the builder's file; switching it to this output is a
separate change.

Each target has 349 installed packages and 19 without a licence file at the
package root. The union has 344 distinct name-and-version pairs, and 23
exceptions: 17 common to all targets and two native packages per target.

## Exceptions

`agent-licence-exceptions.json` is the reviewed table; the texts are in
`agent-licence-texts/`. Every source is pinned to a commit or to the SHA-256
of the npm archive.

| Packages | Declared | Status | Text taken from |
|---|---|---|---|
| `@ai-sdk/provider-utils` 4.0.66, 5.0.81, 5.0.82 | Apache-2.0 | resolved | `vercel/ai` root `LICENSE` at each release tag |
| `@ast-grep/napi-{linux-x64-gnu,win32-x64-msvc,darwin-arm64}` 0.42.3 | MIT | resolved | `ast-grep/ast-grep` `LICENSE` and `crates/napi/LICENSE` at the npm gitHead |
| `@aws-sdk/credential-provider-http` 3.972.86, `@aws-sdk/nested-clients` 3.998.3 | Apache-2.0 | resolved | `aws/aws-sdk-js-v3` root `LICENSE` at `v3.1166.0` |
| `@aws-sdk/credential-provider-login` 3.972.92 | Apache-2.0 | resolved | `aws/aws-sdk-js-v3` root `LICENSE` at `v3.1167.0` |
| `@libsql/client`, `@libsql/core` 0.18.0 | MIT | resolved | `tursodatabase/libsql-client-ts` `LICENSE` at `v0.18.0` |
| `@libsql/{linux-x64-gnu,win32-x64-msvc,darwin-arm64}` 0.5.29 | MIT | resolved | `tursodatabase/libsql-js` `LICENSE` at `v0.5.29` |
| `@libsql/isomorphic-ws` 0.1.5 | MIT | resolved | `libsql/isomorphic-ts` `LICENSE` at the npm gitHead |
| `agent-base` 6.0.2, `https-proxy-agent` 5.0.1, `data-uri-to-buffer` 4.0.1 | MIT | resolved | the "License" section of the README each package ships |
| `js-tiktoken` 1.0.21 | MIT | resolved | `dqbd/tiktoken` root `LICENSE` at the npm gitHead |
| `undici-types` 5.26.5 | MIT | resolved | `nodejs/undici` `LICENSE` at `v5.26.5` |
| `@standard-community/standard-json` 0.4.1 | MIT | **open** | no licence file in the package or the repository |
| `@standard-community/standard-openapi` 0.2.12 | MIT | **open** | no licence file in the package or the repository |
| `promise-limit` 2.7.0 | ISC | **open** | no licence file or copyright line in the package or the repository |

Points a reviewer should know:

- The `vercel/ai` file is a short Apache-2.0 notice with Vercel's copyright
  line, not the full licence. The full Apache-2.0 text is in the output from
  other packages.
- The AWS packages record no gitHead on npm. The tag is the first release
  whose `package.json` in the monorepo has the package's version.
- For `@ast-grep/napi-*` both upstream files are carried, because the one in
  `crates/napi` names "N-API for Rust" and the repository one names the
  ast-grep author.
- The three README texts are stored verbatim, including the HTML entities in
  the copyright line, and the generator checks that each is still part of the
  installed package's README.
- The table covers the licence of each npm package. It does not cover code
  compiled into the native binaries (`@ast-grep/napi-*`, `@libsql/*`) or the
  tokenizer data in `js-tiktoken`.

## Licences other than MIT, ISC, BSD and Apache-2.0

The same versions and the same licence files are in all three targets.

| Package | `package.json` licence | Text | Condition for binary redistribution |
|---|---|---|---|
| `@isaacs/ttlcache` 2.1.5 | `BlueOak-1.0.0` | `LICENSE.md` | Everyone who gets a copy must also get the licence text or a link to `https://blueoakcouncil.org/license/1.0.0`. |
| `lru-cache` 11.5.3 | `BlueOak-1.0.0` | `LICENSE.md` | Same. |
| `sax` 1.6.1 | `BlueOak-1.0.0` | `LICENSE.md` | Same. |
| `json-schema` 0.4.0 | `(AFL-2.1 OR BSD-3-Clause)` | `LICENSE` (both texts) | A choice of two. Under BSD-3-Clause, binary redistribution must reproduce the Dojo Foundation copyright notice, the conditions and the disclaimer in the documentation or other materials. |
| `tslib` 2.9.1 | `0BSD` | `LICENSE.txt` | None. |

The three BlueOak files are byte-identical (SHA-256 `8a1af140…e004`). The
generated notice carries all five texts, which meets the notice conditions
when that file ships with the package.

## Node.js notice

`NODE-LICENSE.txt` (SHA-256
`c738ae413cf561f174e34f6961f8ca458aae2369a73640dda6234c629b98bcc4`) is
byte-identical to `LICENSE` in `node-v22.23.4-linux-x64.tar.xz` and
`node-v22.23.4-darwin-arm64.tar.xz`. The `LICENSE` in
`node-v22.23.4-win-x64.zip` has CRLF line endings (SHA-256
`8cc9bb466b19fc7e7cc99d03e9df1132021fda8b01eea2624c58bb372dbef576`) and equals
the committed file once CRLF is turned into LF. The three archives match
their `SHASUMS256.txt` entries.

## Session adapter attribution

`agent/session.mjs` is adapted from `dist/acp/runtime.js` of
`@mastra/code-sdk` 1.19.1 (Apache-2.0). The attribution "Mastra AI and
contributors; modified by Intcad" is recorded in:

- the header comment of `packages/mastra-runtime/agent/session.mjs`, which
  ships in the agent folder and states what was changed;
- `packages/mastra-runtime/agent-package/adapted-from.json`, which pins the
  SHA-256 of the adapted upstream file;
- `AGENT-SOURCE-INTAKE.md` ("Attribution") and the file's row in
  `desktop/SOURCES.tsv`.

None of these is a notice a user of the installed package is pointed to, and
the builder's `THIRD-PARTY-LICENSES.txt` does not mention it. The generator
adds the sentence to the header of `MASTRA-AGENT-THIRD-PARTY-LICENSES.txt`
when the agent folder contains `agent/session.mjs`. `AGENT-SOURCE-INTAKE.md`
names a donor record `attribution/pending/mastra-agent-session.md`; that file
is not in this repository.

## Linux UAPI keycode table

The table is `scancode_to_physicalkey` in
`desktop/vendor/winit/src/platform_impl/linux/common/xkb/keymap.rs` (vendored
winit 0.30.13). Its comment says the values are taken from
`include/uapi/linux/input-event-codes.h` of the Linux kernel. That header is
`GPL-2.0-only WITH Linux-syscall-note`; the copy at tag `v6.12` (commit
`adc218676eef25575469234709c2d87185ca223a`) has SHA-256
`f9889a73d7d4f7e303d2d346a3622657169c5e8d7d354cb7a030ff47a7fdfdee`, as
`vendor/notices/linux-uapi-keycodes-OPEN-ROW.txt` records. winit names no
kernel revision, and copies numeric key values only, not the header's text.

The row is already recorded as open in `vendor/notices/` and
`NOTICE-BUNDLE.md`, both of which are hash-registered, so no attribution file
was changed. Proposed line, to replace the open row once the owner decides:

> Key code numbers in winit's Linux keymap
> (`src/platform_impl/linux/common/xkb/keymap.rs`) follow the Linux kernel
> header `include/uapi/linux/input-event-codes.h`, which is licensed
> `GPL-2.0-only WITH Linux-syscall-note`. Only the numeric values of the
> kernel's user-space interface are used; no kernel source text is included.

## Decisions for the owner

1. Ship three packages whose publishers state a licence but publish no
   licence text anywhere (`@standard-community/standard-json`,
   `@standard-community/standard-openapi`, `promise-limit`), listed as open
   exceptions; or ask the publishers for a text; or remove the packages.
2. Accept licence texts taken from the upstream repositories for the 20
   resolved packages, including the first-tag rule used for the three AWS
   packages and the short `vercel/ai` notice.
3. Accept that native binaries and the `js-tiktoken` data were reviewed only
   at the level of the npm package's licence, or commission that review.
4. Ship the three BlueOak packages, `json-schema` under BSD-3-Clause, and
   `tslib`, with their texts in the notice file.
5. Ship the LF `NODE-LICENSE.txt` for all three targets, including Windows,
   where the Node archive's own copy uses CRLF.
6. Accept the session adapter sentence in the notice header as the
   user-facing attribution, and decide whether the missing donor record
   matters.
7. Decide the Linux UAPI row: accept the proposed line, or keep the hold.
8. Replace the builder's `THIRD-PARTY-LICENSES.txt` with the generator's
   output in release packages, or keep the builder's file.
