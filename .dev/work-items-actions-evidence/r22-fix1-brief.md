# R22 fix round 1/5 — release that survives sign-out; one hold at the desktop door

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-p2t3` only, branch
`feat/work-items-r22`, clean at `2450ebcd`. Safety floor, fence and process as in
`r22-brief.md` (read it and `r22-report.md` first; you are a new implementer taking
over from the one who did the first pass). Logs `r22-fix1-*.log`; append "Fix round 1"
to `r22-report.md`. Do not touch the branch `rehearsal/p2t3-foundation`.
**Cargo target for this round: `CARGO_TARGET_DIR=/home/hyjing/Code/intgral/.dev/work-items-r22-target`**
(a private directory — the shared one let another checkout's `cargo clean` delete this
checkout's test binaries mid-run last time; never run `cargo clean` on any target you
do not own).

## Independent security review at 2450ebcd (Sol) — what stands

Confirmed from code: deny-by-default classification table with a drift test over the
project registry; no project-command aliases; wrappers walked for the window guard and
the MCP hold including bare `script`, depth limit fails closed; chat-turn marking cannot
be set or cleared by request parameters and every production producer sets it; signed
out / starting / restoring fail closed, and the desktop orders action processing →
lifecycle drain → frame logic in code; both queue refusal branches release without
double release; the new hooks are `test-support` only.

## Open findings for this round (verbatim)

- **P2 · Reachable today — dropped billing release.** Sign out after a non-bridge operation is admitted but before its held refusal (e.g. a guarded CAD job requeued at `control_job.rs:638–641`). `lib.rs:1127–1136,1156–1185` clears the desktop billing source before `control.rs:826–837` consumes the admission; no source means no release **and no recovery notice**. An old hold can remain nonterminal. Queue one durable release intent under the original account/operation when authority is absent; never settle under the replacement account. The bridge already journals its own intent (`control.rs:1251–1271,1293–1301`).
- **P2 · Latent — raw control ingress skips both policies.** A direct `engine.execute` request naming `ticket.update` is unmarked, and is even classified as no-credit by the host (`apps/solidcraft/src/control_server.rs:958`; `control.rs:211–218,656`; `execution_guard.rs:225–230`). Today it reaches unknown-command behavior; a generic project dispatcher here could append a ticket event. Keep the hold at desktop ingress and require separate window authority at the project executor, rather than relying on the external MCP client.
- **P3 · Latent — stale custom-port view.** A port that leaves `signed_in=true` with a label while reporting pending/error/recovery or a lifecycle event can pass `tickets.rs:1715–1721`; a future free write could run against that stale identity. Reject transition flags and expose a local revocation signal to the guard; don’t use credit-related `tool_blocked` as an identity test.
- **Quality.** Tests compare raw worktree bytes including `.intcad/`, and refs, porcelain status and HEAD OID; `.git` index/config/journals and symbolic HEAD are not compared (`assistant_ticket_writes_tests.rs:299–385`). Unknown-id and depth cases lack a project snapshot, some write parameters are placeholders. The MCP read test still asserts only the absence of the hold text (`ticket_write_hold.rs:113–124`). The queue hook fabricates approval and leaves synthetic billing installed through the account flip (`assistant_ticket_writes_tests.rs:166,236–266`).

(Two further P2s from the same review are handled as separate tasks, not here: a
signed-out person can still write through the legacy Tickets page handlers; and some
Work Items reads can contact a promisor remote in a partial clone.)

## Rulings

1. **A release is never lost.** When an admitted, unstarted operation is refused or
   cancelled and the authority needed to release it is gone (signed out, account
   switched, billing source cleared), the release is recorded as a durable intent
   bound to the **original** account and operation and settled the way the bridge
   settles its own journaled intents (`control.rs` ≈1251–1301) — never dropped, never
   settled under a different account, exactly once. If the existing journal/settlement
   mechanism can carry it, reuse it; do not build a second one. The person-visible
   recovery notice that mechanism already produces must appear here too. Walk every
   path that can consume an admission without settling it (the two queue branches,
   requeued CAD jobs at `control_job.rs` ≈638, cancel, preview copy, shutdown) and
   table them in the report: path → authority present? → how the release is settled.
   Tests with the **real** billing port behaviour across the account flip (do not
   leave a synthetic billing source installed through sign-out): admitted → sign out →
   refusal: the operation ends terminal, one release intent exists for the original
   account, none under the new account, a retry under the same id does not conflict;
   sign in again as the same and as another account → settled once / not settled
   under the other.
2. **One hold at the desktop's own door.** Any request that reaches the desktop's
   command dispatch (`control.rs` `engine.execute`/`command`, batch, script and the
   wrappers the guard walks) and names a record **write** per the classification table
   is refused there with the existing unsupported refusal — whatever its origin
   (control port, MCP-forwarded, chat turn, unmarked) — unless it carries the window
   authority of the future reviewed route, which does not exist yet (so: always, today).
   This replaces the narrow `ticket.create`/`ticket.draft` hold at `control.rs` ≈2627
   with the table; unknown `ticket.*`/`goal.*`/`work_item.*` ids are writes. The
   sign-in check stays in front for chat turns (so a signed-out Assistant still gets
   `AUTH_REQUIRED`, a signed-in one the unsupported refusal). Also fix the host's
   no-credit classification (`ticket_command` in `control.rs` ≈211 and
   `control_server.rs` ≈958) so that a held write is not treated as a free command.
   Leave a doc comment at the hold stating that a project executor added later must
   require window authority itself and must not rely on callers. Tests: for each
   origin (unmarked control request, MCP-shaped, chat turn signed in / signed out),
   each wrapper shape, a known write, an unknown prefixed id and a read → exact reply,
   and the project byte-identical.
3. Account view (P3): reject when the port reports a pending sign-out, a sign-out
   error/recovery, or an unprocessed lifecycle event, if the guard can read those from
   the existing port/view without restructuring account code; otherwise leave the code
   and state precisely what a custom port could do.
4. Test strength: one snapshot helper used by every case — worktree bytes including
   `.intcad/`, `git for-each-ref`, symbolic HEAD, `git status --porcelain`, and a hash
   of `.git/index`, `.git/config` and the Work Items private directory under `.git`
   (journal, recovery, published, staging); every refused case (including unknown-id
   and depth-limit cases) takes it before and after; real parameters instead of
   placeholders where the command would otherwise fail validation before reaching the
   guard (prove the refusal comes from the guard, not from parameter validation); the
   MCP read test asserts the exact positive outcome of each read, not the absence of a
   string.

## Tests first, checks, handoff

Per ruling: tests-only commit, then RED recorded **on that clean commit** (first line
of every log is the SHA of a clean committed tree; `test -z "$(git status --porcelain)"`
before each recorded run; a compile error or an already-passing test is not RED), then
the fix. Bash; cargo `--manifest-path desktop/Cargo.toml --locked --offline`; one host
suite per cargo invocation. After the fixes: host `assistant_ticket_writes`, `prefs_`,
`tickets_`, `assistant_web::goal_tests`, `assistant_web::work_items_record_tests`,
`assistant_web::work_items_read_tests`; `-p solidcraft-mcp` (all); ui-egui
`--test locale_ids --test web_text_order --test account_entry --test work_items_recovery_guard`;
`-p intcad-project` default; `-p solidcraft-account-native`;
`cargo check -p solidcraft -p solidcraft-cli`; wasm check; attribution; inventory audit
(`stale=0 verbatim_changed=0`); `git diff --check f0d104f6..HEAD`. SOURCES hashes in
their own last commit. Clean committed handoff; return status, commits, one-line test
summary, concerns. If a ruling cannot be met inside this scope, stop that item, report
the exact obstacle, and finish the others.
