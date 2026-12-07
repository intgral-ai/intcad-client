//! The command surface the desktop and CLI call for Work Items.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use intcad_project::command;
use intcad_project::project;
use intcad_project::project::tickets::Host;
use serde_json::json;
use solidcraft_engine::Session;

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn project() -> (PathBuf, Session) {
    let path = std::env::temp_dir().join(format!(
        "intcad-wi-cmd-{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(&path)
            .args(args)
            .env("LC_ALL", "C")
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "-q", "-b", "main", "."]);
    git(&["config", "user.name", "IntCAD Test"]);
    git(&["config", "user.email", "test@example.invalid"]);
    std::fs::write(path.join("Bracket.sc"), b"").unwrap();
    let made = project::attach(&path.join("Bracket.sc")).unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "project"]);
    let mut session = Session::default();
    session.path = Some(made.design.to_string_lossy().into_owned());
    (path, session)
}

#[test]
fn the_command_surface_creates_lists_comments_and_inspects() {
    let (path, mut session) = project();
    let host = Host { enabled: true, ..Default::default() };
    let created = command::execute(
        &mut session,
        &host,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Revise the bracket"}),
    )
    .unwrap()
    .unwrap();
    let id = created["item"]["id"].as_str().unwrap().to_string();
    assert_eq!(created["item"]["key"], "T01");
    assert!(created["branch"].as_str().unwrap().ends_with(&id));
    let listed = command::execute(&mut session, &host, "work_item.list", &json!({}))
        .unwrap()
        .unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed["items"][0]["id"], id);
    let committed = command::execute(
        &mut session,
        &host,
        "work_item.comment",
        &json!({"id": id, "actor": "alice", "text": "Clears the screw.", "action": "cb-1"}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(committed["recorded"], true);
    let inspected = command::execute(&mut session, &host, "work_item.inspect", &json!({"id": id}))
        .unwrap()
        .unwrap();
    assert_eq!(inspected["events"].as_array().unwrap().len(), 1);
    assert_eq!(inspected["events"][0]["text"], "Clears the screw.");
    let edited = command::execute(
        &mut session,
        &host,
        "work_item.edit",
        &json!({"id": id, "title": "Revised bracket", "seen": committed["commit"]}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(edited["item"]["title"], "Revised bracket");
    let recorded = command::execute(
        &mut session,
        &host,
        "work_item.commit",
        &json!({"message": "model and record", "changes": [{"path": "Bracket.sc", "text": "{}\n"}]}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(recorded["recorded"], true);
    let unchanged = command::execute(
        &mut session,
        &host,
        "work_item.commit",
        &json!({"message": "same", "changes": [{"path": "Bracket.sc", "text": "{}\n"}]}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(unchanged["recorded"], false);
    let refused = command::execute(
        &mut session,
        &host,
        "work_item.create",
        &json!({"kind": "epic", "title": "Nope"}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("not a Work Item kind"),
        "{refused}"
    );
    let _ = std::fs::remove_dir_all(&path);
}

#[test]
fn a_reported_pass_with_correct_input_pins_is_not_a_measured_pass() {
    let (path, mut session) = project();
    let host = Host { enabled: true, ..Default::default() };
    let created = command::execute(
        &mut session, &host, "work_item.create", &json!({"kind":"ticket", "title":"Check the bracket"}),
    ).unwrap().unwrap();
    let id = &created["item"]["id"];
    let reported = command::execute(
        &mut session, &host, "work_item.check",
        &json!({"item":id, "actor":"operator", "paths":["Bracket.sc"], "result":"pass", "measured":12.0}),
    ).unwrap().unwrap();
    assert_eq!(reported["status"], "reported_unverified");
    assert_eq!(reported["reportedResult"], "pass");
    assert!(reported.get("result").is_none());

    let inspected = command::execute(
        &mut session, &host, "work_item.inspect", &json!({"id":id}),
    ).unwrap().unwrap();
    assert_eq!(inspected["events"][0]["type"], "check_report");
    assert_eq!(inspected["events"][0]["check"]["result"], "pass");
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn initialization_command_requires_the_confirmation_from_its_preview() {
    let (path, mut session) = project();
    let host = Host { enabled: true, ..Default::default() };
    let refused = command::execute(&mut session, &host, "work_item.init", &json!({})).unwrap();
    assert!(refused.is_err());

    let preview = command::execute(&mut session, &host, "work_item.init_preview", &json!({})).unwrap().unwrap();
    let confirmation = preview["confirmation"].as_str().unwrap();
    let result = command::execute(
        &mut session, &host, "work_item.init", &json!({"confirmation": confirmation}),
    ).unwrap().unwrap();
    assert!(result["commit"].is_string());
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn work_items_stay_behind_the_part_tickets_switch() {
    let (_path, mut session) = project();
    let host = Host::default();
    let refused = command::execute(&mut session, &host, "work_item.list", &json!({})).unwrap().unwrap_err();
    assert!(refused.to_string().contains("switched off"), "{refused}");
}
