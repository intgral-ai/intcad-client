# Client render-provider lifecycle

Status: **adapter implemented; the imported app's first-window startup is wired;
the withheld UI tab/open/close sites are specified but not applied.** This is not a
desktop, tab or runtime acceptance. Read the evidence in
`../evidence-integration/` and `../evidence/` together with this file.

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
| First window | `apps/solidcraft/src/main.rs:1353` | **applied (source only)** | `SolveApp::new(Session::default(), …)` became `SolveApp::new(startup_session(), …)`; `startup_session()` attaches the Client provider when the default `bundled-render-library` feature is on. |
| Auxiliary/test sessions in the same app file | `main.rs:2130, 2289, 2423` | unchanged | These are fallback/test constructors, not the product's first window; they keep `Session::default()` and therefore the public/no-binary fallback. |

`main.rs` is in the imported allowlist, but it still imports the withheld
`solidcraft_ui_egui` and windowing crates, so **this source edit is not compiled by
the partial desktop workspace.** The startup wiring is proven only at the source and
adapter level; the real Session commands are proven by the local integration harness.

## Withheld UI sites: precise deltas

`crates/ui-egui` is deliberately not imported (`SOURCES.md`), so none of these edits
are applied. They are the exact required changes, traced against the frozen source
`70e6855475aa55906128f8b7fd022259fbf062a4`; they must not be applied by copying the
held carrier.

| Native operation | Frozen site | Required delta |
|---|---|---|
| New design / new tab / prepare open | `documents.rs:612`, `:630`, `:645` (`open_tab(app, Session::default())`) | Replace the fresh argument with `intcad_render_provider::attach(Session::default())` so each new document starts with the host source. Do not share mutable design state. |
| Switch document | `documents.rs:247` (`std::mem::replace(&mut app.session, slot.session)`) | No constructor edit. The whole `Session` (including its provider) is swapped into `DocSlot`, so switching back must retain the outgoing document's provider; verify the same key after switching back. |
| Close last tab | `documents.rs:682` (`app.session.replace_design(Session::default())`) | `replace_design` already retains the receiver's provider, so the receiver keeps the host source. Keep this call, and add a check that a serialized design can never supply a provider. If the receiver's source could be absent, reapply at the outer boundary with `intcad_render_provider::attach(Session::default())`. |
| Open or compute (fresh/open path) | `file_load.rs:490` (`… else { Session::default() }`) | Replace the `Session::default()` branch with `intcad_render_provider::attach(Session::default())`. Insert/update branches use `app.session.scratch()`, which already copies the provider. |
| Staged import (fresh session) | `file_load.rs:620` (`… else { Session::default() }`) | Same replacement as `:490`. |
| Accept/adopt the computed result | `file_load.rs:1071`, `:1091`, `:1094` (`accept_computed` / `adopt`) | No direct constructor edit. The result descends from the scratch/fresh session above; `accept_computed`/`replace_design` retain the receiver's provider and clear only the parse cache. Verify both fresh/open and scratch/insert paths keep the same key after adoption. |

Acceptance for these sites is the checklist in
`../2026-12-03-int-1501-session-render-provider/client-lifecycle.md`: test the same
key at startup, after a new tab, after opening a file, and after switching back. That
requires importing the withheld UI carrier under its own disposition and restoring its
dev dependencies; it is **not run** here.

## What the integration harness proves (and does not)

- Adapter integration: `intcad-render-provider` implements the Platform trait and is
  backed by the frozen bytes; cheap `has_asset` and exact-key-only `asset` are unit
  tested.
- Real Session commands: the local harness attaches the adapter to a real
  `Session` and exercises `render.library.list`, `preview`, `environment.apply`,
  `surface.bind` and `render.preflight` with the actual 216-asset/2-catalog pack,
  including default fallback, session isolation and refusal.
- Not proven: window creation, tab/document switching, file open/compute, GPU
  rendering, or any GUI. Those sites are either withheld (UI) or are not executed.

## Shipping pin boundary

The adapter needs the Platform revision that introduces `RenderProvider`
(`cc7a454b…`, the local candidate). That revision is unpublished, so the shipping
desktop manifests keep the published `61361013…` pin and the local harness resolves
the candidate through a test-only `[patch]` path override. The default desktop build
therefore stops at the unpublished-API boundary; publishing the Platform revision and
bumping the pin is the next blocker. No fake HTTPS pin and no path `solidcraft-engine`
duplicate is committed.
