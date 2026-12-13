//! The account surfaces, the right rail, the Tickets view, the Assistant and the project panels
//! must never show a raw message id (#115, #123).
//!
//! The account menu, the start page's account summary, the title-bar chip and the right rail ask
//! the catalogs for `account.*` and `rail.*` ids, and the Tickets view's page and its host for
//! `ui.tickets_*` ids. When no catalog defined them, the window showed the ids themselves, so
//! during a device sign-in it read `account.sign_in_compare` instead of the instruction. The
//! Assistant (its page, panel, agents, connections, runtime, AI errors, next-step suggestions and
//! preferences) asks for `ui.agent_chat_*`, `ui.mastra_*`, `ui.host_*`, `ui.next_step_*` and
//! `ai.prefs.*` ids, and showed
//! `ui.agent_chat_skill_plain` and its like the same way (#123). So did the Files panel and file
//! tree (`ui.files_*`), the DFM review (`ui.dfm_*`), the New Project dialog, project settings, the
//! surface dialogs, update verification and a few preferences.
//!
//! The ids of those families are read from the source of those surfaces, written out whole (dots
//! included), so an id added there without an entry in English and in every catalog delivered
//! complete fails here. An id built at run time (`format!`) or outside the families is not read. This is an integration test
//! because it must run where the library's own catalog guards in `i18n.rs` cannot.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use solidcraft_ui_egui::i18n::Locale;

/// Where the ids are requested, relative to the desktop workspace root. A directory stands for
/// every Rust file under it, so a new module of the account UI is read too.
const SURFACES: &[&str] = &[
    "crates/ui-egui/src/account",
    "crates/ui-egui/src/right_rail.rs",
    // The host passes the delete-account steps to the panel as catalog ids.
    "apps/solidcraft/src/account.rs",
    // The Tickets view's words (`page_strings`), its host's messages, and the chat card's button.
    "crates/ui-egui/src/tickets.rs",
    // The Assistant: its page's words, its panel, agents, connections, runtime and next steps,
    // its preferences page, its model picker and the viewport's Stop.
    "crates/ui-egui/src/agent_chat",
    "crates/ui-egui/src/ui_kit/preferences_assistant.rs",
    "crates/ui-egui/src/ui_kit/fields.rs",
    "crates/ui-egui/src/viewport.rs",
    // The Files panel and file tree, the DFM review, the New Project dialog, project settings,
    // the surface dialogs, update verification and the preferences that name them.
    "crates/ui-egui/src/file_tree_panel.rs",
    "crates/ui-egui/src/file_tree.rs",
    "crates/ui-egui/src/dfm_review.rs",
    "crates/ui-egui/src/dfm_overlay.rs",
    "crates/ui-egui/src/new_project.rs",
    "crates/ui-egui/src/project_settings.rs",
    "crates/ui-egui/src/dialogs_surface.rs",
    "crates/ui-egui/src/update.rs",
    "crates/ui-egui/src/prefs.rs",
    "crates/ui-egui/src/prefs/interface.rs",
];

/// The id families the surfaces own.
const PREFIXES: &[&str] = &[
    "account.",
    "rail.",
    "ui.tickets_",
    "ui.agent_chat_",
    "ui.mastra_",
    "ui.host_",
    "ui.next_step_",
    "ai.prefs.",
    "ui.files_",
    "ui.dfm_",
    "new_project.",
    "project_settings.",
    "cmd.project.",
    "ui.fair_",
    "ui.match_",
    "update.verification",
    "prefs.new_design_project.",
    "prefs.right_rail",
];

/// Messages that read the same in every language: the app's own name, which the record shows for
/// a step the app took. Every other message must be written in each catalog's script.
const SAME_IN_EVERY_LANGUAGE: &[&str] = &["ui.tickets_actor_app"];

/// Translations that are right but have no letter particular to their catalog's script, exactly
/// as written: the Vietnamese "Theo camera" (follow the camera) needs no diacritic, and the
/// Vietnamese catalog names the agent picker "AI Agent", as many of its Assistant messages do.
const RIGHT_WITHOUT_SCRIPT: &[(&str, &str, &str)] = &[("vi", "ai.prefs.follow_camera", "Theo camera"), ("vi", "ui.agent_chat_pick", "AI Agent")];

