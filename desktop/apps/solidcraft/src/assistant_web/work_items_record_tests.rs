//! T3: a save in a Work Items project records one local commit through the adoption path,
//! without changing the document, its undo history or its dirty state. Real Git; a headless
//! native owner. The Work Items page's record status, saved-changes banner and narrow IPC
//! routes are exercised through the same host functions the WebView calls.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use intcad_entitlement::Refusal;
use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_ui_egui::{self as ui, account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView}};

use super::SolveApp;

struct Account;
impl AccountPort for Account {
    fn view(&self) -> AccountView {
        AccountView { signed_in: true, account_label: Some("alice".into()), ..AccountView::signed_out() }
    }
    fn refresh_status(&mut self) -> Result<AccountView, Refusal> { Ok(self.view()) }
    fn delete_account_guide(&self) -> DeleteAccountGuide { DeleteAccountGuide { help_url: "", steps: &[] } }
    fn own_model_view(&self) -> Option<OwnModelView> { None }
    fn begin_device_code(&self) -> Result<DeviceCode, Refusal> { unreachable!() }
    fn sign_in(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn sign_out(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn switch_account(&mut self) -> Result<(), Refusal> { unreachable!() }
    fn take_lifecycle_event(&mut self) -> Option<ui::account::LifecycleEvent> { None }
}

struct Host {
    app: SolveApp,
    ctx: egui::Context,
    root: PathBuf,
    design: PathBuf,
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Host {
    fn new(label: &str) -> Self {
        Self::with_identity(label, true, true)
    }

    fn signed_out(label: &str) -> Self {
        Self::with_identity(label, true, false)
    }

    fn with_identity(label: &str, identity: bool, signed_in: bool) -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "intcad-record-host-{label}-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git").current_dir(&root).args(args).output().unwrap();
            assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
            output
        };
        git(&["init", "-qb", "main"]);
        if identity {
            git(&["config", "user.name", "Work Items Record Test"]);
            git(&["config", "user.email", "record@example.invalid"]);
        }
        let design = root.join("Box.sc");
        let mut session = Session::default();
        session.execute("solid.box", &json!({"length": 2, "width": 3, "height": 4})).unwrap();
        std::fs::write(&design, solidcraft_engine::io::write_design(&session.doc)).unwrap();
        std::fs::write(root.join("notes.txt"), b"baseline notes\n").unwrap();
        intcad_project::project::attach(&design).unwrap();
        git(&["add", "-A"]);
        if identity {
            git(&["commit", "-qm", "baseline"]);
        } else {
            git(&["-c", "user.name=Baseline", "-c", "user.email=baseline@example.invalid", "commit", "-qm", "baseline"]);
        }
        session.path = Some(design.to_string_lossy().into_owned());
        session.mark_saved();
        let mut app = SolveApp::new(session, Default::default());
        if signed_in {
            app.account = ui::account::State::with_port(Box::new(Account));
        }
        app.home.open = false;
        app.preferences.part_tickets = true;
        app.preferences.right_rail = true;
        app.preferences.right_rail_open = "tickets".into();
        ui::tickets::set_host(&mut app, true);
        ui::tickets::pass_host(&mut app);
        Self { app, ctx: egui::Context::default(), root, design }
    }

