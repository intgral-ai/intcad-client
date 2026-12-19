### Task 1: Actor and attribution

**Files:** Create `desktop/crates/project/src/work_items/actor.rs`; modify `work_items/mod.rs`; tests in `actor.rs`.

**Interfaces — Produces:**
```rust
pub enum ActorKind { Human, Agent }
pub struct Actor { pub kind: ActorKind, pub account: String, pub agent: Option<String> }
impl Actor {
    pub fn human(account: &str) -> Result<Self, &'static str>;          // "sign in to record Work Items"
    pub fn agent(account: &str, agent: &str) -> Result<Self, &'static str>;
    pub fn is_agent(&self) -> bool;
    pub fn label(&self) -> String;                // "acct" or "agent <name> for acct"
    pub fn trailers(&self) -> String;             // see below, always ends with '\n'
    pub fn provenance(&self) -> &'static str;     // "human_reported_unverified" | "agent_reported_unverified"
}
pub fn actor_of_commit(message: &str) -> Option<Actor>;   // parses the trailers back
```
Trailers: human → `Work-Items-Actor: <account>\n`; agent → `Work-Items-Actor: <account>\nWork-Items-Agent: <agent>\n`. `account` and `agent`: non-empty, one line, no control characters, ≤ 200 bytes; `agent` additionally may not contain `:`.

- [ ] Step 1 — failing tests: `human_and_agent_trailers_round_trip` (both kinds through `trailers()` → `actor_of_commit`), `an_agent_needs_an_account` (`Actor::agent("", "x")` is `Err`), `control_characters_are_refused` (`"a\nWork-Items-Agent: b"` as account is `Err`), `a_message_without_trailers_has_no_actor`.
- [ ] Step 2 — run `cargo test -p intcad-project --lib work_items::actor`; expect compile failure/FAIL; commit the tests alone; save red log.
- [ ] Step 3 — implement.
- [ ] Step 4 — same command passes; `cargo clippy -p intcad-project --tests -- -D warnings` clean; save green log.
- [ ] Step 5 — commit "Record who acted on a Work Item: a person or an agent".

