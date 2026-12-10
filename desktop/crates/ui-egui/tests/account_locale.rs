//! The account surfaces and the right rail must never show a raw message id (#115).
//!
//! The account menu, the start page's account summary, the title-bar chip and the right rail ask
//! the catalogs for `account.*` and `rail.*` ids. When no catalog defined them, the window showed
//! the ids themselves, so during a device sign-in it read `account.sign_in_code` instead of the
//! code and the address to enter it at.
//!
//! The ids are read from the source of those surfaces, so an id added there without an entry in
//! English and in every catalog delivered complete fails here. This is an integration test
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
];

/// The id families the surfaces own.
const PREFIXES: &[&str] = &["account.", "rail."];

/// The catalogs every id must be defined in: English and the catalogs `i18n.rs` lists as
/// delivered complete (`COMPLETE`), whose gaps no other guard can report here.
const REQUIRED: &[&str] = &["en", "ar", "he", "ja", "vi", "zh"];

type Catalog = BTreeMap<String, String>;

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
        assert!(path.exists(), "{surface} no longer exists; point SURFACES at where the account or rail UI moved");
        rust_files(&path, &mut files);
    }
    files.sort();
    files.iter().map(|path| std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).collect()
}

fn is_id_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'
}

/// Every string literal in `source` that is exactly an id of one of [`PREFIXES`].
fn ids_in(source: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for prefix in PREFIXES {
        let opening = format!("\"{prefix}");
        for (at, _) in source.match_indices(&opening) {
            let rest = &source[at + opening.len()..];
            let len = rest.find(|c: char| !is_id_char(c)).unwrap_or(rest.len());
            if len > 0 && rest[len..].starts_with('"') {
                ids.insert(format!("{prefix}{}", &rest[..len]));
            }
        }
    }
    ids
}

/// The ids of [`PREFIXES`] passed to `format("<id>", &[("<argument>", …), …])`, with the
/// argument names the call substitutes.
fn formatted_in(source: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut calls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (at, _) in source.match_indices("format(\"") {
        let rest = &source[at + "format(\"".len()..];
        let Some(end) = rest.find('"') else { continue };
        let id = &rest[..end];
        if !PREFIXES.iter().any(|prefix| id.starts_with(prefix)) {
            continue;
        }
        let after = rest[end + 1..].trim_start();
        let Some(args) = after.strip_prefix(',').map(str::trim_start).and_then(|a| a.strip_prefix("&[")) else { continue };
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
            let len = name.find(|c: char| !is_id_char(c)).unwrap_or(name.len());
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
/// translated catalog is caught. English and unknown locales need nothing.
fn in_script(locale: &str, text: &str) -> bool {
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
    for id in ["account.title", "account.sign_in", "account.sign_in_code", "account.sign_in_address", "account.delete_request", "rail.files"] {
        assert!(ids.contains(id), "the scan missed {id}; found {ids:?}");
    }
    let formatted = formatted();
    assert_eq!(formatted.get("account.sign_in_code").map(|n| n.iter().map(String::as_str).collect::<Vec<_>>()), Some(vec!["code"]));
    assert_eq!(formatted.get("account.sign_in_address").map(|n| n.iter().map(String::as_str).collect::<Vec<_>>()), Some(vec!["url"]));
}

#[test]
fn every_account_and_rail_id_is_defined_in_english_and_every_complete_catalog() {
    let ids = requested();
    let mut missing = Vec::new();
    for locale in REQUIRED {
        let catalog = merged(locale);
        for id in &ids {
            match catalog.get(id) {
                None => missing.push(format!("{locale}: {id} is not defined")),
                Some(text) if text.trim().is_empty() => missing.push(format!("{locale}: {id} is empty")),
                Some(text) if text == id => missing.push(format!("{locale}: {id} is defined as its own id")),
                Some(text) if !in_script(locale, text) => missing.push(format!("{locale}: {id} is not translated: {text:?}")),
                Some(_) => {}
            }
        }
    }
    assert!(missing.is_empty(), "{} account/rail message(s) would show as raw ids:\n  {}", missing.len(), missing.join("\n  "));
}

#[test]
fn every_formatted_account_message_keeps_the_values_it_is_given() {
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

/// The acceptance case of #115: while a device sign-in waits, the code and the address to enter
/// it at are readable in every required catalog.
#[test]
fn a_waiting_device_sign_in_shows_its_code_and_address() {
    for locale in REQUIRED {
        let shown = Locale::for_language(locale);
        let code = shown.format("account.sign_in_code", &[("code", "WDJB-MJHT")]);
        assert!(code.contains("WDJB-MJHT") && !code.contains("account."), "{locale}: {code}");
        let address = shown.format("account.sign_in_address", &[("url", "https://auth.example.test/activate")]);
        assert!(address.contains("https://auth.example.test/activate") && !address.contains("account."), "{locale}: {address}");
        for id in
            ["account.sign_in_waiting", "account.sign_in_browser", "account.copy_device_code", "account.sign_in_cancel", "account.sign_in_manually"]
        {
            assert_ne!(shown.text(id), id, "{locale}: {id}");
        }
    }
}

/// The widest line, in characters, that the account menu shows without wrapping. A proxy for
/// font metrics, calibrated on the menu's minimum width (about 190 px, where about 31 Hebrew or
/// Arabic characters fit); the Chat and Review prompts that show the same messages are wider.
/// Check a narrower surface in a real window before it shows these messages.
const MENU_LINE: usize = 30;

/// egui wraps a right-to-left line in stored order, so a wrapped Hebrew or Arabic sentence shows
/// its end above its start (see `crate::bidi`). The instructions beside the device code are split
/// with `\n` into lines the account menu does not wrap, and the address stands on its own line.
#[test]
fn right_to_left_sign_in_instructions_stay_in_order_in_the_menu() {
    for locale in ["ar", "he"] {
        let catalog = merged(locale);
        for id in ["account.sign_in_waiting", "account.sign_in_address"] {
            for line in catalog[id].lines() {
                assert!(line.chars().count() <= MENU_LINE, "{locale}: {id} has a line the menu would wrap out of order: {line:?}");
            }
        }
        assert!(catalog["account.sign_in_address"].lines().any(|line| line == "{url}"), "{locale}: the address must stand on its own line");
    }
}