    fn git_text(&self, args: &[&str]) -> String {
        let output = std::process::Command::new("git").current_dir(&self.root).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn head(&self) -> String { self.git_text(&["rev-parse", "HEAD"]) }
    fn count(&self) -> usize { self.git_text(&["rev-list", "--count", "HEAD"]).parse().unwrap() }
    fn relative(&self) -> String { self.design.strip_prefix(&self.root).unwrap().to_string_lossy().into_owned() }

    fn save(&mut self, command: &'static str, params: Value) {
        if ui::save_job::start(&mut self.app, command, params) {
            ui::save_job::tick(&mut self.app, true);
        }
        self.wait_record();
    }

    fn wait_record(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            ui::save_job::tick_record(&mut self.app, false);
            if !ui::save_job::record_busy(&self.app) {
                break;
            }
            assert!(Instant::now() < deadline, "the record worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn state(&mut self) -> Value {
        ui::tickets::pass_host(&mut self.app);
        serde_json::from_str(&ui::tickets::page_state(&mut self.app)).unwrap()
    }

    fn context(&mut self) -> String {
        self.state()["workItemsContext"].as_str().unwrap().to_string()
    }

    fn send(&mut self, payload: Value) -> Result<(), String> {
        ui::tickets::receive(&mut self.app, &self.ctx, &payload.to_string())
    }

    fn change_design(&mut self) {
        self.app.session.execute("solid.sphere", &json!({"diameter": 4})).unwrap();
    }

    fn commit_paths(&self, commit: &str) -> Vec<String> {
        self.git_text(&["diff-tree", "--no-commit-id", "-r", "--name-only", commit])
            .lines().map(str::to_string).collect()
    }

    fn show_bytes(&self, spec: &str) -> Vec<u8> {
        let output = std::process::Command::new("git").current_dir(&self.root).args(["show", spec]).output().unwrap();
        assert!(output.status.success(), "git show {spec}: {}", String::from_utf8_lossy(&output.stderr));
        output.stdout
    }
}

#[test]
fn record_ctrl_s_save_commits_the_saved_design_without_touching_the_document() {
    let mut host = Host::new("ctrl-s");
    let base = host.count();
    let undo = host.app.session.undo.len();
    let features = host.app.session.doc.features.len();
    host.change_design();
    let undo_after_change = host.app.session.undo.len();
    assert!(undo_after_change > undo);

    host.save("file.save", json!({}));

    assert_eq!(host.count(), base + 1, "one commit on the open branch");
    assert_eq!(host.commit_paths("HEAD"), vec![host.relative()], "exactly the design path");
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "recorded", "{state}");
    assert_eq!(state["workItemsRecord"]["commit"], host.head());
    assert!(host.app.status.as_ref().is_some_and(|(text, _, error)| !*error && text.contains("Recorded locally")),
        "{:?}", host.app.status);
    assert!(!host.app.session.is_dirty(), "the save still leaves the design saved");
    assert_eq!(host.app.session.undo.len(), undo_after_change, "record never edits undo history");
    assert_eq!(host.app.session.doc.features.len(), features + 1);
    assert_eq!(host.git_text(&["status", "--porcelain", "--untracked-files=no"]), "");
}

#[test]
fn record_save_as_into_the_project_records_and_outside_records_nothing() {
    let mut host = Host::new("save-as");
    let base = host.count();
    let second = host.root.join("Other.sc");
    host.save("file.save_as", json!({"path": second.to_string_lossy(), "overwrite": true}));
    assert_eq!(host.count(), base + 1);
    assert_eq!(host.commit_paths("HEAD"), vec!["Other.sc".to_string()]);
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");

    let mut outside_host = Host::new("outside");
    let outside_root = outside_host
        .root
        .parent()
        .unwrap()
        .join(format!("intcad-record-outside-{}-{}", std::process::id(), outside_host.root.file_name().unwrap().to_string_lossy()));
    std::fs::create_dir_all(&outside_root).unwrap();
    let outside = outside_root.join("Free.sc");
    let before = outside_host.count();
    outside_host.save("file.save_as", json!({"path": outside.to_string_lossy(), "overwrite": true}));
    assert_eq!(outside_host.count(), before, "a save outside Work Items records nothing");
    assert!(ui::save_job::record_status(&outside_host.app).is_none(), "no extra record status outside a repository");
    let _ = std::fs::remove_dir_all(&outside_root);
}

#[test]
fn record_two_quick_saves_never_lose_the_last_save() {
    let mut host = Host::new("two-saves");
    let base = host.count();
    host.change_design();
    assert!(ui::save_job::start(&mut host.app, "file.save", json!({})));
    ui::save_job::tick(&mut host.app, true);
    // Start the second save before waiting for the first record: at least one is still queued.
    host.change_design();
    assert!(ui::save_job::start(&mut host.app, "file.save", json!({})));
    ui::save_job::tick(&mut host.app, true);
    host.wait_record();

    let count = host.count();
    assert!(count >= base + 1, "at least the last save is recorded");
    assert!(count <= base + 2, "each save records at most one commit");
    let bytes = std::fs::read(&host.design).unwrap();
    assert_eq!(host.show_bytes(&format!("HEAD:{}", host.relative())), bytes, "the final branch tree holds the final file");
    assert_eq!(host.git_text(&["status", "--porcelain", "--untracked-files=no"]), "");
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");
}

#[test]
fn record_failure_keeps_the_save_and_retry_records_after_the_other_change_is_removed() {
    let mut host = Host::new("failure");
    let base = host.count();
    let notes = host.root.join("notes.txt");
    let baseline_notes = std::fs::read(&notes).unwrap();
    std::fs::write(&notes, b"unrelated change\n").unwrap();
    host.change_design();
    host.save("file.save", json!({}));

    assert!(!host.app.session.is_dirty(), "the save itself succeeded");
    assert!(host.app.session.log.iter().any(|line| line.contains("Save")), "{:?}", host.app.session.log);
    assert_eq!(host.count(), base, "nothing was recorded while another tracked file was modified");
    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
    let reason = state["workItemsRecord"]["reason"].as_str().unwrap();
    assert!(reason.contains("notes.txt"), "{reason}");
    assert_eq!(state["workItemsRecord"]["retryable"], true);
    assert!(ui::tickets::work_items_unrecorded(&host.app).contains(&"notes.txt".to_string()));

    std::fs::write(&notes, baseline_notes).unwrap();
    ui::save_job::retry_record(&mut host.app).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base + 1, "Retry records after the other change is fixed");
    assert_eq!(host.commit_paths("HEAD"), vec![host.relative()]);
}

