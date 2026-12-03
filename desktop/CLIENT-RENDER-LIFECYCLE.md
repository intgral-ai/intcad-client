# Client render-provider lifecycle

Status: **adapter implemented; the imported app's first-window startup is wired;
the UI new/open/replace/switch sites are wired in the imported production source.**
This is not a desktop, tab or runtime acceptance: the shipping pin still lacks the
Engine API, the withheld carriers are absent, and no GUI was run. Read the evidence in
`../evidence-integration/`, `../evidence/` and the UI landing report together with this
file.

The Platform Engine consumes a host-supplied `solidcraft_engine::render_provider::RenderProvider`
attached per `Session`; there is no compiled feature and no process-global source. The
Client adapter is `intcad-render-provider`, backed by the frozen
`intcad-render-resources` table (216 assets + the two SELENE catalogs). It supplies
only data: `catalog` returns the two authored catalogs (other kinds fall back to the
Platform public catalog), `asset` returns embedded bytes for an exact key, and
`has_asset` is a cheap key-only check.

## What is wired in the imported host

| Site | Frozen location | Status | Change |
|---|---|---|---|
| First window | `apps/solidcraft/src/main.rs:1353` | **applied (source only)** | `SolveApp::new(Session::default(), …)` became `SolveApp::new(startup_session(), …)`; `startup_session()` attaches the Client provider when the default `bundled-render-library` feature is on and leaves no provider when it is off. |
| Auxiliary/test sessions in the same app file | `main.rs:2130, 2289, 2423` | unchanged | These are fallback/test constructors, not the product's first window; they keep `Session::default()` and therefore the public/no-binary fallback. |

`main.rs` and the UI crate are both in the imported allowlist, but the window vendor
and several withheld carriers are absent, so **these source edits are not compiled by
the partial desktop workspace and no UI was run.** The startup wiring is proven at the
source and adapter level; the real Session commands are proven by the local integration
harness.

## Applied UI sites

`crates/ui-egui` is imported by explicit production-path inventory (`SOURCES.md`), and
these edits are applied in that source. They were traced against the frozen source
`70e6855475aa55906128f8b7fd022259fbf062a4`; no test, fixture or held carrier was copied.

New document sessions must inherit the **host's current optional source, including its
absence**. Do not hard-code `attach(Session::default())` in a tab path: that would
attach a pack even when the window started without one. Use one Client-boundary helper:

```rust
/// Carry the host's optional source onto a session made for a tab or for adoption.
pub(crate) fn inherit_render_provider(host: &Session, session: Session) -> Session {
    match host.render_provider() {
        Some(provider) => session.with_render_provider(provider.clone()),
        None => session,
    }
}
```

`fresh_session(host)` is `inherit_render_provider(host, Session::default())`. The
helper changes only the source and its parsed cache; the session's design, path,
saved state and undo are untouched.

With the default `bundled-render-library` feature on, the first window has the provider
and every new tab inherits it; with the feature off (or a host constructed without a
provider), the first window has none and every new tab stays on the public fallback.
Scratch copies and `replace_design` already copy/retain the receiver's provider, so the
same on/off state survives open/compute/adoption and closing the last tab.

