# Stream the Client host trace before storing evidence

The unfiltered protected-host trace exhausted both the 512 MiB and 2 GiB file bounds. Keep the 2 GiB retained-file bound. Route the trusted host tracer's output through a bounded-line filter outside the sandbox; persist only the filtered stream. Drop only clearly unrelated, descriptor-annotated writes, including their matching resumed records. Retain lifecycle, socket, exec, exit, seed and novel store flow, and any ambiguous record. Missing pairs or incomplete writes fail closed.

Require an independent private collector completion record before admitting a trace. Preserve the strict parser, scopes, binary and object bounds, and no raw log publication. Validate against existing archives and stock objects offline, then run one read-only rehearsal against the existing seed. Do not retry a write or turn on live switches.
