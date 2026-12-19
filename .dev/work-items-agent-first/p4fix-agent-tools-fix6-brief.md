# Fix batch 6 (L3) — pin inherited-lane calls to the revision the agent was given; one exact offered list on the packaged lane

ONE small, test-first batch (two items). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.
L3: change as little as possible.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-agent-tools`, branch `fix/work-items-agent-tools`, head `321f353f`
(batch 5: hand-off message hold and binding release; tree must be clean). Rules as in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-agent-tools-brief.md`;
background in `…/p4fix-agent-tools-fix3-brief.md` and `…/p4fix-agent-tools-fix4-brief.md`. **Logs:** first line full SHA,
`--- dirty: 0`, output, **last line exactly `EXIT=<n>`**; RED runs every new test by name; RED on `test:`, GREEN on `fix:`, both
from a clean tree: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-agenttools6-{red,green}-<short sha>.log`.
Never amend a commit a log names.

## Findings (independent L3 review of `a78f37db..d305a72f`)
1. **Inherited lane: the document pin still advances without the agent (P2, false attribution).** The inherited Mastra lane
   (`Execution::Mastra` with an API/Anthropic connection, `agent_chat/mod.rs` ≈1615–1670) gives the agent the **turn-start**
   revision, but every UI poll updates the stamp used for later calls, so a person's edit made while the model is thinking can
   pass both document checks on a later Assistant save and be recorded as the Assistant's work. (An edit after forwarding is
   now refused.) `agent_chat/mastra_backend.rs` ≈1151–1155, 1212–1226, 2325–2333; `agent_chat/mod.rs` ≈3982–3991;
   `agent_chat/host_bridge.rs` ≈277–284; `work_items_session/dispatch.rs` ≈573–581, 672–675.
   **Do:** pin inherited-lane Work Items calls to the revision **actually supplied to the agent** for its current turn (the
   turn-start stamp, or the latest stamp the agent was explicitly given by a tool result, if the lane has that), never a stamp
   refreshed by UI polling. A person's edit after that revision → existing `WORK_CHANGED` plain refusal, nothing written, no
   billing. Mirror what the packaged lane does with its `CadTurn` stamp.
2. **Packaged lane: a second spelling skips the offered list (hardening).** A callback from an unoffered session is rejected
   under the mapped name, but the dotted `work_item.*` name skips that check and is still accepted by the host bridge if the
   turn is otherwise ready and authorized (`agent_chat/acp_client.rs` ≈660–681; `agent_chat/host_bridge.rs` ≈410–442).
   **Do:** on the packaged callback path, accept a Work Items call only if its exact name is in the session's offered list
   (the mapped spelling); refuse every other Work Items spelling plainly with nothing captured or billed. One list, bound to
   the session and the account it was offered under.

3. Trivial (floor, plain text): the **tool progress card** for a Work Items tool still forwards the agent's own title
   (`intcad-app_work_item_*`) (`agent_chat/acp_client.rs` ≈937–950; `agent_chat/web.rs` ≈322–335). Show the same plain
   `approval_title` (EN/ZH) on Work Items progress cards. Generic CAD tools stay as they are (issue #255).

Tests first: (c) a Work Items progress card shows the plain title in EN and ZH. (a) inherited lane: the person edits after the turn starts and before the agent's save is forwarded → refused,
nothing written, no billing; an unedited design → admitted; (b) packaged lane: dotted `work_item.list` callback from an
offered and from an unoffered session → refused, nothing captured/billed; mapped name from the offered session → admitted.

## Floor
External MCP/agents get no Work Items tools; generic record writes stay held; signed out nothing is written; writes only on the
goal's copy; no raw ids in normal text.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:` (at least one, or "none" with
a reason).
