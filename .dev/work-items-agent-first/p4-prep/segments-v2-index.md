# Plan 4 v2 segment index — run order, dependencies, parallelism and Assistant turns

For the next rehearsal package built from `develop` `<SOURCE_SHA>`. Every segment is one brief for both platforms, uses
the `<SOURCE_SHA>` / `<EXE_SHA>` / `<HARNESS_SOURCE>` placeholders, and writes to
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/<SOURCE_SHA>/<platform>/<name>.md`. Tasks stay
`p4-lnx-eng` / `p4-win-eng`; Linux and Windows never share a VM or a screenshot path.

## Segments

| # | Brief | What it covers | Evidence | Sessions | Assistant turns |
|---|-------|----------------|----------|----------|-----------------|
| 0 | `segment-r2v2.md` (already written) | A01 through the Assistant + #145 case 10 at delivery; creates `/home/intcad/R2v2 Block` / `C:\Users\intcad\R2v2-Block` | `r2v2-a01.md` | 1 | 12–20 |
| 1 | `segment-r3v2.md` | #145 case 11 (undo + restore one file) and #172; creates `R3-Other` | `r3v2.md` | 1 | 0–1 |
| 2 | `segment-a02a03.md` | A02 (miss, refusals, person waiver, changed tree, moved target) and A03 (four blockers) | `a02a03.md` | 2 | A02 6–10; A03 5–9 |
| 3 | `segment-a04a05.md` | A04 (extract, confirm only size, stale reply) and A05 (policy refusals) | `a04a05.md` | 2 | A04 4–6; A05 5–7 |
| 4 | `segment-a06.md` | A06a Assistant save; A06b armed record failure; A06c NOT_RUN; A06d controller force-close | `a06.md` | 1 | 2–4 |
| 5 | `segment-signout.md` | A07 + condition 2 / #244 recheck in one signed-out round | `signout.md` | 1 | 2–3 |

Per platform: 8 sessions, **24–40** Assistant turns after R2 v2 (36–60 including it). Both platforms: **72–120** turns.
These are the runner's messages, not the Assistant's tool calls. If a segment reaches its high estimate, stop and report;
do not keep retrying.

## Run order and dependencies (per platform)

1. **R2 v2 (A01)** — must reach delivery. No R2 delivery means R3 v2 is `BLOCKED`; do not deliver for it.
2. **R3 v2** — needs R2 v2's delivered project and its `r2v2-a01.md` (refs, design, hashes). Creates `R3-Other` for the
   later project switch.
3. **A02** — fresh `A02-Envelope` project; needs the Assistant with Work Items actions.
4. **A03** — fresh `A03-*` projects; needs the Assistant for (a) and, if not prepared, (c)/(d).
5. **A04** — fresh `A04-Brief` project; needs the controller's `brief.md` and the Assistant's pending proposals.
6. **A05** — fresh `A05-Policy` project; needs the Assistant; the probes only if the dispatch authorizes them.
7. **A06** — `A06-AssistantSave`, controller-armed `A06-RecordFault`, controller-run `A06-Worker`; needs the controller
   for the arm and the force-close.
8. **Sign-out** — needs `A04-Brief` (Project P) and `R3-Other` (Project Q), a live Assistant connection, and the
   controller to sign out; the controller/owner signs in afterwards. **Always last per platform.**

A04's project is the sign-out Project P, so A04 must precede the sign-out; R3 must precede it for Project Q. On a single
platform all seven signed-in segments are sequential (one app, one account, one Assistant). A06's fault project can be
armed while the runner is in an earlier segment, but must not be opened before A06.

## Parallelism

- **Both platforms at once** for every segment: `p4-lnx-eng` and `p4-win-eng` are separate VMs and separate runners.
- **Within one platform:** one segment at a time. Do not run A02 and A03 (or A04 and A05) concurrently on the same VM or
  share the default `accept` task.
- The controller's two sign-outs and the owner's two sign-ins may happen at the same sitting, but each VM is signed out
  and checked separately.
- A06b and A06d are controller-coupled; do not overlap them with A06a on the same VM.

## Gate before spending turns

After R2 v2, check its evidence: the Assistant used the Work Items actions (tickets, its own copy, app checks), did not
edit the open delivery design, and delivered through the acceptance page. If it did not, stop the Assistant-dependent
segments (`A02`–`A05`, `A06a`, the A07 queued approval) as `BLOCKED` with the observed text, and run only what stands
without dispatch: `R3v2` (if delivered), `A06b`/`A06d` (person save + controller fault), the sign-out panel read-only
checks and the condition 2 refusal (without the queued approval). This is the designed stop, not a setup failure.

## Controller-prepared items (cannot be made by the runner through the app on an installed package)

| Item | Why | Where the brief says it |
|------|-----|-------------------------|
| A04 `brief.md` | the app has no text-document authoring; a plain project file with the two sentences is added before handoff | `segment-a04a05.md` Session 1, step 1 |
| A06b `.git/index.lock` marker + one hidden release watcher | a file and a guest process, allowed only by `fault-5.md` §2–§3; armed in the disposable fixture, releases by itself | `segment-a06.md` fixture and step 2 |
| A06d force-close at the recording journal | a process kill the runner's read-only `ssh` cannot do; the controller watches and acts, the runner reopens and checks | `segment-a06.md` step 4 |
| Sign-out and sign-in | owner-only device sign-in; the runner must not open the account menu | `segment-signout.md` pre-phase and end |
| Assistant model connection ("Using CommandCode") | controller sets it; nobody opens or changes it during a run | every brief's Target |
| R3 Windows large design for Inspect | optional: the controller may build it in the app before handoff if the runner should not spend the time | `segment-r3v2.md` §2.6 |
| A03 (c)/(d) waiting decision / unintegrated ticket | optional prepared state, app-made with the Assistant before handoff (fixtures §6 allows it, no seeded commands); the runner checks the blocker | `segment-a02a03.md` Session 2 |
| A02 decision with two reviewed alternatives | optional: if the live flow cannot produce the two frozen options, the controller prepares them with the app/Assistant; the live close/deliver refusals stay in the run | `segment-a02a03.md` Session 1 |

Everything else is made in the app with the project's own design: File › New (empty design) → one Box → set its size in
the app → New Project (the app saves the active design as the project's design) → version history. No Save As, no
hand-made Git repo, no Git command inside a project before its first in-app write.

## Stop and evidence rules (all segments)

- PASS / FAIL / BLOCKED / NOT_RUN per step; quote visible text; flag any Git term, record id, absolute path or raw error
  in normal text (condition 2 / #244 makes that a pass/fail criterion).
- An unseen path is not a pass; a seeded or controller-prepared state is labelled and does not prove the Assistant made
  it in the run.
- Never rebuild, redeploy, run `accept`, or touch another task/VM; only the controller performs the sign-out, the arm and
  the force-close.

## Open questions for the controller

1. Does the next package include the packaged-Assistant Work Items tools (`fix/work-items-agent-tools`)? If not, the gate
   above applies to both platforms.
2. How is `brief.md` added to A04 without a hand-made Git commit, and does an untracked source file satisfy “source
   shown”? If not, A04 is `BLOCKED`.
3. Are A05's probe asks authorized as the case itself (the floor otherwise forbids asking to weaken/choose)? If not,
   A05's agent probes are `NOT_RUN`.
4. Are A03 (c)/(d) and A02's decision/alternatives prepared by the controller or made live by the runner?
5. Windows #172: what counts as the “large” design, and who makes it?

## Controller answers to the open questions
See `controller-rulings.md` ruling 18. In short: the package has the Work Items tools; A04 `brief.md` is
controller-prepared; A05 probes are authorized in A05 only; A02/A03 states are live first; the Windows large design is
the biggest Start-page sample, or a 50-box pattern made in the app.
