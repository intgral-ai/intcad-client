use super::*;
use intcad_project::project::{self, tickets};
use std::collections::BTreeSet;

const SIGN_IN: &str = "Sign in to make changes";

const WRITES: &[&str] = &[
    "ticket_confirm", "ticket_decline", "ticket_start", "ticket_work_myself", "ticket_done",
    "ticket_set_state", "ticket_delete", "ticket_purge", "ticket_void", "ticket_goal_void",
    "ticket_goal_restore", "ticket_restore", "ticket_create", "ticket_edit", "ticket_waits",
    "ticket_assign_parts", "ticket_attach", "ticket_comment", "ticket_comment_attach",
    "ticket_work_items_setup", "ticket_work_items_identity", "ticket_work_items_create_project",
    "ticket_work_items_set_destination", "ticket_work_items_request_respond",
    "ticket_work_items_decision_choose",
    "ticket_work_items_delegate_goal", "ticket_work_items_resume_goal", "ticket_work_items_requirement_write",
    "ticket_work_items_continue_goal",
    "ticket_work_items_create", "ticket_work_items_edit", "ticket_work_items_comment",
    "ticket_work_items_requirement_add", "ticket_work_items_compare", "ticket_work_items_compare_choose", "ticket_work_items_compare_prepare",
    "ticket_work_items_compare_publish", "ticket_work_items_delivery_open", "ticket_work_items_delivery_confirm",
    "ticket_work_items_third_open", "ticket_work_items_third_import",
    "ticket_work_items_contribution_start", "ticket_work_items_goal_confirm",
    "ticket_work_items_goal_accept_review", "ticket_work_items_accept_deliver",
    "ticket_work_items_accept_later", "ticket_work_items_accept_decline",
    "ticket_work_items_delivery_change_confirm", "ticket_work_items_record_retry", "ticket_work_items_record_now",
    "ticket_work_items_recovery_run", "ticket_work_items_lock_recover", "ticket_work_items_recovery_force",
    "ticket_work_items_recovery_restore", "ticket_work_items_recovery_keep", "ticket_work_items_recovery_discard",
];

fn setup(legacy: bool) -> (ProjectFixture, Harness) {
    let mut project = project_fixture("r23-page");
    if legacy {
        // Use a fresh project with a plain Git repository, without any Work Items baseline.
        let made = project::create(&project.base, "Legacy", "Legacy").unwrap();
        project.root = made.project.root().to_path_buf();
        project.design = made.design;
        git_text(&project.root, &["init", "-q"]);
        git_text(&project.root, &["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
            "commit", "--allow-empty", "-qm", "Legacy fixture"]);
        let person = tickets::Person { account: "synthetic-account".into(), name: "Fixture".into() };
        let by = tickets::Who::of(tickets::Actor::Person, Some(&person));
        tickets::create(&project.root, tickets::Draft { title: "Legacy ticket".into(), ..Default::default() }, &by, &tickets::Limit::default()).unwrap();
        tickets::create_goal(&project.root, tickets::NewGoal {
            title: "Legacy goal".into(), request: "Make a bracket".into(), ..Default::default()
        }, &by).unwrap();
    }
    let mut h = project_app(Who::SignedOut, &project);
    h.app.preferences.language = "en".into();
    assert_eq!(page(&mut h)["workItems"].is_null(), legacy);
    (project, h)
}

fn page(h: &mut Harness) -> Value {
    serde_json::from_str(&ui::tickets::page_state(&mut h.app)).unwrap()
}

fn receive(h: &mut Harness, mut message: Value) -> Result<(), String> {
    if message.get("activation").is_none() {
        message["activation"] = page(h)["ticketActivation"].clone();
    }
    ui::tickets::receive(&mut h.app, &h.ctx, &message.to_string())
}

#[test]
fn every_page_write_stops_at_the_signed_out_door() {
    for legacy in [true, false] {
        let (project, mut h) = setup(legacy);
        let state = page(&mut h);
        let ticket = tickets::load(&project.root, "T-1").unwrap();
        let mut failures = Vec::new();
        for (index, kind) in WRITES.iter().copied().chain(["ticket_future_write", "goal_future_write"]).enumerate() {
            let ask = index + 1;
            let message = json!({
                "type":kind, "ask":ask, "context":state["workItemsContext"],
                "id": if kind.starts_with("ticket_goal_") { "G-1" } else { "T-1" },
                "revision":ticket.revision, "text":"A comment", "title":"Another ticket",
                "reason":"No longer needed", "to":"blocked", "waits":[], "request":"new-request",
            });
            let before = project_evidence(&project.root);
            let result = receive(&mut h, message);
            let after = page(&mut h);
            let expected = json!({"kind":"sign_in_to_make_changes"});
            if result.as_ref().err().map(String::as_str) != Some(SIGN_IN) || after["refusal"] != expected
                || after["answered"].as_array().unwrap().last().is_none_or(|a| a["ask"] != ask || a["ok"] != false)
            {
                failures.push(format!("{kind}: {result:?}; refusal={}", after["refusal"]));
            }
            if project_evidence(&project.root) != before {
                failures.push(format!("{kind}: project changed"));
            }
        }
        assert!(failures.is_empty(), "legacy={legacy}:\n{}", failures.join("\n"));
    }
}

