# Plan 4 — Windows segment 3

Candidate `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`; source `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, clean. Windows 11 VM `intcad-win-intcad-client-work-items-t2fix-4e60146697e6-p4-wi`, task `p4-win-eng`. Installed MSI; app SHA-256 `fe7dbc6df39c2f17702c9f9bb6be0ff3365335bad65db45403921267ee32056b`. Screenshots below are in:

`/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-t2fix-4e60146697e6-p4-wi/20261214T113925Z-193435/screenshots/`

## 1. Assistant connection smoke — FAIL (connection PASS, answer FAIL)

- Checked the signed-in account A chip in `s3-start.png`; account menu was not opened. The Assistant initially showed “No agent found” (`s3-assistant.png`), then “OpenCode Starting…” (`s3-picker.png`), then “OpenCode Ready.” The picker explicitly listed OpenCode as “Signed in” (`s3-agent-list.png`). The chat started executing the question without a sign-in gate (`s3-smoke-running.png`).
- Before asking, Inspect → Properties on the box body showed **42,000.00 mm³**, bounding box **40.00 × 30.00 × 35.00 mm** (`s3-measure.png`).
- One question was sent in Chat mode. No volume was returned. Approved `ui.screenshot` and `ui.render` once each through their cards. The chat showed `Not allowed for the agent: 'ticket.list' is not a command` and refused access to crash reports (`s3-smoke-after-read-approval.png`, `s3-smoke-render-result.png`). Stopped the turn when it moved on to host-side shell/config probing without a volume answer; chat showed `(cancelled)` and returned to Ready (`s3-smoke-complete.png`, `s3-smoke-stopped.png`). No design writes were requested or approved during smoke.

## 2. A01 — BLOCKED (controller: external-agent route under investigation)

- **PASS — fixture setup.** Created one Box primitive in the app, saved `C:\Users\intcad\Documents\Box\Box.sc`, and started version history under the operator's project identity (`s3-box-created.png`, `s3-box-version2.png`, `s3-baseline.png`). The app's save notice names `Box.sc`. Baseline commit/tip, tree, and on-disk design SHA-256 are in `fixtures.tsv`; they were read after the first app write. The older `C:\Users\intcad\Box` was left alone. An initial New Project action while the sample was open also saved a separate `C:\Users\intcad\P4-A01\P4-A01.sc`; that project was closed and wasn't used for acceptance.
- Before the controller stop, I sent the goal request once in a fresh chat (`s3-a01-prompt-ready.png`). The chat reported `Not allowed for the agent: 'ticket.list' is not a command`, and I stopped that turn after it moved on to shell probing. No goal appeared in Work Items (`s3-a01-outcome.png`, `s3-a01-waiting.png`, `s3-a01-stopped.png`, `s3-a01-no-goals.png`).
- Also before the stop, I used Work Items → New goal → Hand to the assistant once, with Box selected and both requirements entered in the app form (`s3-a01-goal-form.png`). The app named Box on the resulting goal card and said “Work Item definition recorded locally.” It also said “The Assistant already has a conversation in progress; start a new conversation there to continue with this goal.” The card showed **0/2 requirements met · 0/0 tasks included**. No Assistant actor label was observed (`s3-a01-handoff-result.png`, `s3-final-state.png`). No further Assistant turns or retries after the controller instruction.

| Local definition record | Commit | Tree |
| --- | --- | --- |
| G01: Resize this block to meet both requirements. | `252eaf5681e8e48c09b35a2b62723b206f35c628` | `8ed77c510f22060bf252c9eae6861d7f5712ef2e` |
| R01: Volume at most 20,000 cubic millimeters | `5805d10519357a5e41dda6c61dad8fca17daafbc` | `d6c0509b02646f4535744e228416f545209eb8f7` |
| R02: Fits in 20 x 30 x 35 mm | `2a120796b6f7022ab7a2d87ceeb8a774344e0633` | `0037b21684d3898b05ace8cbfa65d6ce33e17b86` |

**NOT_RUN:** Assistant requirement confirmation, ticket → own copy → edit → save → integrate, acceptance measurements and delivery, and #145 case 10 (dirty target refusal, edit preservation, undo, automatic reload, result notice, and delivered-byte match). No delivery was attempted. Guest SSH verified that the on-disk Box SHA-256 and `main` tip/tree still matched `fixtures.tsv`. The app was left signed in with `C:\Users\intcad\Documents\Box\Box.sc` open and no unsaved indicator (`s3-final-state.png`).
