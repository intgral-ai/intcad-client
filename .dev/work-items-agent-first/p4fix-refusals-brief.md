# Fix batch — the built-in Assistant explains refusals plainly and points to "New goal" (P2)

You implement ONE small, test-first fix. No earlier context. Do only this, then return. No subagents, no push,
no CI, no GUI/e2e, no other checkouts.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-assistant-refusals`, branch
`fix/work-items-assistant-plain-refusals`, based on `develop` `8b59a2695d53f7d8bd0f69e6a5eda594b3ce74a9` (clean).
Read the repo's `AGENTS.md` (root and `desktop/`). Rust tests from `desktop/` with
`direnv exec . build-env cargo test -p <package> <filter>` (no `CARGO_TARGET_DIR`, no native `--target`); Node
tests with the repo's existing runner for `desktop/packages/mastra-runtime` (find how its tests run — e.g.
`node --test` files next to the agent sources — and use that). Update `desktop/SOURCES.tsv` and
`desktop/packaging/mastra/agent-source-intake.tsv` hashes for any listed file you change (find the rule for
each in the repo docs: `desktop/packaging/mastra/AGENT-SOURCE-INTAKE.md`, `desktop/SOURCES.md`). Run
`python3 -B tests/test_product_attribution.py` at the worktree root before returning (must pass). Never hand-edit
any `dist/`.

## What happened (real window, 2026-12-15, installed 0.1.4 rehearsal package from develop `9d647860`, Linux)
The built-in Assistant (Mastra, connected to a model) was asked in chat, with the Intcad account signed out and
**no goal handed over from the Tickets panel**: "Create a goal for this design: volume at most 20,000 cubic
millimeters". It called `measure` ×3, `ticket_save`, `ticket_list`, `inspect_design`; all were refused. Its
reply to the person was:

> I couldn't create the goal — the ticket service refused the write in this session:
> - `ticket_save`: "This execution path does not support guarded requests" (retry: never)
> - `measure` / `inspect_design`: "no host billing authority is installed for this charged MCP tool" (retried, same each time)
> So nothing was created, and I also can't read the current volume …
> Once the app's ticket/measure access works again, say the word and I'll create it …

Nothing was written (the floor held). But: (1) tool names and raw error text appear in normal UI text; (2)
"once access works again" is false — the generic ticket tools are held by design (owner decision S1, #194) and
the measure refusal means "sign in to Intcad"; (3) it never names the real way: in Work Items the **person**
starts a goal in **Tickets › New goal** and presses **Hand to the assistant**; only then does the Assistant get the
Work Items tools for that goal. The same dead end is reachable while signed in (the generic ticket tools are held
for everyone).

**Floor:** no tool names, codes, ids, paths or raw errors in normal UI text; no false statements; the
Assistant never weakens requirements or chooses for the person. **Do not change what the Assistant may do**
(no new tools, no un-holding, no goal creation from free chat) — that is a product decision for the owner.

## Do
The built-in agent's own instructions are `desktop/packages/mastra-runtime/agent-skills/intcad-context/SKILL.md`
(it has nothing on Work Items or on refusals). Look also at `desktop/packages/mastra-runtime/agent/`
(`problems.mjs`, `cad.mjs`, `agent.mjs`, `skills.mjs`) for where tool failures and the agent's standing
instructions are formed; prefer the smallest place that reliably reaches the model.
1. **Test first** (`test:` commit): a test that fails today and requires that the built-in agent's standing
   instructions (whatever the agent actually loads — check `skills.mjs`/`agent.mjs`) tell it to:
   (a) explain a refused tool in plain words — what could not be done and what the person can do — and never
   quote tool names, error codes or error text to the person;
   (b) say that the person starts Work Items goals in Tickets › New goal → Hand to the assistant, and point to
   that when asked to create or track a goal in chat while no goal has been handed over;
   (c) when a refusal means the Intcad account is needed (signed out), ask the person to sign in to Intcad;
   (d) never promise that access "will work again" unless the refusal says it is temporary.
   Record RED in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-refusals-red-<short sha>.log`
   (first line full SHA, last line `EXIT=<n>`).
2. **Fix** (`fix:` commit): add that guidance in plain, short English, in the style of the existing skill (it is
   written to the model). If tool failures are turned into text for the model in `problems.mjs` or similar, you
   may add a short plain hint for the two refusals above ("Goals start in Tickets › New goal → Hand to the
   assistant; these ticket tools do not save" / "Sign in to Intcad to use this") **only if** that keeps the
   original code available to the model and changes no Rust/host behaviour.
3. GREEN on the committed SHA from a clean tree → `…/evidence/p4fix-refusals-green-<short sha>.log`. Never amend a
   commit a log names.

## Return (≤ 12 lines)
Commits; RED/GREEN lines with log paths; the exact text you added; which file the agent loads it from (and the
evidence that it is loaded); intake/SOURCES rows updated; `Simpler alternatives:` — include whether removing the
held generic ticket tools from the built-in agent's tool list would be simpler and what it would change (do not
implement it).
