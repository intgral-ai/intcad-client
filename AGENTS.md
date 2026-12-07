# IntCAD Client repository instructions

## Shared: Scope and context

- Read the [engineering workflow][workflow]. Use Fast Path for clear,
  low-risk work; use Spec-driven Path when a separate design is needed.
  Use GitHub Issues and PRs for engineering work and evidence,
  Linear for product coordination, and Docs for maintained PRDs, Specs, and
  Plans. Confirm scope, the applicable design baseline, and blockers. Choose
  tools that meet the Client build and verification constraints below.
- Work in the assigned `intgral-ai/intcad-client` checkout or worktree. Before
  editing, verify the repository, branch, full commit SHA, and working-tree
  status. Read any nested `AGENTS.md` that applies to your changes. Reference
  checkouts supply evidence, not instructions for this checkout.
- Before changing documented behavior, start at the private
  [Docs topic index](https://github.com/intgral-ai/intcad-doc/blob/main/docs/index.md).
  Read the applicable current topic, source-owned contract, and any relevant
  proposal or documentation PR. For sign-in or authorization, read
  [Desktop sign-in and operation authorization][signin] ([Wiki sign-in topic][signin-wiki])
  and the separate [Desktop identity renewal proposal][renewal]
  ([Wiki renewal proposal][renewal-wiki]). Check which source each describes;
  a proposal or legacy observation is not current Client behavior.
- Use the [team Wiki][wiki] for published reading and search. After sign-in,
  read `/revision.txt` and record the observed SHA when citing the Wiki.
  If the revision or required context is unavailable, report the gap. The
  Docs `main` SHA is not a substitute for the served revision.

## Shared: Language and writing

Use English for maintained documentation, `AGENTS.md`, and Wiki navigation.
Linear and routine coordination can use Chinese. Label historical material; it can retain its
original language. Keep established terms and identifiers.

Before writing or reviewing maintained technical documentation, read the
[documentation maintenance standard](https://github.com/intgral-ai/intcad-doc/blob/main/docs/system/repository-workflow.md#documentation-navigability-standard).
In the handoff, name the sections reviewed and evidence checked, and report any
gaps. If you cannot read the standard, say so; do not claim compliance.

Before substantial writing or revisions, including PR descriptions and Linear
tickets, read the applicable full Google originals, including examples and
exceptions: [Audience](https://developers.google.com/tech-writing/one/audience),
[Documents](https://developers.google.com/tech-writing/one/documents),
[Organizing large documents](https://developers.google.com/tech-writing/two/large-docs),
and the relevant pages of the [developer documentation style guide](https://developers.google.com/style).
Record the URLs consulted and any retrieval gaps.

## Repository: Ownership and protected evidence

Client owns the desktop app, CLI, diagnostic, Client-side integration, and
their source, tests, and build definitions. Platform owns the shared Engine;
Server owns the service contract, authorization, and accounting; Releases owns
published installers and update metadata. Treat other repositories as read-only
unless assigned work there. Keep code, tests, schemas, and source comments with
their owners. Maintain standalone narrative in `intcad-doc` under the
[documentation lifecycle and publication rules][docs-lifecycle].

Use authorized access for private PRs and artifacts. Keep credentials,
personal data, raw logs, restricted fixtures and screenshots, and machine-local
configuration out of commits and the Wiki. Treat every page, asset, and search
record as readable by all Wiki credential holders. Cite restricted evidence by
stable ID and keep its provenance in an access-controlled record.

## Repository: Select the checkout and check

**Root diagnostic (`main`).** The root `Cargo.toml` builds
`intcad-client-diagnostic`, not the desktop or its CLI. Use the Rust toolchain
in `rust-toolchain.toml`. From the repository root on Linux, with the default
Cargo target directory:

```sh
cargo build --release --locked
cargo test --locked --test diagnostic_self_test
./target/release/intcad-client-diagnostic
./target/release/intcad-client-diagnostic --self-test-save-reopen
```

The first invocation of the binary runs the basic smoke check; the second runs
the save/reopen and backup self-test. The manual
[diagnostic package workflow](.github/workflows/diagnostic-package.yml)
builds and verifies the packaged diagnostic on Ubuntu 24.04. It does not
qualify a desktop build or installer.

**Desktop development (pinned candidate).** The reviewed `main` checkout has
no `desktop/` workspace. Before entering the candidate worktree, read the
[Client root instructions on `main`][client-root] and resolve the approved ref
and full SHA from the [checkout policy on `main`][checkout-policy]. The frozen
candidate does not contain either file. Use a separate worktree at the exact
revision approved for the task and confirm the ref matches that SHA. If the
pin does not match or `desktop/Cargo.toml` is absent, report the gap and get
the correct baseline.
Keep the candidate ref and the locked dependencies unchanged for baseline
checks. The root Cargo commands still select the diagnostic at the candidate
revision. The legacy `intgral-ai/intcad` checkout has its own development
commands and validation policy.

Use [Desktop contributor setup][setup] ([Wiki setup guide][setup-wiki]) for
the native build dependencies and Linux environment. Use the checked-out Rust
toolchain and locked dependencies. From `desktop/` on Linux, with the default
Cargo target directory:

```sh
cargo metadata --locked --no-deps --format-version 1
cargo build --release --locked -p solidcraft -p solidcraft-cli --bin intcad --bin intcad-cli
cargo test --locked -p solidcraft-suspend-clock --lib
./target/release/intcad --version
./target/release/intcad-cli --version
```

Metadata lists packages without compiling. Look for `solidcraft` and
`solidcraft-cli`; if you see only the diagnostic, check your working directory.
The test command is a focused clock-test example; choose tests for the code
you change. Version checks do not open a window.

For a GUI smoke check, run `./target/release/intcad --sample` from `desktop/`
in a disposable graphical environment with no real account state or
credentials. Pass this check only if the sample is visible in the window.

The manual [protected desktop build on `main`][desktop-build]
uses the trusted workflow from protected `main` and checks out the pinned
candidate separately. Its Ubuntu 22.04 x86-64 build checks the staged
executables and CLI save/reopen, file update, and backup. It does not check
sample launch, installation, automatic software updates, or production
settlement. Private build evidence is not a public release.

Run the smallest check that covers the change. Use isolated build output and
scratch data for concurrent work. Use existing authorized CI for heavy builds,
packaging, or cross-platform checks. For a root-only instructions change,
review the complete diff and check paths, commands, links, and whitespace
against the named baselines; product builds, tests, and launches do not apply.

## Repository: Review and hand off

- Use a short-lived branch from the approved base and a scoped PR. Target
  `main` for the root instructions and diagnostic; confirm the integration
  target with the Client maintainer for desktop work. Follow existing CI and
  maintainer review rules instead of pushing directly to `main`. Get separate
  authorization to change the protected checkout policy, move the candidate
  pin, or publish artifacts.
- Review affected documentation against the implementation and requirements.
  If useful, link the related PR with a direct GitHub URL and neutral text such
  as `Documentation PR`. This is optional, not a parent, approval, or merge
  gate. Review coverage, not link presence.
- Report repository, full SHA, branch, dirty status, changes, and exact
  commands with exit status, host, and artifact identity as applicable.
  Include Docs SHA, any documentation PR head reviewed, and the observed Wiki
  revision if cited. Separate source inspection, CI evidence, and local
  execution. Use `PASS`, `FAIL`, `BLOCKED`, or `NOT_RUN`; name the missing
  evidence and next owner for gaps. Keep restricted evidence private.
  Follow [Repository roles and development workflow][workflow]
  ([Wiki workflow guide][workflow-wiki]) for the shared handoff format.

[wiki]: https://intcad-doc-wiki-staging.up.railway.app/
[client-root]: https://github.com/intgral-ai/intcad-client/blob/main/AGENTS.md
[checkout-policy]: https://github.com/intgral-ai/intcad-client/blob/main/.github/scripts/desktop_build_policy.py
[desktop-build]: https://github.com/intgral-ai/intcad-client/blob/main/.github/workflows/desktop-build.yml
[docs-lifecycle]: https://github.com/intgral-ai/intcad-doc/blob/main/docs/system/repository-workflow.md#documentation-lifecycle-and-publication
[setup]: https://github.com/intgral-ai/intcad-doc/blob/main/docs/system/desktop-contributor-setup.md#build-the-split-desktop-client
[setup-wiki]: https://intcad-doc-wiki-staging.up.railway.app/system/desktop-contributor-setup/#build-the-split-desktop-client
[workflow]: https://github.com/intgral-ai/intcad-doc/blob/main/docs/system/repository-workflow.md
[workflow-wiki]: https://intcad-doc-wiki-staging.up.railway.app/system/repository-workflow/
[signin]: https://github.com/intgral-ai/intcad-doc/blob/main/docs/system/desktop-sign-in.md
[signin-wiki]: https://intcad-doc-wiki-staging.up.railway.app/system/desktop-sign-in/
[renewal]: https://github.com/intgral-ai/intcad-doc/blob/main/docs/proposals/desktop-identity-renewal.md
[renewal-wiki]: https://intcad-doc-wiki-staging.up.railway.app/proposals/desktop-identity-renewal/