#[test]
fn every_page_write_requires_the_activation_of_its_writer() {
    let (project, mut h) = setup(false);
    install(&mut h.app, Who::SignedIn);
    let old = page(&mut h);
    h.app.account = ui::account::State::with_port(Box::new(Account {
        view: AccountView { signed_in: true, account_label: Some("replacement-writer".into()), ..AccountView::signed_out() },
        lifecycle: None,
    }));
    let current = page(&mut h);
    assert_ne!(current["ticketActivation"], old["ticketActivation"]);
    assert_eq!(current["workItemsContext"], old["workItemsContext"]);
    let before = project_evidence(&project.root);
    for kind in WRITES {
        for activation in [old["ticketActivation"].clone(), Value::Null] {
            let result = receive(&mut h, json!({
                "type":kind, "activation":activation, "context":old["workItemsContext"],
                "id":project.item.item.id, "tip":project.item.commit,
            }));
            assert_eq!(result.as_ref().err().map(String::as_str), Some("the Tickets project changed; open it again"), "{kind}: {result:?}");
        }
    }
    assert_eq!(project_evidence(&project.root), before);
}

#[test]
fn panel_read_only_state_tracks_account_without_reopening() {
    for legacy in [true, false] {
        let (project, mut h) = setup(legacy);
        let start = page(&mut h);
        assert_eq!(start["ticketPanelReadOnly"], true);
        assert_eq!(start["strings"]["ticketsSignInToChange"], SIGN_IN);
        assert_eq!(start["strings"]["ticketsSignInAction"], "Sign in");
        assert_eq!(start["workItemsAccountEntry"], true);
        let open = if legacy {
            json!({"type":"ticket_open", "id":"T-1"})
        } else {
            json!({"type":"ticket_work_items_open", "id":project.item.item.id, "context": start["workItemsContext"]})
        };
        without_project_changes(&project, || receive(&mut h, open)).unwrap();
        install(&mut h.app, Who::SignedIn);
        let signed_in = page(&mut h);
        assert_eq!(signed_in["ticketPanelReadOnly"], false);
        if legacy {
            receive(&mut h, json!({"type":"ticket_comment", "id":"T-1", "text":"Signed-in comment", "ask":42})).unwrap();
            assert!(tickets::record(&project.root, "T-1").unwrap().iter().any(|event|
                event.note.as_deref() == Some("Signed-in comment") && event.by.as_ref().unwrap().account == "synthetic-account"
            ));
        }
        h.app.account.request(Action::SignOut);
        let pending = page(&mut h);
        assert_eq!(pending["ticketPanelReadOnly"], true);
        assert_eq!(pending["selected"], signed_in["selected"]);
        install(&mut h.app, Who::SignedOut);
        assert_eq!(page(&mut h)["ticketPanelReadOnly"], true);
    }
}

#[test]
fn the_same_work_items_comment_is_refused_then_recorded_after_sign_in() {
    let (project, mut h) = setup(false);
    let id = &project.item.item.id;
    let context = page(&mut h)["workItemsContext"].clone();
    receive(&mut h, json!({"type":"ticket_work_items_open", "id":id, "context":context})).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let state = loop {
        let state = page(&mut h);
        if state["workItems"]["detail"]["definition"].is_object() {
            break state;
        }
        assert!(std::time::Instant::now() < deadline, "{state}");
        h.app.logic(&h.ctx);
        std::thread::yield_now();
    };
    let branch = format!("refs/heads/task/{id}");
    let tip = git_text(&project.root, &["rev-parse", &branch]).trim().to_owned();
    let action = json!({"type":"ticket_work_items_comment", "context":state["workItemsContext"],
        "id":id, "tip":tip, "text":"Draft from the same open panel", "request":"r23-comment"});
    assert_eq!(without_project_changes(&project, || receive(&mut h, action.clone())).unwrap_err(), SIGN_IN);
    install(&mut h.app, Who::SignedIn);
    receive(&mut h, action).unwrap();
    let result = page(&mut h);
    let receipt = &result["workItems"]["comment"];
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    assert_eq!(receipt["request"], "r23-comment");
    assert_eq!(receipt["commit"], git_text(&project.root, &["rev-parse", &branch]).trim());
    assert_ne!(receipt["commit"], tip);
}

