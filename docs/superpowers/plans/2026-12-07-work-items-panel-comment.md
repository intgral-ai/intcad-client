# Local Work Items Panel Comment Implementation Plan

**Goal:** Let a signed-in person append one comment to the selected local Work Item, without opening assistant or MCP writes.

**Architecture:** The Tickets host binds an explicit submit to its current checkout context, stable selected ID and displayed local tip. The project writer compares the seen tip and uses expected-old ref publication under the writer lock. The panel keeps the draft until the matching recorded receipt; refresh merely rereads local state.

**Spec:** #98 and the owner's #92 walkthrough decisions. This slice does not fetch, push, edit geometry, enable assistant writes, or authenticate historical Git actors.

- [ ] Regression: unauthorized and stale submissions do not move the task ref, stale context is refused, and local refresh does not write. Successful resubmission records one event with native actor and leaves the model, index and active branch unchanged.
- [ ] Add the native-only request and outcome, and implement a local comment composer in the existing page. On stale, require Refresh before another manual submit; retain the draft on refusal.
- [ ] Test the generated page with stale response, refresh, explicit resubmit, and receipt. Run project/MCP suites, UI check, reproducible bundle verification and diff check before review and publication.
