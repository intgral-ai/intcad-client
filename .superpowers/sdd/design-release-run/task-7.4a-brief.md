### Task 7.4a: Bind producer receipts and align release retention

In `.github/workflows/desktop-build.yml`, give the shared native receipt upload an ID. Expose `receipt_artifact_id` and `receipt_artifact_digest` (`sha256:` prefix exactly once) from both Windows and macOS. Expose the corresponding digest next to the existing Linux build receipt ID. No new top-level workflow outputs are needed. Keep the existing Linux evidence and native payload pins. Do not change the admission, policy or build gates.

In `.github/release-drafts/package_inputs.py`, require the exact expanded build/native locator sets on the new same-run path. Match receipt IDs and digests to the unique expected names, run listing, by-ID metadata and downloaded bytes via existing helpers. No fallback to name alone; retain receipt content and binary checks and the old waiting-run contract. Explicitly pass empty cache handoffs in consumer tests. No change to direct build cache permissions or behavior.

Keep formal release payloads, admission evidence and receipts for 90 days, using the protected caller identity. Keep seven days for ordinary direct builds and one day for cache handoffs. The separate rehearsal workflow is T12. Leave legacy package consumers, signing and release enablement alone.

Test first. Include both native jobs (including YAML anchors), Linux, wrong/absent receipt locators, actual digest formatting, retention paths, direct builds and existing fixtures. Run the release-drafts and scripts suites plus diff checks. Record commands and results, consumer field names, remaining limitations and local commit(s) in `task-7.4a-report.md` beside this file. No push, PR, cloud, secrets, delegation or changes outside the specified producer/intake code and relevant tests.