#[test]
fn a_deferred_attachment_rechecks_the_account_when_the_picker_returns() {
    for (kind, id) in [("ticket_attach", json!("T-1")), ("ticket_attach", Value::Null), ("ticket_comment_attach", json!("T-1"))] {
        let (project, mut h) = setup(true);
        let path = project.base.join("external.txt");
        std::fs::write(&path, b"attachment from outside the project").unwrap();
        let path = path.to_string_lossy().into_owned();
        h.app.services.pick_file = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(path.clone())))));
        install(&mut h.app, Who::SignedIn);
        receive(&mut h, json!({"type":"ticket_open", "id":"T-1"})).unwrap();
        receive(&mut h, json!({"type":kind, "id":id})).unwrap();
        assert!(h.app.file_picker_busy());
        install(&mut h.app, Who::SignedOut);
        without_project_changes(&project, || h.app.logic(&h.ctx));
        assert!(!h.app.file_picker_busy());
        assert_eq!(page(&mut h)["refusal"], json!({"kind":"sign_in_to_make_changes"}));
    }
}

#[test]
fn closure_autosave_rechecks_the_writer_after_the_worker_is_spawned() {
    let (project, mut h) = setup(true);
    install(&mut h.app, Who::SignedIn);
    ui::tickets::tick(&mut h.app);
    h.app.run("solid.sphere", json!({"diameter": 11})).unwrap();
    let ticket = tickets::load(&project.root, "T-1").unwrap();
    let (ready, started) = std::sync::mpsc::channel();
    let (resume, gate) = std::sync::mpsc::channel();
    ui::save_job::test_before_save(move || {
        ready.send(()).unwrap();
        gate.recv().unwrap();
    });
    receive(&mut h, json!({"type":"ticket_done", "id":"T-1", "revision":ticket.revision})).unwrap();
    ui::tickets::tick(&mut h.app);
    started.recv_timeout(Duration::from_secs(5)).expect("the real closure autosave reached the worker gate");
    h.app.account.request(Action::SignOut);
    without_project_changes(&project, || {
        resume.send(()).unwrap();
        ui::save_job::tick(&mut h.app, true);
    });
    assert_eq!(h.app.tickets.refusal, Some(json!({"kind":"sign_in_to_make_changes"})));
    assert!(h.app.session.is_dirty());
}

#[test]
fn legacy_closure_autosave_past_the_writer_check_finishes_after_sign_out() {
    let (project, mut h) = setup(true);
    install(&mut h.app, Who::SignedIn);
    ui::tickets::tick(&mut h.app);
    h.app.run("solid.sphere", json!({"diameter": 11})).unwrap();
    let revision = tickets::load(&project.root, "T-1").unwrap().revision;
    let resume = park_closure_save(|| {
        receive(&mut h, json!({"type":"ticket_done", "id":"T-1", "revision":revision})).unwrap();
        ui::tickets::tick(&mut h.app);
    });
    let design = tickets::relative_design(&project.root, &project.design).unwrap();
    let original = std::fs::read(&project.design).unwrap();
    let before = evidence_except_saved_design(&project, &design);
    install(&mut h.app, Who::SignedOut);
    resume.send(()).unwrap();
    ui::save_job::tick(&mut h.app, true);
    ui::save_job::tick_record(&mut h.app, true);

    assert_saved_design(&project, &h, &design, &original);
    assert_eq!(evidence_except_saved_design(&project, &design), before);
    // The save completes normally. This legacy fixture has no Work Items baseline to record it.
    assert!(ui::save_job::record_status(&h.app).is_none());
    assert!(h.app.status.as_ref().is_some_and(|(text, _, error)| {
        !error && text.contains(project.design.to_str().unwrap())
    }), "{:?}", h.app.status);
}

#[test]
fn closure_autosave_past_the_writer_check_is_recorded_after_sign_out() {
    assert_work_items_save_records_once(|h| {
        install(&mut h.app, Who::SignedIn);
        // The Work Items view suppresses legacy automation. Enter at the closure save
        // worker boundary to exercise normal save and record handling with a real baseline.
        let resume = park_closure_save(|| ui::save_job::test_start_for_ticket_closure(&mut h.app));
        install(&mut h.app, Who::SignedOut);
        resume.send(()).unwrap();
    });
}

