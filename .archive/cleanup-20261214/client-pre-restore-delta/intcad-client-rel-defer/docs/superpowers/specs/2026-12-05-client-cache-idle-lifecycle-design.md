# Client cache daemon lifetime

Run `47565322007/1` observed Cargo exit `0`, collector completion, and exit `2` from both stop clients. A local network-isolated test reproduced exit `2` after stock sccache 0.18.0 idled out, and exit `0` when it stayed alive. The hosted cause is not yet proven.

Use `SCCACHE_IDLE_TIMEOUT=0` in the two existing sandbox-local lane environments. The supervisor already owns explicit stop, child reaping, and a bounded outer run; increasing the idle limit would retain a race, and accepting failed stop would weaken proof. Keep the strict verifier, compile recipes, cache keys, trace limits, workflow defaults, and S3 permissions unchanged.

Verify both lane environments, override any inherited value, and keep the setting out of Cargo and unrelated compiler commands. Confirm with the pinned binary offline, then review and merge default-off before one approved hosted read-only rehearsal. A diagnostic pass is not writeback acceptance.
