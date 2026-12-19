# R23 — signed out, the Tickets panel is read-only (legacy handlers included)

Pre-merge task for PR #145. You work ONLY in
`/home/hyjing/Code/intgral/intcad-client-wi-p2t3`, branch `feat/work-items-r23`, clean at
`d881b123` (`<base>`): a local integration of the #145 branch that already contains the
Assistant sign-in guard and the runner-level record-write hold (your own R22 work), the
page's working "Sign in" action (title-bar account entry; `workItemsAccountEntry`), the
result notice, the root-identity work and the "plain language" changes. Private Cargo
target `/home/hyjing/Code/intgral/.dev/work-items-r22-target`.

Two tests fail on `<base>` for reasons that belong to another task running in a
different checkout — do not fix them here, and do not count them as yours:
`assistant_web::work_items_record_tests::record_status_controls_match_the_route_that_can_succeed`
and `crates/project/tests/page_error_summary.rs::every_of_mapping_is_driven_over_every_source_variant`
(plus the three long-known host failures `nav_bridge…`, `msaa_tests…`, `viewport_tests…`).
That other task is also editing `tickets.rs`, `save_job.rs`, `situation.rs`,
`ErrorNotice.tsx`, `WorkItemsNotice.tsx`, `WorkItemsView.tsx` and the pending locale
overlays right now, and your commits will be cherry-picked next to its: keep your edits
in those files small and local, put new strings in a NEW overlay file
(`desktop/assets/locales/pending/work-items-signed-out.json`), keep the regenerated
bundle in its own commit and `SOURCES.tsv` hashes in their own last commit. Local commits only; no other checkouts,
subagents, push, merge, CI, GUI, `intcad-e2e`, fixture edits.

## Why

The Tickets entry is now shown by default on every install. The owner's rule for that:
**signed out, the panel is read-only and the project's files do not change.** The new
Work Items handlers follow it (`save_job::panel_write_allowed`, the comparison/goal
account checks). The security review found that the **legacy** Tickets handlers do not:
in a project without a Work Items snapshot the page's `ticket_*` messages go to `act()`
(`desktop/crates/ui-egui/src/tickets.rs`, the dispatch arm
`_ if kind.starts_with("ticket_") => act(...)`), and there
`ticket_comment`, `ticket_confirm/decline/start/work_myself/done/set_state`,
`ticket_delete/purge/void/restore`, `goal_void/restore`, `ticket_edit/waits/assign_parts`,
`ticket_attach/comment_attach` and friends write through the legacy store
(`desktop/crates/project/src/project/tickets.rs`), which appends events for
`Actor::Person` without requiring an account. Only creation has a sign-in check
(`may_make`). Verified by reading: a signed-out person can comment on an existing
ticket and the event lands on disk. In addition, `ticket_work_items_setup` /
`ticket_work_items_identity` open native forms from the page that can start version
history or save a name and email signed out, and compare/third-result cancel clean
their own scratch without an account check.

## Required behaviour

1. **One gate at the page-message door.** Every message the Tickets page can send is
   classified in one table as *read/navigation* or *write*, deny by default (an
   unlisted `ticket_*`/`goal_*` message is a write). A write message from a window
   where nobody is signed in is refused before any handler runs, with a typed refusal
   the page shows as "Sign in to make changes" — and the project is byte-identical
   afterwards. The table is the single source for this gate; the existing per-handler
   checks stay as a second line. A drift test fails when a handler arm exists that the
   table does not classify (enumerate the arms the same way the dispatch does; if that
   cannot be done mechanically, a test that sends every `kind` string found in the
   page sources and in `tickets.rs` and asserts each is classified).
   Classify by what the handler can do to the project or the person's files, not by
   its name: opening a native form that can write after its own confirmation
   (`ticket_work_items_setup`, `ticket_work_items_identity`) is a write for this
   purpose; cancelling one's own scratch comparison/third-result is not (state why in
   the table); deferred attachments are checked again at the moment they are written.
   Messages that only start a chat with the Assistant (`goal round/run_all/ask_draft`)
   are not project writes by themselves — the Assistant's own writes are refused by
   the existing guard — but say in the report what a signed-out person gets when they
   press them.