#[test]
fn standalone_save_preserves_existing_git_history_and_objects() {
    let (project, mut h) = setup(false);
    h.app.preferences.unreleased_features = false;
    h.frames(2);
    let git = |args: &[&str]| git_text(&project.root, args);
    let refs = git(&["show-ref"]);
    let objects = || git(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"]);
    let before = objects();
    let design = tickets::relative_design(&project.root, &project.design).unwrap();
    let original = std::fs::read(&project.design).unwrap();
    h.app.run("solid.sphere", json!({"diameter": 11})).unwrap();
    assert!(ui::save_job::start(&mut h.app, "file.save", json!({})));
    ui::save_job::tick(&mut h.app, true);
    assert_saved_design(&project, &h, &design, &original);
    assert!(!ui::save_job::record_busy(&h.app));
    assert!(ui::save_job::record_status(&h.app).is_none());
    assert_eq!(git(&["show-ref"]), refs);
    assert_eq!(objects(), before);
}

#[test]
fn ordinary_file_save_while_signed_out_is_recorded_with_the_local_git_identity() {
    assert_work_items_save_records_once(|h| {
        assert!(!h.app.account.view().signed_in);
        assert!(ui::save_job::start(&mut h.app, "file.save", json!({})));
    });
}

fn park_closure_save(start: impl FnOnce()) -> std::sync::mpsc::Sender<()> {
    let (ready, started) = std::sync::mpsc::channel();
    let (resume, gate) = std::sync::mpsc::channel();
    ui::save_job::test_after_save_writer_check(move || {
        ready.send(()).unwrap();
        gate.recv().unwrap();
    });
    start();
    started.recv_timeout(Duration::from_secs(5)).expect("the save passed its writer check");
    resume
}

fn evidence_except_saved_design(project: &ProjectFixture, design: &str) -> ProjectEvidence {
    let mut evidence = project_evidence(&project.root);
    evidence.files.remove(design);
    evidence.files.remove(&format!("{design}.bak"));
    // Compare file bytes and index separately from the status summary.
    evidence.status.clear();
    evidence
}

fn assert_saved_design(project: &ProjectFixture, h: &Harness, design: &str, original: &[u8]) {
    assert!(!h.app.session.is_dirty());
    assert_ne!(std::fs::read(&project.design).unwrap(), original);
    assert_eq!(std::fs::read(project.root.join(format!("{design}.bak"))).unwrap(), original);
}

fn assert_work_items_save_records_once(start_save: impl FnOnce(&mut Harness)) {
    let (project, mut h) = setup(false);
    let git = |args: &[&str]| git_text(&project.root, args).trim().to_string();
    git(&["config", "user.name", "Local Save Author"]);
    git(&["config", "user.email", "local-save@example.invalid"]);
    git(&["add", "--", ".intcad/tickets"]);
    git(&["commit", "-qm", "Commit ticket fixture before saving"]);
    assert!(git(&["--no-optional-locks", "status", "--porcelain"]).is_empty());
    h.app.run("solid.sphere", json!({"diameter": 11})).unwrap();

    let design = tickets::relative_design(&project.root, &project.design).unwrap();
    let original = std::fs::read(&project.design).unwrap();
    // The journal inventory no longer creates this directory on a read. Setup keeps
    // the assertion below focused on the record's persistent changes.
    intcad_project::work_items::Git::open(&project.root).unwrap().private("journal").unwrap();
    let mut before = evidence_except_saved_design(&project, &design);
    let branch = git(&["symbolic-ref", "HEAD"]);
    let head_before = git(&["rev-parse", "HEAD"]);
    assert_eq!(git(&["rev-parse", &branch]), head_before);
    let objects = || -> BTreeSet<String> {
        git(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname) %(objecttype)"])
            .lines().map(str::to_owned).collect()
    };
    let objects_before = objects();
    start_save(&mut h);
    assert!(!h.app.account.view().signed_in);
    ui::save_job::tick(&mut h.app, true);
    ui::save_job::tick_record(&mut h.app, true);

    assert_saved_design(&project, &h, &design, &original);
    assert!(!ui::save_job::record_busy(&h.app));
    let head = git(&["rev-parse", "HEAD"]);
    let status = ui::save_job::record_status(&h.app);
    assert!(matches!(status.map(|status| &status.view),
        Some(ui::save_job::RecordStateView::Recorded { commit, warning: None }) if commit == &head),
        "expected a record for signed-out save, got {status:?}");
    assert_eq!(git(&["rev-parse", &branch]), head);
    assert_eq!(git(&["show", "-s", "--format=%P", &head]), head_before, "expected exactly one new commit");
    assert_eq!(git(&["diff-tree", "--no-commit-id", "--name-only", "-r", &head]), design);
    assert_eq!(git(&["show", "-s", "--format=%an <%ae>", &head]), "Local Save Author <local-save@example.invalid>");
    assert_eq!(git(&["diff", "--cached", "--name-only"]), "", "the index must match HEAD");
    assert_eq!(git(&["diff", "--name-only"]), "", "the tracked files must match the index");
    let tree = git(&["rev-parse", "HEAD^{tree}"]);
    let blob = git(&["rev-parse", &format!("HEAD:{design}")]);
    assert_eq!(git(&["hash-object", "--no-filters", "--", &design]), blob);
    let objects_after = objects();
    assert!(objects_before.is_subset(&objects_after));
    assert_eq!(objects_after.difference(&objects_before).cloned().collect::<BTreeSet<_>>(),
        [format!("{head} commit"), format!("{tree} tree"), format!("{blob} blob")].into());

    let mut after = evidence_except_saved_design(&project, &design);
    before.head = head.clone();
    before.refs = before.refs.replace(&format!("{branch} {head_before}\n"), &format!("{branch} {head}\n"));
    // Recording updates the index to the new HEAD; the cached diff above checks its entries.
    before.private_hashes.remove("index");
    after.private_hashes.remove("index");
    assert_eq!(after.files, before.files, "only the saved design and its backup may change");
    assert_eq!(after, before, "recording must leave config, private state and other refs unchanged");
}

#[test]
fn a_picker_does_not_write_for_a_replacement_writer() {
    let (project, mut h) = setup(true);
    let path = project.base.join("outside.txt");
    std::fs::write(&path, b"external file").unwrap();
    let path = path.to_string_lossy().into_owned();
    h.app.services.pick_file = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(path.clone())))));
    install(&mut h.app, Who::SignedIn);
    receive(&mut h, json!({"type":"ticket_attach", "id":"T-1"})).unwrap();
    assert!(h.app.file_picker_busy());
    // Even the same account label in a new account session is a different writer.
    install(&mut h.app, Who::SignedIn);
    without_project_changes(&project, || h.app.logic(&h.ctx));
    assert_eq!(h.app.tickets.refusal, Some(json!({"kind":"sign_in_to_make_changes"})));
}