#[test]
fn record_missing_identity_offers_the_identity_form_and_records_after_it() {
    let global = std::env::temp_dir().join(format!("intcad-record-identity-{}", std::process::id()));
    std::fs::create_dir_all(&global).unwrap();
    let global = global.join("gitconfig");
    std::fs::write(&global, "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "assistant_web::work_items_record_tests::record_missing_identity_child", "--nocapture", "--test-threads=1"])
        .env("INTCAD_RECORD_IDENTITY_CHILD", "1")
        .env("GIT_CONFIG_GLOBAL", &global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_AUTHOR_NAME")
        .env_remove("GIT_AUTHOR_EMAIL")
        .env_remove("GIT_COMMITTER_NAME")
        .env_remove("GIT_COMMITTER_EMAIL")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "the isolated identity test failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
}

#[test]
fn record_missing_identity_child() {
    if std::env::var_os("INTCAD_RECORD_IDENTITY_CHILD").is_none() {
        return;
    }
    let global = PathBuf::from(std::env::var_os("GIT_CONFIG_GLOBAL").expect("the parent names an empty global configuration"));
    let before = std::fs::read(&global).unwrap();
    let mut host = Host::with_identity("identity", false, true);
    let base = host.count();
    host.change_design();
    host.save("file.save", json!({}));
    assert_eq!(host.count(), base, "no identity means no commit");

    let state = host.state();
    assert_eq!(state["workItemsRecord"]["status"], "notRecorded", "{state}");
    assert_eq!(state["workItemsRecord"]["identity"], true, "{state}");
    let reason = state["workItemsRecord"]["reason"].as_str().unwrap();
    assert!(reason.to_ascii_lowercase().contains("identity"), "{reason}");

    ui::new_project_baseline::open_identity(&mut host.app, &host.root);
    let mut baseline = host.app.new_project_baseline.take().expect("the identity form is open");
    assert!(baseline.identity_only && baseline.needs_identity);
    assert!(!baseline.ready(), "the form waits for both fields");
    baseline.name = "Local Person".into();
    baseline.email = "local@example.invalid".into();
    assert!(baseline.ready());
    baseline.confirm().unwrap();
    ui::save_job::after_identity(&mut host.app);
    host.wait_record();

    assert_eq!(host.count(), base + 1, "the pending save records after the identity is written");
    assert_eq!(host.git_text(&["config", "--local", "user.name"]), "Local Person");
    assert_eq!(host.git_text(&["config", "--local", "user.email"]), "local@example.invalid");
    assert_eq!(std::fs::read(&global).unwrap(), before, "the global configuration is untouched");
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");
}

#[test]
fn record_reopen_banner_lists_saved_changes_and_record_now_commits() {
    let mut host = Host::new("banner");
    let base = host.count();
    // A design written outside the app (a crash between save and record has the same shape).
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 5})).unwrap();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let file_before = std::fs::read(&host.design).unwrap();

    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]), "{state}");
    assert!(ui::tickets::work_items_unrecorded(&host.app).contains(&host.relative()));

    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_inspect","context":context})).unwrap();
    let state = host.state();
    let entry = &state["workItemsUnrecorded"]["inspect"][0];
    assert_eq!(entry["path"], host.relative());
    assert_ne!(entry["base"], Value::Null);
    assert_ne!(entry["current"], Value::Null);
    assert_ne!(entry["base"], entry["current"], "the inspected blobs differ");
    assert_eq!(host.count(), base, "Inspect writes nothing");
    assert_eq!(std::fs::read(&host.design).unwrap(), file_before);

    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base + 1, "Record now adopts the current bytes");
    assert_eq!(host.commit_paths("HEAD"), vec![host.relative()]);
    let state = host.state();
    assert!(state["workItemsUnrecorded"]["paths"].as_array().unwrap().is_empty(), "{state}");
    assert!(ui::tickets::work_items_unrecorded(&host.app).is_empty());
    assert_eq!(state["workItemsRecord"]["status"], "recorded");
}

