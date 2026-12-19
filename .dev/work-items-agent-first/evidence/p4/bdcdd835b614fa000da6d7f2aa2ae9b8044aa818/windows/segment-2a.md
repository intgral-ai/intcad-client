# Windows engineering — segment 2a

- Candidate `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`, source clean, Windows 11 package executable SHA-256 `fe7dbc6df39c2f17702c9f9bb6be0ff3365335bad65db45403921267ee32056b`.
- VM `intcad-win-intcad-client-work-items-t2fix-4e60146697e6-p4-wi`; source `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`; task `p4-win-eng`.
- Screenshots are under `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-t2fix-4e60146697e6-p4-wi/20261214T113925Z-193435/screenshots/`.
- New Project saved `C:\Users\intcad\Box\Box.sc` from the open model (not the requested single-primitive fixture). Version history setup said “Git is not installed. Nothing was written.” Expanded details: “could not run `git`: program not found; install Git to use versioned Work Items”. Read-only SSH confirmed the design SHA-256 `42f9c4a0a9ece2466d4eb004849f2ca4e362cd017f7bfe83518eb701830b7bca`, no `.git` at the project root, and no Git command discoverable in the SSH session. Screenshots: `2a-created.png`, `2a-saved-blocked.png`.

| Case | Result | Refs, design bytes, screenshot |
| --- | --- | --- |
| 10 | **BLOCKED** — no version history; ticket copy, delivery, reload, notice, byte comparison and dirty-target refusal were not exercised. | No refs or delivered design hash. Saved design hash above. `2a-saved-blocked.png`, `2a-end.png`. |
| 11 | **NOT_RUN** — no delivery to undo and no version history from which to restore. | No undo or restore refs or resulting design hashes. `2a-end.png`. |

Account A remained signed in (764 credits), and the saved Box tab showed no pending edit at exit (`2a-end.png`). No relaunch.
