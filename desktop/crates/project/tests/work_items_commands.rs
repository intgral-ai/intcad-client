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
fn integration_command_resumes_only_the_named_checkpoint() {
    let (path, mut session) = project();
    let host = Host { enabled: true, ..Default::default() };
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let item = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let definition = intcad_project::work_items::Item::new(item.into(), "ticket", "Bracket".into());
    let item_path = intcad_project::work_items::Item::path(item);
    let full = path.join(&item_path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, intcad_project::work_items::format::item_bytes(&definition).unwrap()).unwrap();
    git.text(&["add", "--", &item_path]).unwrap();
    let write = |text: &[u8]| {
        for name in ["first.txt", "second.txt"] { std::fs::write(path.join(name), text).unwrap(); }
        git.text(&["add", "--", "first.txt", "second.txt"]).unwrap();
        git.text(&["commit", "-qm", "write both files"]).unwrap();
    };
    write(b"base\n");
    git.text(&["checkout", "-qb", "incoming"]).unwrap();
    write(b"incoming\n");
    let source = git.resolve("HEAD").unwrap();
    git.text(&["checkout", "-q", "main"]).unwrap();
    write(b"current\n");
    let target = git.resolve("HEAD").unwrap();
    let begin = json!({"source":"incoming", "target":"main", "item":item});
    let (foreign_path, _) = project();
    let foreign = intcad_project::work_items::Git::open(&foreign_path).unwrap();
    let foreign_before = foreign.text(&["worktree", "list", "--porcelain"]).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "resume_checkpoint_in_child", "--nocapture"])
        .env("INTCAD_TEST_RESUME_ROOT", &path).env_remove("INTCAD_TEST_RESUME_ID")
        .env("GIT_COMMON_DIR", foreign.git_dir())
        .output().unwrap();
    let output = String::from_utf8(child.stdout).unwrap();
    assert!(child.status.success(), "{output}\n{}", String::from_utf8_lossy(&child.stderr));
    let isolated: serde_json::Value = serde_json::from_str(output.lines()
        .find_map(|line| line.strip_prefix("RESUMED: ")).unwrap()).unwrap();
    assert_eq!(isolated["conflicts"].as_array().unwrap().len(), 2);
    let cancel = json!({"integrationId":isolated["integrationId"]});
    command::execute(&mut session, &host, "work_item.integrate_cancel", &cancel).unwrap().unwrap();
    assert_eq!(foreign.text(&["worktree", "list", "--porcelain"]).unwrap(), foreign_before);
    std::fs::remove_dir_all(foreign_path).unwrap();
    let started = command::execute(&mut session, &host, "work_item.integrate", &begin).unwrap().unwrap();
    assert_eq!(started["conflicts"].as_array().unwrap().len(), 2);
    let id = started["integrationId"].as_str().expect("pending conflicts need a session ID");
    let mut reopened = Session::default();
    reopened.path = session.path.clone();
    let run = |session: &mut Session, p| command::execute(session, &host, "work_item.integrate", &p).unwrap();
    assert!(run(&mut reopened, json!({"integrationId":id, "source":"incoming", "target":"main"})).is_err());
    assert!(run(&mut reopened, json!({"integrationId":id, "item":"substituted"})).is_err());
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "resume_checkpoint_in_child", "--nocapture"])
        .env("INTCAD_TEST_RESUME_ROOT", &path).env("INTCAD_TEST_RESUME_ID", id)
        .output().unwrap();
    let output = String::from_utf8(child.stdout).unwrap();
    assert!(child.status.success(), "{output}\n{}", String::from_utf8_lossy(&child.stderr));
    let partial: serde_json::Value = serde_json::from_str(output.lines()
        .find_map(|line| line.strip_prefix("RESUMED: ")).expect("child returned a checkpoint reply")).unwrap();
    assert_eq!(partial["integrationId"], id);
    assert_eq!(partial["conflicts"].as_array().unwrap().len(), 1);
    assert_eq!(partial["conflicts"][0]["path"], "second.txt");
    git.text(&["update-ref", "refs/heads/incoming", &target, &source]).unwrap();
    let stale = run(&mut reopened, json!({"integrationId":id})).unwrap_err();
    assert!(stale.to_string().contains("moved"), "{stale}");
    git.text(&["update-ref", "refs/heads/incoming", &source, &target]).unwrap();
    let done = run(&mut reopened, json!({"integrationId":id, "resolutions":[{"path":"second.txt","choice":"current"}]})).unwrap();
    let commit = done["commit"].as_str().unwrap();
    let review = git.git_dir().join("intcad-work-items/reviews").join(format!("{}.json", done["review"].as_str().unwrap()));
    let frozen: serde_json::Value = serde_json::from_slice(&std::fs::read(review).unwrap()).unwrap();
    assert_eq!(frozen["item"], item, "the item was fixed at start and omitted on resume");
    assert_eq!(git.parents(commit).unwrap(), [target.clone(), source.clone()]);
    assert_eq!(git.blob(commit, "first.txt").unwrap().unwrap(), b"incoming\n");
    assert_eq!(git.resolve("refs/heads/main").unwrap(), target);
    assert_eq!(git.resolve("refs/heads/incoming").unwrap(), source);

    let stopped = run(&mut reopened, begin).unwrap();
    let stop_id = &stopped["integrationId"];
    let result = command::execute(&mut reopened, &host, "work_item.integrate_cancel", &json!({"integrationId":stop_id})).unwrap().unwrap();
    assert_eq!(result["cancelled"], true);
    assert!(run(&mut reopened, json!({"integrationId":stop_id})).is_err());
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
#[ignore = "run in a fresh process by integration_command_resumes_only_the_named_checkpoint"]
fn resume_checkpoint_in_child() {
    let path = PathBuf::from(std::env::var_os("INTCAD_TEST_RESUME_ROOT").unwrap());
    let mut session = Session::default();
    session.path = Some(path.join("Bracket.sc").to_string_lossy().into_owned());
    let host = Host { enabled: true, ..Default::default() };
    let request = match std::env::var("INTCAD_TEST_RESUME_ID") {
        Ok(id) => json!({"integrationId":id, "resolutions":[{"path":"first.txt","choice":"incoming"}]}),
        Err(_) => json!({"source":"incoming", "target":"main"}),
    };
    let reply = command::execute(&mut session, &host, "work_item.integrate", &request).unwrap().unwrap();
    println!("RESUMED: {reply}");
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