/// The places the Tickets and Assistant pages fill in their words themselves (packages/assistant-web),
/// which the formatted-message check cannot see when no Rust call fills them too: each catalog must
/// keep them, or the page shows the bare template.
const PAGE_PLACEHOLDERS: &[(&str, &[&str])] = &[
    ("ui.tickets_back_title", &["state"]),
    ("ui.tickets_confirm_with_subs", &["n"]),
    ("ui.tickets_delete_with_subs", &["n"]),
    ("ui.tickets_deleted_toast", &["id"]),
    ("ui.tickets_did_moved", &["state"]),
    ("ui.tickets_filter_part", &["part"]),
    ("ui.tickets_in_design", &["file"]),
    ("ui.tickets_next_round", &["n"]),
    ("ui.tickets_purge_title", &["id"]),
    ("ui.tickets_purge_with_subs", &["id", "n"]),
    ("ui.tickets_request_of", &["who"]),
    ("ui.tickets_round", &["n"]),
    ("ui.tickets_round_closed", &["at"]),
    ("ui.tickets_still_waits", &["ids"]),
    ("ui.tickets_version", &["file"]),
    ("ui.tickets_void_title", &["id"]),
    ("ui.tickets_why_busy", &["id"]),
    ("ui.tickets_why_subs", &["n"]),
    ("ui.tickets_why_waits", &["ids"]),
    ("ui.tickets_with_ticket", &["id"]),
    // The Assistant page's own fills.
    ("ui.agent_chat_model_custom", &["model"]),
    ("ui.agent_chat_review_changed", &["bodies"]),
    ("ui.agent_chat_review_made", &["bodies"]),
    ("ui.agent_chat_review_more_steps", &["n"]),
    ("ui.agent_chat_review_removed", &["bodies"]),
    ("ui.agent_chat_web_turn", &["n"]),
];

/// The catalogs every id must be defined in: English and the catalogs `i18n.rs` lists as
/// delivered complete (`COMPLETE`), whose gaps no other guard can report here.
const REQUIRED: &[&str] = &["en", "ar", "he", "ja", "vi", "zh"];

type Catalog = BTreeMap<String, String>;

/// Failure, waiting and next-step words that must stay plain. Static labels and evidence rows
/// of the normal views are listed separately as deferred to the new panel.
const PLAIN_FAILURE_KEYS: &[&str] = &[
    "ui.work_items_def_exclusive_plain", "ui.work_items_def_uncertain_plain", "ui.work_items_def_missing_receipt_plain",
    "ui.work_items_goal_uncertain_plain", "ui.work_items_goal_history_reading_plain", "ui.work_items_goal_history_empty_plain",
    "ui.work_items_goal_history_stale_plain", "ui.work_items_goal_procedure_plain",
    "ui.work_items_history_targets_pending_plain", "ui.work_items_history_targets_limited_plain",
    "ui.work_items_history_targets_unavailable_plain", "ui.work_items_history_targets_empty_plain",
    "ui.work_items_history_stale_plain", "ui.work_items_history_empty_plain",
    "ui.work_items_change_stale_plain", "ui.work_items_change_uncertain_plain", "ui.work_items_change_recorded_plain",
    "ui.work_items_change_undo_scope_plain", "ui.work_items_change_window_update_plain",
    "ui.work_items_change_restore_write_scope_plain", "ui.work_items_change_exclusive_plain", "ui.work_items_change_detached_plain",
    "ui.work_items_comment_uncertain_plain", "ui.work_items_candidate_plain", "ui.work_items_publish_scope_plain",
    "ui.work_items_task_published_plain", "ui.work_items_delivery_source_plain", "ui.work_items_delivery_window_update_plain",
    "ui.work_items_delivery_scope_plain", "ui.work_items_delivery_recorded_plain",
    "ui.work_items_record_recorded_plain", "ui.work_items_record_unrecorded_hint_plain",
    "ui.work_items_preview_unavailable_plain", "ui.work_items_result_definition_absent_plain",
    "ui.work_items_result_definition_absent_restore_plain",
];