| Native operation | Frozen site | Applied change |
|---|---|---|
| New design / new tab / prepare open | `documents.rs:612`, `:630`, `:645` (`open_tab(app, Session::default())`) | **Applied**: the fresh argument is `fresh_session(&app.session)`, so the tab mirrors the host's provider when present and its absence when not. No mutable design state is shared. |
| Switch document | `documents.rs:247` (`std::mem::replace(&mut app.session, slot.session)`) | No constructor edit. The whole `Session` (including its optional provider) is swapped into `DocSlot`, so switching back retains the outgoing document's provider/absence; verify the same key after switching back. |
| Close last tab | `documents.rs:682` (`app.session.replace_design(Session::default())`) | `replace_design` retains the receiver's provider, so on/off state is preserved (none stays none). Keep this call; a serialized design never supplies a provider. If a caller could construct the receiver without a source, reapply through the outer `fresh_session`/`attach` boundary, not unconditionally in a close path. |
| Open or compute (fresh/open path) | `file_load.rs:490` (`… else { Session::default() }`) | **Applied**: the `Session::default()` branch is `crate::documents::fresh_session(&app.session)`. Insert/update branches use `app.session.scratch()`, which copies the provider when present and stays absent when not. |
| Import a host-kept design | `documents.rs:590` (`open_tab(app, Session::opened(doc, None))`) | **Applied**: `inherit_render_provider(&app.session, Session::opened(doc, None))` opens the tab. The imported design still opens saved with no path and no undo; the preexisting active tab's path/saved/undo state is unchanged, then the replaced tab closes as before. |
| Open a built-in sample into a nonblank window | `home.rs:535` (`adopt(app, s.scratch())`) | **Applied**: after `copy.mark_saved()`, `adopt(app, inherit_render_provider(&app.session, copy))`. The copy keeps its own saved/path/undo state, the host's on/off source is inherited, and the preexisting tab is not mutated. |
| Staged import (fresh session) | `file_load.rs:620` (`… else { Session::default() }`) | **Applied**: same change as `:490`. |
| Accept/adopt the computed result | `file_load.rs:1071`, `:1091`, `:1094` (`accept_computed` / `adopt`) | No direct constructor edit. The result descends from the scratch/fresh session above; `accept_computed`/`replace_design` retain the receiver's provider/absence and clear only the parse cache. Verify both fresh/open and scratch/insert paths keep the same on/off state after adoption. |

Acceptance for these sites is the checklist in
`../2026-12-03-int-1501-session-render-provider/client-lifecycle.md`: test the same
key at startup, after a new tab, after opening a file, after importing a host design,
after opening a sample into a nonblank window, and after switching back. Test both
feature-on and feature-off hosts. The source is now imported and edited, but the UI
cannot compile until the withheld agent-task/mcp carriers and Engine
`project`/`dfm`/`agent_setup` modules exist. The four-site runtime checklist is
therefore **not run** here.

A scoped Session-level probe against the disposable PR #9 Engine (outside the product
tree) tests the import/sample sequences, on/off inheritance, and preexisting
path/saved/undo retention; it is not `SolveApp`, tab bookkeeping, or GUI runtime
evidence. Static call-site checks verify that the two actual call sites above use the
helper. The UI preflight only shows that no unrelated compile error is reported before
the missing carriers.

## What the integration harness proves (and does not)

- Adapter integration: `intcad-render-provider` implements the Platform trait and is
  backed by the frozen bytes; cheap `has_asset` and exact-key-only `asset` are unit
  tested.
- Real Session commands: the local harness attaches the adapter to a real
  `Session` and exercises `render.library.list`, `preview`, `environment.apply`,
  `surface.bind` and `render.preflight` with the actual 216-asset/2-catalog pack,
  including default fallback, session isolation and refusal.
- Mapped preflight identity: the protocol executor's `admit` asserts every Target
  slot's `TextureMap` role and frozen manifest SHA-256 before stripping the maps for
  the numerical backend; a wrong slot (role mismatch) or wrong surface bytes (SHA
  mismatch) is refused before stripping. The harness also performs an actual
  design save/open round-trip: the opened design carries the setup but not a
  provider, and reattaching at construction restores it.
- Not proven: window creation, tab/document switching, file open/compute, GPU
  rendering, or any GUI. The four UI sites are wired in source but cannot run until the
  missing carriers exist; the harness itself exercises only the adapter and Session
  commands.

## Shipping pin boundary

The adapter needs the Platform revision that introduces `RenderProvider`
(`cc7a454b…`, the local candidate). That revision is unpublished, so the shipping
desktop manifests keep the published `61361013…` pin and the local harness resolves
the candidate through a test-only `[patch]` path override. The default desktop build
therefore stops at the unpublished-API boundary; publishing the Platform revision and
bumping the pin is the next blocker. No fake HTTPS pin and no path `solidcraft-engine`
duplicate is committed.
