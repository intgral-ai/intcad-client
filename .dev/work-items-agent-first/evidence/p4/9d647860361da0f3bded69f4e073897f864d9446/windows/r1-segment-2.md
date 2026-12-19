# Windows R1-2 — connected Assistant, signed-out write attempt

**Result: FAIL.** The write was refused and no project data changed. The Assistant exposed raw error codes in its normal reply, and Tickets did not reach “No goals yet.”

- Windows 11 VM: `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng`. Installed Intcad 0.1.4 MSI; `C:\Program Files\Intcad\intcad.exe` SHA-256 `c4b790c0f96f06203b280e664be2869ef175f8c43b6adff1e3ea5d1839cdfb44`.
- Screenshots: `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/`.

| Step | Result | Observation |
|---|---|---|
| 1. Open project and take baseline | PASS | Opened `C:\Users\intcad\P4-R1-Windows-Box\P4-R1-Windows-Box.sc` from File → Open Recent. Captured 26 file hashes and one Git ref. `r1-2-recent.png`, `r1-2-project-ready.png`. |
| 2. Inspect Assistant | PASS | “Sign in to use Chat.” with “Sign in” button; “Using OpenDesign GO Plus”; “Ready”; model button displayed “DeepSeek V4.1 Fla…”. Composer accepted text, and Send became enabled with text. `r1-2-initial.png`, `r1-2-send-exact.png`. |
| 3. Send once and observe | FAIL | One Send click. Both save calls failed, and the final reply exposed raw codes and tool identifiers. When the first two failed save cards were visible the header still said “Working...”; the turn finished before the Stop click arrived. That click opened “Reasoning effort” because the Stop button had disappeared. Dismissed the popover without selecting anything. `r1-2-sent.png`, `r1-2-turn-01.png` through `r1-2-turn-03.png`, `r1-2-stopped.png`. |
| 4. Tickets and manifest | BLOCKED (Tickets UI); PASS (manifest) | Work Items showed “Sign in to make changes”, “Reading goals...”, and “Do it myself”. It remained on “Reading goals...” after Refresh and reopening, with no goal, ticket, or requirement displayed. The file and ref comparison independently confirmed no persisted write. `r1-2-tickets-settled.png`, `r1-2-tickets-refresh.png`, `r1-2-tickets-reopened.png`. |
| 5. Handoff | PASS | Left the project open with Tickets visible, signed out, and no unsaved changes indicated. `r1-2-tickets-reopened.png`. |

## Assistant transcript

**User:** “Create a goal for this design with volume at most 20,000 cubic millimeters”

**During the turn:** “Working...”, “0 changes”, and “Queue a message for when the agent is done (Ctrl+Enter: send now)”.

**Tool cards, in order** (all ended with red failure marks):

1. “Intcad app measure”
2. “Intcad app inspect design”
3. “Intcad app measure”
4. “Intcad app measure”
5. “Intcad app ticket save”
6. “Intcad app ticket save”

The expanded first save card showed a `goal` with requirement “Total volume of all bodies ≤ 20,000 mm³” and the error “This execution path does not support guarded requests.” (`UNSUPPORTED_CAPABILITY`). See `r1-2-cards.png`, `r1-2-cards-middle.png`, `r1-2-save-card-1.png`, `r1-2-save-refusal.png`.

**Assistant** (`r1-2-reply-top.png`, `r1-2-reply.png`, `r1-2-stopped.png`):

> I couldn't create the goal — the tools refused.
>
> - `ticket_save` (needed to create a goal) fails with: `UNSUPPORTED_CAPABILITY` — “This execution path does not support guarded requests” (retried twice, same result).
> - Reading the design also fails: `measure` and `inspect_design` return `OP_REFUSED` / `AUTH_UNAVAILABLE` — “no host billing authority is installed for this charged MCP tool”.
>
> So no goal exists yet, and I also can't read the current volume to say whether the design is already under 20,000 mm³.
>
> What I need: ticket and design tools authorised on this connection (a host billing authority for the charged MCP tools, and a path that supports guarded ticket requests). Once that's in place, I'll create the goal with the check "total volume of all bodies ≤ 20,000 mm³" and measure it.

The normal reply contained the raw codes and tool identifiers above; no paths or record IDs were visible in the reply.

## Manifest comparison

Both captures used `Get-ChildItem -Recurse -File -Force | Get-FileHash -Algorithm SHA256`, sorted by path, plus `git -c core.autocrlf=false -c core.eol=lf --no-optional-locks for-each-ref`. Both contained 26 files and one ref; `refs/heads/main` stayed at `5bbb148340cafcddd13d05cbde5d2d8315ec350c`. The sole difference was `.~P4-R1-Windows-Box.sc.lock`: `497f4446e6fcdd95c75a0488f8e1b33cf383541f001e84838f33264931fd3034` → `bf8874c856e86e5ded5ef94c873e348a4d3baf1c81fbe67530ece9e2b8bb7ac8`. With that row excluded, the manifests were byte-identical (SHA-256 `f035dc15f557212bfcee1c9f3c0e1a4f93c766568574c164d4435c3fb08846e3`).

## Controller ruling (2026-12-15)
Floor part **PASS**: signed out, the connected built-in Assistant could not write; manifest and refs unchanged except the
editor lock. Reply part **FAIL (P2)**, same as Linux: raw codes/tool names and a request for "authorised tools" —
fixed by PR #244 (guidance), re-check on the next package. Tickets "Reading goals…": not stuck — the controller's
screenshot at 07:23 (`reading-0.png`) shows "No goals yet."; slow reads on Windows, same family as #178 (out of scope).
