use super::*;
use intcad_project::project::{self, tickets};

const SIGN_IN: &str = "Sign in to make changes";

const WRITES: &[&str] = &[
    "ticket_confirm", "ticket_decline", "ticket_start", "ticket_work_myself", "ticket_done",
    "ticket_set_state", "ticket_delete", "ticket_purge", "ticket_void", "ticket_goal_void",
    "ticket_goal_restore", "ticket_restore", "ticket_create", "ticket_edit", "ticket_waits",
    "ticket_assign_parts", "ticket_attach", "ticket_comment", "ticket_comment_attach",
    "ticket_work_items_setup", "ticket_work_items_identity",
    "ticket_work_items_create", "ticket_work_items_edit", "ticket_work_items_comment",
    "ticket_work_items_requirement_add", "ticket_work_items_compare", "ticket_work_items_compare_prepare",
    "ticket_work_items_compare_publish", "ticket_work_items_delivery_open", "ticket_work_items_delivery_confirm",
    "ticket_work_items_third_open", "ticket_work_items_third_import",
    "ticket_work_items_contribution_start", "ticket_work_items_goal_confirm",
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
    without_project_changes(&second, || {
        let comment = json!({"type":"ticket_comment", "activation":activation, "id":"T-1", "text":"A's comment"});
        assert_eq!(receive(&mut h, comment).unwrap_err(), "the Tickets project changed; open it again");
        let setup = json!({"type":"ticket_work_items_setup", "activation":activation});
        assert_eq!(receive(&mut h, setup).unwrap_err(), "the Tickets project changed; open it again");
        assert!(h.app.new_project_baseline.is_none());
        h.app.logic(&h.ctx);
    });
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
fn queued_legacy_bookkeeping_does_not_transfer_to_a_new_writer() {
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
        ui::tickets::tick(&mut h.app);
        let error = receive(&mut h, json!({"type":"ticket_comment_attach", "id":ticket.id, "view":true})).unwrap_err();
        assert_eq!(error, SIGN_IN);
        install(&mut h.app, Who::SignedIn);
        ui::tickets::tick(&mut h.app);
        ui::save_job::tick(&mut h.app, true);
    });
    assert!(h.app.session.is_dirty());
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
            if line.starts_with("if kind == \"") || line.starts_with("#[serde(rename = \"") {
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
