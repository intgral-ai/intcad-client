#![cfg(not(target_arch = "wasm32"))]

//! The folder-scope refusal also comes from a denied write (a theme or shortcut export), so the
//! sentence shown for it names no operation: it says a file outside the folders is needed, not
//! that the assistant could not read one. The refused theme export also has no "Theme export:"
//! fragment in front of it, and keeps the engine's own words only in the copied report.

use serde_json::json;
use solidcraft_ui_egui::scenario;

#[test]
fn a_refused_theme_export_reads_plainly() {
    let mut h = scenario::Harness::new();
    h.app.home.open = false;
    h.call("ui.prefs", json!({"theme": "dark", "open": "Interface"}));
    h.frames(2);
    // The theme carousel is at the top of the Interface page; page it into view first.
    for _ in 0..32 {
        let Some(page) = scenario::rect_of("dialog:page_body") else { break };
        if scenario::rect_of("prefs:theme_tile:dark").is_some_and(|tile| page.contains_rect(tile)) {
            break;
        }
        h.call("ui.scroll", json!({"x": page.center().x, "y": page.center().y, "delta": -100}));
        h.frames(20);
    }
    assert!(scenario::rect_of("prefs:theme_tile:dark").is_some(), "the dark theme tile is reachable");

    let (root, out) = (h.dir.join("root"), h.dir.join("out"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    let path = out.join("Dark.json");
    let answer = path.to_string_lossy().to_string();
    h.app.services.pick_save = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(answer.clone())))));
    let outside_text = out.to_string_lossy().to_string();
    let root_text = root.to_string_lossy().to_string();
    for (language, sentence) in [
        ("en", "This needs a file outside the folders the assistant may use."),
        ("zh", "这需要用到助手可使用的文件夹之外的文件。"),
    ] {
        h.app.preferences.language = language.to_string();
        h.app.status = None;
        h.frames(2);
        solidcraft_engine::io::vfs::scoped(Some(solidcraft_engine::io::vfs::PathScope::new([root.clone()])), || {
            h.step(&json!({"click": {"handle": "prefs:theme_tile:dark"}, "button": "right"})).unwrap();
            h.step(&json!({"click": {"handle": "menu:theme_export"}})).unwrap();
            h.frames(4);
        });
        let status = h.app.status.clone().map(|(text, ..)| text);
        assert_eq!(status.as_deref(), Some(sentence), "{language}: the refused export says it plainly");
        for technical in ["outside the folders this agent may use", "--allow-path", outside_text.as_str(), root_text.as_str(), "Dark.json"] {
            assert!(!status.as_deref().unwrap_or_default().contains(technical), "{language}: the status hides {technical:?}");
        }
    }
}