2. **The legacy store agrees.** `project/tickets.rs` mutators called for a person
   require a signed-in person the same way creation does (`may_make`'s rule), so that
   no caller can append a person's event without an account. Keep reads, the CLI's
   explicit `Host { enabled: true, .. }` paths and existing tests working — where a
   test wrote as an anonymous person, give it a signed-in fixture instead of weakening
   the rule; list every such test.
3. **The page does not offer what the host will refuse.** Signed out, the legacy views
   and the Work Items views show their content and no enabled write control; one clear
   line says changes need sign-in and offers the Sign in action that already works
   (title-bar account entry; when no account entry exists, the existing "Signing in is
   not available…" text). Use the page state the host already sends for sign-in
   (`workItemsCanComment` and its legacy counterpart — add one host-computed boolean
   for the legacy views if none exists; do not let the page infer it). Prefer one
   shared read-only flag consumed by the existing controls over per-control logic. New
   EN/ZH wording = new keys in a pending `work-items-*.json` overlay; regenerate the
   bundle with the repo tool; never hand-edit `dist/`.
4. Signing in makes the controls available without reopening the panel; signing out
   while a draft comment is typed keeps the typed text and disables sending.
5. Nothing else changes: signed-in behaviour of every handler, the Assistant guard,
   the MCP hold, the desktop command-door hold, recovery admission, holds, notices.

## Tests first (tests-only commit, RED recorded on that clean commit)

Host tests through the real page messages, on two real fixtures — a **legacy** project
(legacy tickets and a goal, no Work Items snapshot) and a Work Items project: for every
write message in the table, signed out → the typed refusal, the page state carries the
sign-in line, and the project is byte-identical (worktree bytes including `.intcad/`,
`git for-each-ref`, symbolic HEAD, `git status --porcelain`, hashes of `.git/index`,
`.git/config` and the Work Items private directory; reuse the snapshot helper from
`assistant_ticket_writes_tests.rs` if it is there); signed in → the same message is
accepted as before. Reads signed out succeed. The drift test. Legacy-store unit tests
for each mutator without an account. Sign-in/sign-out transitions (rule 4). Page-level:
the bundle's signed-out state renders no enabled write control in the legacy ticket
detail, the legacy list, and the Work Items list/detail (use the existing browser
wrapper read-only; if a fixture assertion must change, work on a private copy via
`WI_BROWSER_FIXTURES` and hand over a patch — do not edit the shared fixtures).
State RED vs coverage for each.

## Checks and handoff

Private Cargo target as above, one host suite per cargo invocation, every recorded log
headed by the SHA of a clean committed tree (`r23-*.log`), never `cargo clean`. Run: host
`tickets_`, `prefs_`, `assistant_ticket_writes`, `assistant_web::goal_tests`,
`assistant_web::work_items_record_tests`, `assistant_web::work_items_read_tests`,
`contribution_`, `requirement_`, `record_`; `-p intcad-project` default and
`--features test-support` (all legacy ticket-store tests); `-p solidcraft-mcp`;
`-p solidcraft-cli` tests if any touch tickets; ui-egui `--test locale_ids --test
web_text_order --test notice_words`; clippy `-p intcad-project --tests -- -D warnings`;
`cargo check -p solidcraft -p solidcraft-cli`; wasm check; bundle `--check`; browser
wrapper; attribution; inventory audit (`stale=0 verbatim_changed=0`);
`git diff --check <base>..HEAD`. Report `r23-report.md` in the evidence folder: the
classification table (message → read/write → why → gate → test), legacy mutators and
their new requirement, tests changed to a signed-in fixture, EN/ZH strings, page states
before/after, RED vs coverage, gaps (no Windows run, no real window). Commit in
milestones (tests-only; host gate; store; page + locale; bundle; inventory). Clean
committed handoff. Return only: status, commits, one-line test summary, concerns.
