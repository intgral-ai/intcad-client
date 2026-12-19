# SDD ledger — plan: docs/superpowers/plans/2026-12-07-work-items-integration-resume.md
Pre-flight: Task 2 consumes Task 1 checkpoint/resume. Keep item selection in the checkpoint for command requests.
Ruling: Reject split-index checkpoints — raw index digest alone does not pin the shared index; unusual repositories need a normal index to use resume.
Task 1: core implemented in 28c3386; review findings covered by red-green tests in the command integration revision.
Task 2: command round trip implemented; fresh child process resumed the checkpoint, 90 project tests and 3 MCP hold tests passed.
Ruling: stale cancel refuses and retains the worktree for inspection — cancellation must not discard divergent files or a replacement registration.
Task 1: complete (commits 47c5db0..cbd45a9, tests: cargo test --manifest-path desktop/Cargo.toml --locked -p intcad-project → test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s)
Task 2: complete (commits 28c3386..cbd45a9, tests: bash -ec 'cargo test --manifest-path desktop/Cargo.toml --locked -p intcad-project && cargo test --manifest-path desktop/Cargo.toml --locked -p solidcraft-mcp --test ticket_write_hold && git diff --check' → test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s)
