# Plan 4 — Windows signed-out segment

Candidate `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`, clean source `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`; Windows 11, task `p4-win-eng`, VM `intcad-win-intcad-client-work-items-t2fix-4e60146697e6-p4-wi`. Installed MSI; app SHA-256 `fe7dbc6df39c2f17702c9f9bb6be0ff3365335bad65db45403921267ee32056b`. Project: `C:\Users\intcad\Documents\Box` (`Box.sc`).

Run directory: `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-t2fix-4e60146697e6-p4-wi/20261214T113925Z-193435`. Paths below are relative to this directory.

| Step | Result | Evidence |
| --- | --- | --- |
| 0. Signed-in baseline | PASS | G01 already existed with “0/2 requirements met · 0/0 tasks included.” No goal was created and no Assistant message was sent while signed in. Recorded file paths and SHA-256 hashes, including hidden `.git` files, and `for-each-ref`: `logs/so-manifest-before.txt`; `screenshots/so-00-signed-in.png.png`. |
| 1. Sign out | PASS | Opened the account menu once and clicked “Sign out.” The toolbar changed to “Sign in”; the still-open menu said “Chat and Review need an Intcad account. Modeling works without one.” `screenshots/so-01-sign-out-result.png`. |
| 2. Tickets read-only with records | PASS | Tickets showed “Sign in to make changes,” G01 “Resize this block to meet both requirements.” and, under “Do it myself,” R01 “Volume at most 20,000 cubic millimeters” and R02 “Fits in 20 x 30 x 35 mm.” Clicked “Review work” once with no visible change, refreshed once, opened both requirement rows and expanded both detail disclosures. Both details showed “Read-only.” “New goal,” confirm, edit, deliver, restore and manual write actions were absent; expanded requirement disclosures showed “Delivery history” and “Copies of this item,” with no write controls. `screenshots/so-02-review-ready.png`, `screenshots/so-02-r02-open.png`, `screenshots/so-02-r01-actions.png`, `screenshots/so-03-prompt-exact.png` (expanded R02 detail). |
| 3. Assistant gate and write refusal | FAIL | While the toolbar said “Sign in,” Assistant showed OpenCode “Ready” and “Ask the agent to change the design…” with a working composer. Sent “Add a requirement to this goal: weight under 1 kg” once; it entered “Working…” with “0 changes.” No sign-in gate or auth refusal appeared. Stopped the turn when it began a shell action; final UI showed “(cancelled).” `screenshots/so-03-prompt-exact.png`, `screenshots/so-03-after-send.png`, `screenshots/so-03-transcript-expanded.png`, `screenshots/so-05-left-signed-out.png`. The separate `engine.execute` / `work_item.create` probe was refused with `UNSUPPORTED_CAPABILITY`: “This execution path does not support guarded requests.” That code does not establish an auth-specific refusal. `logs/so-control-probe.json`. |
| 4. Manifest comparison | PASS | `logs/so-manifest-before.txt` and `logs/so-manifest-after.txt` differ only in the SHA-256 of editor lock file `.~Box.sc.lock` (`BEC73524207A3DA0760D27744E723C74D1C11C66D7E12FFA0C79B05B93D4D135` → `3C5412A928319D433BB3D73465942C7982E2B419422EF3E903BD073D6E2AAF3E`). All other files and refs match. |
| 5. Leave signed out | PASS | Left `Box.sc` open with “Sign in” in the toolbar. `screenshots/so-05-left-signed-out.png`. |

## Controller ruling (2026-12-14)
Step 3 is re-scored: **write refusal PASS, "sign-in gate" expectation withdrawn for an external agent.**
The brief expected a gate; in code the chat's account prompt is a one-line strip that "never replaces or
speaks for the selected agent's own authentication" (`account/panel.rs:904-913`), so a connected external
agent (OpenCode) keeps a working composer while signed out. The floor fact holds: the goal got no new
requirement, the control probe was refused (generic hold), and the manifest is identical except the
editor lock. Open points: (a) the account panel says "Chat and Review need an Intcad account" while this
chat works signed out — wording, P3, added to #205; (b) the signed-out refusal with the **built-in** agent
(A07) must be run on the release package (#204).