#[test]
fn record_interrupted_adoption_journal_is_recovered_without_a_second_commit() {
    let mut host = Host::new("journal");
    let base = host.count();
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let head = host.head();
    let old_object = git.text(&["rev-parse", &format!("HEAD:{}", host.relative())]).unwrap();
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 6})).unwrap();
    let bytes = solidcraft_engine::io::write_design(&changed.doc);
    std::fs::write(&host.design, &bytes).unwrap();
    let object = git.write_blob(&bytes).unwrap();
    let journal = json!({
        "kind": "adoption",
        "action": "adoptiontest",
        "branch": "main",
        "base": head,
        "commit": null,
        "tree": null,
        "paths": [{
            "path": host.relative(),
            "new_sha256": "0".repeat(64),
            "old_exists": true,
            "object": object,
            "old_object": old_object,
            "old_mode": "100644",
        }],
        "started_unix_nanos": 0,
    });
    let journal_dir = git.private("journal").unwrap();
    std::fs::write(journal_dir.join("adoptiontest.json"), serde_json::to_vec(&journal).unwrap()).unwrap();

    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]), "{state}");
    assert!(state["workItemsUnrecorded"]["manual"].as_array().unwrap().is_empty(), "{state}");
    assert!(!journal_dir.join("adoptiontest.json").exists(), "recover finished the journal");
    assert_eq!(host.count(), base, "recovery never makes a second commit");
    assert!(ui::save_job::record_status(&host.app).is_none(), "recovery is not a save status");

    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base + 1);
    assert_eq!(host.commit_paths("HEAD"), vec![host.relative()]);
}

#[test]
fn record_third_result_editor_save_never_records() {
    let mut host = Host::new("third-editor");
    let base = host.count();
    let scratch = host.root.join("Scratch.sc");
    let mut session = host.app.session.scratch();
    session.execute("solid.box", &json!({"length": 8, "width": 8, "height": 8})).unwrap();
    std::fs::write(&scratch, solidcraft_engine::io::write_design(&session.doc)).unwrap();
    host.app.session.path = Some(scratch.to_string_lossy().into_owned());
    host.app.session.mark_saved();
    host.app.bind_work_item_editor(scratch.to_string_lossy().into_owned());
    host.save("file.save", json!({}));
    assert_eq!(host.count(), base, "the third-result editor's scratch model never records");
    assert!(ui::save_job::record_status(&host.app).is_none());
}