#[test]
fn messages_and_open_pickers_do_not_follow_the_active_project() {
    let (first, mut h) = setup(true);
    let (second, _) = setup(true);
    install(&mut h.app, Who::SignedIn);
    let activation = page(&mut h)["ticketActivation"].clone();
    let revision = tickets::load(&first.root, "T-1").unwrap().revision;
    assert_eq!(tickets::load(&second.root, "T-1").unwrap().revision, revision);
    let path = first.base.join("outside.txt");
    std::fs::write(&path, b"external file").unwrap();
    let path = path.to_string_lossy().into_owned();
    h.app.services.pick_file = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(path.clone())))));
    receive(&mut h, json!({"type":"ticket_attach", "activation":activation, "id":"T-1"})).unwrap();
    assert!(h.app.file_picker_busy());

    h.app.session.path = Some(second.design.to_string_lossy().into_owned());
    let first_before = project_evidence(&first.root);
    without_project_changes(&second, || {
        let comment = json!({"type":"ticket_comment", "activation":activation, "id":"T-1", "text":"A's comment"});
        assert_eq!(receive(&mut h, comment).unwrap_err(), "the Tickets project changed; open it again");
        let setup = json!({"type":"ticket_work_items_setup", "activation":activation});
        assert_eq!(receive(&mut h, setup).unwrap_err(), "the Tickets project changed; open it again");
        assert!(h.app.new_project_baseline.is_none());
        h.app.logic(&h.ctx);
    });
    assert_eq!(project_evidence(&first.root), first_before);
}

#[test]
fn a_door_refusal_identifies_the_exact_definition_or_requirement_request() {
    let (project, mut h) = setup(false);
    let context = page(&mut h)["workItemsContext"].clone();
    let writes = ["ticket_work_items_create", "ticket_work_items_edit", "ticket_work_items_requirement_add"];
    for kind in writes {
        let action = json!({"type":kind,"request":"same-operation-id","context":context});
        assert_eq!(without_project_changes(&project, || receive(&mut h, action)).unwrap_err(), SIGN_IN);
    }
    let state = page(&mut h);
    let exact: Vec<_> = writes.into_iter().map(|kind| json!({
        "type":kind,"request":"same-operation-id","context":context,"code":"sign_in_to_make_changes",
    })).collect();
    assert_eq!(state["ticketWriteRefusals"], json!(exact));
}

#[test]
fn a_signed_out_replay_does_not_claim_a_cached_definition_wrote_nothing() {
    let (project, mut h) = setup(false);
    install(&mut h.app, Who::SignedIn);
    let state = page(&mut h);
    let context = &state["workItemsContext"];
    let base = &state["workItems"]["createBase"];
    let first = json!({
        "type":"ticket_work_items_create", "context":context, "request":"first-recorded",
        "draft":{"base":base,"kind":"ticket","title":"First definition","description":""},
    });
    let state = accepted(&mut h, first.clone());
    assert_eq!(state["workItems"]["definitionReceipt"]["status"], "recorded");
    let mut second = first.clone();
    second["request"] = json!("second-recorded");
    second["draft"]["title"] = json!("Second definition");
    let state = accepted(&mut h, second);
    assert_eq!(state["workItems"]["definitionReceipt"]["request"], "second-recorded");
    assert_eq!(state["workItems"]["definitionReceipt"]["status"], "recorded");
    install(&mut h.app, Who::SignedOut);
    assert_eq!(without_project_changes(&project, || receive(&mut h, first)).unwrap_err(), SIGN_IN);
    let state = page(&mut h);
    assert!(!state["ticketWriteRefusals"].as_array().unwrap().iter().any(|reply| reply["request"] == "first-recorded"),
        "a replay of a recorded operation was treated as a fresh refusal");
}

