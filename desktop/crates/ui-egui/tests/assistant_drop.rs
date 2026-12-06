#![cfg(not(target_arch = "wasm32"))]

use serde_json::json;
use solidcraft_ui_egui::{
    SolveApp,
    agent_chat::{status, web},
};

#[test]
fn dropped_text_waits_as_a_removable_attachment() {
    let mut app = SolveApp::new(Default::default(), Default::default());
    app.preferences.language = "en".into();
    let ctx = egui::Context::default();
    let drop_text = |app: &mut SolveApp, text: &str| {
        web::act(
            app,
            &ctx,
            &json!({"type": "drop_text", "text": text}).to_string(),
        )
        .unwrap();
    };
    drop_text(&mut app, "  \n");
    drop_text(&mut app, &"x".repeat(64_001));
    assert_eq!(status(&app)["attachments"], json!([]));

    drop_text(&mut app, "Width: 42 mm\n\u{539a}\u{5ea6}: 2 mm");
    let page: serde_json::Value = serde_json::from_str(&web::state(&mut app)).unwrap();
    assert_eq!(page["attachments"][0]["name"], "Selected text");
    assert_eq!(status(&app)["pending"], json!([]));
    web::act(&mut app, &ctx, r#"{"type":"remove_file","index":0}"#).unwrap();
    assert_eq!(status(&app)["attachments"], json!([]));
}