#[test]
fn record_page_ipc_requires_a_signed_in_host_and_record_now_records() {
    let mut signed_out = Host::signed_out("ipc-out");
    let mut changed = signed_out.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    std::fs::write(&signed_out.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let context = signed_out.context();
    let base = signed_out.count();
    let error = signed_out.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap_err();
    assert!(error.contains("sign in"), "{error}");
    let error = signed_out.send(json!({"type":"ticket_work_items_record_retry","context":context})).unwrap_err();
    assert!(error.contains("sign in"), "{error}");
    signed_out.wait_record();
    assert_eq!(signed_out.count(), base, "a signed-out page cannot record");

    let mut host = Host::new("ipc-in");
    let base = host.count();
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 3})).unwrap();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base + 1);
    assert_eq!(host.state()["workItemsRecord"]["status"], "recorded");
}

#[test]
fn record_manual_recovery_shows_its_directory_without_record_now() {
    let mut host = Host::new("manual");
    let git = intcad_project::work_items::Git::open(&host.root).unwrap();
    let mut changed = host.app.session.scratch();
    changed.execute("solid.sphere", &json!({"diameter": 7})).unwrap();
    std::fs::write(&host.design, solidcraft_engine::io::write_design(&changed.doc)).unwrap();
    let old_object = git.text(&["rev-parse", &format!("HEAD:{}", host.relative())]).unwrap();
    let object = git.write_blob(&std::fs::read(&host.design).unwrap()).unwrap();
    let journal = json!({
        "kind": "adoption",
        "action": "manualtest",
        "branch": "main",
        "base": "0".repeat(40),
        "commit": null,
        "tree": null,
        "paths": [{
            "path": host.relative(),
            "new_sha256": "0".repeat(64),
            "old_exists": true,
            "object": object,
            "old_object": old_object,
            "old_mode": "100644",
        }],
        "started_unix_nanos": 0,
    });
    let journal_dir = git.private("journal").unwrap();
    std::fs::write(journal_dir.join("manualtest.json"), serde_json::to_vec(&journal).unwrap()).unwrap();

    let state = host.state();
    let manual = state["workItemsUnrecorded"]["manual"].as_array().unwrap();
    assert!(!manual.is_empty(), "an ambiguous recovery keeps and shows its directory: {state}");
    let directory = manual[0].as_str().unwrap();
    assert!(directory.ends_with("recovery/manualtest"), "{directory}");
    assert!(std::path::Path::new(directory).is_dir());
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([host.relative()]), "the saved bytes are still offered");
    assert!(!journal_dir.join("manualtest.json").exists(), "the journal was archived");
}

/// Contract update: `unrecorded_changes` will list only tracked modifications. T2's current
/// worktree still lists untracked `.json` files, so this test stays RED until the T2 fix is
/// cherry-picked; it is not weakened.
#[test]
fn record_untracked_notes_json_is_never_listed_or_recorded() {
    let mut host = Host::new("untracked");
    let notes = host.root.join("notes.json");
    std::fs::write(&notes, b"{\"secret\":\"never commit me\"}\n").unwrap();
    let state = host.state();
    assert_eq!(state["workItemsUnrecorded"]["paths"], json!([]), "an untracked JSON file is not a saved design");
    let base = host.count();
    let context = host.context();
    host.send(json!({"type":"ticket_work_items_record_now","context":context})).unwrap();
    host.wait_record();
    assert_eq!(host.count(), base, "Record now cannot commit an untracked JSON file");
    assert!(!host.git_text(&["ls-tree", "-r", "--name-only", "HEAD"]).lines().any(|path| path == "notes.json"));
}