#[test]
fn an_old_activation_cannot_follow_a_checkout_replaced_at_the_same_path() {
    let (original, mut h) = setup(true);
    let (replacement, _) = setup(true);
    install(&mut h.app, Who::SignedIn);
    let activation = page(&mut h)["ticketActivation"].clone();
    std::fs::rename(&original.root, original.base.join("old-project")).unwrap();
    std::fs::rename(&replacement.root, &original.root).unwrap();
    without_project_changes(&original, || {
        let action = json!({"type":"ticket_comment","activation":activation,"id":"T-1","text":"For the old checkout"});
        assert_eq!(receive(&mut h, action).unwrap_err(), "the Tickets project changed; open it again");
    });
    assert_ne!(page(&mut h)["ticketActivation"], activation);
}

#[test]
fn legacy_bookkeeping_pauses_while_signed_out_and_completes_once_as_the_app() {
    let (project, mut h) = setup(true);
    install(&mut h.app, Who::SignedIn);
    let person = tickets::Person { account: "synthetic-account".into(), name: "Fixture".into() };
    let human = tickets::Who::of(tickets::Actor::Person, Some(&person));
    let agent = tickets::Who::of(tickets::Actor::Agent, Some(&person));
    ui::tickets::tick(&mut h.app);
    let ticket = tickets::load(&project.root, "T-1").unwrap();
    let ticket = tickets::start(&project.root, &ticket.id, ticket.revision, &human).unwrap();
    ui::tickets::tick(&mut h.app);
    h.app.run("solid.sphere", json!({"diameter": 12})).unwrap();
    install(&mut h.app, Who::SignedOut);
    tickets::finished(&project.root, &ticket.id, Some("Added a sphere"), &[], true, &agent).unwrap();
    let picture = tickets::draft(&project.root, tickets::Draft {
        title: "Needs a picture".into(), view: true, ..Default::default()
    }, &agent, &tickets::Limit::default()).unwrap();
    let goal = tickets::load_goal(&project.root, "G-1").unwrap();
    let design = tickets::relative_design(&project.root, &project.design).unwrap();
    tickets::close_goal(&project.root, &goal.id, tickets::Close {
        design: Some(design), ..Default::default()
    }, &human).unwrap();
    assert!(tickets::load(&project.root, &picture.id).unwrap().wants_view);
    assert_eq!(tickets::round_pictures_wanted(&project.root).unwrap(), [goal.id]);
    without_project_changes(&project, || {
        ui::tickets::test_tick_with_picture(&mut h.app, |_| panic!("no picture capture while signed out"));
        let error = receive(&mut h, json!({"type":"ticket_comment_attach", "id":ticket.id, "view":true})).unwrap_err();
        assert_eq!(error, SIGN_IN);
    });
    install(&mut h.app, Who::SignedIn);
    ui::tickets::test_tick_with_picture(&mut h.app, |_| Ok(b"synthetic picture".to_vec()));
    ui::save_job::tick(&mut h.app, true);
    let events = tickets::events(&project.root, None).unwrap();
    for (id, action) in [
        (ticket.id.as_str(), "parts"),
        (ticket.id.as_str(), "comment_view"),
        (picture.id.as_str(), "view_attached"),
        ("G-1", "round_picture"),
    ] {
        let matches: Vec<_> = events.iter().filter(|event| event.ticket == id && event.action == action).collect();
        assert_eq!(matches.len(), 1, "{id}: expected exactly one {action}");
        assert_eq!(matches[0].actor, tickets::Actor::App);
        assert!(matches[0].by.as_ref().unwrap().account.is_empty());
    }
    without_project_changes(&project, || {
        for _ in 0..3 {
            ui::tickets::test_tick_with_picture(&mut h.app, |_| panic!("a completed request was captured twice"));
            ui::save_job::tick(&mut h.app, true);
        }
    });
}

#[test]
fn a_picture_captured_by_a_revoked_writer_is_discarded_and_can_be_recaptured() {
    let (project, mut h) = setup(true);
    let agent = tickets::Who::of(tickets::Actor::Agent, Some(&tickets::Person {
        account: "synthetic-account".into(), name: "Fixture".into(),
    }));
    let ticket = tickets::draft(&project.root, tickets::Draft {
        title: "Needs a picture".into(), view: true, ..Default::default()
    }, &agent, &tickets::Limit::default()).unwrap();
    install(&mut h.app, Who::SignedIn);
    without_project_changes(&project, || {
        ui::tickets::test_tick_with_picture(&mut h.app, |app| {
            install(app, Who::SignedOut);
            Ok(b"old writer's picture".to_vec())
        });
    });
    assert_eq!(h.app.tickets.refusal, Some(json!({"kind":"sign_in_to_make_changes"})));
    install(&mut h.app, Who::SignedIn);
    ui::tickets::test_tick_with_picture(&mut h.app, |_| Ok(b"new writer's picture".to_vec()));
    let ticket = tickets::load(&project.root, &ticket.id).unwrap();
    assert!(!ticket.wants_view);
    let [path] = ticket.attachments.as_slice() else { panic!("expected one new picture") };
    assert_eq!(std::fs::read(project.root.join(path)).unwrap(), b"new writer's picture");
}

