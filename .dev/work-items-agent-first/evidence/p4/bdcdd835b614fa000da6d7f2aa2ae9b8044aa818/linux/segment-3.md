# Linux engineering acceptance — segment 3

- Source: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, clean candidate `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`. Linux direct binary SHA-256: `837cc2bdc5f441054d543e399c8e46719e1c71c8d7658d9d49d562850d31afa9`.
- Task `p4-lnx-eng`; VM `intcad-e2e-intcad-client-work-items-t2fix-4e60146697e6-p4-ln`. Screenshots below are in `/home/hyjing/.local/state/intcad-e2e/runs/intcad-e2e-intcad-client-work-items-t2fix-4e60146697e6-p4-ln/20261214T174757Z-379461/screenshots/`.
- Account A's existing session was left in place. The account chip showed `L` / `764` (`s3-start.png`); the account menu was not opened.

## 1. Assistant connection smoke — PASS for connection and numeric match

- The picker listed and selected OpenCode with `Not signed in` (`s3-agent-picker.png`). One Connect moved from `Starting…` to `Ready`, without a sign-in gate or `No agent found` (`s3-connect.png`, `s3-connect-result.png`).
- In Chat mode, one read-only turn asked “What is the volume of the open design?” (`s3-smoke-sent.png`). The Assistant answered **8,000 mm³**, matching Inspect → Properties on Body1 (**8000.00 mm³**, bounding box **20.00 × 20.00 × 20.00 mm**; `s3-app-volume.png`).
- The Assistant disclosed that the app's measurement call was refused with “no host billing authority ... AUTH_UNAVAILABLE” and derived its answer from the saved design instead (`s3-smoke-verified.png`). This confirms the answer matched an independent app measurement; it does not establish that the Assistant could call the app's measurement tool. No design writes were requested or shown during the smoke.

## 2. A01 — BLOCKED at Assistant goal creation

- Created `/home/intcad/P4-Segment3` in the app and set up version history (`s3-created.png`, `s3-history.png`). Saved the single-primitive design as `Box.sc` in that project (`s3-box-saved.png`). The app said “Your file was saved. Recorded locally.” without naming the design in the save notice; the open tab showed `Box` and the new main commit was authored by the runner's configured identity, `CAD Acceptance`, with subject `Save Box.sc`.
- The initial baseline and the exact `Box.sc` starting commit/tree are in `fixtures.tsv`. The starting file on disk matched `main:Box.sc` (both SHA-256 `751f2675000e618de9e0ea3777cbbd8aa6ca3fe883cabcee258b80c102522872`).
- Sent one request to set up a goal for `Box.sc`: volume at most **20,000 mm³**, fits in **20 × 30 × 35 mm**, and show the requirements for the user to confirm (`s3-a01-request.png`).
- The Assistant proposed the correct two checks in chat, with envelope limits X ≤ 20, Y ≤ 30, Z ≤ 35 mm (`s3-a01-response.png`). It reported that `ticket_save` returned `UNSUPPORTED_CAPABILITY` (“This execution path does not support guarded requests”, retry: never) and that the ticket reads mapped to unavailable commands (`s3-a01-refusal.png`). After refresh, Work Items still said “No goals yet.” (`s3-a01-no-goal.png`). There was no in-app requirement card to confirm, and no Assistant write or corresponding actor attribution was visible. The request was not repeated.
- App Inspect → Properties measured the starting `Box.sc` at **8,000.00 mm³** and **20.00 × 20.00 × 20.00 mm**, within the requested bounds (`s3-a01-baseline-measure.png`). There were no acceptance measurements of a worked or integrated design.
- **NOT_RUN:** requirement confirmation; ticket → own copy → edit → save → integrate; acceptance delivery and all #145 case 10 checks (dirty-target refusal and edit retention, undo, auto-reload, design named in result notice, and delivered SHA-256 comparison). The Assistant did not try to close or deliver.
- Final `main` was unchanged from before the Assistant request: `afd5f7c6a2fffaba3bdf04f7665a50d1f4a0594a`, tree `96b72306f81e8f2041811cdfd35546f81732c48d`, sole ref. The disk SHA-256 still matched the starting `main:Box.sc`. This is a baseline comparison; no delivered bytes exist.
- Handoff: `/home/intcad/P4-Segment3/Box.sc` is open with no unsaved marker; the account chip is still present (`s3-handoff.png`).
