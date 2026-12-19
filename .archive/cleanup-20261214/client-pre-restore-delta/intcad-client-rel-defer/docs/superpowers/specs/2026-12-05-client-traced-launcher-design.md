# Client traced desktop launcher

Approved scope: wire and verify the Client launcher offline. This does not authorize a PR merge, a hosted dispatch, cloud operations, or changes to a release lane.

## Approaches

- **Selected:** Run the fixed release build through the existing `release_runner` seam. A trusted supervisor inside the existing sandbox starts two isolated stock sccache daemons, runs the original Cargo command once, and shuts the daemons down. The host observes that sandbox from outside it. Use the existing ELF and CLI checks and the existing trace-to-export gate.
- Do not duplicate the desktop build in a cache-specific path: the two builds could drift and a trace would no longer necessarily cover the tested binaries.
- Do not put a daemon on the host or trust a cache-directory snapshot as the export source: both would weaken the approved boundary.

## Acceptance

- Keep the pinned candidate, offline Cargo argv, both ELF checks, and CLI save, reopen, update and backup checks. Preparation may fetch allowlisted dependencies through the existing proxy; the release sandbox gets neither that socket nor network, credentials, or a host daemon socket.
- Use a fresh target, a nested fs-verity seed mount plan, and a separate fresh cache for the second daemon. Independently pin both rustc invocations. A missing pin or an inability to prove the seed mounts or process boundaries must fail closed.
- Keep the completed trace private to the controller. Only the stock daemon's traced bytes can be exported. The finished sandbox's cache file supplies a separate byte equality check, not evidence that the inode was exclusive during rename. Accept at most 64 KiB for the novel object; require a consumed Platform seed, a successful novel store in the same invocation, and unchanged seed bytes.
- In offline integration tests, use simulated storage and prove that the successful path requests only the novel write key. A trace, identity, binary, CLI, seed, or cache-readback failure must not request a writer. Do not repeat the historical full build or claim hosted Jammy readiness from synthetic or local evidence.
