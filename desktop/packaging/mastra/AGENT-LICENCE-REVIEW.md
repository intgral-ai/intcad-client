# Built-in agent: licence and attribution review material

Prepared on 2026-12-14 for the owner's distribution sign-off. Nothing here
approves distribution. It covers the agent folder `mastra-agent/` built by
`packages/mastra-runtime/scripts/agent-package.mjs` for
`x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` and
`aarch64-apple-darwin` with Node.js 22.23.4.

Updated after the owner's decision of 2026-12-15: the builder now leaves out
`hono-openapi` and the seven packages only it leads to, including
`@standard-community/standard-json` and `@standard-community/standard-openapi`
(see "Left out: `hono-openapi` and the two `@standard-community` packages").
The counts below are for builds made with that builder.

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

A run on one target accepts table entries that the target does not use (the
other targets' native packages), so it cannot show that the table is free of
stale entries. Only the run on all three targets fails on an entry that no
target uses. Sign-off, and the notice that ships, must therefore come from
the three-target union run:

```sh
python3 -B desktop/tools/agent_licences.py \
  --output MASTRA-AGENT-THIRD-PARTY-LICENSES.txt \
  <builds>/agent-linux-x64 <builds>/agent-win-x64 <builds>/agent-macos-arm64
```

Add `--fail-on-open` once no open exception is meant to remain.

### Root files read

The root files of all 341 packages on the three builds were listed. Compared
without case, these names are read as licence files: `LICENSE` (873 files
over the three builds), `LICENSE.md` (69), `LICENSE.txt` (24), `LICENCE.md`
(3) and `LICENSE-MIT` (3). These are read as notice files and printed in a
separate part of the output, each under its file name:
`thirdpartynotices.txt` (12: `vscode-jsonrpc` 8.2.1 and 10.0.0,
`vscode-languageserver-protocol` 3.18.5, `vscode-languageserver-types`
3.18.5) and `CopyrightNotice.txt` (3: `tslib` 2.9.1). That is five installed
packages with notice files on each target. The
`vscode-languageserver-protocol` notice holds a DefinitelyTyped MIT notice;
the builder's own file leaves all of these out. No package root has a file
named `NOTICE*`, `COPYING*`, `UNLICENSE*`, `AUTHORS`, `PATENTS` or a
directory of licences. No other root file name was judged notice-like; the
nearest, left out, are `CODEOWNERS` and `SECURITY.md`. Files below the
package root (for example inside `dist/`) and notices inside source files
were not listed.

A notice file does not count as a licence file: a package with a notice but
no licence file would still need a table entry. No package is in that state.
A folder in `node_modules` without a `package.json` is not a package and is
skipped (none exists in the three builds); a `package.json` that cannot be
read as a JSON object fails the run.

Each target has 341 installed packages and 17 without a licence file at the
package root. The union has 336 distinct name-and-version pairs, and 21
exceptions: 15 common to all targets and two native packages per target.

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
| `promise-limit` 2.7.0 | ISC | **open** | no licence file or copyright line in the package or the repository |

`@standard-community/standard-json` 0.4.1 and
`@standard-community/standard-openapi` 0.2.12 were open exceptions and are
no longer in the agent folder. The table keeps them under `left_out`, with
what was checked and why they were left out; the generator does not read
that list.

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

## The open package

"Checked" means the files of the npm package, the root of the upstream
repository at the release commit and at the default branch, and the README.
Other places (source file headers, the publishers' sites, other branches)
were not searched. The same version is in all three targets.

| Package | `package.json` | npm registry metadata | Installed at | Required by |
|---|---|---|---|---|
| `promise-limit` 2.7.0 | `ISC` | `ISC` | `node_modules/promise-limit` | `@libsql/client` 0.18.0 (dependency) |

- **`promise-limit`.** `@libsql/client/lib-esm/http.js` and `ws.js` (and the
  `lib-cjs` copies) import it with a static `import`. `lib-esm/node.js`, the
  package's entry under Node, imports both files statically.
  `@mastra/libsql` 1.31.0 imports `@libsql/client` statically, and
  `@mastra/code-sdk` 1.19.1 imports `@mastra/libsql` statically in
  `dist/index.js` and `dist/utils/storage-factory.js`. So it is loaded
  whenever the agent loads the SDK's storage. Leaving it out would make
  `@libsql/client` fail to load; removal would need `@libsql/client` patched
  or replaced, or the whole libSQL storage path left out. Its library code
  is one file, `index.js` (88 lines), with no licence or copyright line.
  On 2026-12-15 the owner decided to keep it, as an open exception.

## Left out: `hono-openapi` and the two `@standard-community` packages

On 2026-12-15 the owner decided to leave out of the agent folder, rather
than ship as open exceptions, the two packages that had no licence text in
the package or the root of its repository and that the agent does not load.
The table keeps what was checked for each under `left_out`.

| Package | `package.json` | Was installed at | Required by |
|---|---|---|---|
| `@standard-community/standard-json` 0.4.1 | `MIT` | `node_modules/@standard-community/standard-json` | `hono-openapi` 1.6.0 (dependency); `@standard-community/standard-openapi` 0.2.12 (peer dependency) |
| `@standard-community/standard-openapi` 0.2.12 | `MIT` | `node_modules/hono-openapi/node_modules/@standard-community/standard-openapi` | `hono-openapi` 1.6.0 (dependency) |

`hono-openapi` 1.6.0 is their only dependant, and only `@mastra/core`
1.84.0 declares it. Every file of the three earlier builds (`agent/`,
`node_modules/` and the rest) was searched for `hono-openapi`,
`standard-community`, `standard-json` and `standard-openapi`, for a
static `import`, `require` or `import()` of any of the eight packages below,
and for names built from pieces (`"hono-"`, `-openapi"`). Outside those
eight packages the only hits are the dependency line in
`@mastra/core/package.json`, a sentence in
`@mastra/core/dist/docs/references/reference-server-register-api-route.md`
(the OpenAPI fields of a Mastra HTTP server's routes), and the builder's
own `agent.json` and `licenses/THIRD-PARTY-LICENSES.txt`. Each of the
eight is imported only from inside the eight.

`LEFT_OUT` in `agent-package.mjs` names `hono-openapi`. By the lock file's
graph the builder then drops eight packages on each target, 150 files:
`hono-openapi` 1.6.0, `@standard-community/standard-json` 0.4.1,
`@standard-community/standard-openapi` 0.2.12, `@hono/standard-validator`
0.4.1, `@types/json-schema` 7.0.15, `openapi-types` 12.1.3, `quansync`
0.2.11 and `zod-to-json-schema` 3.25.2. Every other file is byte-identical
to the earlier builds except `agent.json` and
`licenses/THIRD-PARTY-LICENSES.txt`. The new builds pass `check` on all
three targets and the Linux smoke (`agent-smoke.mjs`, 28 of 28 cases). The
Windows and macOS smoke were not run. A module name built at run time from
other pieces would not show in a text search; the smoke covers only its
cases.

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
generated notice carries all five licence files in full, and `tslib`'s
`CopyrightNotice.txt`. Whether shipping that file satisfies each licence's
notice condition is a legal judgement that was not made here; it also depends
on the file reaching the installed package, which has not been read back.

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

1. Decided on 2026-12-15 for the three packages whose publishers state a
   licence but for which no licence text was found in the npm package or in
   the root of the upstream repository: `@standard-community/standard-json`
   and `@standard-community/standard-openapi` are left out (see "Left out"),
   and `promise-limit` ships as an open exception (see "The open package").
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
   output in release packages, or keep the builder's file. The builder's file
   does not carry the five packages' notice files
   (`thirdpartynotices.txt`, `CopyrightNotice.txt`); the generator's output
   does. Keeping the builder's file means shipping without them unless the
   builder is changed too.