/// Static labels and evidence fields of the normal views, deferred to the new panel. They are
/// not failure, refusal, waiting or next-step messages.
const DEFERRED_KEYS: &[&str] = &[
    "ui.work_items_copy_editing_branch", "ui.work_items_copy_detached", "ui.work_items_copy_editing_contribution",
    "ui.work_items_copy_editing_result", "ui.work_items_copy_editing_unnamed", "ui.work_items_copy_region",
    "ui.work_items_goal_reference", "ui.work_items_goal_tip", "ui.work_items_goal_commit",
    "ui.work_items_goal_present", "ui.work_items_goal_absent", "ui.work_items_goal_current_tip",
    "ui.work_items_goal_scope", "ui.work_items_history_scope", "ui.work_items_history_branch",
    "ui.work_items_history_choose", "ui.work_items_history_reload", "ui.work_items_history_inspect",
    "ui.work_items_history_commit", "ui.work_items_history_target", "ui.work_items_history_source",
    "ui.work_items_history_present", "ui.work_items_history_absent", "ui.work_items_history_path",
    "ui.work_items_history_actor", "ui.work_items_history_candidate", "ui.work_items_history_decision",
    "ui.work_items_change_delivery_version", "ui.work_items_change_tip", "ui.work_items_change_commit",
    "ui.work_items_change_before", "ui.work_items_change_after", "ui.work_items_change_parent",
    "ui.work_items_change_parents", "ui.work_items_change_paths", "ui.work_items_change_actual_source",
    "ui.work_items_change_checkout", "ui.work_items_change_checkout_tip", "ui.work_items_record_base",
    "ui.work_items_record_current", "ui.work_items_locations", "ui.work_items_delivery_target",
    "ui.work_items_snapshot_scope", "ui.work_items_snapshot_commit", "ui.work_items_result_scope",
    "ui.work_items_result_commit", "ui.work_items_result_definition", "ui.work_items_result_activity",
    "ui.work_items_result_no_activity", "ui.work_items_result_model", "ui.work_items_result_path",
];

/// Words that name Git or its data outside the folded Technical details.
fn git_word(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    for word in ["git", "tree", "pinned", "branch", "commit", "checkout", "worktree", "detached", "repository", "hash", "parent", "merge", "rebase", "index", "stage", "blob"] {
        if lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| part == word) {
            return Some(word);
        }
    }
    for word in ["分支", "引用", "顶端", "检出", "工作树", "分离头", "仓库", "哈希", "父提交", "合并", "变基", "暂存", "对象"] {
        if text.contains(word) {
            return Some(word);
        }
    }
    if lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| part == "ref" || part == "tip" || part == "pin" || part == "head") {
        return Some("ref/tip/pin/head");
    }
    None
}

#[test]
fn failure_words_stay_plain_and_deferred_keys_are_explicit() {
    let mut violations = Vec::new();
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/locales/pending");
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if !path.file_name().unwrap().to_string_lossy().starts_with("work-items-") { continue; }
        let overlay: std::collections::BTreeMap<String, Catalog> =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for (language, catalog) in overlay {
            for (key, value) in catalog {
                if !DEFERRED_KEYS.contains(&key.as_str()) && let Some(word) = git_word(&value) {
                    violations.push(format!("{language}: {key} contains {word:?}: {value}"));
                }
            }
        }
    }
    for (key, (en, zh)) in intcad_project::work_items::Situation::ALL.into_iter().flat_map(|state| [
        (format!("{state:?}.summary"), state.summary()), (format!("{state:?}.next"), state.next()),
    ]).chain(intcad_project::work_items::RefusalReason::ALL.into_iter().flat_map(|state| [
        (format!("{state:?}.summary"), state.summary()), (format!("{state:?}.next"), state.next()),
    ])) {
        for (language, value) in [("en", en), ("zh", zh)] {
            if !DEFERRED_KEYS.contains(&key.as_str()) && let Some(word) = git_word(value) {
                violations.push(format!("{language}: {key} contains {word:?}: {value}"));
            }
        }
    }
    for key in DEFERRED_KEYS {
        assert!(!PLAIN_FAILURE_KEYS.contains(key), "{key} is both in scope and deferred");
        eprintln!("deferred to the new panel: {key}");
    }
    violations.sort();
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

/// The catalogs as the build merged them: each `assets/locales/<id>.json` plus every
/// `assets/locales/pending/*.json` overlay. These are the bytes the application embeds.
fn merged(locale: &str) -> Catalog {
    let text = match locale {
        "en" => include_str!(concat!(env!("OUT_DIR"), "/locales/en.json")),
        "ar" => include_str!(concat!(env!("OUT_DIR"), "/locales/ar.json")),
        "he" => include_str!(concat!(env!("OUT_DIR"), "/locales/he.json")),
        "ja" => include_str!(concat!(env!("OUT_DIR"), "/locales/ja.json")),
        "vi" => include_str!(concat!(env!("OUT_DIR"), "/locales/vi.json")),
        "zh" => include_str!(concat!(env!("OUT_DIR"), "/locales/zh.json")),
        other => panic!("no merged catalog wired for {other}"),
    };
    serde_json::from_str(text).unwrap()
}