fn accepted(h: &mut Harness, mut action: Value) -> Value {
    action["ask"] = json!(42);
    receive(h, action.clone()).unwrap_or_else(|error| panic!("{action}: {error}"));
    let state = page(h);
    assert_eq!(state["answered"].as_array().unwrap().last().unwrap()["ok"], true, "{action}: {}", state["error"]);
    state
}

#[test]
fn signed_in_legacy_write_routes_accept_valid_page_payloads() {
    use ui::agent_chat::backend::{ChatBackend, Event, PromptPart};
    struct Connected;
    impl ChatBackend for Connected {
        fn poll(&mut self) -> Vec<Event> { Vec::new() }
        fn prompt(&mut self, _: &[PromptPart]) {}
        fn cancel(&mut self) {}
        fn new_session(&mut self) {}
        fn answer_permission(&mut self, _: u64, _: Option<&str>) {}
        fn authenticate(&mut self, _: &str) {}
        fn shutdown(&mut self, _: bool) {}
    }

    let (project, mut h) = setup(true);
    install(&mut h.app, Who::SignedIn);
    ui::agent_chat::install_test_backend(&mut h.app, Box::new(Connected));
    let root = &project.root;
    let person = tickets::Person { account: "synthetic-account".into(), name: "Fixture".into() };
    let agent = tickets::Who::of(tickets::Actor::Agent, Some(&person));
    let draft = |title: &str| tickets::draft(root, tickets::Draft {
        title: title.into(), ..Default::default()
    }, &agent, &tickets::Limit::default()).unwrap().id;
    let assistant = draft("Hand to assistant");
    let declined = draft("Decline this draft");

    let body = h.app.run("solid.sphere", json!({"diameter": 4})).unwrap();
    assert!(body.is_object());
    h.app.session.selection = vec![solidcraft_engine::Sel::Body { name: "Sphere".into() }];
    accepted(&mut h, json!({"type":"ticket_create","title":"Person's ticket"}));
    let person_ticket = tickets::list(root).unwrap().into_iter().find(|ticket| ticket.title == "Person's ticket").unwrap().id;
    for (kind, id, fields) in [
        ("ticket_confirm", assistant.as_str(), json!({"with_subs":false})),
        ("ticket_decline", declined.as_str(), json!({})),
        ("ticket_start", assistant.as_str(), json!({})),
        ("ticket_work_myself", person_ticket.as_str(), json!({})),
        ("ticket_set_state", person_ticket.as_str(), json!({"to":"blocked","reason":"Waiting for dimensions"})),
        ("ticket_done", "T-1", json!({})),
        ("ticket_edit", person_ticket.as_str(), json!({"title":"Revised title"})),
        ("ticket_waits", person_ticket.as_str(), json!({"waits":["T-1"]})),
        ("ticket_assign_parts", person_ticket.as_str(), json!({})),
        ("ticket_comment", person_ticket.as_str(), json!({"text":"A signed-in comment"})),
        ("ticket_void", person_ticket.as_str(), json!({"reason":"No longer needed"})),
        ("ticket_restore", person_ticket.as_str(), json!({})),
        ("ticket_delete", person_ticket.as_str(), json!({})),
        ("ticket_purge", person_ticket.as_str(), json!({})),
    ] {
        let before = project_evidence(root);
        let mut action = fields;
        action["type"] = json!(kind);
        action["id"] = json!(id);
        action["revision"] = json!(tickets::load(root, id).unwrap().revision);
        accepted(&mut h, action);
        assert_ne!(project_evidence(root), before, "{kind}");
    }
    assert!(tickets::load(root, &person_ticket).is_err());
    assert_eq!(tickets::load(root, &assistant).unwrap().state, tickets::State::InProgress);
    assert!(tickets::load(root, &declined).unwrap().deleted);
    accepted(&mut h, json!({"type":"ticket_goal_void","id":"G-1","reason":"No longer needed"}));
    assert_eq!(tickets::load_goal(root, "G-1").unwrap().state, tickets::GoalState::Void);
    accepted(&mut h, json!({"type":"ticket_goal_restore","id":"G-1"}));
    assert_eq!(tickets::load_goal(root, "G-1").unwrap().state, tickets::GoalState::Open);

    for kind in ["ticket_attach", "ticket_comment_attach"] {
        let path = project.base.join(format!("{kind}.txt"));
        std::fs::write(&path, kind).unwrap();
        let path = path.to_string_lossy().into_owned();
        h.app.services.pick_file = Some(Box::new(move |_, _| Box::pin(std::future::ready(Some(path.clone())))));
        accepted(&mut h, json!({"type":kind,"id":"T-1"}));
        assert!(h.app.file_picker_busy(), "{kind}");
        h.app.logic(&h.ctx);
        assert!(std::fs::read_dir(root.join("attachments")).unwrap().any(|entry| {
            std::fs::read_to_string(entry.unwrap().path()).is_ok_and(|text| text == kind)
        }), "{kind}");
    }
}

