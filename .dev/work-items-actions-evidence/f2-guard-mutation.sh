#!/usr/bin/env bash
set -eu
file=desktop/crates/ui-egui/src/tickets.rs
backup=$(mktemp /tmp/opencode/f2-guard.XXXXXX)
cp "$file" "$backup"
restore() {
    cp "$backup" "$file"
    rm "$backup"
}
trap restore EXIT

printf '%s\n' 'Temporary working-tree edit: add a disabled outside-module access to paused_recovery; restore on exit.'
cat >>"$file" <<'EOF'

#[cfg(any())]
fn f2_temporary_guard_probe(app: &mut SolveApp) {
    app.tickets.work_items_record.paused_recovery.clear();
}
EOF
cargo test --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft-ui-egui \
    --test work_items_recovery_guard only_the_record_entry_point_admits_recovery_or_clears_decisions
