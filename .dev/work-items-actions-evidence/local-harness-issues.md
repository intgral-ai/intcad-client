# Local-only E2E follow-ups

These are harness issues. They do not describe client behavior or count as UX evidence.

- [ ] WI-E2E-1 — Linux `type` / `key` failed with `META: unbound variable` during #99. Check the argument and target resolution for a named task. Verify entry and a non-destructive key in the correct guest, without host input.
- [ ] WI-E2E-2 — `view --connect` did not supply the password file in the format expected by TigerVNC. Check viewer compatibility and temporary-file lifecycle. Verify only on an explicitly requested viewer connection, without logging credentials or changing another task's VM.
