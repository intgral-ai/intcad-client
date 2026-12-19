# Issue #198 foundation follow-ups

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, final commit `610d8a5c`.

| Item | Change | Commit |
| --- | --- | --- |
| a. Read failure showed untrue headings | A failed read no longer derives the "Saved changes not recorded" heading (only real saved paths/manual rows get it, and the section's accessible name follows); the goal review no longer calls a version "changed" when the pin is missing (a read that did not land), only when a known pin differs. | `483c7e1b` |
| b. "Not saved" refusal stayed after saving | A successful save clears an earlier `SaveFailed` record status for the open checkout. | `483c7e1b` |
| c. Interrupted change that never wrote was silent | `Recovery::OriginalIntact` now says whether the settled journal was a publication; a confirmed publication that never wrote produces one notice, "A change that was interrupted was not applied. Nothing was changed; you can do it again." (EN + ZH overlay). | `483c7e1b` |
| d. Name and email accepted any text | The identity step requires one `@` with text on both sides and a plain hint, "Enter an email like name@example.com." (EN + ZH); the hint is chosen from what the person typed. | `483c7e1b`, `610d8a5c` |

**Tests and logs.** RED `f4f26186` (`p3-198-red-host.log`, `p3-198-red-browser.log`): the save refusal stayed after a successful save, an invalid email was accepted, a read failure showed the unrecorded heading, and a settled confirmed change showed no notice. GREEN `610d8a5c`: those tests (`p3-198-host-green.log`, `p3-198-browser-green.log`), the whole host (930 passed, exactly the three known baseline failures), project both modes, strict Clippy both modes, the seven UI suites + `window_work`, MCP, bundle `--check`, attribution and inventory.

Note: the read-failure goal-review case (the missing-pin guard) has no dedicated panel fixture — the goal review page is not driven by the browser harness; the guard is a two-line condition and the change is reviewed by inspection. The recovery notice's page rendering is covered by the browser fixture; the native `publication` flag is exercised by the recovery code paths in `action.rs` but has no separate assertion on the notice.
