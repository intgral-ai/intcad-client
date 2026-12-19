### Follow-up review of the local fix (`2aebc4f`, not the PR head)

Project A now keeps its own reload when a delivery finishes while B is open. A second project's work no longer masks that pending save guard, and a late inspection no longer replaces the other project's message. Seven host tests and one project test passed on a local rerun. The delivery fixture changed project metadata, not the design geometry, and the host recovery results were simulated. This is **not** real-window acceptance or a report of lost user data.

Still blocking #145:

- Choosing **Keep my edits** once can suppress the next decision for another delivery to that design. The next save could overwrite the new version. Test two installs and a tab opened in between; an earlier choice must not carry over.
- A clean design may reload repeatedly while a different tab is waiting for a decision. Verify that it updates once. A failed reload must not count as success or silently release protection.
- Some reads can still wait indefinitely or hide an incomplete result. Bound project opening and file checks, distinguish missing data from an unsuccessful read, and retain ownership until any admitted write has finished.

Next evidence must include real changed design bytes, an interrupted installation and recovery, and separate Linux and Windows window results. The issue stays open.

### Second review — local `e6370db`, not the PR head

A second delivery now asks again after **Keep my edits**, and a clean tab reloads once while another tab waits for a decision. Project opening, input reads and manifest checks now share a limit and report incomplete reads. Corrected fixtures reproduced three reload failures and two failed reads on the earlier code. Those five cases passed on `e6370db`.

The host test checks changed `Box.sc` bytes using a simulated recovery result. A separate project test recovered a real interrupted publication of a text file. Neither proves a full design delivery in a window.

**Blocking at `e6370db` (see later results below):**
- [ ] If the installed change removed a design, discarding its unsaved edits must close that tab and allow other saves in the project. The current code can keep them blocked indefinitely.
- [ ] If a second delivery arrives while the first design is loading and another project has a file queued, the earlier file must not be accepted as current. Check both models and files before allowing saves.
- [ ] Confirm both paths on Linux and Windows. An unrelated dirty tab may also block a safe copy to another project; check the actual copy destination without weakening delete protection.

The local full host run had 492 passes and the three existing failures. A separate text-order check found a new failure in the reload notice. No new window results yet.

### Local `536362c` — progress, not window acceptance

Discarding a removed design now lets the person save another file. The previous mixed-project test held the wrong load. The replacement test held project A’s old model **after the file was read**, queued B, installed a second version of A and processed a frame before releasing the old result. It reproduced an unprotected save on the earlier code. On the fix, saves and edits remained blocked until the displayed A model matched the second file. B opened unchanged. Both designs were read by the real desktop file loader, but the notifications that the changes had been installed were simulated.

The window now asks for a manual reopen only if the automatic retry also fails. The retry tests used Linux file permissions. Independent review passed these fixes and the text-order regression is resolved. Local full host: 497 passed, the same three unrelated failures. No Windows result is implied.

At `536362c` we still needed to check that an unrelated file operation cannot keep saves blocked after it ends, and that a second installation cannot reopen a tab the person deliberately closed. Verify on both platforms before merging #145. The safe-copy follow-up above remains tracked.

### Follow-up `24aaa8f` — local tests and independent review

Both additional cases reproduced on earlier code. An unrelated file that failed to open left the project unable to save. A second installation reopened a tab the person had closed while another decision was pending. Both tests now pass, including a valid unrelated file opening, saving again and deliberately reopening the closed design. The file loads and saves were real; the completed-install notifications were simulated. The local host run had 499 passes and the same three existing failures. [The separate UI library target remains blocked by #64](https://github.com/intgral-ai/intcad-client/issues/64).

**Still open:** Linux and Windows window verification on the reviewed candidate. Also check a queued request to focus an already-open design if the tab is then closed before the next frame. It may leave saves blocked until a manual reopen. Check mixed operation types at the same path, inserts and exports, and relative paths for busy files. The unrelated-file test exercises filtering, not every possible path for clearing stale state. No merge or release conclusion.