/// The Rust files under `path`, without test-only files (`tests.rs`, `*_tests.rs` and the
/// `tests/` and `test_data/` directories), whose literals are fixtures rather than ids the UI
/// shows.
fn rust_files(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        if path.file_name().is_some_and(|name| name == "tests" || name == "test_data") {
            return;
        }
        for entry in std::fs::read_dir(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())) {
            rust_files(&entry.unwrap().path(), out);
        }
    } else if path.extension().is_some_and(|x| x == "rs") {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        if stem != "tests" && !stem.ends_with("_tests") {
            out.push(path.to_path_buf());
        }
    }
}

/// The source of every file in [`SURFACES`]. A surface that moved fails here rather than
/// silently dropping out of the guard.
fn sources() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for surface in SURFACES {
        let path = root.join(surface);
        assert!(path.exists(), "{surface} no longer exists; point SURFACES at where that surface moved");
        rust_files(&path, &mut files);
    }
    files.sort();
    files.iter().map(|path| std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).collect()
}

fn is_id_char(c: char) -> bool {
    is_name_char(c) || c == '.'
}

/// A character of an argument name (`{name}`), which has no dots, unlike an id inside the
/// arguments (`tr("ui.ai_model")`).
fn is_name_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'
}

/// Every string literal in `source` that is exactly an id of one of [`PREFIXES`]: the prefix and
/// what follows it up to the closing quote, dots included (`ui.dfm_check.title`), or the prefix
/// alone where it is a whole id (`prefs.right_rail`).
fn ids_in(source: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for prefix in PREFIXES {
        let opening = format!("\"{prefix}");
        for (at, _) in source.match_indices(&opening) {
            let rest = &source[at + opening.len()..];
            let len = rest.find(|c: char| !is_id_char(c)).unwrap_or(rest.len());
            let id = format!("{prefix}{}", &rest[..len]);
            if rest[len..].starts_with('"') && !id.ends_with(['.', '_']) {
                ids.insert(id);
            }
        }
    }
    ids
}

