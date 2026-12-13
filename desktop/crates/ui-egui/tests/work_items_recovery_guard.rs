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
    let mut violations = Vec::new();
    for file in source_files() {
        let relative = relative(&file);
        if relative == owner {
            continue;
        }
        let source = std::fs::read_to_string(&file).unwrap();
        for pattern in bypasses(&source) {
            violations.push(format!("{relative}: {pattern}"));
        }
    }
    assert!(violations.is_empty(), "recovery state must go through the typed entry point:\n{}", violations.join("\n"));
}

fn bypasses(source: &str) -> Vec<&'static str> {
    // The control protocol has a distinct wire state with this name.
    let source = source.replace("\"pending_recovery\"", "\"\"");
    let words: Vec<_> = source.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty()).collect();
    let mut found = Vec::new();
    for name in [
        "pending_recovery", "project_open", "open_roots", "restore_confirm", "restore_confirm_root",
        "discard_confirm", "discard_confirm_root", concat!("work_items_record_", "changed"),
    ] {
        if words.contains(&name) {
            found.push(name);
        }
    }
    if words.windows(2).any(|pair| pair[0] == "work_items_record"
        && matches!(pair[1], "changed" | "changed_for_root" | "refresh"))
    {
        found.push("legacy write entry point");
    }
    if source.match_indices("WriteReport").any(|(index, _)| {
        source[index + "WriteReport".len()..].trim_start().strip_prefix('{')
            .and_then(|fields| fields.split('}').next())
            .is_some_and(|fields| {
                let fields: String = fields.chars().filter(|c| !c.is_whitespace()).collect();
                fields.contains("started:true") || fields.contains("started:false")
            })
    }) {
        found.push("literal write report");
    }
    found
}

#[test]
fn the_guard_catches_each_bypass_form() {
    for (source, expected) in [
        ("state.pending_recovery .take()", "pending_recovery"),
        ("state.pending_recovery = Default::default();", "pending_recovery"),
        ("state.project_open.insert(root);", "project_open"),
        ("state.open_roots.insert(root);", "open_roots"),
        ("state.restore_confirm = Some(files);", "restore_confirm"),
        ("state.restore_confirm_root.take();", "restore_confirm_root"),
        ("state.discard_confirm.clear();", "discard_confirm"),
        ("state.discard_confirm_root = None;", "discard_confirm_root"),
        ("WriteReport { root, started :\n true, account, notice }", "literal write report"),
        ("WriteReport { started:false, root, account, notice }", "literal write report"),
    ] {
        assert!(bypasses(source).contains(&expected), "missed {source}");
    }
}
