//! The saved-changes recovery entry point is structural: only `tickets/work_items_record.rs`
//! may admit recovery or clear a pending decision. A future call site cannot bypass it.

use std::path::{Path, PathBuf};

fn source_files() -> Vec<PathBuf> {
    fn visit(path: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(path).unwrap().filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                visit(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    visit(&src, &mut found);
    found
}

fn relative(path: &Path) -> String {
    path.strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap().display().to_string()
}

#[test]
fn only_the_record_entry_point_admits_recovery_or_clears_decisions() {
    let owner = "src/tickets/work_items_record.rs";
    // Assembled so this guard file itself does not match the grep it enforces.
    let api = ["work_items_record::", "work_items_record_"].map(str::to_owned);
    let forbidden = vec![
        format!("{}{}", api[0], "changed_for_root"),
        format!("{}{}", api[0], "changed"),
        format!("{}{}", api[0], "refresh"),
        format!("{}{}", api[1], "changed"),
        format!("{}{}", "pending_recovery.", "insert"),
        format!("{}{}", "pending_recovery.", "remove"),
        format!("{}{}", "pending_recovery.", "clear"),
        format!("{}{}", "restore_confirm", " = None"),
        format!("{}{}", "discard_confirm", " = None"),
    ];
    let mut violations = Vec::new();
    for file in source_files() {
        let relative = relative(&file);
        if relative == owner {
            continue;
        }
        let source = std::fs::read_to_string(&file).unwrap();
        for pattern in &forbidden {
            if source.contains(pattern.as_str()) {
                violations.push(format!("{relative}: {pattern}"));
            }
        }
    }
    assert!(violations.is_empty(), "recovery state must go through the typed entry point:\n{}", violations.join("\n"));
}