/// The ids of [`PREFIXES`] passed to `format("<id>", &[("<argument>", …), …])`, with the
/// argument names the call substitutes.
fn formatted_in(source: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut calls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    // `trf` is how tickets.rs imports the formatting lookup (`format_reading`, reading order);
    // `Phrase::with` formats a notice where it is shown (`Phrase::format` is a `format(` call too).
    let calls_at = source
        .match_indices("format(\"")
        .chain(source.match_indices("trf(\""))
        .chain(source.match_indices("format_reading(\""))
        .chain(source.match_indices("Phrase::with(\""))
        .map(|(at, call)| at + call.len());
    for start in calls_at {
        let rest = &source[start..];
        let Some(end) = rest.find('"') else { continue };
        let id = &rest[..end];
        if !PREFIXES.iter().any(|prefix| id.starts_with(prefix)) {
            continue;
        }
        let after = rest[end + 1..].trim_start();
        // `&[…]` for `format`, `[…]` for `Phrase::with`.
        let Some(args) = after.strip_prefix(',').map(str::trim_start).and_then(|a| a.strip_prefix("&[").or_else(|| a.strip_prefix('['))) else {
            continue;
        };
        let mut depth = 1usize;
        let close = args
            .char_indices()
            .find(|&(_, c)| {
                match c {
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
            .map_or(args.len(), |(i, _)| i);
        let names = calls.entry(id.to_string()).or_default();
        for (start, _) in args[..close].match_indices("(\"") {
            let name = &args[start + 2..];
            let len = name.find(|c: char| !is_name_char(c)).unwrap_or(name.len());
            if len > 0 && name[len..].starts_with('"') {
                names.insert(name[..len].to_string());
            }
        }
    }
    calls
}

fn requested() -> BTreeSet<String> {
    sources().iter().map(String::as_str).flat_map(ids_in).collect()
}

/// Every formatted id across the surfaces, with the union of the argument names its calls pass.
fn formatted() -> BTreeMap<String, BTreeSet<String>> {
    let mut all: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (id, names) in sources().iter().map(String::as_str).flat_map(formatted_in) {
        all.entry(id).or_default().extend(names);
    }
    all
}

/// Whether `text` is written in `locale`'s own script, so an English text copied into a
/// translated catalog is caught. English and unknown locales need nothing, nor does a text with no
/// letters outside its placeholders (`{name}: {error}`).
fn in_script(locale: &str, text: &str) -> bool {
    let words: String = text.split('{').map(|part| part.split_once('}').map_or(part, |(_, rest)| rest)).collect();
    if !words.chars().any(char::is_alphabetic) {
        return true;
    }
    let any = |ranges: &[(char, char)]| text.chars().any(|c| ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&c)));
    match locale {
        "ar" => any(&[('\u{0600}', '\u{06ff}')]),
        "he" => any(&[('\u{0590}', '\u{05ff}')]),
        "ja" => any(&[('\u{3040}', '\u{30ff}'), ('\u{4e00}', '\u{9fff}')]),
        // Vietnamese writes its tones and vowels as Latin letters with diacritics; punctuation
        // such as `…` alone does not count.
        "vi" => any(&[('\u{00c0}', '\u{00d6}'), ('\u{00d8}', '\u{00f6}'), ('\u{00f8}', '\u{024f}'), ('\u{1e00}', '\u{1eff}')]),
        "zh" => any(&[('\u{4e00}', '\u{9fff}')]),
        _ => true,
    }
}

#[test]
fn the_scan_finds_the_ids_the_surfaces_request() {
    let ids = requested();
    // A scan that silently found nothing would make the guards below pass vacuously.
    for id in [
        "account.title",
        "account.sign_in",
        "account.sign_in_compare",
        "account.sign_in_enter",
        "account.use_another_device",
        "account.page_address",
        "account.delete_request",
        "rail.files",
        "ui.tickets_title",
        "ui.tickets_show",
        "ui.tickets_start_message",
        "ui.agent_chat_skill_plain",
        "ui.mastra_runtime_failed",
        "ai.prefs.direct_streaming",
        "ui.agent_chat_models_heading",
        "ui.dfm_check.title",
        "prefs.right_rail",
        "ui.files_move_to_recycle_bin",
        "ui.files_move_to_trash_macos",
        "ui.files_trash_unavailable",
    ] {
        assert!(ids.contains(id), "the scan missed {id}; found {ids:?}");
    }
    let formatted = formatted();
    // A notice formatted where it is shown (`Phrase::with`, #122) is read as a `format` call is.
    let with = formatted_in(r#"Phrase::with("ui.agent_chat_failed_start", [("error", Phrase::id("ui.ai_no_http"))])"#);
    assert_eq!(
        with.get("ui.agent_chat_failed_start").map(|n| n.iter().map(String::as_str).collect::<Vec<_>>()),
        Some(vec!["error"]),
        "the scan must read `Phrase::with` calls too"
    );
    assert_eq!(formatted.get("account.panel_held").map(|n| n.iter().map(String::as_str).collect::<Vec<_>>()), Some(vec!["held"]));
    assert_eq!(formatted.get("account.panel_balance").map(|n| n.iter().map(String::as_str).collect::<Vec<_>>()), Some(vec!["credits"]));
    assert_eq!(
        formatted.get("ui.tickets_start_message").map(|n| n.iter().map(String::as_str).collect::<Vec<_>>()),
        Some(vec!["id", "title"]),
        "the scan must read `trf` calls too"
    );
}

#[test]
fn every_requested_id_is_defined_in_english_and_every_complete_catalog() {
    let ids = requested();
    let mut missing = Vec::new();
    for locale in REQUIRED {
        let catalog = merged(locale);
        for id in &ids {
            match catalog.get(id) {
                None => missing.push(format!("{locale}: {id} is not defined")),
                Some(text) if text.trim().is_empty() => missing.push(format!("{locale}: {id} is empty")),
                Some(text) if text == id => missing.push(format!("{locale}: {id} is defined as its own id")),
                Some(text)
                    if !SAME_IN_EVERY_LANGUAGE.contains(&id.as_str())
                        && !RIGHT_WITHOUT_SCRIPT.contains(&(*locale, id.as_str(), text.as_str()))
                        && !in_script(locale, text) =>
                {
                    missing.push(format!("{locale}: {id} is not translated: {text:?}"))
                }
                Some(_) => {}
            }
        }
    }
    assert!(missing.is_empty(), "{} message(s) would show as raw ids:\n  {}", missing.len(), missing.join("\n  "));
}

#[test]
fn every_formatted_message_keeps_the_values_it_is_given() {
    let calls = formatted();
    let mut wrong = Vec::new();
    for locale in REQUIRED {
        let catalog = merged(locale);
        let shown = Locale::for_language(locale);
        for (id, names) in &calls {
            let Some(template) = catalog.get(id) else {
                wrong.push(format!("{locale}: {id} is not defined"));
                continue;
            };
            for name in names {
                if !template.contains(&format!("{{{name}}}")) {
                    wrong.push(format!("{locale}: {id} does not show {{{name}}}: {template:?}"));
                }
            }
            let values: Vec<(String, String)> = names.iter().map(|name| (name.clone(), format!("<{name} value>"))).collect();
            let args: Vec<(&str, &str)> = values.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
            let text = shown.format(id, &args);
            if text.contains('{') || text.contains(id.as_str()) {
                wrong.push(format!("{locale}: {id} renders as {text:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The acceptance case of #115: while a device sign-in waits, the instruction, the fallback and
/// its labels are readable in every required catalog. The code and the page address are provider
/// values shown as they are, not messages (#140).
#[test]
fn a_waiting_device_sign_in_has_translated_instructions() {
    for locale in REQUIRED {
        let shown = Locale::for_language(locale);
        for id in [
            "account.sign_in_compare",
            "account.sign_in_enter",
            "account.use_another_device",
            "account.page_address",
            "account.sign_in_browser",
            "account.open_page_again",
            "account.switch_same_account_hint",
            "account.copy_device_code",
            "account.device_code_copied",
            "account.sign_in_cancel",
        ] {
            assert_ne!(shown.text(id), id, "{locale}: {id}");
        }
    }
}

/// The widest line, in characters, that the account panel shows without wrapping. A proxy for
/// font metrics, calibrated on the panel's 288 px inner width, where about 30 Hebrew or Arabic
/// characters fit at the instruction's label size. Check a narrower surface in a real window
/// before it shows these messages.
const PANEL_LINE: usize = 30;

/// egui wraps a right-to-left line in stored order, so a wrapped Hebrew or Arabic sentence shows
/// its end above its start (see `crate::bidi`). The instructions are split with `\n` into lines
/// the account panel does not wrap.
#[test]
fn right_to_left_sign_in_instructions_stay_in_order_in_the_panel() {
    for locale in ["ar", "he"] {
        let catalog = merged(locale);
        for id in ["account.sign_in_compare", "account.sign_in_enter", "account.use_another_device", "account.page_address", "account.switch_same_account_hint"] {
            for line in catalog[id].lines() {
                assert!(line.chars().count() <= PANEL_LINE, "{locale}: {id} has a line the panel would wrap out of order: {line:?}");
            }
        }
    }
}

/// The `{name}` places in `text`.
fn placeholders(text: &str) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    let mut rest = text;
    while let Some((_, after)) = rest.split_once('{') {
        let Some((name, remaining)) = after.split_once('}') else { break };
        names.insert(name);
        rest = remaining;
    }
    names
}

/// A translation keeps exactly the places its English text has: a dropped one loses a value, an
/// extra one shows as a bare `{name}`.
#[test]
fn every_required_catalog_keeps_the_english_placeholders() {
    let english = merged("en");
    let mut wrong = Vec::new();
    for locale in REQUIRED.iter().filter(|locale| **locale != "en") {
        let catalog = merged(locale);
        for id in requested() {
            if let (Some(source), Some(text)) = (english.get(&id), catalog.get(&id))
                && placeholders(source) != placeholders(text)
            {
                wrong.push(format!("{locale}: {id} has {:?}, English has {:?}", placeholders(text), placeholders(source)));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The Tickets and Assistant pages fill these places themselves, so every required catalog must carry them.
#[test]
fn every_page_placeholder_is_in_every_required_catalog() {
    let ids = requested();
    let mut wrong = Vec::new();
    for (id, names) in PAGE_PLACEHOLDERS {
        assert!(ids.contains(*id), "{id} is no longer requested; update PAGE_PLACEHOLDERS");
        for locale in REQUIRED {
            let Some(text) = merged(locale).get(*id).cloned() else {
                wrong.push(format!("{locale}: {id} is not defined"));
                continue;
            };
            for name in *names {
                if !text.contains(&format!("{{{name}}}")) {
                    wrong.push(format!("{locale}: {id} does not show {{{name}}}: {text:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
