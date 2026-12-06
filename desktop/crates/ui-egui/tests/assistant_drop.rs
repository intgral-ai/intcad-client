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

#[test]
fn dragging_files_from_the_tree_attaches_without_editing_the_design() {
    use egui::{Event, Modifiers, PointerButton, Pos2};
    use solidcraft_ui_egui::scenario::{Harness, rect_of};

    let mut scene = Harness::new();
    scene.app.home.open = false;
    scene.app.preferences.right_rail = true;
    scene.app.preferences.right_rail_open = "files".into();
    scene.app.preferences.agent_chat_centre = true;
    scene.app.agent_chat.open = true;
    web::set_host(&mut scene.app, true);

    let text = scene.dir.join("context.txt");
    let cad = scene.dir.join("reference.step");
    std::fs::write(&text, "Thickness: 2 mm").unwrap();
    std::fs::write(&cad, "Referenced CAD fixture").unwrap();
    assert_eq!(
        scene.call("ui.files", json!({"root": scene.dir}))["ok"],
        true
    );
    let revision = scene.app.session.design_revision();

    let button = |pos: Pos2, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for name in ["context.txt", "reference.step"] {
        let source = rect_of(&format!("files:row:{name}")).unwrap().center();
        let target = rect_of("agent_chat:web").unwrap().center();
        scene.frame_with(vec![Event::PointerMoved(source)]);
        scene.frame_with(vec![button(source, true)]);
        scene.frame_with(vec![Event::PointerMoved(target)]);
        assert!(rect_of("agent_chat:drop_hint").is_some());
        assert!(web::placement(&mut scene.app, &scene.ctx).is_none());
        scene.frame_with(vec![button(target, false)]);
    }
    assert_eq!(
        status(&scene.app)["attachments"],
        json!(["context.txt", "reference.step"])
    );
    assert!(text.is_file() && cad.is_file());
    assert_eq!(scene.app.session.design_revision(), revision);
}
