# Plan 1 final review, db460fd..0ffe1b3 — changes requested

Approved designs govern. One project-layer fix wave in t2fix; one scoped re-review.
Keep Assistant/MCP held; no product enablement, cross-branch integration, or UI work here.

## Fix wave (numbers from whole-branch review)

- [ ] 1. Protect work records throughout integration and publication. In integrate.rs,
  enforce the app's contribution → owning task and child ticket → parent goal topology for
  agent task writes. Preserve the separate review-only goal → recorded destination path.
  Do not let agents resolve `.intcad` manually or alter existing protected definitions,
  choices, events, requirements or destinations by automatic integration. Allow legitimate
  new child records only with exact owning-source provenance. Validate the final tree and
  recheck under publication lock even for stored reviews. Test invariants through commands,
  including positive contribution, child integration and formal goal delivery cases.
- [ ] 2. Support an actual frozen review alternative in store.rs. Use the app's verified
  review and candidate tree, not a caller assertion. Validate association with the work,
  choice and listed requirements. Replace hand-built success evidence in work_items_closure.rs
  with open_decision → human choose_decision → gate → close → deliver on the real combined
  candidate. A changed tree cannot reuse a waiver.
- [ ] 3. command/work_items.rs edit must CAS against the loaded revision if a human omits seen;
  require an explicit expected revision for agent edits. Preserve a concurrent person's edits.
- [ ] 4. Keep titles and reasons from injecting attribution lines; use attributed message
  validation on write, preserve readable legacy data, test both actors.
- [ ] 5. Resolve and persist the project default destination once on new goal creation using
  the same authoritative base as the new branch. Do not let the agent choose it. Do not
  infer a new target on every close/delivery from a changing checkout. Never silently
  redirect a legacy missing or deleted destination. Preserve explicit person targets.
- [ ] 6, 21. Truthful distinct missing-task-branch verdict for legacy embedded requirements;
  preserve old human flow, no implicit confirmation. Migration and replacing the legacy
  panel writer belong to Plan 3 before enabling the new flow for these projects.
- [ ] 7, 17. Provide a typed reader for new closure evidence, with exact candidate, review,
  actor, verdicts, remaining blockers and measurements. Distinguish malformed or stale
  records from verified ones; preserve legacy reader. Test real readback after delivery.
  If rendering requires the later panel, explicitly list the unavailable surfaces.
- [ ] 9. Shared complete local evidence prerequisite (partial, shallow, promisor packs)
  for measurement, gate, closure and delivery. Fail closed before recording.
- [ ] 18. Revalidate closure inputs under the writer lock through publication; avoid
  nested acquisition. Ensure no change between evaluation and commit can invalidate it.
- [ ] 19. Preserve attribution when publishing reviews; never present a different actor's
  review commit as an agent's action. Prefer enforcing same actor for agent publication.

## Integration and next-plan requirements (do not open the write hold)

- [ ] 8, 14. Measure spawns for gate/close/deliver/confirm if feasible now. After integrating
  #145 consolidate counters, batch event/provenance and candidate scans, no silent truncation.
  Verify 12/50-item fixtures at 200 ms/spawn and multiple linked goals, typed limits and
  off-thread execution before enabling tools.
- [ ] 10. Plan 2 owns trusted window/project/copy/session bindings, authenticated actor,
  save_job/RecordTask attribution, visible typed refusal reasons, exact checked-out paths
  for owner reload, current review access and human resolution endpoints. Keep writes
  disabled until a person can actually confirm, choose and resolve in the window.
- [ ] 11–13. Align malformed Decision blockers with gate, mark stale reviews and provide
  named fields for gate reports before exposing to the assistant.
- [ ] 15–16. Attribute proposals to the agent and avoid reporting replayed event IDs
  as the current actor's writes. Address now if local to changed paths; otherwise Plan 2.
- [ ] 20. Remove duplicate constants/formatting glue when touched. Map post-check ref
  moves to typed refusals when integrating #145.
- [ ] Remaining ledger notes for Plan 2: duplicate top-level keys, mismatched ids and
  resolved-create coverage, carry and missing-trailer cases, AABB limits, skipped carries.
  Reconcile action CAS, Git facts, line endings, journal acknowledgement, typed errors,
  worker lifecycle, history evidence and actor trailers with the reviewed #145 branch later.
