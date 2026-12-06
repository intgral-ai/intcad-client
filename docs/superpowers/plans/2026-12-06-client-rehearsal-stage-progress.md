# Client Rehearsal Stage Progress

Run `47596340141/1` was cancelled at the 95-minute job limit while the rehearsal step had redirected its internal output. It produced no receipt, so the last completed stage was unknown. Do not infer a pass, and do not rerun without stage visibility.

Publish a fixed stage name to a private file and the GitHub job summary as the existing rehearsal advances. Stages are `admission`, `trusted-preparation`, `setup`, `seed-volume`, `seed-read`, `seed-seal`, `cargo-preparation`, `release`, `native-checks`, `seed-readback`, `strict-trace`, `seed-volume-cleanup`, and `offline-build-completed`. The file contains only schema and stage; it never contains paths, arguments, exceptions, trace data, or keys. A stage-write failure must not change the rehearsal result. Raise only the diagnostic job limit from 95 to 120 minutes; do not change admission, proof, cache, or cloud permissions. The workflow prints the fixed stage in an always-run step.

The next hosted run must still be one attempt at the protected SHA; stage output identifies whether it is progressing or blocked.
