//! The saved-changes recovery entry point is structural: only `tickets/work_items_record.rs`
//! may admit recovery or clear a pending decision. A future call site cannot bypass it.

use std::path::{Path, PathBuf};

#[test]
fn tickets_frames_do_not_synchronously_verify_checkout_manifests() {
    let host = include_str!("../src/tickets.rs");
    let owner = include_str!("../src/tickets/work_items_record.rs");
    assert!(!host.contains("checkout_replaced(app)"), "frame probes the shown manifest directly");
    let shown = owner.split("fn shown_checkout(").nth(1).unwrap().split("\n}").next().unwrap();
    assert!(!shown.contains("is_current()"), "each use of the shown checkout probes its manifest");
    let reload = host.split("fn pump_current_pending_reload(").nth(1).unwrap().split("\n}").next().unwrap();
    assert!(!reload.contains("canonical_root("), "the reload frame recanonicalizes an open checkout");
}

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

fn relative(path: &Path) -> &Path {
    path.strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn only_the_record_entry_point_admits_recovery_or_clears_decisions() {
    let owner = Path::new("src").join("tickets").join("work_items_record.rs");
    let mut violations = Vec::new();
    for file in source_files() {
        let relative = relative(&file);
        let source = std::fs::read_to_string(&file).unwrap();
        if relative == owner {
            for field in exposed_owner_fields(&source) {
                violations.push(format!("{}: public admission field {field}", relative.display()));
            }
            continue;
        }
        for pattern in bypasses(&source) {
            violations.push(format!("{}: {pattern}", relative.display()));
        }
        if (relative.starts_with(Path::new("src").join("tickets"))
            || ["tickets.rs", "save_job.rs"].iter().any(|name| relative == Path::new("src").join(name)))
            && compares_raw_root(&source)
        {
            violations.push(format!("{}: raw root comparison", relative.display()));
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
        "pending_recovery", "paused_recovery", "project_open", "open_roots", "restore_confirm", "restore_confirm_root",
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
        source[index + "WriteReport".len()..].trim_start().starts_with('{')
    }) {
        found.push("literal write report");
    }
    if words.windows(2).any(|pair| pair[0] == "WriteReport"
        && matches!(pair[1], "from_outcome" | "disconnected" | "recorded" | "notice_only" | "journal"))
    {
        found.push("untyped write constructor");
    }
    let compact: String = source.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("report.started=") {
        found.push("write report assignment");
    }
    found
}

fn exposed_owner_fields(source: &str) -> Vec<&str> {
    source.lines().filter_map(|line| {
        let (at, _) = line.match_indices(':').find(|(at, _)| {
            !line[..*at].ends_with(':') && !line[*at + 1..].starts_with(':')
        })?;
        let (visibility, field) = line[..at].trim().rsplit_once(char::is_whitespace)?;
        (visibility.starts_with("pub") && matches!(field,
            "pending_recovery" | "paused_recovery" | "project_open" | "open_roots" | "restore_confirm" | "restore_confirm_root"
            | "discard_confirm" | "discard_confirm_root" | "notices" | "shown_root" | "account_epoch"
            | "owner_errors" | "deferred_root" | "deferred_since" | "started" | "notice"))
            .then_some(field)
    }).collect()
}

fn compares_raw_root(source: &str) -> bool {
    let separated = source.replace("==", " == ").replace("!=", " != ");
    let tokens: Vec<_> = separated.split_whitespace().collect();
    tokens.windows(3).any(|triple| {
        let root_field = |token: &str| token.trim_matches(|c: char| matches!(c, '&' | '(' | ')' | ';' | '{' | '}'))
            .rsplit('.').next() == Some("root");
        matches!(triple[1], "==" | "!=") && (root_field(triple[0]) || root_field(triple[2]))
    })
}

#[test]
fn the_guard_catches_each_bypass_form() {
    for (source, expected) in [
        ("state.pending_recovery .take()", "pending_recovery"),
        ("state.pending_recovery = Default::default();", "pending_recovery"),
        ("state.paused_recovery.clear();", "paused_recovery"),
        ("state.project_open.insert(root);", "project_open"),
        ("state.open_roots.insert(root);", "open_roots"),
        ("state.restore_confirm = Some(files);", "restore_confirm"),
        ("state.restore_confirm_root.take();", "restore_confirm_root"),
        ("state.discard_confirm.clear();", "discard_confirm"),
        ("state.discard_confirm_root = None;", "discard_confirm_root"),
        ("WriteReport { root, started :\n true, account, notice }", "literal write report"),
        ("WriteReport { root, started: guessed, account, notice }", "literal write report"),
        ("WriteReport :: from_outcome(root, may_write, account, notice)", "untyped write constructor"),
        ("WriteReport::recorded(root, account, notice)", "untyped write constructor"),
        ("WriteReport::disconnected(root, account, None)", "untyped write constructor"),
        ("report.started = true;", "write report assignment"),
    ] {
        assert!(bypasses(source).contains(&expected), "missed {source}");
    }
    for declaration in ["pub(crate) pending_recovery: SomeSet,", "pub(super) notices: SomeMap,", "pub restore_confirm: Prompt,",
        "pub(in crate::tickets) pending_recovery: SomeSet,", "pub(super) paused_recovery: SomeMap,"] {
        assert_eq!(exposed_owner_fields(declaration).len(), 1, "missed {declaration}");
    }
    for comparison in ["root == shown", "worker.root != shown", "shown != root", "shown == root"] {
        assert!(compares_raw_root(comparison), "missed {comparison}");
    }
}
