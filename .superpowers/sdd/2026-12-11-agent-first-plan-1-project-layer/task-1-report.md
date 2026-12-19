# Task 1 report: Actor and attribution

**Status:** DONE

**Worktree:** `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
**Branch:** `feat/work-items-agent-first`, based on `db460fd`

## Commits

| Commit | Subject |
|---|---|
| `e01baba` | Test who acted on a Work Item: a person or an agent |
| `c385c0f` | Record who acted on a Work Item: a person or an agent |

The RED commit contains only `work_items/actor.rs` (tests) and `pub mod actor;` in
`work_items/mod.rs`. The fix commit adds the implementation and the root re-export.

## What was implemented

New `desktop/crates/project/src/work_items/actor.rs`:

- `ActorKind { Human, Agent }` and `Actor { kind, account, agent }`, both deriving
  `Clone`, `Debug`, `PartialEq`, `Eq` (`ActorKind` also `Copy`).
- `Actor::human(account)` and `Actor::agent(account, agent)`, returning
  `Result<Self, &'static str>` exactly as specified.
  - Empty account: `"sign in to record Work Items"` (verbatim from the brief).
  - Non-empty accounts and agent names must be 1–200 bytes on one line with no control
    characters; an agent name may not contain `:`.
  - Malformed values use lowercase English fragments with no trailing period:
    `"the account name must be 1–200 bytes on one line, with no control characters"`,
    `"the agent name must be 1–200 bytes on one line, with no control characters or colons"`.
- `is_agent`, `label` (`"acct"` / `"agent <name> for acct"`), `provenance`
  (`"human_reported_unverified"` / `"agent_reported_unverified"`).
- `trailers()` keeps the existing `Work-Items-Actor:` spelling and writes exactly:
  - human: `Work-Items-Actor: <account>\n`
  - agent: `Work-Items-Actor: <account>\nWork-Items-Agent: <agent>\n`
- `actor_of_commit(message)` reads the final non-empty trailer paragraph (Git trailer
  convention) and rebuilds the actor through the constructors, so malformed or incomplete
  trailers yield `None`; an agent trailer without an actor yields `None`.

`work_items/mod.rs` gains `pub mod actor;` and
`pub use actor::{Actor, ActorKind, actor_of_commit};`.

No existing file or trailer spelling changed; `panel_definition.rs` is untouched.

## Tests

Five tests in `actor.rs`, all asserting behavior:

- `human_and_agent_trailers_round_trip` — both kinds through `trailers()` →
  `actor_of_commit`, including a message with a body; exact trailer text, label and
  provenance.
- `an_agent_needs_an_account` — `Actor::agent("", "x")` and `Actor::human("")` are
  `Err("sign in to record Work Items")`.
- `control_characters_are_refused` — the brief's injection string
  `"a\nWork-Items-Agent: b"` as account, plus tab/newline in both fields.
- `a_message_without_trailers_has_no_actor` — plain message, empty message, and an agent
  trailer without an actor are all `None`.
- `names_are_bounded_and_an_agent_name_has_no_colon` — 200 bytes accepted, 201 refused,
  empty agent refused, `:` in the agent name refused.

### Results

```
$ CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4 \
  cargo test --manifest-path desktop/Cargo.toml -p intcad-project --lib work_items::actor \
  --locked --offline
running 5 tests
test work_items::actor::tests::an_agent_needs_an_account ... ok
test work_items::actor::tests::control_characters_are_refused ... ok
test work_items::actor::tests::a_message_without_trailers_has_no_actor ... ok
test work_items::actor::tests::names_are_bounded_and_an_agent_name_has_no_colon ... ok
test work_items::actor::tests::human_and_agent_trailers_round_trip ... ok
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 252 filtered out; finished in 0.00s
EXIT: 0
```

Full crate lib tests before the fix commit:
`235 passed; 0 failed; 22 ignored; 0 measured; 0 filtered out; finished in 3.35s`
(exit 0).

```
$ CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4 \
  cargo clippy --manifest-path desktop/Cargo.toml -p intcad-project --tests \
  --locked --offline -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 3.66s
EXIT: 0
```

## TDD evidence

- RED: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t1-red.log`
  - first line `e01baba6d608195a5dceea9a0e7dda3c348a9142`
  - command: same focused `cargo test` as above on the tests-only commit
  - result: `error: could not compile intcad-project (lib test) due to 23 previous
    errors`, `EXIT: 101` (missing `Actor`, `ActorKind`, `actor_of_commit`).
- GREEN: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p1-t1-green.log`
  - first line `c385c0f3e31717f59a8d520caa98113f05001ecd`
  - focused test: 5 passed, `EXIT: 0`
  - clippy `--tests -- -D warnings`: `EXIT: 0`.

## Files changed

- `desktop/crates/project/src/work_items/actor.rs` — new module (implementation + tests).
- `desktop/crates/project/src/work_items/mod.rs` — module declaration and re-export.

No files outside the crate were modified; no push, GUI or VM work.

## Self-review

- Every interface name, signature, trailer spelling/order, label, provenance and the
  sign-in refusal match the brief verbatim.
- Validation covers non-empty, one line (control characters, including `\n`/`\t`),
  ≤ 200 bytes, and the agent-only `:` rule; the agent and human paths share the sign-in
  refusal for an empty account.
- Tests assert observable behavior (exact strings, round trips, refusals), not
  implementation details.
- No overbuilding: no serde/event wiring, no unrelated refactors, no changes to existing
  callers.
- Green test output is warning-free; clippy with `-D warnings` is clean.
- Repo has no rustfmt config or fmt CI and surrounding modules use compact one-liners;
  the file follows that style, so default `rustfmt --check` would reflow a few lines.

## Concerns

- The brief pins only the sign-in refusal text; the two malformed-name refusal fragments
  are new, deliberately lowercase and period-free. Downstream tasks can surface them as
  they are.
- `actor_of_commit` follows Git trailer convention and reads the final trailer paragraph.
  All current writers place attribution last; a future writer that appends a separate
  trailer paragraph after the actor must keep the actor in the final block or extend the
  parser.