#[test]
fn signed_in_definition_routes_accept_valid_page_payloads() {
    let (_project, mut h) = setup(false);
    install(&mut h.app, Who::SignedIn);
    let state = page(&mut h);
    let context = &state["workItemsContext"];
    let base = &state["workItems"]["createBase"];
    assert!(base.is_object(), "{state}");
    let state = accepted(&mut h, json!({
        "type":"ticket_work_items_create", "context":context, "request":"valid-create",
        "draft":{"base":base,"kind":"ticket","title":"Created from Tickets","description":"Original"},
    }));
    let receipt = &state["workItems"]["definitionReceipt"];
    assert_eq!(receipt["status"], "recorded", "{receipt}");
    let item = receipt["item"].as_str().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let pin = loop {
        h.app.logic(&h.ctx);
        ui::tickets::poll_background(&mut h.app, &h.ctx);
        let state = page(&mut h);
        let detail = &state["workItems"]["detail"];
        if detail["id"] == item && detail["editTarget"].is_object() {
            break detail["editTarget"].clone();
        }
        assert!(std::time::Instant::now() < deadline, "{detail}");
        std::thread::yield_now();
    };
    let state = accepted(&mut h, json!({
        "type":"ticket_work_items_edit", "context":context, "request":"valid-edit",
        "draft":{"item":item,"target":pin,"title":"Edited from Tickets","description":"Revised"},
    }));
    let receipt = &state["workItems"]["definitionReceipt"];
    assert_eq!(receipt["status"], "recorded", "{receipt}");
}

#[test]
fn page_handler_and_message_classification_stay_in_sync() {
    let source = include_str!("../../../crates/ui-egui/src/tickets.rs");
    let (before, table) = source.split_once("fn page_message_access(").expect("a single page-message classification");
    let (table, after) = table.split_once("\n}\n").expect("the classification function");
    fn messages(source: &str) -> std::collections::BTreeSet<&str> {
        source.split(['"', '\'']).filter(|text| {
            *text == "copy" || ((text.starts_with("ticket_") || text.starts_with("goal_")) && !text.ends_with('_')
                && text.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_'))
        }).collect()
    }
    // Match arms can continue on `|` lines. Only the pattern before `=>` counts,
    // never a string in the arm body or a comment. Entry checks and Serde tags
    // are separate dispatch forms and are enumerated explicitly below.
    fn dispatch(source: &str) -> std::collections::BTreeSet<&str> {
        let mut found = std::collections::BTreeSet::new();
        let mut pattern = Vec::new();
        for line in source.lines().map(str::trim) {
            if line.starts_with("if kind == \"") || line.starts_with("|| kind == \"") || line.starts_with("#[serde(rename = \"") {
                found.extend(messages(line));
            }
            if !line.starts_with('|') {
                pattern.clear();
            }
            if !line.starts_with(['"', '|']) {
                continue;
            }
            if let Some((last, _)) = line.split_once("=>") {
                pattern.push(last);
                found.extend(pattern.drain(..).flat_map(messages));
            } else {
                pattern.push(line);
            }
        }
        found
    }
    let mut handlers = dispatch(after);
    for delegated in [
        include_str!("../../../crates/ui-egui/src/tickets/goal.rs"),
        include_str!("../../../crates/ui-egui/src/tickets/contribution.rs"),
        include_str!("../../../crates/ui-egui/src/tickets/snapshot.rs"),
    ] {
        handlers.extend(dispatch(delegated));
    }
    let classified = messages(table);
    assert_eq!(classified, handlers);
    assert!(!before.contains("fn receive("), "the table must precede dispatch");
    let mut posted = messages(include_str!("../../../packages/assistant-web/src/host.ts"));
    let frontend = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/assistant-web/src/tickets");
    let sources: Vec<_> = std::fs::read_dir(frontend).unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap()).collect();
    for source in &sources {
        posted.extend(source.lines().filter(|line| !line.contains("entry.kind === 'goal_closure'")).flat_map(messages));
    }
    // `ticket_show` is an Assistant-page message; Tickets uses `ticket_show_parts`.
    posted.remove("ticket_show");
    let unknown: Vec<_> = posted.difference(&classified).collect();
    assert!(unknown.is_empty(), "page posts unclassified messages: {unknown:?}");
    let (_, writes) = table.split_once("Some(PageMessageAccess::Read),").unwrap();
    assert_eq!(messages(writes), WRITES.iter().copied().collect());
}
