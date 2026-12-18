//! The command surface the desktop and CLI call for Work Items.

// Test fixtures compare owned commit ids with one-element slices; the clone is the clearest
// spelling there and never reaches production code.
#![allow(clippy::cloned_ref_to_slice_refs)]

mod common;

use common::Temp;
use std::path::PathBuf;
use std::process::Command;

use intcad_project::command;
use intcad_project::work_items::format;
use intcad_project::project;
use intcad_project::project::tickets::Host;
use serde_json::json;
use solidcraft_engine::Session;

#[test]
fn panel_delegate_rejects_an_unlisted_design_before_writing() {
    use intcad_project::work_items::{Actor, CreateDraft, WorkItems};
    let (root, _) = project();
    let store = WorkItems::open(&root).unwrap();
    let before = store.git().text(&["show-ref"]).unwrap();
    let mut draft = CreateDraft { kind: "goal".into(), title: "Improve the design".into(), ..Default::default() };
    draft.extra.insert("design_path".into(), json!("Unlisted.sc"));
    assert!(store.create_as(&Actor::human("alice").unwrap(), draft).is_err());
    assert_eq!(store.git().text(&["show-ref"]).unwrap(), before);
}

#[test]
fn panel_delegate_standalone_requirement_reuses_the_record_and_carries_exact_edits() {
    use intcad_project::work_items::{Actor, Item, WorkItems, kinds, store::GoalDelegation};
    let (root, _) = project();
    let store = WorkItems::open(&root).unwrap();
    let actor = Actor::human("alice").unwrap();
    let goal = store.record_delegated_goal(&actor, "delegated", &GoalDelegation {
        description: "Improve the bracket".into(), design: "Bracket.sc".into(), requirements: Vec::new(), extract: false,
    }, false).unwrap();
    let goal_tip = store.load(&goal).unwrap().tip;
    let constraint = |max_mm3| kinds::Constraint::VolumeLimit { path: "Bracket.sc".into(), max_mm3 };
    let requirement = store.create_panel_requirement(&actor, "requirement", &goal, &goal_tip, "Limit volume", constraint(100.0)).unwrap();
    let refs = store.git().text(&["show-ref"]).unwrap();
    assert_eq!(store.create_panel_requirement(&actor, "requirement", &goal, &goal_tip, "Limit volume", constraint(100.0)).unwrap(), requirement);
    assert_eq!(store.git().text(&["show-ref"]).unwrap(), refs);
    let old = store.load(&requirement).unwrap();
    let edited = store.edit_panel_requirement(&actor, &requirement, &old.tip, "Keep it lighter", Some(constraint(90.0))).unwrap();
    assert!(edited.skipped.is_empty(), "{edited:?}");
    let tip = store.load(&goal).unwrap().tip;
    let path = Item::path(&requirement);
    let bytes = store.git().blob(&edited.commit.commit, &path).unwrap().unwrap();
    assert_eq!(store.git().blob(&tip, &path).unwrap().as_deref(), Some(bytes.as_slice()));
    assert_eq!(kinds::requirement(&bytes).unwrap().constraint, constraint(90.0));
    assert!(!store.carry_requirement(&actor, &goal, &requirement, &tip).unwrap().recorded);
    let goal_bytes = store.git().blob(&tip, &Item::path(&goal)).unwrap().unwrap();
    assert_eq!(kinds::goal(&goal_bytes).unwrap().design_path.as_deref(), Some("Bracket.sc"));
}

/// A01's hand-off: what the person typed in the New goal form, as the panel sends it.
fn typed_handoff(volume: serde_json::Value, envelope: serde_json::Value) -> serde_json::Value {
    json!({
        "description": "Make the bracket smaller", "design": "Bracket.sc", "extract": false,
        "requirements": [
            {"text": "Volume at most 20,000 cubic millimeters", "constraint": volume},
            {"text": "Fits in 20 x 30 x 35 mm", "constraint": envelope},
            "Keep the mounting holes",
        ],
    })
}

#[test]
fn panel_delegate_stores_form_typed_limits_exactly_as_the_requirement_card_does() {
    use intcad_project::work_items::{Actor, Item, WorkItems, kinds, store::GoalDelegation};
    let (root, _) = project();
    let store = WorkItems::open(&root).unwrap();
    let actor = Actor::human("alice").unwrap();
    let draft: GoalDelegation = serde_json::from_value(typed_handoff(
        json!({"kind": "volume", "design": "Bracket.sc", "max_mm3": 20000.0}),
        json!({"kind": "envelope", "design": "Bracket.sc", "max_mm": [20.0, 30.0, 35.0]}),
    )).expect("the hand-off carries a limit with each requirement");
    let goal = store.record_delegated_goal(&actor, "delegated", &draft, false).unwrap();
    let found = store.load(&goal).unwrap();
    let links: Vec<String> = found.item.unwrap().links.into_iter().filter(|link| link.rel == "requires").map(|link| link.id).collect();
    assert_eq!(links.len(), 3);
    let stored = |id: &str| {
        let bytes = store.git().blob(&found.tip, &Item::path(id)).unwrap().expect("the goal carries the requirement");
        (store.load(id).unwrap().item.unwrap(), kinds::requirement(&bytes).unwrap())
    };
    let (volume, volume_spec) = stored(&links[0]);
    let (envelope, envelope_spec) = stored(&links[1]);
    let (plain, plain_spec) = stored(&links[2]);
    // The person's words stay the title; the limit is recorded beside them.
    assert_eq!(volume.title, "Volume at most 20,000 cubic millimeters");
    assert_eq!(volume.extra["volume_limit"], json!({"path": "Bracket.sc", "max_mm3": 20000.0}));
    assert!(volume.extra.get("envelope").is_none());
    assert_eq!(envelope.title, "Fits in 20 x 30 x 35 mm");
    assert_eq!(envelope.extra["envelope"], json!({"path": "Bracket.sc", "max_mm": [20.0, 30.0, 35.0]}));
    assert!(envelope.extra.get("volume_limit").is_none());
    assert_eq!(plain_spec.constraint, kinds::Constraint::Manual);
    assert!(plain.extra.get("volume_limit").is_none() && plain.extra.get("envelope").is_none());
    // In force at once, as a plain form requirement is: nothing waits for a confirmation.
    for spec in [&volume_spec, &envelope_spec, &plain_spec] {
        assert_eq!(spec.state, kinds::RequirementState::Confirmed);
        assert_eq!(spec.confirmed_by.as_deref(), Some("alice"));
    }
    // The same limits through the existing routes store the same members.
    let tip = store.load(&goal).unwrap().tip;
    let card_volume = store.create_panel_requirement(&actor, "card-volume", &goal, &tip, "Limit volume",
        kinds::Constraint::VolumeLimit { path: "Bracket.sc".into(), max_mm3: 20000.0 }).unwrap();
    let old = store.load(&links[2]).unwrap();
    store.edit_panel_requirement(&actor, &links[2], &old.tip, "Keep the mounting holes",
        Some(kinds::Constraint::Envelope { path: "Bracket.sc".into(), max_mm: [20.0, 30.0, 35.0] })).unwrap();
    let card_volume = store.load(&card_volume).unwrap().item.unwrap();
    let card_envelope = store.load(&links[2]).unwrap().item.unwrap();
    assert_eq!(card_volume.extra["volume_limit"], volume.extra["volume_limit"]);
    assert_eq!(card_envelope.extra["envelope"], envelope.extra["envelope"]);
    let members = |item: &Item| item.extra.keys().cloned().collect::<Vec<_>>();
    assert_eq!(members(&card_volume), members(&volume), "the same members, no more and no fewer");
    assert_eq!(members(&card_envelope), members(&envelope));
}

#[test]
fn panel_delegate_refuses_an_invalid_limit_before_recording_anything() {
    use intcad_project::work_items::{Actor, WorkItems, store::GoalDelegation};
    let (root, _) = project();
    let store = WorkItems::open(&root).unwrap();
    let actor = Actor::human("alice").unwrap();
    let before = store.git().text(&["show-ref"]).unwrap();
    let good_volume = json!({"kind": "volume", "design": "Bracket.sc", "max_mm3": 20000.0});
    let good_envelope = json!({"kind": "envelope", "design": "Bracket.sc", "max_mm": [20.0, 30.0, 35.0]});
    // The second requirement is the wrong one each time: the first must not be left behind.
    for (name, envelope) in [
        ("a zero extent", json!({"kind": "envelope", "design": "Bracket.sc", "max_mm": [20.0, 0.0, 35.0]})),
        ("a negative extent", json!({"kind": "envelope", "design": "Bracket.sc", "max_mm": [20.0, -30.0, 35.0]})),
        ("an extent beyond what the app measures", json!({"kind": "envelope", "design": "Bracket.sc", "max_mm": [20.0, 30.0, 1.0e7]})),
        ("a limit on another design", json!({"kind": "envelope", "design": "Other.sc", "max_mm": [20.0, 30.0, 35.0]})),
    ] {
        let draft: GoalDelegation = serde_json::from_value(typed_handoff(good_volume.clone(), envelope))
            .expect("the hand-off carries a limit with each requirement");
        assert!(store.record_delegated_goal(&actor, "refused", &draft, false).is_err(), "{name} is refused");
        assert_eq!(store.git().text(&["show-ref"]).unwrap(), before, "{name}: nothing was recorded");
    }
    for (name, volume) in [
        ("a zero volume", json!({"kind": "volume", "design": "Bracket.sc", "max_mm3": 0.0})),
        ("a negative volume", json!({"kind": "volume", "design": "Bracket.sc", "max_mm3": -1.0})),
        ("a volume beyond what the app measures", json!({"kind": "volume", "design": "Bracket.sc", "max_mm3": 1.0e13})),
        ("a volume limit on another design", json!({"kind": "volume", "design": "Other.sc", "max_mm3": 5.0})),
    ] {
        let draft: GoalDelegation = serde_json::from_value(typed_handoff(volume, good_envelope.clone()))
            .expect("the hand-off carries a limit with each requirement");
        assert!(store.record_delegated_goal(&actor, "refused", &draft, false).is_err(), "{name} is refused");
        assert_eq!(store.git().text(&["show-ref"]).unwrap(), before, "{name}: nothing was recorded");
    }
    // A limit that is not three extents, or names something that is not a limit, never parses.
    for malformed in [
        json!({"kind": "envelope", "design": "Bracket.sc", "max_mm": [20.0, 30.0]}),
        json!({"kind": "envelope", "design": "Bracket.sc"}),
        json!({"kind": "volume", "design": "Bracket.sc", "max_mm3": "big"}),
        json!({"kind": "mass", "design": "Bracket.sc", "max_g": 5.0}),
    ] {
        assert!(serde_json::from_value::<GoalDelegation>(typed_handoff(good_volume.clone(), malformed.clone())).is_err(), "{malformed}");
    }
    assert_eq!(store.git().text(&["show-ref"]).unwrap(), before);
}

#[test]
fn panel_delegate_retry_of_a_typed_handoff_records_nothing_twice() {
    use intcad_project::work_items::{Actor, WorkItems, store::GoalDelegation};
    let (root, _) = project();
    let store = WorkItems::open(&root).unwrap();
    let actor = Actor::human("alice").unwrap();
    let handoff = |max_mm3: f64| -> GoalDelegation {
        serde_json::from_value(typed_handoff(
            json!({"kind": "volume", "design": "Bracket.sc", "max_mm3": max_mm3}),
            json!({"kind": "envelope", "design": "Bracket.sc", "max_mm": [20.0, 30.0, 35.0]}),
        )).expect("the hand-off carries a limit with each requirement")
    };
    let goal = store.record_delegated_goal(&actor, "delegated", &handoff(20000.0), false).unwrap();
    let refs = store.git().text(&["show-ref"]).unwrap();
    assert_eq!(store.record_delegated_goal(&actor, "delegated", &handoff(20000.0), false).unwrap(), goal);
    assert_eq!(store.git().text(&["show-ref"]).unwrap(), refs, "the retry recorded nothing");
    let checked = serde_json::to_value(store.check_delegated_goal(&actor, "delegated", &handoff(20000.0)).unwrap()).unwrap();
    assert_eq!(checked["status"], "recorded", "{checked}");
    assert_eq!(checked["item"], goal.as_str());
    // The same request with another limit is not this record: it is refused, not rewritten.
    assert!(store.record_delegated_goal(&actor, "delegated", &handoff(5.0), false).is_err());
    assert_eq!(store.git().text(&["show-ref"]).unwrap(), refs);
}

#[test]
fn panel_delegate_standalone_requirement_retry_tolerates_a_goal_comment() {
    use intcad_project::work_items::{Actor, CreateDraft, WorkItems, kinds};
    let (root, _) = project();
    let store = WorkItems::open(&root).unwrap();
    let actor = Actor::human("alice").unwrap();
    let goal = store.create_as(&actor, CreateDraft { kind: "goal".into(), title: "Bracket".into(), ..Default::default() }).unwrap();
    let copy = Temp::new("requirement-link-held");
    let path = copy.to_str().unwrap();
    store.git().text(&["worktree", "add", path, &format!("task/{}", goal.item.id)]).unwrap();
    let submit = || store.create_panel_requirement(&actor, "standalone", &goal.item.id, &goal.commit, "Keep the finish", kinds::Constraint::Manual);
    assert!(submit().is_err());
    store.git().text(&["worktree", "remove", path]).unwrap();
    store.comment(&goal.item.id, &Actor::human("bob").unwrap(), "I can check it.", None).unwrap();
    let requirement = submit().expect("a comment does not change the goal definition being edited");
    let tip = store.load(&goal.item.id).unwrap();
    assert_eq!(tip.item.unwrap().links[0].id, requirement);
    assert_eq!(store.discover_local().unwrap().len(), 2);
}

#[test]
#[ignore = "subprocess fixture owned by the editor exit regression"]
fn third_editor_child_waits_for_eof() {
    std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink()).unwrap();
    if std::env::var_os("INTCAD_TEST_EDITOR_FAILED").is_some() {
        std::process::exit(2);
    }
}

#[test]
fn third_editor_exit_never_admits_a_live_or_stale_process() {
    use intcad_project::work_items::panel::{ThirdEditorProcess, ThirdEditorStatus};
    use std::{process::Stdio, time::{Duration, Instant}};
    for failed in [false, true] {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "third_editor_child_waits_for_eof", "--ignored"])
            .stdin(Stdio::piped()).stdout(Stdio::null());
        if failed { command.env("INTCAD_TEST_EDITOR_FAILED", "1"); }
        let mut child = command.spawn().unwrap();
        let release = child.stdin.take();
        let mut editor = ThirdEditorProcess::track(child, "checkout-a", "compare-a", PathBuf::from("Result.sc"));
        assert_eq!(editor.status().unwrap(), ThirdEditorStatus::Running);
        assert!(editor.require_exit("checkout-a", "compare-a", false).is_err());
        assert!(editor.require_exit("checkout-a", "compare-a", true).is_err());
        drop(release);
        let until = Instant::now() + Duration::from_secs(5);
        while editor.status().unwrap() == ThirdEditorStatus::Running {
            assert!(Instant::now() < until, "test editor did not exit");
            std::thread::yield_now();
        }
        assert_eq!(editor.status().unwrap(), if failed { ThirdEditorStatus::Failed } else { ThirdEditorStatus::Ready });
        assert!(editor.require_exit("checkout-a", "compare-a", false).is_ok());
        assert_eq!(editor.require_exit("checkout-a", "compare-a", true).is_ok(), !failed);
        assert!(editor.require_exit("checkout-b", "compare-a", false).is_err());
        assert!(editor.require_exit("checkout-a", "compare-b", true).is_err());
    }
}

/// Run a project-layer read synchronously: the worker path stays real, the test does not poll.
fn settle_read(panel: &mut intcad_project::work_items::panel::Panel) {
    if let Some(job) = panel.take_read_job() {
        assert!(panel.complete_read(job.run()), "a test read completion did not match its request");
    }
}


fn project() -> (Temp, Session) {
    let path = Temp::new("cmd");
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
    // Before the first commit, so no detached automatic maintenance races the fixture's removal.
    git(&["config", "gc.auto", "0"]);
    git(&["config", "maintenance.auto", "false"]);
    std::fs::write(path.join("Bracket.sc"), b"").unwrap();
    let made = project::attach(&path.join("Bracket.sc")).unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "project"]);
    let mut session = Session::default();
    session.path = Some(made.design.to_string_lossy().into_owned());
    (path, session)
}

fn signed_in(account: &str) -> Host {
    Host {
        enabled: true,
        account: Some(intcad_project::project::tickets::Person {
            account: account.into(),
            name: "Pat".into(),
        }),
        ..Default::default()
    }
}

fn agent_host(account: &str, agent: &str) -> Host {
    Host {
        enabled: true,
        account: Some(intcad_project::project::tickets::Person {
            account: account.into(),
            name: "Pat".into(),
        }),
        agent: Some(agent.into()),
        ..Default::default()
    }
}

fn signed_out() -> Host {
    Host { enabled: true, ..Default::default() }
}

/// A human requirement and a human ticket candidate, plus an empty session rooted in the
/// project. Used by the command-level provenance tests.
fn window_contract_fixture() -> (Temp, Session, Host, Host, String, String, String, String) {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let requirement = call(
        &mut session,
        &human,
        "work_item.create",
        json!({
            "kind": "requirement", "title": "Keep it light",
            "requirement": {"constraint": {"volume_limit": {"path": "Bracket.sc", "max_mm3": 24000.0}}}
        }),
    );
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let ticket = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Human candidate"}),
    );
    let ticket_id = ticket["item"]["id"].as_str().unwrap().to_string();
    let candidate = ticket["commit"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let tree = git.commit_tree(&candidate).unwrap();
    (
        path,
        session,
        human,
        agent,
        requirement_id,
        candidate,
        tree,
        ticket_id,
    )
}

#[test]
fn the_command_surface_creates_lists_comments_and_inspects() {
    let (_project, mut session) = project();
    let host = signed_in("fixture");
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
}

#[test]
fn a_reported_pass_with_correct_input_pins_is_not_a_measured_pass() {
    let (path, mut session) = project();
    let host = signed_in("fixture");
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
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let item = id.as_str().unwrap();
    let reference = format!("refs/heads/task/{item}");
    let base = git.resolve(&reference).unwrap();
    let mut imported = intcad_project::work_items::Event::new("check_measurement", "intcad.engine".into(), None);
    imported.extra.insert("check".into(), inspected["events"][0]["check"].clone());
    imported.extra.insert("candidate".into(), json!(base));
    imported.extra.insert("provenance".into(), json!("locally_recomputed"));
    let event_path = intcad_project::work_items::Item::event_path(item, "imported-measurement");
    let bytes = intcad_project::work_items::format::event_bytes(&imported).unwrap();
    let tree = git.tree_from(Some(&base), &[(event_path, Some(bytes))]).unwrap();
    let tip = git.commit_object(&tree, &[base], "import foreign measurement\n").unwrap();
    git.text(&["update-ref", &reference, &tip]).unwrap();
    let inspected = command::execute(&mut session, &host, "work_item.inspect", &json!({"id":item})).unwrap().unwrap();
    let imported = inspected["events"].as_array().unwrap().iter()
        .find(|event| event["type"] == "check_measurement").unwrap();
    assert_eq!(imported["actor"], "intcad.engine");
    assert_eq!(imported["check"]["result"], "pass", "preserve the claim");
    assert_eq!(imported["provenance"], "reported_unverified", "Git-supplied provenance must not be trusted");
}

#[test]
fn panel_third_result_reopens_saved_design_and_never_moves_shared_refs() {
    use intcad_project::work_items::{Git, panel::Panel};
    let (root, mut session) = project();
    let git = Git::open(&root).unwrap();
    let host = Host { enabled: true, account: Some(intcad_project::project::tickets::Person {
        account: "fixture".into(), name: "Pat".into(),
    }), ..Default::default() };
    let item = command::execute(&mut session, &host, "work_item.create",
        &json!({"kind":"ticket","title":"Third result"})).unwrap().unwrap();
    let id = item["item"]["id"].as_str().unwrap();
    let task = format!("refs/heads/task/{id}");
    let source = format!("refs/heads/work/{id}/{}", format::new_id());
    let make = |parent: &str, size| {
        let mut model = Session::default();
        model.execute("solid.box", &json!({"length":size,"width":size,"height":size})).unwrap();
        let tree = git.tree_from(Some(parent), &[
            ("Bracket.sc".into(), Some(solidcraft_io::write_design(&model.doc))),
        ]).unwrap();
        git.commit_object(&tree, &[parent.into()], "fixed box\n").unwrap()
    };
    let base = make(&git.resolve(&task).unwrap(), 2);
    let current = make(&base, 3);
    let incoming = make(&base, 5);
    git.text(&["update-ref", &task, &current]).unwrap();
    git.text(&["update-ref", &source, &incoming]).unwrap();
    let refs = git.text(&["for-each-ref", "refs/heads"]).unwrap();
    let checkout = git.resolve("HEAD").unwrap();
    let live = std::fs::read(root.join("Bracket.sc")).unwrap();
    let initial_worktrees = git.text(&["worktree", "list", "--porcelain"]).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let context = panel.context();
    assert!(panel.open(&context, id));
    settle_read(&mut panel);
    panel.start_comparison(&host, &context, &source, &incoming).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();

    let edit = panel.begin_third_edit(&host, &context, cmp, "Bracket.sc", 2).unwrap();
    let scratch = Git::open(edit.parent().unwrap()).unwrap();
    assert_eq!(scratch.text(&["ls-files"]).unwrap(), "Result.sc");
    assert!(scratch.status().unwrap().is_empty());
    assert_eq!(std::fs::read(&edit).unwrap(), git.blob(&current, "Bracket.sc").unwrap().unwrap());
    assert!(panel.accept_third_edit(&host, &context, cmp).is_err());
    std::fs::write(&edit, b"not a CAD save").unwrap();
    assert!(panel.accept_third_edit(&host, &context, cmp).is_err());
    assert!(panel.prepare_comparison(&host, &context, cmp).is_err());
    assert!(panel.cancel_comparison(&context, cmp).is_err());
    let added_file = edit.with_file_name("Another-design.sc");
    std::fs::write(&added_file, b"keep the user's unexpected file").unwrap();
    assert!(panel.cancel_third_edit(&context, cmp).is_err());
    assert!(added_file.exists());
    std::fs::remove_file(added_file).unwrap();
    std::fs::remove_file(&edit).unwrap();
    std::fs::create_dir(&edit).unwrap();
    std::fs::write(edit.join("keep.txt"), b"user data").unwrap();
    assert!(panel.cancel_third_edit(&context, cmp).is_err());
    assert_eq!(std::fs::read(edit.join("keep.txt")).unwrap(), b"user data");
    std::fs::remove_file(edit.join("keep.txt")).unwrap();
    std::fs::remove_dir(&edit).unwrap();
    std::fs::write(&edit, b"discarded draft").unwrap();
    scratch.text(&["update-index", "--assume-unchanged", "Result.sc"]).unwrap();
    assert!(panel.cancel_third_edit(&context, cmp).is_err());
    assert!(edit.exists());
    scratch.text(&["update-index", "--no-assume-unchanged", "Result.sc"]).unwrap();
    panel.cancel_third_edit(&context, cmp).unwrap();
    assert!(!edit.exists());
    assert_eq!(git.text(&["for-each-ref", "refs/heads"]).unwrap(), refs);

    let edit = panel.begin_third_edit(&host, &context, cmp, "Bracket.sc", 3).unwrap();
    let mut editor = Session::default();
    let path = edit.to_str().unwrap();
    editor.execute("doc.open", &json!({"path": path})).unwrap();
    editor.execute("solid.box", &json!({"length":7,"width":7,"height":7})).unwrap();
    editor.execute("file.save", &json!({"cache":false})).unwrap();
    drop(editor);
    let saved = std::fs::read(&edit).unwrap();
    let mut malformed = saved.clone();
    malformed.extend_from_slice(b"outside the native ZIP trailer");
    assert!(solidcraft_io::read_design(&malformed).is_err());
    std::fs::write(&edit, &malformed).unwrap();
    assert!(panel.accept_third_edit(&host, &context, cmp).is_err(), "do not import a container rejected by native reopen");
    std::fs::write(&edit, &saved).unwrap();
    let other = Host { enabled: true, account: Some(intcad_project::project::tickets::Person {
        account: "another-account".into(), name: "Pat".into(),
    }), ..Default::default() };
    assert!(panel.accept_third_edit(&other, &context, cmp).is_err());
    assert!(panel.accept_third_edit(&host, "obsolete", cmp).is_err());
    git.text(&["update-ref", &source, &base, &incoming]).unwrap();
    assert!(panel.accept_third_edit(&host, &context, cmp).is_err());
    assert_eq!(std::fs::read(&edit).unwrap(), saved);
    git.text(&["update-ref", &source, &incoming, &base]).unwrap();
    panel.accept_third_edit(&host, &context, cmp).unwrap();
    panel.prepare_comparison(&host, &context, cmp).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let candidate = view["comparison"]["candidate"]["commit"].as_str().unwrap();
    assert_eq!(git.parents(candidate).unwrap(), [current, incoming.clone()]);
    assert_eq!(git.blob(candidate, "Bracket.sc").unwrap().unwrap(), saved);
    assert_eq!(git.text(&["for-each-ref", "refs/heads"]).unwrap(), refs);
    assert_eq!(git.text(&["worktree", "list", "--porcelain"]).unwrap(), initial_worktrees);
    assert_eq!(git.resolve("HEAD").unwrap(), checkout);
    assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), live);

    panel.cancel_comparison(&context, cmp).unwrap();
    let bad_tree = git.tree_from(Some(&incoming), &[("Bracket.sc".into(), Some(malformed))]).unwrap();
    let bad_seed = git.commit_object(&bad_tree, &[incoming.clone()], "malformed input container\n").unwrap();
    git.text(&["update-ref", &source, &bad_seed, &incoming]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    panel.start_comparison(&host, &context, &source, &bad_seed).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();
    let compare_worktrees = git.text(&["worktree", "list", "--porcelain"]).unwrap();
    assert!(panel.begin_third_edit(&host, &context, cmp, "Bracket.sc", 3).is_err());
    assert_eq!(git.text(&["worktree", "list", "--porcelain"]).unwrap(), compare_worktrees);
    panel.cancel_comparison(&context, cmp).unwrap();
    panel.start_comparison(&host, &context, &source, &bad_seed).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();
    let stale_file = panel.begin_third_edit(&host, &context, cmp, "Bracket.sc", 2).unwrap();
    #[cfg(unix)]
    {
        let storage_parent = git.git_dir().join("intcad-work-items/editor-state");
        std::os::unix::fs::symlink(&root, &storage_parent).unwrap();
        assert!(panel.third_editor_storage(&context, cmp).is_err());
        assert!(!root.join(stale_file.parent().unwrap().file_name().unwrap()).exists());
        std::fs::remove_file(storage_parent).unwrap();
    }
    let storage = panel.third_editor_storage(&context, cmp).unwrap();
    assert!(storage.is_dir() && !storage.starts_with(stale_file.parent().unwrap()));
    panel.observe(None);
    panel.observe(Some(&root));
    assert_ne!(panel.context(), context);
    assert!(panel.accept_third_edit(&host, &context, cmp).is_err());
    assert!(panel.cancel_third_edit(&context, cmp).is_err());
    assert!(stale_file.is_file());
    assert_eq!(git.resolve(&source).unwrap(), bad_seed);
    assert_eq!(git.resolve("HEAD").unwrap(), checkout);
}

#[test]
fn panel_geometry_preview_is_bound_to_comparison_commits() {
    use intcad_project::work_items::{Git, panel::Panel};
    let (root, mut session) = project();
    let git = Git::open(&root).unwrap();
    let host = Host { enabled: true, account: Some(intcad_project::project::tickets::Person {
        account: "fixture".into(), name: "Pat".into(),
    }), ..Default::default() };
    let created = command::execute(&mut session, &host, "work_item.create",
        &json!({"kind":"ticket","title":"Bracket"})).unwrap().unwrap();
    let item = created["item"]["id"].as_str().unwrap();
    let task = format!("refs/heads/task/{item}");
    let work = format!("refs/heads/work/{item}/{}", format::new_id());
    let box_bytes = |size| {
        let mut design = solidcraft_engine::Session::new(Default::default());
        design.execute("solid.box", &json!({"length":size,"width":size,"height":size})).unwrap();
        solidcraft_io::write_design(&design.doc)
    };
    let make = |parent: &str, size| {
        let mut design = solidcraft_engine::Session::new(Default::default());
        design.execute("solid.box", &json!({"length":size,"width":size,"height":size})).unwrap();
        let doc = std::sync::Arc::make_mut(&mut design.doc);
        if size == 5 {
            doc.name = "A".repeat(2 * 1024 * 1024 + 1);
        }
        let packed = solidcraft_io::write_design_container(doc).unwrap();
        assert!(packed.len() < 2 * 1024 * 1024);
        doc.name = "Linked fixture".into();
        if size == 5 {
            doc.links.insert(0, solidcraft_engine::doc::DesignLink {
                path: "Bracket.sc".into(), feature: doc.features[0].id, inherited: Vec::new(), file_sha256: None,
            });
        }
        let tree = git.tree_from(Some(parent), &[
            ("Bracket.sc".into(), Some(box_bytes(size))),
            ("Packed.sc".into(), Some(packed)),
            ("Deleted.sc".into(), (size != 5).then(|| box_bytes(size))),
            ("Before.sc".into(), (size == 2).then(|| box_bytes(9))),
            ("Renamed.sc".into(), (size == 3).then(|| box_bytes(9))),
            ("Linked.sc".into(), Some(solidcraft_io::write_design(doc))),
        ]).unwrap();
        git.commit_object(&tree, &[parent.into()], "box fixture\n").unwrap()
    };
    let initial = git.resolve(&task).unwrap();
    let base = make(&initial, 2);
    let target = make(&base, 3);
    let source = make(&base, 5);
    git.text(&["update-ref", &task, &target]).unwrap();
    git.text(&["update-ref", &work, &source]).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let context = panel.context();
    assert!(panel.open(&context, item));
    settle_read(&mut panel);
    panel.start_comparison(&host, &context, &work, &source).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let comparison = view["comparison"]["id"].as_str().unwrap();
    let renamed = view["comparison"]["conflicts"].as_array().unwrap().iter()
        .find(|entry| entry["path"] == "Renamed.sc").unwrap();
    let ancestor_stage = renamed["stages"].as_array().unwrap().iter()
        .find(|entry| entry["stage"] == 1).unwrap();
    assert_eq!(ancestor_stage["canPreview"], false);
    let moved = make(&source, 30);
    git.text(&["update-ref", &work, &moved, &source]).unwrap();
    let live = box_bytes(60);
    std::fs::write(root.join("Bracket.sc"), &live).unwrap();
    let preview = |stage| panel.comparison_geometry(&context, comparison, "Bracket.sc", stage).unwrap();
    let ancestor = preview(1);
    let current = preview(2);
    let incoming = preview(3);
    for (geometry, commit) in [(&ancestor, &base), (&current, &target), (&incoming, &source)] {
        assert_eq!(&geometry.revision, commit);
        assert_eq!(geometry.object, git.resolve(&format!("{commit}:Bracket.sc")).unwrap());
        assert!(!geometry.scene.meshes.is_empty());
    }
    assert!((incoming.camera.distance / ancestor.camera.distance - 2.5).abs() < 1e-6);
    assert!((current.camera.distance / ancestor.camera.distance - 1.5).abs() < 1e-6);
    assert!(panel.comparison_geometry("obsolete", comparison, "Bracket.sc", 3).is_err());
    assert!(panel.comparison_geometry(&context, "obsolete", "Bracket.sc", 3).is_err());
    assert!(panel.comparison_geometry(&context, comparison, "Other.sc", 3).is_err());
    assert!(panel.comparison_geometry(&context, comparison, "Bracket.sc", 0).is_err());
    assert!(panel.comparison_geometry(&context, comparison, "Deleted.sc", 3).is_err());
    assert!(panel.comparison_geometry(&context, comparison, "Packed.sc", 2).is_ok());
    assert!(matches!(panel.comparison_geometry(&context, comparison, "Packed.sc", 3),
        Err(error) if error.contains("expanded metadata limit")));
    assert!(matches!(panel.comparison_geometry(&context, comparison, "Linked.sc", 3),
        Err(error) if error.contains("self-contained")));
    let job = panel.begin_preview(&context, comparison, "Bracket.sc", 2).unwrap();
    assert!(panel.begin_preview(&context, comparison, "Bracket.sc", 3).is_err());
    let result = job.render();
    assert!(result.is_err(), "a process with no desktop renderer must not return a substitute image");
    assert!(panel.complete_preview(&context, comparison, result).is_ok());
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert_eq!(view["comparison"]["previewPending"], false);
    assert!(view["comparison"]["previewError"]["details"].as_str().unwrap().contains("no renderer"));
    assert_eq!(view["comparison"]["previewError"]["situation"], "unknown");
    let job = panel.begin_preview(&context, comparison, "Bracket.sc", 3).unwrap();
    assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), live);
    assert_eq!(git.resolve(&work).unwrap(), moved);
    panel.cancel_comparison(&context, comparison).unwrap();
    assert!(panel.complete_preview(&context, comparison, job.render()).is_err());
}

#[test]
fn panel_comparison_pins_both_tips_and_never_freezes_unresolved_paths() {
    use intcad_project::{project::tickets, work_items::{Git, panel::Panel}};
    let (root, mut session) = project();
    let git = Git::open(&root).unwrap();
    let host = Host {
        enabled: true, account: Some(tickets::Person { account: "fixture".into(), name: "Pat".into() }),
        ..Default::default()
    };
    let created = command::execute(&mut session, &host, "work_item.create",
        &json!({"kind":"ticket","title":"Bracket"})).unwrap().unwrap();
    let id = created["item"]["id"].as_str().unwrap();
    let target_ref = format!("refs/heads/task/{id}");
    let source_ref = format!("refs/heads/work/{id}/{}", format::new_id());
    let initial = git.resolve(&target_ref).unwrap();
    let tree = git.tree_from(Some(&initial), &[
        (".gitattributes".into(), Some(b"Bracket.sc text eol=lf\n".to_vec())),
    ]).unwrap();
    let fixture = git.commit_object(&tree, &[initial.clone()], "fixture attributes\n").unwrap();
    let revision = |parent: &str, bytes: &[u8]| {
        let tree = git.tree_from(Some(parent), &[
            ("Bracket.sc".into(), Some(bytes.to_vec())),
            ("Part.sc".into(), Some(bytes.to_vec())),
            ("Notes.txt".into(), Some(bytes.iter().copied().filter(|byte| *byte != b'\r').collect())),
        ]).unwrap();
        git.commit_object(&tree, &[parent.into()], "fixture version\n").unwrap()
    };
    // Git's normal text driver could merge these independent lines. CAD files
    // still require a whole-file decision on both paths.
    let before_bytes = b"{\n\"hole\": 1,\n\"width\": 10,\n\"height\": 20,\n\"units\": \"mm\",\n\"rib\": false\n}\n";
    let target_bytes = b"{\r\n\"hole\": 2,\r\n\"width\": 10,\r\n\"height\": 20,\r\n\"units\": \"mm\",\r\n\"rib\": false\r\n}\r\n";
    let source_bytes = b"{\n\"hole\": 1,\n\"width\": 10,\n\"height\": 20,\n\"units\": \"mm\",\n\"rib\": true\n}\n";
    let base = revision(&fixture, before_bytes);
    let target = revision(&base, target_bytes);
    let source = revision(&base, source_bytes);
    git.text(&["update-ref", &target_ref, &target, &initial]).unwrap();
    git.text(&["update-ref", &source_ref, &source]).unwrap();
    let refs = git.text(&["for-each-ref", "refs/heads"]).unwrap();
    let head_worktrees = git.text(&["worktree", "list", "--porcelain"]).unwrap();
    let head = git.resolve("HEAD").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = git.git_dir().join("hooks/post-checkout");
        std::fs::write(&hook, "#!/bin/sh\ntouch unexpected-checkout-hook\n").unwrap();
        std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let context = panel.context();
    assert!(panel.open(&context, id));
    settle_read(&mut panel);
    assert!(panel.start_comparison(&Host::default(), &context, &source_ref, &source).is_err());
    assert!(panel.start_comparison(&host, &context, &source_ref, &base).is_err());
    let alternate = format!("refs/heads/{source_ref}");
    git.text(&["update-ref", &alternate, &source]).unwrap();
    git.text(&["update-ref", "-d", &source_ref, &source]).unwrap();
    assert!(panel.start_comparison(&host, &context, &source_ref, &source).is_err(), "a literal ref must not resolve to another namespace");
    git.text(&["update-ref", &source_ref, &source]).unwrap();
    git.text(&["update-ref", "-d", &alternate, &source]).unwrap();
    panel.start_comparison(&host, &context, &source_ref, &source).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let comparison = &view["comparison"];
    let comparison_id = comparison["id"].as_str().unwrap();
    assert_eq!(comparison["targetTip"], target);
    assert_eq!(comparison["sourceTip"], source);
    assert_eq!(comparison["base"], base);
    assert_eq!(comparison["conflicts"].as_array().unwrap().len(), 2);
    assert!(comparison["conflicts"][0]["stages"][0].get("text").is_none());
    let scratch_listing = git.text(&["worktree", "list", "--porcelain"]).unwrap();
    let scratch = scratch_listing.lines().filter_map(|line| line.strip_prefix("worktree "))
        .find(|path| path.contains("intcad-work-items")).unwrap();
    assert!(!std::path::Path::new(scratch).join("unexpected-checkout-hook").exists());
    assert!(panel.prepare_comparison(&host, &context, comparison_id).is_err());
    panel.choose_comparison(&host, &context, comparison_id, "Bracket.sc", "current").unwrap();
    assert!(panel.prepare_comparison(&host, &context, comparison_id).is_err());
    panel.cancel_comparison(&context, comparison_id).unwrap();
    assert_eq!(git.text(&["for-each-ref", "refs/heads"]).unwrap(), refs);
    // Closing keeps the private scratch so the comparison can be reopened; only an explicit
    // Abandon retires it.
    assert_ne!(git.text(&["worktree", "list", "--porcelain"]).unwrap(), head_worktrees);
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    let state = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let saved = state["detail"]["integrations"].as_array().unwrap().last().unwrap()["id"]
        .as_str().unwrap().to_owned();
    panel.open_saved_comparison(&host, &context, &saved, true).unwrap();
    assert_eq!(git.text(&["worktree", "list", "--porcelain"]).unwrap(), head_worktrees);
    assert!(git.text(&["for-each-ref", "refs/intcad/candidates"]).unwrap().is_empty());
    assert_eq!(git.resolve("HEAD").unwrap(), head);
    assert!(git.status().unwrap().is_empty());

    panel.start_comparison(&host, &context, &source_ref, &source).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let id = view["comparison"]["id"].as_str().unwrap();
    git.text(&["update-ref", &source_ref, &base, &source]).unwrap();
    panel.cancel_comparison(&context, id).unwrap();
    assert_eq!(git.resolve(&source_ref).unwrap(), base);
    assert_eq!(git.resolve(&target_ref).unwrap(), target);
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    let state = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let saved = state["detail"]["integrations"].as_array().unwrap().last().unwrap()["id"]
        .as_str().unwrap().to_owned();
    panel.open_saved_comparison(&host, &context, &saved, true).unwrap();
    assert_eq!(git.text(&["worktree", "list", "--porcelain"]).unwrap(), head_worktrees);
    git.text(&["update-ref", &source_ref, &source, &base]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    panel.start_comparison(&host, &context, &source_ref, &source).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let id = view["comparison"]["id"].as_str().unwrap();
    panel.choose_comparison(&host, &context, id, "Bracket.sc", "current").unwrap();
    panel.choose_comparison(&host, &context, id, "Part.sc", "incoming").unwrap();
    git.text(&["config", "user.name", ""]).unwrap();
    assert!(panel.prepare_comparison(&host, &context, id).is_err());
    assert!(panel.choose_comparison(&host, &context, id, "Bracket.sc", "incoming").is_err());
    git.text(&["config", "user.name", "IntCAD Test"]).unwrap();
    panel.prepare_comparison(&host, &context, id).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let candidate = view["comparison"]["candidate"]["commit"].as_str().unwrap();
    assert_eq!(git.parents(candidate).unwrap(), [target.clone(), source.clone()]);
    let entry = |rev: &str, path: &str| git.text(&["ls-tree", rev, "--", path]).unwrap();
    assert_eq!(entry(candidate, "Bracket.sc"), entry(&target, "Bracket.sc"));
    assert_eq!(entry(candidate, "Part.sc"), entry(&source, "Part.sc"));
    assert_eq!(git.blob(candidate, "Bracket.sc").unwrap().unwrap(), target_bytes);
    assert_eq!(git.blob(candidate, "Part.sc").unwrap().unwrap(), source_bytes);
    assert_eq!(git.blob(candidate, "Notes.txt").unwrap().unwrap(),
        b"{\n\"hole\": 2,\n\"width\": 10,\n\"height\": 20,\n\"units\": \"mm\",\n\"rib\": true\n}\n");
    assert_eq!(git.text(&["for-each-ref", "refs/heads"]).unwrap(), refs);
    panel.cancel_comparison(&context, id).unwrap();

    let included = git.git_dir().join("comparison-included-config");
    std::fs::write(&included, "[filter \"foreign\"]\nsmudge = false\n").unwrap();
    git.text(&["config", "include.path", included.to_str().unwrap()]).unwrap();
    let refused = panel.start_comparison(&host, &context, &source_ref, &source).unwrap_err();
    assert!(refused.contains("local filter.foreign.smudge"), "{refused}");
    git.text(&["config", "--unset", "include.path"]).unwrap();

    let attrs = git.tree_from(Some(&base), &[(".gitattributes".into(), Some(b"*.sc merge=text\n".to_vec()))]).unwrap();
    let attrs_base = git.commit_object(&attrs, &[base], "force text merge\n").unwrap();
    let text_target: Vec<_> = target_bytes.iter().copied().filter(|byte| *byte != b'\r').collect();
    let attrs_target = revision(&attrs_base, &text_target);
    let attrs_source = revision(&attrs_base, source_bytes);
    git.text(&["update-ref", &target_ref, &attrs_target, &target]).unwrap();
    git.text(&["update-ref", &source_ref, &attrs_source, &source]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    let refused = panel.start_comparison(&host, &context, &source_ref, &attrs_source).unwrap_err();
    assert!(refused.contains("whole file"), "{refused}");
    assert_eq!(git.text(&["worktree", "list", "--porcelain"]).unwrap(), head_worktrees);
}

#[test]
fn panel_empty_list_exposes_the_named_create_base() {
    use intcad_project::work_items::{Git, panel::Panel};
    let (root, _) = project();
    let git = Git::open(&root).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert_eq!(view["items"], json!([]));
    assert_eq!(view["createBase"], json!({
        "reference": "refs/heads/main", "tip": git.resolve("HEAD").unwrap()
    }));
}

mod panel_definitions {
    use super::*;
    use intcad_project::{project::tickets::Person, work_items::{
        Actor, actor_of_commit, Git, Item, WorkItems,
        panel::{AddVolumeRequirement, CreateDefinition, DefinitionKind, DefinitionPin, EditDefinition, Panel},
    }};
    use serde_json::Value;

    fn host() -> Host {
        Host {
            enabled: true,
            account: Some(Person { account: "native-account".into(), name: "Pat".into() }),
            ..Default::default()
        }
    }

    fn view(panel: &Panel) -> Value {
        serde_json::to_value(panel.snapshot().unwrap()).unwrap()
    }

    fn create(panel: &Panel) -> CreateDefinition {
        CreateDefinition {
            base: serde_json::from_value(view(panel)["createBase"].clone()).unwrap(),
            kind: DefinitionKind::Ticket,
            title: "Backlog bracket".into(),
            description: "First line\nSecond line".into(),
        }
    }

    fn edit(panel: &Panel, id: &str) -> EditDefinition {
        EditDefinition {
            item: id.into(),
            target: serde_json::from_value(view(panel)["detail"]["editTarget"].clone()).unwrap(),
            title: "Revised requirement".into(),
            description: "Updated constraint".into(),
        }
    }

    #[test]
    fn create_records_one_definition_on_an_absent_task_without_touching_checkout() {
        let (root, _) = project();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let index = std::fs::read(git.git_dir().join("index")).unwrap();
        std::fs::write(root.join("Bracket.sc"), b"unsaved worktree bytes").unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        let draft = create(&panel);
        panel.submit_create(&host(), &context, "first-create", draft.clone());
        let receipt = view(&panel)["definitionReceipt"].clone();
        assert_eq!(receipt["status"], "recorded", "{receipt}");
        assert_eq!(receipt["operation"], "create");
        assert_eq!(receipt["request"], "first-create");
        let id = receipt["item"].as_str().unwrap();
        assert_eq!(id.len(), 36);
        let reference = format!("refs/heads/task/{id}");
        assert_eq!(receipt["reference"], reference);
        let commit = git.resolve(&reference).unwrap();
        assert_eq!(receipt["commit"], commit);
        assert_eq!(git.parents(&commit).unwrap(), [base.clone()]);
        assert_eq!(git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", &commit]).unwrap(), Item::path(id));
        let item = WorkItems::open(&root).unwrap().load_at(id, &commit).unwrap();
        assert_eq!((item.title.as_str(), item.description.as_str(), item.key.as_deref()), ("Backlog bracket", "First line\nSecond line", Some("T01")));
        assert_eq!(git.text(&["show", "-s", "--format=%B", &commit]).unwrap(),
            "Work Items: create definition\n\nWork-Items-Actor: native-account");
        assert_eq!(view(&panel)["detail"]["id"], id);
        assert!(panel.refresh(&context));
        settle_read(&mut panel);
        panel.submit_create(&host(), &context, "first-create", draft.clone());
        assert_eq!(view(&panel)["definitionReceipt"], receipt);
        let mut different = draft;
        different.title = "Another draft".into();
        panel.submit_create(&host(), &context, "first-create", different);
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        assert_eq!(git.refs(&["refs/heads/task"]).unwrap(), [(reference, commit)]);
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        assert_eq!(std::fs::read(git.git_dir().join("index")).unwrap(), index);
        assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), b"unsaved worktree bytes");
    }

    #[test]
    fn create_rejects_another_named_head_at_the_same_commit_and_a_moved_base() {
        let (root, _) = project();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        let draft = create(&panel);
        git.text(&["switch", "-c", "other"]).unwrap();
        assert_eq!(git.resolve("HEAD").unwrap(), base);
        panel.submit_create(&host(), &context, "old-name", draft.clone());
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "stale");
        git.text(&["switch", "main"]).unwrap();
        git.text(&["commit", "--allow-empty", "-m", "new base"]).unwrap();
        panel.submit_create(&host(), &context, "old-tip", draft);
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "stale");
        assert!(git.refs(&["refs/heads/task"]).unwrap().is_empty());
        git.text(&["switch", "--detach"]).unwrap();
        assert!(panel.refresh(&context));
        settle_read(&mut panel);
        assert!(view(&panel)["createBase"].is_null());
    }

    #[test]
    fn create_has_no_success_receipt_if_git_cannot_lock_the_base() {
        let (root, _) = project();
        let git = Git::open(&root).unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        let draft = create(&panel);
        let lock = git.git_dir().join("refs/heads/main.lock");
        std::fs::write(&lock, b"external Git writer").unwrap();
        panel.submit_create(&host(), &context, "blocked", draft.clone());
        let receipt = view(&panel)["definitionReceipt"].clone();
        assert_eq!(receipt["status"], "refused", "{receipt}");
        assert!(git.refs(&["refs/heads/task"]).unwrap().is_empty());
        std::fs::remove_file(lock).unwrap();
        panel.submit_create(&host(), &context, "blocked", draft.clone());
        assert_eq!(view(&panel)["definitionReceipt"], receipt);
        assert!(git.refs(&["refs/heads/task"]).unwrap().is_empty());
        panel.submit_create(&host(), &context, "explicit-retry", draft);
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "recorded");
    }

    #[test]
    fn edit_preserves_the_pinned_definition_fields_and_rejects_stale_and_noop() {
        let (root, _) = project();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let id = "req-1";
        let path = Item::path(id);
        let reference = "refs/heads/task/req-1";
        let mut original = json!({"v":1, "id":id, "kind":"requirement", "title":"Old",
            "key":null, "description":"Old description", "links":[{"rel":"parent", "id":"goal-1", "custom":[1,2]}],
            "extension":{"nested":true}});
        // A newer writer can store numeric fields beyond this reader's
        // precision. Do not corrupt them just because the title changed.
        let mut original_bytes = serde_json::to_vec(&original).unwrap();
        assert_eq!(original_bytes.pop(), Some(b'}'));
        original_bytes.extend_from_slice(br#","largeExtension":1234567890123456789012345678901234567890}"#);
        let tree = git.tree_from(Some(&base), &[(path.clone(), Some(original_bytes))]).unwrap();
        let initial = git.commit_object(&tree, &[base.clone()], "initial").unwrap();
        git.text(&["update-ref", reference, &initial]).unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, id));
    settle_read(&mut panel);
        let draft = edit(&panel, id);
        let moved = git.commit_object(&tree, &[initial.clone()], "someone else").unwrap();
        git.text(&["update-ref", reference, &moved, &initial]).unwrap();
        panel.submit_edit(&host(), &context, "old-edit", draft);
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "stale");
        assert_eq!(git.resolve(reference).unwrap(), moved);
        assert!(panel.refresh(&context));
        settle_read(&mut panel);
        let draft = edit(&panel, id);
        panel.submit_edit(&host(), &context, "edit", draft.clone());
        let receipt = view(&panel)["definitionReceipt"].clone();
        assert_eq!(receipt["status"], "recorded", "{receipt}");
        assert_eq!(receipt["operation"], "edit");
        assert_eq!(receipt["item"], id);
        assert_eq!(receipt["reference"], reference);
        let commit = git.resolve(reference).unwrap();
        assert_eq!(receipt["commit"], commit);
        assert_eq!(git.parents(&commit).unwrap(), [moved]);
        original["title"] = json!("Revised requirement");
        original["description"] = json!("Updated constraint");
        let edited = String::from_utf8(git.blob(&commit, &path).unwrap().unwrap()).unwrap();
        assert!(edited.contains("1234567890123456789012345678901234567890"), "{edited}");
        let mut edited: Value = serde_json::from_str(&edited).unwrap();
        edited.as_object_mut().unwrap().remove("largeExtension").unwrap();
        assert_eq!(edited, original);
        assert_eq!(git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", &commit]).unwrap(), path);
        let same = edit(&panel, id);
        panel.submit_edit(&host(), &context, "noop", same);
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        assert_eq!(git.resolve(reference).unwrap(), commit);
        assert_eq!(git.resolve("HEAD").unwrap(), base);
    }

    #[test]
    fn definitions_refuse_unauthorized_invalid_or_unsafe_contexts() {
        let (root, _) = project();
        let git = Git::open(&root).unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        let draft = create(&panel);
        for (request, person) in [("signed-out", Host { enabled: true, ..Host::default() }),
            ("disabled", Host { enabled: false, ..host() })] {
            panel.submit_create(&person, &context, request, draft.clone());
            assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        }
        let mut invalid = draft.clone();
        invalid.title = " ".repeat(201) + "title";
        panel.submit_create(&host(), &context, "oversize", invalid);
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        let mut invalid = draft.clone();
        invalid.description = "no\0".into();
        panel.submit_create(&host(), &context, "nul", invalid);
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        git.text(&["config", "filter.fixture.smudge", "cat"]).unwrap();
        panel.submit_create(&host(), &context, "unsafe-config", draft.clone());
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        assert!(panel.refresh(&context));
        settle_read(&mut panel);
        let blocked = view(&panel);
        assert!(blocked["createBase"].is_null());
        assert!(blocked["definitionAdmissionError"]["details"].as_str().unwrap_or_default().contains("filter.fixture.smudge"));
        assert_eq!(blocked["definitionAdmissionError"]["situation"], "project_unusable");
        git.text(&["config", "--unset", "filter.fixture.smudge"]).unwrap();
        assert!(panel.refresh(&context));
        settle_read(&mut panel);
        assert!(view(&panel)["definitionAdmissionError"].is_null());
        git.text(&["config", "remote.test.promisor", "true"]).unwrap();
        panel.submit_create(&host(), &context, "partial-clone", draft.clone());
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        git.text(&["config", "--unset", "remote.test.promisor"]).unwrap();
        std::fs::write(git.git_dir().join("MERGE_HEAD"), git.resolve("HEAD").unwrap()).unwrap();
        panel.submit_create(&host(), &context, "merge-in-progress", draft.clone());
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        std::fs::remove_file(git.git_dir().join("MERGE_HEAD")).unwrap();
        panel.observe(None);
        panel.observe(Some(&root));
        panel.submit_create(&host(), &context, "former-panel", draft);
        assert!(view(&panel)["definitionReceipt"].is_null());
        assert!(git.refs(&["refs/heads/task"]).unwrap().is_empty());
    }

    #[test]
    fn edit_refuses_checked_out_symbolic_divergent_and_fetched_only_targets() {
        let (root, _) = project();
        let git = Git::open(&root).unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        panel.submit_create(&host(), &context, "create", create(&panel));
        let receipt = view(&panel)["definitionReceipt"].clone();
        assert_eq!(receipt["status"], "recorded");
        let id = receipt["item"].as_str().unwrap();
        let reference = receipt["reference"].as_str().unwrap();
        let tip = receipt["commit"].as_str().unwrap();
        let draft = edit(&panel, id);
        let owner = Temp::new("definition-owner");
        let linked = owner.join("checkout");
        git.text(&["worktree", "add", "-q", linked.to_str().unwrap(), reference.trim_start_matches("refs/heads/")]).unwrap();
        panel.submit_edit(&host(), &context, "linked", draft.clone());
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        assert_eq!(git.resolve(reference).unwrap(), tip);
        git.text(&["worktree", "remove", linked.to_str().unwrap()]).unwrap();
        git.text(&["switch", reference.trim_start_matches("refs/heads/")]).unwrap();
        panel.submit_edit(&host(), &context, "current", draft.clone());
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        assert_eq!(git.resolve(reference).unwrap(), tip);
        git.text(&["switch", "main"]).unwrap();
        let fetched = format!("refs/remotes/fixture/task/{id}");
        let other = git.commit_object(&git.commit_tree(tip).unwrap(), &[tip.into()], "remote move").unwrap();
        git.text(&["update-ref", &fetched, &other]).unwrap();
        panel.submit_edit(&host(), &context, "divergent", draft.clone());
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        assert_eq!(git.resolve(reference).unwrap(), tip);
        assert!(panel.refresh(&context));
        settle_read(&mut panel);
        assert!(view(&panel)["detail"]["editTarget"].is_null());
        git.text(&["update-ref", &fetched, tip, &other]).unwrap();
        assert!(panel.refresh(&context));
        settle_read(&mut panel);
        assert_eq!(view(&panel)["detail"]["editTarget"], json!(DefinitionPin { reference: reference.into(), tip: tip.into() }));
        git.text(&["update-ref", "-d", reference, tip]).unwrap();
        git.text(&["symbolic-ref", reference, &fetched]).unwrap();
        panel.submit_edit(&host(), &context, "alias", draft);
        assert_eq!(view(&panel)["definitionReceipt"]["status"], "refused");
        assert!(panel.refresh(&context));
        settle_read(&mut panel);
        assert!(view(&panel)["detail"]["editTarget"].is_null());
        assert_eq!(git.text(&["symbolic-ref", reference]).unwrap(), fetched);
        git.text(&["symbolic-ref", "--delete", reference]).unwrap();
        assert!(panel.refresh(&context));
        settle_read(&mut panel);
        assert!(view(&panel)["detail"]["editTarget"].is_null());
        assert!(view(&panel)["detail"]["definition"].is_object());
        assert_eq!(git.resolve(&fetched).unwrap(), tip);
    }

    #[test]
    fn an_agent_host_is_recorded_as_the_agent_in_every_definition_route() {
        let (root, _) = project();
        let git = Git::open(&root).unwrap();
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        let agent = Host {
            enabled: true,
            account: Some(Person { account: "alice".into(), name: "Pat".into() }),
            agent: Some("claude".into()),
            ..Default::default()
        };
        let expected = Actor::agent("alice", "claude").unwrap();
        let recorded_actor = |commit: &str| {
            actor_of_commit(&git.text(&["show", "-s", "--format=%B", commit]).unwrap())
        };

        panel.submit_create(&agent, &context, "agent-create", create(&panel));
        let receipt = view(&panel)["definitionReceipt"].clone();
        assert_eq!(receipt["status"], "recorded", "{receipt}");
        let ticket = receipt["item"].as_str().unwrap().to_string();
        assert_eq!(recorded_actor(receipt["commit"].as_str().unwrap()), Some(expected.clone()));

        panel.submit_edit(&agent, &context, "agent-edit", edit(&panel, &ticket));
        let receipt = view(&panel)["definitionReceipt"].clone();
        assert_eq!(receipt["status"], "recorded", "{receipt}");
        assert_eq!(recorded_actor(receipt["commit"].as_str().unwrap()), Some(expected.clone()));

        let mut goal = create(&panel);
        goal.kind = DefinitionKind::Goal;
        goal.title = "Ship the bracket".into();
        goal.description = String::new();
        panel.submit_create(&agent, &context, "agent-goal", goal);
        let receipt = view(&panel)["definitionReceipt"].clone();
        assert_eq!(receipt["status"], "recorded", "{receipt}");
        let goal_id = receipt["item"].as_str().unwrap().to_string();
        assert!(panel.open(&context, &goal_id));
        assert!(panel.refresh(&context));
        let target: DefinitionPin = serde_json::from_value(view(&panel)["detail"]["editTarget"].clone()).unwrap();
        panel.submit_requirement(&agent, &context, "agent-volume", AddVolumeRequirement {
            item: goal_id.clone(),
            target: target.clone(),
            title: "Whole-design volume".into(),
            path: "Bracket.sc".into(),
            max_mm3: 24000.0,
        });
        let receipt = view(&panel)["requirementReceipt"].clone();
        assert_eq!(receipt["status"], "refused", "{receipt}");
        assert!(
            receipt["error"]["details"]
                .as_str()
                .unwrap()
                .contains("an agent can only propose a requirement"),
            "{receipt}"
        );
        panel.submit_requirement(&host(), &context, "person-volume", AddVolumeRequirement {
            item: goal_id,
            target,
            title: "Whole-design volume".into(),
            path: "Bracket.sc".into(),
            max_mm3: 24000.0,
        });
        let receipt = view(&panel)["requirementReceipt"].clone();
        assert_eq!(receipt["status"], "recorded", "{receipt}");
        assert_eq!(
            recorded_actor(receipt["commit"].as_str().unwrap()),
            Some(Actor::human("native-account").unwrap())
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn panel_comment_queued_behind_comparison_gets_a_correlated_refusal_without_writing() {
    use intcad_project::{project::tickets, work_items::{Git, WorkItems, panel::Panel}};
    let (root, mut session) = project();
    let git = Git::open(&root).unwrap();
    let host = Host {
        enabled: true, account: Some(tickets::Person { account: "native-account".into(), name: "Pat".into() }),
        ..Default::default()
    };
    let created = command::execute(&mut session, &host, "work_item.create",
        &json!({"kind":"ticket","title":"Bracket"})).unwrap().unwrap();
    let item = created["item"]["id"].as_str().unwrap();
    let task = format!("refs/heads/task/{item}");
    let before = git.resolve(&task).unwrap();
    let source = format!("refs/heads/work/{item}/{}", format::new_id());
    let tree = git.tree_from(Some(&before), &[("Notes.txt".into(), Some(b"Contribution\n".to_vec()))]).unwrap();
    let contribution = git.commit_object(&tree, &[before.clone()], "contribution\n").unwrap();
    git.text(&["update-ref", &source, &contribution]).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let context = panel.context();
    let view = |panel: &Panel| serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert!(panel.open(&context, item));
    settle_read(&mut panel);
    panel.submit_comment(&host, &context, item, &before, "already-recorded", "Recorded before review");
    let recorded = view(&panel)["comment"].clone();
    assert_eq!(recorded["status"], "recorded");
    let tip = git.resolve(&task).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    assert!(view(&panel)["comment"].is_null());
    panel.start_comparison(&host, &context, &source, &contribution).unwrap();
    let review = view(&panel)["comparison"]["id"].as_str().unwrap().to_owned();
    let refs = git.text(&["for-each-ref"]).unwrap();
    let index = std::fs::read(git.git_dir().join("index")).unwrap();

    panel.submit_comment(&host, "old-context", item, &tip, "wrong-context", "Do not record");
    panel.submit_comment(&host, &context, "other-item", &tip, "wrong-item", "Do not record");
    panel.submit_comment(&host, &context, item, &tip, "invalid/request", "Do not record");
    assert!(view(&panel)["comment"].is_null());

    panel.submit_comment(&host, &context, item, &tip, "queued-comment", "Keep this draft");
    let refused = view(&panel);
    assert_eq!(refused["comment"], json!({"item": item, "request": "queued-comment", "status": "refused",
        "error": {"situation": "refused", "refusal": "close_comparison", "action": "none",
            "details": "close the open comparison before submitting a comment"}, "identity": false}));
    assert_eq!(refused["comparison"]["id"], review);
    assert_eq!(git.text(&["for-each-ref"]).unwrap(), refs);
    assert_eq!(std::fs::read(git.git_dir().join("index")).unwrap(), index);
    panel.cancel_comparison(&context, &review).unwrap();
    assert_eq!(view(&panel)["comment"], refused["comment"], "closing review must preserve the terminal refusal");

    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    panel.start_comparison(&host, &context, &source, &contribution).unwrap();
    let review = view(&panel)["comparison"]["id"].as_str().unwrap().to_owned();
    panel.submit_comment(&host, &context, item, &before, "already-recorded", "Recorded before review");
    assert_eq!(view(&panel)["comment"], recorded, "review must not replace a cached success with refusal");
    assert_eq!(git.resolve(&task).unwrap(), tip);
    panel.submit_comment(&host, &context, item, &tip, "queued-before-publish", "Keep this draft too");
    let refusal = view(&panel)["comment"].clone();
    assert_eq!(refusal["status"], "refused");
    panel.prepare_comparison(&host, &context, &review).unwrap();
    let candidate = view(&panel)["comparison"]["candidate"]["commit"].as_str().unwrap().to_owned();
    panel.publish_comparison(&host, &context, &review, &candidate).unwrap();
    panel.cancel_comparison(&context, &review).unwrap();
    assert_eq!(view(&panel)["comment"], refusal, "rereading after publishing the comparison must preserve the refusal");
    assert_eq!(git.resolve(&task).unwrap(), candidate);
    assert_eq!(WorkItems::open(&root).unwrap().events(item).unwrap().len(), 1);
    assert!(git.status().unwrap().is_empty());
}

#[test]
fn panel_comment_requires_native_actor_and_the_seen_local_tip() {
    use intcad_project::{project::tickets, work_items::{Git, WorkItems, panel::Panel}};
    let (root, mut session) = project();
    let owner = Temp::new("comment-owner");
    let git = Git::open(&root).unwrap();
    let mut host = signed_out();
    let created = command::execute(&mut session, &signed_in("fixture"), "work_item.create",
        &json!({"kind":"ticket","title":"Bracket"})).unwrap().unwrap();
    let id = created["item"]["id"].as_str().unwrap();
    let reference = format!("refs/heads/task/{id}");
    let initial = git.resolve(&reference).unwrap();
    let head = git.resolve("HEAD").unwrap();
    let index = std::fs::read(git.git_dir().join("index")).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let context = panel.context();
    assert!(panel.open(&context, id));
    settle_read(&mut panel);
    let result = |panel: &Panel| serde_json::to_value(panel.snapshot().unwrap()).unwrap()["comment"].clone();
    panel.submit_comment(&host, &context, id, &initial, "request-1", "Draft comment");
    assert_eq!(result(&panel)["status"], "refused");
    assert_eq!(git.resolve(&reference).unwrap(), initial);
    host.account = Some(tickets::Person { account: "native-account".into(), name: "Pat".into() });
    let other = WorkItems::open(&root).unwrap().comment(id, &intcad_project::work_items::Actor::human("Other").unwrap(), "New note", None).unwrap().commit;
    panel.submit_comment(&host, &context, id, &initial, "request-2", "Draft comment");
    assert_eq!(result(&panel)["status"], "stale");
    assert_eq!(git.resolve(&reference).unwrap(), other);
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    assert_eq!(git.resolve(&reference).unwrap(), other, "refresh must not publish the draft");
    panel.submit_comment(&host, &context, id, &other, "request-3", "Draft comment");
    let commit = git.resolve(&reference).unwrap();
    assert_eq!(result(&panel)["status"], "recorded");
    assert_eq!(result(&panel)["commit"], commit);
    assert_eq!(git.parents(&commit).unwrap(), [other.clone()]);
    let events = WorkItems::open(&root).unwrap().events(id).unwrap();
    assert_eq!(events.len(), 2);
    let saved = events.iter().find(|event| event.text.as_deref() == Some("Draft comment")).unwrap();
    assert_eq!(saved.actor, "native-account");
    panel.submit_comment(&host, &context, id, &other, "request-3", "Draft comment");
    assert_eq!(git.resolve(&reference).unwrap(), commit, "duplicate click must not record another event");
    assert_eq!(result(&panel)["status"], "recorded", "transport replay cannot erase the original receipt");
    assert_eq!(result(&panel)["commit"], commit);
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    panel.submit_comment(&host, &context, id, &other, "request-3", "Draft comment");
    assert_eq!(result(&panel)["commit"], commit, "local refresh cannot forget a published request");
    panel.observe(None);
    panel.observe(Some(&root));
    panel.submit_comment(&host, &context, id, &commit, "late", "Must not be recorded");
    assert_eq!(git.resolve(&reference).unwrap(), commit);
    assert_eq!(git.resolve("HEAD").unwrap(), head);
    assert_eq!(std::fs::read(git.git_dir().join("index")).unwrap(), index);
    assert!(git.status().unwrap().is_empty());
    let linked = owner.join("checkout");
    git.text(&["worktree", "add", "-q", linked.to_str().unwrap(), &format!("task/{id}")]).unwrap();
    let current = panel.context();
    assert!(panel.open(&current, id));
    settle_read(&mut panel);
    panel.submit_comment(&host, &current, id, &commit, "request-4", "Refuse from another checkout");
    assert_eq!(result(&panel)["status"], "refused");
    assert_eq!(git.resolve(&reference).unwrap(), commit);
    panel.observe(Some(&linked));
    let context = panel.context();
    assert!(panel.open(&context, id));
    settle_read(&mut panel);
    panel.submit_comment(&host, &context, id, &commit, "request-5", "From owning checkout");
    assert_eq!(result(&panel)["status"], "recorded");
    let checkout = Git::open(&linked).unwrap();
    assert_eq!(checkout.resolve("HEAD").unwrap(), result(&panel)["commit"].as_str().unwrap());
    assert!(checkout.status().unwrap().is_empty());
    drop(checkout);
    drop(panel);
    git.text(&["worktree", "remove", linked.to_str().unwrap()]).unwrap();
}

#[test]
fn panel_reads_stable_ids_and_rejects_a_former_worktree_context() {
    use intcad_project::work_items::{Git, Item, format, panel::Panel};
    let (root, mut session) = project();
    let host = signed_in("fixture");
    let owner = Temp::new("linked");
    let created = command::execute(&mut session, &host, "work_item.create",
        &json!({"kind":"ticket","title":"Revise the bracket"})).unwrap().unwrap();
    let id = created["item"]["id"].as_str().unwrap();
    let reference = format!("refs/heads/task/{id}");
    let git = Git::open(&root).unwrap();
    command::execute(&mut session, &host, "work_item.comment",
        &json!({"id":id,"actor":"Alice","text":"On this exact tip"})).unwrap().unwrap();
    let tip = git.resolve(&reference).unwrap();
    let fetched = format!("refs/remotes/origin/task/{id}");
    git.text(&["update-ref", &fetched, &tip]).unwrap();
    let refs = git.text(&["for-each-ref"]).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let first = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let context = first["context"].as_str().unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    assert_eq!(first["items"][0]["id"], id);
    assert_eq!(first["items"][0]["locations"].as_array().unwrap().len(), 2);
    assert_eq!(first["items"][0]["divergent"], false);
    assert!(!panel.open(context, "T01"));
    settle_read(&mut panel);
    assert!(panel.open(context, id));
    settle_read(&mut panel);
    let detail = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert_eq!(detail["detail"]["definition"]["id"], id);
    assert_eq!(detail["detail"]["events"][0]["text"], "On this exact tip");
    assert_eq!(git.text(&["for-each-ref"]).unwrap(), refs);

    let mut alternative = format::parse_item(&git.blob(&tip, &Item::path(id)).unwrap().unwrap()).unwrap();
    alternative.title = "Different title".into();
    let tree = git.tree_from(Some(&tip), &[(Item::path(id), Some(format::item_bytes(&alternative).unwrap()))]).unwrap();
    let fork = git.commit_object(&tree, &[tip.clone()], "fetched alternative\n").unwrap();
    git.text(&["update-ref", &fetched, &fork, &tip]).unwrap();
    assert!(panel.open(context, id));
    settle_read(&mut panel);
    let pinned = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert_eq!(pinned["detail"]["definition"]["title"], "Revise the bracket");
    assert!(pinned["detail"]["definition"].get("links").is_none());
    assert_eq!(pinned["detail"]["locations"][1]["tip"], tip);
    assert!(panel.refresh(context));
    settle_read(&mut panel);
    let divergent = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert_eq!(divergent["items"][0]["divergent"], true);
    assert!(divergent["detail"]["definition"].is_null());
    assert_eq!(divergent["detail"]["locations"].as_array().unwrap().len(), 2);
    assert_eq!(divergent["detail"]["events"], json!([]));

    let linked = owner.join("checkout");
    git.text(&["worktree", "add", "-q", "--detach", linked.to_str().unwrap(), "HEAD"]).unwrap();
    panel.observe(Some(&linked));
    assert!(!panel.open(context, id));
    settle_read(&mut panel);
    assert!(serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"].is_null());
    panel.observe(Some(&root));
    assert!(!panel.open(context, id), "switching back must not revive the first context");
    settle_read(&mut panel);
    assert!(serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"].is_null());
    let current = panel.context();
    let broken = git.commit_object(&git.commit_tree("HEAD").unwrap(), &[tip.clone()], "missing definition\n").unwrap();
    git.text(&["update-ref", &fetched, &broken, &fork]).unwrap();
    assert!(panel.refresh(&current));
    settle_read(&mut panel);
    assert!(panel.open(&current, id));
    settle_read(&mut panel);
    let invalid = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert!(invalid["detail"]["definition"].is_null());
    assert!(invalid["detail"]["locations"].as_array().unwrap().iter().any(|location| {
        location["error"]["details"].is_string() && location["error"]["situation"] == "project_unusable"
    }));
    git.text(&["config", "remote.origin.promisor", "true"]).unwrap();
    assert!(panel.refresh(&current));
    settle_read(&mut panel);
    let partial = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert!(partial["error"]["details"].as_str().unwrap().contains("partial clone"));
    assert!(partial["detail"].is_null());
    git.text(&["config", "--unset", "remote.origin.promisor"]).unwrap();
    panel.observe(None);
    assert!(panel.snapshot().is_none());
    git.text(&["worktree", "remove", linked.to_str().unwrap()]).unwrap();
}

#[test]
fn panel_preserves_the_legacy_view_in_a_legacy_only_partial_clone() {
    use intcad_project::{project::tickets, work_items::{Git, panel::Panel}};
    let (root, _) = project();
    let git = Git::open(&root).unwrap();
    let by = tickets::Who::of(tickets::Actor::Person, Some(&tickets::Person { account: "test".into(), name: "Pat".into() }));
    tickets::create(&root, tickets::Draft { title: "Legacy only".into(), ..Default::default() }, &by, &tickets::Limit::default()).unwrap();
    git.text(&["config", "remote.origin.promisor", "true"]).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    assert!(panel.snapshot().is_none(), "a legacy-only project should retain its Tickets view");
}

#[test]
fn migration_preview_is_read_only_and_cutover_blocks_legacy_writes() {
    use intcad_project::project::tickets;
    let (path, mut session) = project();
    let host = Host {
        enabled: true,
        account: Some(tickets::Person { account: "synthetic".into(), name: "Pat".into() }),
        ..Default::default()
    };
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    // The preview must not change the object store. The fixture disables automatic
    // maintenance before its first commit, so nothing writes objects between the snapshots.
    let call = |session: &mut Session, id, params| command::execute(session, &host, id, &params).unwrap();
    let legacy = tickets::create(&path, tickets::Draft {
        title: "Legacy bracket".into(), requirements: vec!["Hole clearance".into()],
        ..Default::default()
    }, &host.person(), &host.limit).unwrap();
    git.text(&["add", "--", ".intcad/tickets"]).unwrap();
    git.text(&["commit", "-qm", "legacy records"]).unwrap();
    let base = git.resolve("HEAD").unwrap();
    let count = git.text(&["count-objects", "-v"]).unwrap();
    let refs = git.text(&["for-each-ref"]).unwrap();
    let index = std::fs::read(git.git_dir().join("index")).unwrap();
    let preview = call(&mut session, "work_item.migrate_preview", json!({})).unwrap();
    assert_eq!(preview["baseline"], base);
    assert_eq!(preview["tickets"], 1);
    assert_eq!(preview["goals"], 0);
    assert_eq!(preview["requirements"], 1);
    assert_eq!(preview["events"], 1);
    assert_eq!(preview["refs"].as_array().unwrap().len(), 2);
    assert_eq!(preview["schemaVersions"].as_object().unwrap().values().next().unwrap(), 1);
    assert!(preview["estimatedBytes"].as_u64().unwrap() > 0);
    assert_eq!(git.text(&["count-objects", "-v"]).unwrap(), count);
    assert_eq!(git.text(&["for-each-ref"]).unwrap(), refs);
    assert_eq!(std::fs::read(git.git_dir().join("index")).unwrap(), index);
    assert!(git.text(&["status", "--porcelain"]).unwrap().is_empty());
    assert!(call(&mut session, "work_item.migrate", json!({})).is_err());
    let original_branch = git.branch().unwrap();
    git.text(&["checkout", "-qb", "other-import-base"]).unwrap();
    let switched = call(&mut session, "work_item.migrate", json!({"confirmation":preview["confirmation"]})).unwrap_err();
    assert!(switched.to_string().contains("preview"), "{switched}");
    assert_eq!(git.resolve("HEAD").unwrap(), base);
    git.text(&["checkout", "-q", &original_branch]).unwrap();
    let source = path.join(".intcad/tickets");
    let moved = path.join(".intcad/tickets-saved");
    std::fs::rename(&source, &moved).unwrap();
    let removed = call(&mut session, "work_item.migrate", json!({"confirmation":preview["confirmation"]})).unwrap_err();
    assert!(removed.to_string().contains("preview"), "{removed}");
    std::fs::rename(&moved, &source).unwrap();
    assert_eq!(preview["targetRef"], format!("refs/heads/{original_branch}"));

    tickets::comment(&path, &legacy.id, &host.person(), "Before cutover", &[], false).unwrap();
    git.text(&["add", "--", ".intcad/tickets"]).unwrap();
    git.text(&["commit", "-qm", "legacy comment"]).unwrap();
    let old = git.resolve("HEAD").unwrap();
    let stale = call(&mut session, "work_item.migrate", json!({"confirmation":preview["confirmation"]})).unwrap_err();
    assert!(stale.to_string().contains("preview"), "{stale}");
    assert_eq!(git.resolve("HEAD").unwrap(), old);
    tickets::comment(&path, &legacy.id, &host.person(), "Still writable after refusal", &[], false).unwrap();
    git.text(&["add", "--", ".intcad/tickets"]).unwrap();
    git.text(&["commit", "-qm", "still legacy"]).unwrap();
    let preview = call(&mut session, "work_item.migrate_preview", json!({})).unwrap();
    let result = call(&mut session, "work_item.migrate", json!({"confirmation":preview["confirmation"]})).unwrap();
    assert_eq!(result["events"], 3);
    let expected_actor = human_actor("synthetic");
    assert_eq!(
        committed_actor(&git, result["receiptCommit"].as_str().unwrap()),
        Some(expected_actor.clone())
    );
    for reference in git
        .text(&["for-each-ref", "--format=%(refname)", "refs/heads/task"])
        .unwrap()
        .lines()
    {
        let message = git.text(&["log", "-1", "--format=%B", reference]).unwrap();
        assert_eq!(
            intcad_project::work_items::actor_of_commit(&message),
            Some(expected_actor.clone()),
            "{reference}: {message}"
        );
    }
    let log_path = path.join(".intcad/tickets/events.jsonl");
    let old_log = std::fs::read(&log_path).unwrap();
    assert_eq!(tickets::load(&path, &legacy.id).unwrap().title, "Legacy bracket");
    let comment = tickets::comment(&path, &legacy.id, &host.person(), "No legacy write", &[], false).unwrap_err();
    assert!(comment.to_string().contains("read-only"), "{comment}");
    let create = tickets::create(&path, tickets::Draft { title: "No ticket".into(), ..Default::default() }, &host.person(), &host.limit).unwrap_err();
    assert!(create.to_string().contains("read-only"), "{create}");
    let view = tickets::store_view(&path, &legacy.id, b"synthetic view").unwrap_err();
    assert!(view.to_string().contains("read-only"), "{view}");
    assert!(!path.join("attachments").exists());
    assert_eq!(std::fs::read(&log_path).unwrap(), old_log);
    let new_comment = call(&mut session, "work_item.comment", json!({
        "id":legacy.uid,"actor":"Pat","text":"Versioned comment"
    })).unwrap();
    assert_eq!(new_comment["recorded"], true);
    git.text(&["checkout", "-q", &format!("task/{}", legacy.uid)]).unwrap();
    assert!(tickets::comment(&path, &legacy.id, &host.person(), "No task checkout exception", &[], false)
        .unwrap_err().to_string().contains("read-only"));
    git.text(&["checkout", "-q", &original_branch]).unwrap();
    git.text(&["revert", "--no-edit", result["receiptCommit"].as_str().unwrap()]).unwrap();
    assert!(!path.join(".intcad/work-items/legacy-read-only").exists());
    assert!(tickets::comment(&path, &legacy.id, &host.person(), "Reverting the receipt must not reopen legacy writes", &[], false)
        .unwrap_err().to_string().contains("read-only"));
    assert_eq!(std::fs::read(&log_path).unwrap(), old_log);
}

#[test]
fn earlier_receipt_keeps_unmarked_imported_tasks_read_only() {
    use intcad_project::{project::tickets, work_items::{Git, migrate}};
    let (path, _) = project();
    let git = Git::open(&path).unwrap();
    let person = tickets::Person { account: "synthetic".into(), name: "Pat".into() };
    let by = tickets::Who::of(tickets::Actor::Person, Some(&person));
    let legacy = tickets::create(&path, tickets::Draft { title: "Old import".into(), ..Default::default() },
        &by, &tickets::Limit::default()).unwrap();
    git.text(&["add", "--", ".intcad/tickets"]).unwrap();
    git.text(&["commit", "-qm", "legacy records"]).unwrap();
    let (branch, base) = git.branch_tip().unwrap();
    let imported = migrate::import(&path, &human_actor("synthetic")).unwrap();
    let receipt_commit = imported.receipt_commit.unwrap();
    let marker = ".intcad/work-items/legacy-read-only";
    let (task_ref, tip) = &imported.refs[0];
    let old_task_tree = git.tree_from(Some(tip), &[(marker.into(), None)]).unwrap();
    let old_task = git.commit_object(&old_task_tree, &[base.clone()], "old importer task\n").unwrap();
    let mut receipt: migrate::Receipt = serde_json::from_slice(&git.blob(&receipt_commit, &imported.receipt).unwrap().unwrap()).unwrap();
    receipt.commits.insert(legacy.uid.clone(), old_task.clone());
    let old_receipt_tree = git.tree_from(Some(&receipt_commit), &[
        (marker.into(), None), (imported.receipt.clone(), Some(serde_json::to_vec(&receipt).unwrap())),
    ]).unwrap();
    let old_receipt = git.commit_object(&old_receipt_tree, &[base], "old importer receipt\n").unwrap();
    git.text(&["checkout", "-q", "--detach", &old_task]).unwrap();
    git.text(&["update-ref", task_ref, &old_task, tip]).unwrap();
    git.text(&["update-ref", &format!("refs/heads/{branch}"), &old_receipt, &receipt_commit]).unwrap();
    git.text(&["checkout", "-q", &branch]).unwrap();
    assert!(migrate::import(&path, &human_actor("synthetic")).unwrap().rerun);
    git.text(&["checkout", "-q", &format!("task/{}", legacy.uid)]).unwrap();
    assert!(!path.join(marker).exists());
    assert!(!path.join(&imported.receipt).exists());
    assert_eq!(tickets::load(&path, &legacy.id).unwrap().title, "Old import");
    let error = tickets::comment(&path, &legacy.id, &by, "old task must be read-only", &[], false).unwrap_err();
    assert!(error.to_string().contains("read-only"), "{error}");
    assert_eq!(git.resolve("HEAD").unwrap(), old_task);
    assert!(git.status().unwrap().is_empty());
}

#[test]
fn volume_check_recomputes_an_exact_candidate_and_invalidates_changed_inputs() {
    use intcad_project::work_items::{Check, CheckResult, Git, Item, check, format};
    let (path, mut caller) = project();
    let host = signed_in("fixture");
    let git = Git::open(&path).unwrap();
    let requirement = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let mut rule = Item::new(requirement.into(), "requirement", "Volume limit".into());
    rule.extra.insert("volume_limit".into(), json!({"path":"Bracket.sc","max_mm3":20.0}));
    let rule_path = Item::path(requirement);
    let full = path.join(&rule_path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, format::item_bytes(&rule).unwrap()).unwrap();
    let mut design = Session::default();
    design.execute("solid.box", &json!({"length":2,"width":3,"height":4})).unwrap();
    std::fs::write(path.join("Bracket.sc"), solidcraft_io::write_design(&design.doc)).unwrap();
    git.text(&["add", "--", "Bracket.sc", &rule_path]).unwrap();
    git.text(&["commit", "-qm", "volume fixture"]).unwrap();
    let call = |session: &mut Session, command, params| command::execute(session, &host, command, &params).unwrap();
    let created = call(&mut caller, "work_item.create", json!({
        "kind":"ticket","title":"Check bracket", "links":[{"rel":"requires","id":requirement}]
    })).unwrap();
    let item = created["item"]["id"].as_str().unwrap();
    let task = format!("refs/heads/task/{item}");
    let tip = git.resolve(&task).unwrap();
    git.text(&["checkout", "-qb", "volume-contributor", &tip]).unwrap();
    std::fs::write(path.join("context.txt"), b"measure this contribution\n").unwrap();
    git.text(&["add", "--", "context.txt"]).unwrap();
    git.text(&["commit", "-qm", "contribution"]).unwrap();
    git.text(&["checkout", "-q", "main"]).unwrap();
    let frozen = call(&mut caller, "work_item.integrate", json!({
        "item":item,"source":"volume-contributor","target":task
    })).unwrap();
    let candidate = frozen["commit"].as_str().unwrap();

    let other_size = if candidate.len() == 40 { 64 } else { 40 };
    let alias = "a".repeat(other_size);
    git.text(&["update-ref", &format!("refs/heads/{alias}"), candidate]).unwrap();
    let malformed = call(&mut caller, "work_item.measure_volume", json!({
        "item":item,"candidate":alias,"requirement":requirement
    })).unwrap_err();
    assert!(malformed.to_string().contains("exact commit object ID"), "{malformed}");

    // A different live model must not influence the fixed candidate's measurement.
    let mut live = Session::default();
    live.execute("solid.box", &json!({"length":1,"width":1,"height":1})).unwrap();
    std::fs::write(path.join("Bracket.sc"), solidcraft_io::write_design(&live.doc)).unwrap();
    let evaluate = |session: &mut Session, candidate: &str| call(session, "work_item.measure_volume",
        json!({"item":item,"candidate":candidate,"requirement":requirement})).unwrap();
    let claimed = call(&mut caller, "work_item.measure_volume", json!({
        "item":item,"candidate":candidate,"requirement":requirement,"measured":1,"result":"pass"
    })).unwrap_err();
    assert!(claimed.to_string().contains("measured"), "{claimed}");
    let fresh = evaluate(&mut caller, candidate);
    let first: Check = serde_json::from_value(fresh["check"].clone()).unwrap();
    assert!((first.measured.unwrap() - 24.0).abs() < 1e-8);
    assert_eq!(first.result, CheckResult::Miss);
    assert_eq!(fresh["provenance"], "locally_recomputed");
    let evidence = fresh["evidenceCommit"].as_str().unwrap();
    assert_eq!(
        committed_actor(&git, evidence),
        Some(human_actor("fixture"))
    );
    let event_path = fresh["eventPath"].as_str().unwrap();
    let event_id = event_path.rsplit('/').next().unwrap().trim_end_matches(".json");
    let event = format::parse_event(&git.blob(evidence, event_path).unwrap().unwrap()).unwrap();
    assert_eq!(event.kind, "check_measurement");
    assert_eq!(event.extra["candidate"], candidate);
    assert_eq!(git.parents(evidence).unwrap(), [candidate]);
    assert_eq!(git.resolve(&task).unwrap(), tip);
    let verify = |session: &mut Session, current: &str, evidence: &str| call(session, "work_item.verify_volume", json!({
        "item":item, "current":current, "evidence":evidence, "event":event_id, "requirement":requirement
    })).unwrap();
    let evidence_refs = git.text(&["for-each-ref", "refs/intcad/checks"]).unwrap();
    let recomputed = verify(&mut caller, candidate, evidence);
    assert_eq!(recomputed["status"], "locally_recomputed");
    assert_eq!(recomputed["check"]["measured"], 24.0);
    assert_eq!(recomputed["check"]["result"], "miss");
    let graft_path = git.git_dir().join("info/grafts");
    std::fs::create_dir_all(graft_path.parent().unwrap()).unwrap();
    let graft_parent = git.resolve("HEAD").unwrap();
    std::fs::write(&graft_path, format!("{evidence} {graft_parent}\n")).unwrap();
    assert_eq!(git.parents(evidence).unwrap(), [graft_parent], "the fixture changes Git's traversed ancestry");
    assert_eq!(verify(&mut caller, candidate, evidence)["status"], "locally_recomputed");
    std::fs::remove_file(graft_path).unwrap();
    for (current, evidence) in [("HEAD", evidence), (candidate, "HEAD")] {
        let invalid = call(&mut caller, "work_item.verify_volume", json!({
            "item":item,"current":current,"evidence":evidence,"event":event_id,"requirement":requirement
        })).unwrap_err();
        assert!(invalid.to_string().contains("exact commit object ID"), "{invalid}");
    }
    let mut forged = event;
    forged.extra.get_mut("check").unwrap()["measured"] = json!(1.0);
    forged.extra.get_mut("check").unwrap()["result"] = json!("pass");
    let forged_tree = git.tree_from(Some(evidence), &[(event_path.into(), Some(format::event_bytes(&forged).unwrap()))]).unwrap();
    let forged = git.commit_object(&forged_tree, &[candidate.into()], "forged matching pins\n").unwrap();
    let rejected = verify(&mut caller, candidate, &forged);
    assert_eq!(rejected["status"], "reported_unverified");
    assert!(rejected.get("check").is_none(), "do not surface a claimed pass as current evidence");
    let malformed_tree = git.tree_from(Some(evidence), &[(event_path.into(),
        Some(br#"{"v":1,"type":"check_report","actor":"external"}"#.to_vec()))]).unwrap();
    let malformed = git.commit_object(&malformed_tree, &[candidate.into()], "invalid evidence event\n").unwrap();
    let error = call(&mut caller, "work_item.verify_volume", json!({
        "item":item,"current":"HEAD","evidence":malformed,"event":event_id,"requirement":requirement
    })).unwrap_err();
    assert!(error.to_string().contains("exact commit object ID"), "{error}");
    assert_eq!(git.text(&["for-each-ref", "refs/intcad/checks"]).unwrap(), evidence_refs);

    let comment_path = Item::event_path(item, "comment-fixture");
    let comment_bytes = format::event_bytes(&format::Event::new("comment", "Pat".into(), Some("Inspect the box".into()))).unwrap();
    let comment_tree = git.tree_from(Some(candidate), &[(comment_path, Some(comment_bytes))]).unwrap();
    let comment = git.commit_object(&comment_tree, &[candidate.into()], "comment only\n").unwrap();
    let same: Check = serde_json::from_value(evaluate(&mut caller, &comment)["check"].clone()).unwrap();
    assert!(check::applies(&first.inputs, &same.inputs));
    let checked_comment = verify(&mut caller, &comment, evidence);
    assert_eq!(checked_comment["status"], "locally_recomputed");
    assert_eq!(checked_comment["check"]["measured"], 24.0);
    assert_eq!(checked_comment["check"]["result"], "miss");
    let changed_tree = git.tree_from(Some(candidate), &[("Bracket.sc".into(), Some(solidcraft_io::write_design(&live.doc)))]).unwrap();
    let changed = git.commit_object(&changed_tree, &[candidate.into()], "changed model\n").unwrap();
    let stale = verify(&mut caller, &changed, evidence);
    assert_eq!(stale["status"], "stale");
    assert_eq!(stale["reasons"], json!(["model or dependency blobs changed"]));
    assert!(stale.get("check").is_none());
    let changed: Check = serde_json::from_value(evaluate(&mut caller, &changed)["check"].clone()).unwrap();
    assert!(!check::applies(&first.inputs, &changed.inputs));
    assert_eq!(changed.result, CheckResult::Pass);
    rule.extra.get_mut("volume_limit").unwrap()["max_mm3"] = json!(25.0);
    let changed_tree = git.tree_from(Some(candidate), &[(rule_path, Some(format::item_bytes(&rule).unwrap()))]).unwrap();
    let changed = git.commit_object(&changed_tree, &[candidate.into()], "changed requirement\n").unwrap();
    let stale = verify(&mut caller, &changed, evidence);
    assert_eq!(stale["status"], "stale");
    assert_eq!(stale["reasons"], json!(["requirement revisions changed"]));
    let changed: Check = serde_json::from_value(evaluate(&mut caller, &changed)["check"].clone()).unwrap();
    assert!(!check::applies(&first.inputs, &changed.inputs));
    assert_eq!(changed.result, CheckResult::Pass);

    let unsupported = Session::default();
    let tree = git.tree_from(Some(candidate), &[("Bracket.sc".into(), Some(solidcraft_io::write_design(&unsupported.doc)))]).unwrap();
    let unsupported = git.commit_object(&tree, &[candidate.into()], "no supported solid\n").unwrap();
    let skipped: Check = serde_json::from_value(evaluate(&mut caller, &unsupported)["check"].clone()).unwrap();
    assert_eq!(skipped.result, CheckResult::NotChecked);
    assert_eq!(skipped.measured, None);
    assert!(!skipped.uncovered.is_empty());
    let missing_tree = git.tree_from(Some(candidate), &[("Bracket.sc".into(), None)]).unwrap();
    let missing = git.commit_object(&missing_tree, &[candidate.into()], "missing design\n").unwrap();
    assert!(call(&mut caller, "work_item.measure_volume",
        json!({"item":item,"candidate":missing,"requirement":requirement})).is_err());
    let absent = verify(&mut caller, &missing, evidence);
    assert_eq!(absent["status"], "stale");
    assert!(absent.get("check").is_none());
    assert!(absent["reasons"][0].as_str().unwrap().contains("Bracket.sc"));
    git.text(&["config", "remote.fixture.promisor", "false"]).unwrap();
    assert_eq!(verify(&mut caller, candidate, evidence)["status"], "locally_recomputed");
    git.text(&["config", "remote.fixture.promisor", "true"]).unwrap();
    let unavailable = call(&mut caller, "work_item.verify_volume", json!({
        "item":item,"current":candidate,"evidence":evidence,"event":event_id,"requirement":requirement
    })).unwrap_err();
    assert!(unavailable.to_string().contains("partial clone"), "{unavailable}");
    assert_eq!(git.resolve(&task).unwrap(), tip);
}

#[test]
fn a_check_report_pins_model_and_requirements_from_the_same_revision() {
    let (path, mut session) = project();
    let host = signed_in("fixture");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let item = command::execute(&mut session, &host, "work_item.create", &json!({"kind":"ticket","title":"Bracket"}))
        .unwrap().unwrap()["item"]["id"].as_str().unwrap().to_string();
    let requirement = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let definition = intcad_project::work_items::Item::new(requirement.into(), "requirement", "Mass limit".into());
    let requirements_path = intcad_project::work_items::Item::path(requirement);
    let full = path.join(&requirements_path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, intcad_project::work_items::format::item_bytes(&definition).unwrap()).unwrap();
    git.text(&["add", "--", &requirements_path]).unwrap();
    git.text(&["commit", "-qm", "record requirement"]).unwrap();
    let revision = git.resolve("HEAD").unwrap();
    let requirement_blob = git.resolve(&format!("{revision}:{requirements_path}")).unwrap();
    let model_blob = git.resolve(&format!("{revision}:Bracket.sc")).unwrap();
    let mut changed = definition;
    changed.title = "Revised mass limit".into();
    changed.kind = "ticket".into(); // A replacement blob must not reclassify the pinned requirement.
    std::fs::write(path.join(&requirements_path), intcad_project::work_items::format::item_bytes(&changed).unwrap()).unwrap();
    std::fs::write(path.join("Bracket.sc"), b"new model bytes\n").unwrap();
    git.text(&["add", "--", &requirements_path, "Bracket.sc"]).unwrap();
    git.text(&["commit", "-qm", "change latest requirement and design"]).unwrap();
    let request = json!({"item":item,"actor":"operator","revision":revision,
        "paths":["Bracket.sc"],"requirements":[requirement],"measured":12,"result":"pass"});
    let mut invalid = request.clone();
    invalid["paths"] = json!([".intcad"]);
    assert!(command::execute(&mut session, &host, "work_item.check", &invalid).unwrap().is_err());
    let mut missing = request.clone();
    missing["requirements"] = json!(["requirement-not-found"]);
    assert!(command::execute(&mut session, &host, "work_item.check", &missing).unwrap().is_err());
    for bad_revision in [serde_json::Value::Null, json!(42)] {
        let mut invalid = request.clone();
        invalid["revision"] = bad_revision;
        let error = command::execute(&mut session, &host, "work_item.check", &invalid).unwrap().unwrap_err();
        assert!(error.to_string().contains("`revision` must be text"), "{error}");
    }
    let latest = git.resolve("HEAD").unwrap();
    let replacement_requirement = git.resolve(&format!("{latest}:{requirements_path}")).unwrap();
    git.text(&["replace", &revision, &latest]).unwrap();
    git.text(&["replace", &requirement_blob, &replacement_requirement]).unwrap();
    let report = command::execute(&mut session, &host, "work_item.check", &request).unwrap().unwrap();
    assert_eq!(report["status"], "reported_unverified");
    let stored = command::execute(&mut session, &host, "work_item.inspect", &json!({"id":item})).unwrap().unwrap();
    assert_eq!(stored["events"].as_array().unwrap().len(), 1);
    assert_eq!(stored["events"][0]["check"]["inputs"]["paths"], json!([{"path":"Bracket.sc","blob":model_blob}]));
    assert_eq!(stored["events"][0]["check"]["inputs"]["requirements"], json!([{"id":requirement,"blob":requirement_blob}]));
}

#[test]
fn panel_history_reads_a_pinned_checked_out_target_without_writing() {
    use intcad_project::work_items::{Item, deliver::{self, Confirm}, integrate};
    let HistoryPanel { root, git, mut panel, item } = history_panel();
    let context = panel.context();
    let target = "refs/heads/main";
    let source_ref = format!("refs/heads/task/{item}");
    let source = git.resolve(&source_ref).unwrap();
    let parent = git.resolve(target).unwrap();
    let candidate = integrate::Integration::start(&root, &source_ref, "main").unwrap()
        .finish_review(Some(&item), &human_actor("reported-actor"), "review\n").unwrap();
    let delivery = deliver::deliver(&root, &Confirm {
        item: item.clone(), source: source.clone(), target_ref: target.into(),
        target: parent.clone(), candidate: candidate.tree.clone(), review: candidate.review,
    }, &human_actor("reported-actor"), "approved").unwrap();
    let receipt_bytes = git.blob(&delivery.commit, &delivery.receipt).unwrap().unwrap();
    let recorded_at = git.text(&["show", "-s", "--format=%cI", &delivery.commit]).unwrap();
    let comment = Item::event_path(&item, "later-comment");
    std::fs::write(root.join(&comment), br#"{"v":1,"type":"comment","actor":"other","text":"later"}"#).unwrap();
    git.text(&["add", "--", &comment]).unwrap();
    git.text(&["commit", "-qm", "a later comment"]).unwrap();
    git.text(&["revert", "--no-edit", "-m", "1", &delivery.commit]).unwrap();
    let tip = git.resolve(target).unwrap();
    let undone_at = git.text(&["show", "-s", "--format=%cI", &tip]).unwrap();
    git.text(&["replace", &delivery.commit, &parent]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    load_history_targets(&mut panel, &context, &item);
    let index = std::fs::read(git.git_dir().join("index")).unwrap();
    let objects = || git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"]).unwrap();
    let before = (git.refs(&["refs"]).unwrap(), objects(), git.text(&["worktree", "list", "--porcelain"]).unwrap());
    assert!(panel.begin_history(&context, &item, target, "HEAD").is_err());
    assert!(panel.begin_history(&context, &item, target, &tip[..8]).is_err());
    assert!(panel.begin_history(&context, "wrong-item", target, &tip).is_err());
    assert!(panel.begin_history(&context, &item, target, &delivery.commit).is_err());
    let job = panel.begin_history(&context, &item, target, &tip).unwrap();
    let fallback = job.request().clone();
    let request = serde_json::to_value(&fallback).unwrap();
    assert_eq!(request["context"], context);
    assert_eq!(request["item"], item);
    assert_eq!(request["target"], target);
    assert_eq!(request["tip"], tip);
    assert!(request["generation"].as_str().is_some());
    let mut pending = request;
    pending["status"] = json!("pending");
    assert_eq!(history_state(&panel), pending);
    assert!(panel.complete_history(job.run()));
    assert!(!panel.complete_history(fallback.unavailable()), "a completed generation cannot be overwritten");
    assert_eq!(history_state(&panel)["status"], "receipts");
    let row = &history_state(&panel)["receipts"][0];
    assert_eq!(row, &json!({
        "commit": delivery.commit, "path": delivery.receipt, "actor": "reported-actor", "recordedAt": recorded_at,
        "actorProvenance": "reported_unverified", "target": parent, "source": source,
        "candidate": candidate.tree, "decision": "approved", "present": false, "undone": true,
        "undoneActor": null, "undoneAt": undone_at,
    }));
    assert_eq!(history_state(&panel)["tip"], tip);
    assert_eq!(std::fs::read(git.git_dir().join("index")).unwrap(), index);
    assert_eq!((git.refs(&["refs"]).unwrap(), objects(), git.text(&["worktree", "list", "--porcelain"]).unwrap()), before);
    assert!(git.status().unwrap().is_empty());
    std::fs::write(root.join(&delivery.receipt), receipt_bytes).unwrap();
    git.text(&["add", "--", &delivery.receipt]).unwrap();
    git.text(&["commit", "-qm", "restore only the receipt bytes"]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    load_history_targets(&mut panel, &context, &item);
    let job = panel.begin_history(&context, &item, target, &git.resolve(target).unwrap()).unwrap();
    assert!(panel.complete_history(job.run()));
    let restored = &history_state(&panel)["receipts"][0];
    assert_eq!(restored["commit"], delivery.commit);
    assert_eq!(restored["present"], true);
    assert_eq!(restored["undone"], true);
}

fn checked_out_delivery() -> (Temp, PathBuf, intcad_project::work_items::Git, String, intcad_project::work_items::deliver::Confirm) {
    use intcad_project::work_items::{Git, deliver::Confirm, integrate};
    let (root, mut session) = project();
    let git = Git::open(&root).unwrap();
    let item = command::execute(&mut session, &signed_in("fixture"),
        "work_item.create", &json!({"kind":"ticket","title":"Checked-out delivery"}))
        .unwrap().unwrap()["item"]["id"].as_str().unwrap().to_owned();
    let task_ref = format!("refs/heads/task/{item}");
    let task_tip = git.resolve(&task_ref).unwrap();
    let mut changed = Session::default();
    changed.execute("solid.box", &json!({"length": 12, "width": 7, "height": 3})).unwrap();
    let bytes = solidcraft_engine::io::write_design(&changed.doc);
    let tree = git.tree_from(Some(&task_tip), &[("Bracket.sc".into(), Some(bytes.clone()))]).unwrap();
    let source = git.commit_object(&tree, &[task_tip], "design change\n").unwrap();
    git.text(&["update-ref", &task_ref, &source]).unwrap();
    let main = git.resolve("refs/heads/main").unwrap();
    let candidate = integrate::Integration::start(&root, &task_ref, "main").unwrap()
        .finish_review(Some(&item), &human_actor("reported-actor"), "review\n").unwrap();
    let confirm = Confirm {
        item: item.clone(), source, target_ref: "refs/heads/main".into(), target: main,
        candidate: candidate.tree, review: candidate.review,
    };
    let root_path = root.to_path_buf();
    (root, root_path, git, item, confirm)
}

#[test]
fn delivery_into_the_checked_out_main_installs_the_delivery_tree_and_keeps_head() {
    use intcad_project::work_items::deliver;
    let (_owner, root, git, _item, confirm) = checked_out_delivery();
    let delivered_bytes = git.blob(&confirm.candidate, "Bracket.sc").unwrap().unwrap();
    let delivery = deliver::deliver(&root, &confirm, &human_actor("reported-actor"), "approved").unwrap();
    assert!(delivery.checked_out);
    assert!(delivery.paths.iter().any(|path| path == "Bracket.sc"), "{:?}", delivery.paths);
    assert_eq!(git.resolve("refs/heads/main").unwrap(), delivery.commit, "the target moves exactly once");
    assert_eq!(git.text(&["symbolic-ref", "--short", "HEAD"]).unwrap(), "main");
    assert_eq!(git.resolve("HEAD").unwrap(), delivery.commit);
    assert_eq!(git.text(&["write-tree"]).unwrap(), delivery.tree, "the index is the delivery tree");
    assert!(git.status().unwrap().is_empty());
    assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), delivered_bytes);
    assert!(git.blob(&delivery.commit, &delivery.receipt).unwrap().is_some(), "the receipt is present");
}

#[test]
fn delivery_into_a_dirty_checked_out_main_changes_nothing() {
    use intcad_project::work_items::deliver;
    let (_owner, root, git, _item, confirm) = checked_out_delivery();
    let main = git.resolve("refs/heads/main").unwrap();
    std::fs::write(root.join("Bracket.sc"), b"dirty local edit\n").unwrap();
    let error = deliver::deliver(&root, &confirm, &human_actor("reported-actor"), "approved").unwrap_err().to_string();
    assert!(error.contains("saved changes that are not recorded") && error.contains("Bracket.sc"), "{error}");
    assert_eq!(git.resolve("refs/heads/main").unwrap(), main);
    assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), b"dirty local edit\n");
}

#[test]
fn delivery_into_main_checked_out_in_another_worktree_names_that_folder() {
    use intcad_project::work_items::{Git, deliver};
    let (_owner, root, git, _item, mut confirm) = checked_out_delivery();
    let owner = Temp::new("checked-out-other");
    let other = owner.join("checkout");
    let main = git.resolve("refs/heads/main").unwrap();
    git.text(&["update-ref", "refs/heads/release", &main]).unwrap();
    git.text(&["worktree", "add", "--quiet", other.to_str().unwrap(), "release"]).unwrap();
    confirm.target_ref = "refs/heads/release".into();
    confirm.target = main.clone();
    let candidate = intcad_project::work_items::integrate::Integration::start(&root, &format!("refs/heads/task/{}", confirm.item), "release").unwrap()
        .finish_review(Some(&confirm.item), &human_actor("reported-actor"), "review\n").unwrap();
    confirm.candidate = candidate.tree;
    confirm.review = candidate.review;
    let error = deliver::deliver(&root, &confirm, &human_actor("reported-actor"), "approved").unwrap_err().to_string();
    assert!(error.contains(&format!("`release` is open in {}", other.display())), "{error}");
    assert_eq!(git.resolve("refs/heads/release").unwrap(), main);
    assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), b"");
    let _ = Git::open(&root).unwrap().text(&["worktree", "remove", "--force", other.to_str().unwrap()]);
}

#[test]
fn a_stale_delivery_target_is_refused_before_any_install() {
    use intcad_project::work_items::deliver;
    let (_owner, root, git, _item, mut confirm) = checked_out_delivery();
    let main = git.resolve("refs/heads/main").unwrap();
    confirm.target = "0".repeat(40);
    let error = deliver::deliver(&root, &confirm, &human_actor("reported-actor"), "approved").unwrap_err();
    assert!(matches!(error, deliver::DeliveryError::Stale { .. }), "{error:?}");
    assert_eq!(git.resolve("refs/heads/main").unwrap(), main);
    assert!(git.status().unwrap().is_empty());
}

#[test]
fn undo_and_one_path_restore_install_on_the_checked_out_main() {
    use intcad_project::work_items::deliver;
    let (_owner, root, git, _item, confirm) = checked_out_delivery();
    let old_bytes = std::fs::read(root.join("Bracket.sc")).unwrap();
    let delivered_bytes = git.blob(&confirm.candidate, "Bracket.sc").unwrap().unwrap();
    let delivery = deliver::deliver(&root, &confirm, &human_actor("reported-actor"), "approved").unwrap();
    let undo = deliver::revert(&root, &human_actor("reported-actor"), "main", &delivery.commit, Some(1)).unwrap();
    assert_eq!(git.resolve("refs/heads/main").unwrap(), undo);
    assert_eq!(git.parents(&undo).unwrap(), [delivery.commit.clone()]);
    assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), old_bytes);
    assert_eq!(git.text(&["symbolic-ref", "--short", "HEAD"]).unwrap(), "main");
    assert!(git.status().unwrap().is_empty());

    let restore = deliver::restore(&root, &human_actor("reported-actor"), "main", &delivery.commit, &["Bracket.sc".into()], "restore one path\n").unwrap();
    assert!(restore.recorded);
    assert_eq!(git.resolve("refs/heads/main").unwrap(), restore.commit);
    assert_eq!(git.parents(&restore.commit).unwrap(), [undo.clone()]);
    assert_eq!(std::fs::read(root.join("Bracket.sc")).unwrap(), delivered_bytes);
    assert_ne!(std::fs::read(root.join("Bracket.sc")).unwrap(), old_bytes);
    let changed = git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", &undo, &restore.commit]).unwrap();
    assert_eq!(changed, "Bracket.sc");
    assert!(git.status().unwrap().is_empty());
}

#[test]
fn panel_delivery_change_publishes_on_the_checked_out_main() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome};
    let mut f = DeliveryChangeFixture::new(&[]);
    f.git.text(&["checkout", "-q", "main"]).unwrap();
    assert!(f.git.status().unwrap().is_empty(), "fixture starts on a clean main");
    let preview = f.preview(DeliveryChange::Undo).unwrap();
    let mainline = (preview.parents.len() == 2).then_some(1);
    let job = f.confirm(&preview.id, mainline, true).unwrap();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, job.run());
    assert!(matches!(&outcome, DeliveryChangeOutcome::Recorded { paths, .. } if !paths.is_empty()), "{outcome:?}");
    assert_eq!(f.git.text(&["symbolic-ref", "--short", "HEAD"]).unwrap(), "main");
    assert!(f.git.status().unwrap().is_empty(), "the undo synchronized index and files");
    assert_eq!(
        f.git.text(&["write-tree"]).unwrap(),
        f.git.commit_tree(&f.git.resolve("HEAD").unwrap()).unwrap(),
    );
}

struct HistoryPanel {
    git: intcad_project::work_items::Git,
    panel: intcad_project::work_items::panel::Panel,
    item: String,
    // Fields drop in declaration order; keep the checkout alive through panel teardown.
    root: Temp,
}

fn history_panel() -> HistoryPanel {
    use intcad_project::work_items::{Git, panel::Panel};
    let (root, mut session) = project();
    let item = command::execute(&mut session, &signed_in("fixture"),
        "work_item.create", &json!({"kind":"ticket","title":"Read delivery history"}))
        .unwrap().unwrap()["item"]["id"].as_str().unwrap().to_owned();
    let git = Git::open(&root).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    assert!(panel.open(&panel.context(), &item));
    settle_read(&mut panel);
    let context = panel.context();
    load_history_targets(&mut panel, &context, &item);
    HistoryPanel { git, panel, item, root }
}

fn load_history_targets(panel: &mut intcad_project::work_items::panel::Panel, context: &str, item: &str) {
    let picker = panel.begin_history_targets(context, item).unwrap();
    assert!(panel.complete_history_targets(picker.run()));
    assert_eq!(serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"]["historyTargets"]["status"], "ready");
}

fn history_state(panel: &intcad_project::work_items::panel::Panel) -> serde_json::Value {
    serde_json::to_value(panel.snapshot().unwrap()).unwrap()["history"].clone()
}

const CHANGE_TARGET: &str = "refs/heads/main";
const CHANGE_FILE: &str = "design[1].txt";
const CHECK_REQUIREMENT: &str = "aa9994ea-90ae-44e2-ba69-2189ecab382d";

struct DeliveryChangeFixture {
    git: intcad_project::work_items::Git,
    panel: intcad_project::work_items::panel::Panel,
    host: Host,
    item: String,
    parent: String,
    commit: String,
    receipt: String,
    tip: String,
    // Fields drop in declaration order; keep the checkout alive through panel teardown.
    root: Temp,
}

impl DeliveryChangeFixture {
    fn new(later: &[(&str, Option<&[u8]>)]) -> Self {
        Self::with_model(later, b"old\n", b"delivered\n", true)
    }

    fn with_model(later: &[(&str, Option<&[u8]>)], old: &[u8], delivered: &[u8], executable_baseline: bool) -> Self {
        Self::with_delivered_files(later, old, delivered, executable_baseline, Vec::new())
    }

    fn with_delivered_files(
        later: &[(&str, Option<&[u8]>)], old: &[u8], delivered: &[u8], executable_baseline: bool,
        files: Vec<(String, Option<Vec<u8>>)>,
    ) -> Self {
        Self::with_change(CHANGE_FILE, later, old, delivered, executable_baseline, files)
    }

    fn with_records(
        change: &str, later: &[(&str, Option<&[u8]>)], old: &[u8], delivered: &[u8],
        files: Vec<(String, Option<Vec<u8>>)>,
    ) -> Self {
        Self::build(true, false, change, later, old, delivered, false, files)
    }

    fn with_check(
        change: &str, later: &[(&str, Option<&[u8]>)], old: &[u8], delivered: &[u8],
        files: Vec<(String, Option<Vec<u8>>)>,
    ) -> Self {
        Self::build(true, true, change, later, old, delivered, false, files)
    }

    fn with_change(
        change: &str, later: &[(&str, Option<&[u8]>)], old: &[u8], delivered: &[u8],
        executable_baseline: bool, files: Vec<(String, Option<Vec<u8>>)>,
    ) -> Self {
        Self::build(false, false, change, later, old, delivered, executable_baseline, files)
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        records: bool, requirement: bool, change: &str, later: &[(&str, Option<&[u8]>)], old: &[u8],
        delivered: &[u8], executable_baseline: bool, files: Vec<(String, Option<Vec<u8>>)>,
    ) -> Self {
        use intcad_project::work_items::{Item, Link, deliver::{self, Confirm}, integrate};
        let HistoryPanel { root, git, panel, item } = history_panel();
        std::fs::write(root.join(change), old).unwrap();
        #[cfg(unix)]
        if executable_baseline {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root.join(change), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        git.text(&["add", "--", change]).unwrap();
        if executable_baseline {
            git.text(&["update-index", "--chmod=+x", "--", change]).unwrap();
        }
        git.text(&["commit", "-qm", "base model"]).unwrap();
        let mut parent = git.resolve(CHANGE_TARGET).unwrap();
        let task = format!("refs/heads/task/{item}");
        let item_path = Item::path(&item);
        let mut record = None;
        if records {
            let definition = if requirement {
                let mut linked = Item::new(item.clone(), "ticket", "Read delivery history".into());
                linked.links.push(Link {
                    rel: "requires".into(), id: CHECK_REQUIREMENT.into(), extra: Default::default(),
                });
                intcad_project::work_items::format::item_bytes(&linked).unwrap()
            } else {
                git.blob(&task, &item_path).unwrap().unwrap()
            };
            let mut baseline = vec![(item_path.clone(), Some(definition.clone()))];
            if requirement {
                let mut rule = Item::new(CHECK_REQUIREMENT.into(), "requirement", "Volume limit".into());
                rule.extra.insert("volume_limit".into(), json!({"path":"Bracket.sc","max_mm3":20.0}));
                baseline.push((
                    Item::path(CHECK_REQUIREMENT),
                    Some(intcad_project::work_items::format::item_bytes(&rule).unwrap()),
                ));
            }
            let tree = git.tree_from(Some(&parent), &baseline).unwrap();
            parent = git.commit_object(&tree, &[parent], "baseline records").unwrap();
            git.text(&["update-ref", CHANGE_TARGET, &parent]).unwrap();
            git.text(&["reset", "--hard", &parent]).unwrap();
            record = Some(definition);
        }
        let record = record.or_else(|| git.blob(&task, &item_path).unwrap());
        let mut changes = vec![
            (item_path, record), (change.into(), Some(delivered.to_vec())),
        ];
        changes.extend(files);
        let tree = git.tree_from(Some(&parent), &changes).unwrap();
        let source = git.commit_object(&tree, &[parent.clone()], "source").unwrap();
        git.text(&["update-ref", &task, &source]).unwrap();
        let review = integrate::Integration::start(&root, &task, "main").unwrap()
            .finish_review(Some(&item), &human_actor("reported-actor"), "review\n").unwrap();
        let delivery = deliver::deliver(&root, &Confirm {
            item: item.clone(), source, target_ref: CHANGE_TARGET.into(), target: parent.clone(),
            candidate: review.tree, review: review.review,
        }, &human_actor("original"), "approved").unwrap();
        let comment = Item::event_path(&item, "later-decision");
        let mut changes = vec![(comment, Some(br#"{"v":1,"type":"decision","actor":"later","text":"preserve this"}"#.to_vec()))];
        changes.extend(later.iter().map(|(path, bytes)| (path.to_string(), bytes.map(<[u8]>::to_vec))));
        let tree = git.tree_from(Some(&delivery.commit), &changes).unwrap();
        git.text(&["checkout", "--detach", &parent]).unwrap();
        let tip = git.commit_object(&tree, &[delivery.commit.clone()], "later decisions").unwrap();
        git.text(&["update-ref", CHANGE_TARGET, &tip]).unwrap();
        let host = Host { enabled: true, account: Some(intcad_project::project::tickets::Person {
            account: "reviewer".into(), name: "Reviewer".into(),
        }), ..Default::default() };
        let mut fixture = Self {
            root, git, panel, host, item, parent, commit: delivery.commit, receipt: delivery.receipt, tip,
        };
        fixture.reload();
        fixture
    }

    fn reload(&mut self) {
        let context = self.panel.context();
        assert!(self.panel.refresh(&context));
        settle_read(&mut self.panel);
        load_history_targets(&mut self.panel, &context, &self.item);
        let job = self.panel.begin_history(&context, &self.item, CHANGE_TARGET, &self.tip).unwrap();
        assert!(self.panel.complete_history(job.run()));
        assert_eq!(history_state(&self.panel)["status"], "receipts");
    }

    fn preview(&mut self, operation: intcad_project::work_items::panel::DeliveryChange)
        -> Result<intcad_project::work_items::panel::DeliveryChangePreview, intcad_project::work_items::panel::DeliveryChangeOutcome>
    {
        let generation = history_state(&self.panel)["generation"].as_str().unwrap().to_owned();
        let job = self.panel.begin_delivery_change_preview(
            &self.host, &self.panel.context(), &generation, &self.commit, &self.receipt, operation,
        )?;
        self.panel.complete_delivery_change_preview(&self.host, job.run())
    }

    fn confirm(&mut self, id: &str, mainline: Option<u32>, exclusive: bool)
        -> Result<intcad_project::work_items::panel::DeliveryChangeConfirmJob, intcad_project::work_items::panel::DeliveryChangeOutcome>
    {
        self.panel.begin_delivery_change_confirmation(&self.host, &self.panel.context(), id, mainline, exclusive)
    }
}

fn delivered_box(size: u32, packed: bool) -> Vec<u8> {
    let mut design = Session::new(Default::default());
    design.execute("solid.box", &json!({"length":size,"width":size,"height":size})).unwrap();
    if packed { solidcraft_io::write_design_container(&design.doc).unwrap() }
    else { solidcraft_io::write_design(&design.doc) }
}

fn begin_delivery_snapshot(f: &mut DeliveryChangeFixture) -> intcad_project::work_items::panel::DeliverySnapshotJob {
    let history = history_state(&f.panel);
    f.panel.begin_delivery_snapshot(&f.panel.context(), history["generation"].as_str().unwrap(), &f.commit, &f.receipt).unwrap()
}

#[test]
fn panel_delivery_snapshot_reads_old_models_and_typed_records_without_touching_live_state() {
    use intcad_project::work_items::Item;
    let f = &mut DeliveryChangeFixture::with_delivered_files(
        &[("Bracket[1].sc", Some(&delivered_box(30, false)))], b"old", b"delivered", false,
        vec![
            ("Bracket[1].sc".into(), Some(delivered_box(3, true))),
            ("Second.json".into(), Some(delivered_box(6, false))),
            ("settings.json".into(), Some(br#"{"format":"custom/1","features":[]}"#.to_vec())),
            ("tools.json".into(), Some(br#"{"name":"Options","params":[],"features":[{"id":1,"name":"Autoupdate","type":"flag"}]}"#.to_vec())),
            ("package.json".into(), Some(br#"{"name":"example","version":"1.1.1"}"#.to_vec())),
            ("tool.json".into(), Some(b"{not a native design}".to_vec())),
        ],
    );
    let mut later_item = Item::new(f.item.clone(), "ticket", "Later title".into());
    later_item.description = "Not delivered".into();
    let tree = f.git.tree_from(Some(&f.tip), &[
        (Item::path(&f.item), Some(serde_json::to_vec(&later_item).unwrap())),
    ]).unwrap();
    let later = f.git.commit_object(&tree, &[f.tip.clone()], "moved since history").unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &later, &f.tip]).unwrap();
    std::fs::write(f.root.join("Bracket[1].sc"), delivered_box(60, false)).unwrap();
    let mut live = Session::new(Default::default());
    live.execute("solid.box", &json!({"length":90,"width":90,"height":90})).unwrap();
    let live_doc = live.doc.to_json();
    let before = |f: &DeliveryChangeFixture| (
        f.git.resolve("HEAD").unwrap(), f.git.refs(&["refs"]).unwrap(),
        f.git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"]).unwrap(),
        f.git.text(&["worktree", "list", "--porcelain"]).unwrap(),
        std::fs::read(f.git.git_dir().join("index")).unwrap(),
        std::fs::read(f.root.join("Bracket[1].sc")).unwrap(),
        f.git.git_dir().join("intcad-work-items/tmp").read_dir().ok().map(|dir| dir.map(|entry| entry.unwrap().file_name()).collect::<std::collections::BTreeSet<_>>()),
    );
    let unchanged = before(f);
    let context = f.panel.context();
    let history = history_state(&f.panel);
    let generation = history["generation"].as_str().unwrap();
    for (commit, path) in [(&f.parent, f.receipt.as_str()), (&f.tip, f.receipt.as_str()), (&f.commit, "bogus")] {
        assert!(f.panel.begin_delivery_snapshot(&context, generation, commit, path).is_err());
    }
    let worker = begin_delivery_snapshot(f);
    let completion = std::thread::spawn(move || worker.run()).join().unwrap();
    let view = f.panel.complete_delivery_snapshot(completion).unwrap();
    assert_eq!(view.request.commit, f.commit);
    assert_eq!(serde_json::to_value(&view.request).unwrap()["receiptPath"], f.receipt);
    assert_eq!(view.definition.title, "Read delivery history");
    assert_eq!(view.definition.id, f.item);
    assert!(view.activity.iter().any(|row| row.path == f.receipt && row.event.kind == "delivery" && row.event.actor == "original"));
    assert!(!view.activity.iter().any(|row| row.event.actor == "later"));
    // The unchanged `Bracket.sc` came from the project's base; this is a
    // delivery snapshot inventory, not a list of changed paths.
    assert_eq!(view.models.iter().map(|entry| entry.path.as_str()).collect::<Vec<_>>(), ["Bracket.sc", "Bracket[1].sc", "Second.json"]);
    assert_eq!(serde_json::to_value(&view).unwrap()["notices"], json!([
        {"path":"tool.json","status":"unclassified","reason":"json_unreadable"}
    ]));
    assert!(f.panel.begin_delivery_snapshot_model(&context, &view.request.id, "Bracket1.sc").is_err());
    let mut frames = Vec::new();
    for path in ["Bracket[1].sc", "Second.json"] {
        let job = f.panel.begin_delivery_snapshot_model(&context, &view.request.id, path).unwrap();
        let completion = std::thread::spawn(move || job.run()).join().unwrap();
        let frame = f.panel.complete_delivery_snapshot_model(completion).unwrap();
        assert_eq!(frame.request.snapshot, view.request);
        assert_eq!(frame.request.model.path, path);
        assert_eq!(frame.request.model.mode, "100644");
        assert_eq!(frame.request.model.object, f.git.resolve(&format!("{}:{path}", f.commit)).unwrap());
        assert!(!frame.scene.meshes.is_empty());
        frames.push(frame);
    }
    for (frame, size) in frames.iter().zip([3.0_f64, 6.0]) {
        assert!((frame.scene.meshes[0].mesh.bounds().diagonal() - 3.0_f64.sqrt() * size).abs() < 1e-6);
    }
    assert!((frames[1].camera.distance / frames[0].camera.distance - 2.0).abs() < 1e-6);
    assert_eq!(live.doc.to_json(), live_doc);
    assert_eq!(before(f), unchanged);
}

#[test]
fn panel_delivery_snapshot_discards_late_close_reselect_history_and_checkout_results() {
    use intcad_project::work_items::panel::DeliverySnapshotError;
    let f = &mut DeliveryChangeFixture::with_delivered_files(
        &[], b"old", b"delivered", false, vec![
            ("First.sc".into(), Some(delivered_box(3, false))),
            ("Second.sc".into(), Some(delivered_box(6, false))),
        ],
    );
    let context = f.panel.context();
    let job = begin_delivery_snapshot(f);
    let generation = history_state(&f.panel)["generation"].as_str().unwrap().to_owned();
    assert!(matches!(f.panel.begin_delivery_snapshot(&context, &generation, &f.commit, &f.receipt), Err(DeliverySnapshotError::Busy)));
    let late = job.run();
    assert!(f.panel.close_delivery_snapshot(&context));
    assert!(matches!(f.panel.complete_delivery_snapshot(late), Err(DeliverySnapshotError::Stale)));
    let pending = begin_delivery_snapshot(f).run();
    let replacement = begin_delivery_snapshot(f).run();
    assert!(matches!(f.panel.complete_delivery_snapshot(pending), Err(DeliverySnapshotError::Stale)));
    let view = f.panel.complete_delivery_snapshot(replacement).unwrap();
    let id = &view.request.id;
    let late = f.panel.begin_delivery_snapshot_model(&context, id, "First.sc").unwrap().run();
    let selected = f.panel.begin_delivery_snapshot_model(&context, id, "Second.sc").unwrap().run();
    assert!(matches!(f.panel.complete_delivery_snapshot_model(late), Err(DeliverySnapshotError::Stale)));
    assert_eq!(f.panel.complete_delivery_snapshot_model(selected).unwrap().request.model.path, "Second.sc");
    let late = f.panel.begin_delivery_snapshot_model(&context, id, "Second.sc").unwrap().run();
    f.reload();
    assert!(matches!(f.panel.complete_delivery_snapshot_model(late), Err(DeliverySnapshotError::Stale)));
    let ready = begin_delivery_snapshot(f).run();
    let view = f.panel.complete_delivery_snapshot(ready).unwrap();
    let late = f.panel.begin_delivery_snapshot_model(&context, &view.request.id, "First.sc").unwrap().run();
    assert!(f.panel.close_delivery_snapshot(&context));
    assert!(matches!(f.panel.complete_delivery_snapshot_model(late), Err(DeliverySnapshotError::Stale)));
    let late = begin_delivery_snapshot(f).run();
    assert!(f.panel.open(&context, &f.item));
    settle_read(&mut f.panel);
    assert!(matches!(f.panel.complete_delivery_snapshot(late), Err(DeliverySnapshotError::Stale)));
    f.reload();
    let late = begin_delivery_snapshot(f).run();
    let linked = f.root.join("alternate-checkout");
    f.git.text(&["worktree", "add", "--detach", linked.to_str().unwrap(), &f.parent]).unwrap();
    f.panel.observe(Some(&linked));
    assert_ne!(f.panel.context(), context);
    assert!(matches!(f.panel.complete_delivery_snapshot(late), Err(DeliverySnapshotError::Stale)));
}

#[test]
fn panel_delivery_snapshot_reports_unsupported_and_limited_models_and_stays_offline() {
    use intcad_project::work_items::panel::DeliverySnapshotError as Error;
    let mut design = Session::new(Default::default());
    design.execute("solid.box", &json!({"length":3,"width":3,"height":3})).unwrap();
    let doc = std::sync::Arc::make_mut(&mut design.doc);
    doc.links.insert(0, solidcraft_engine::doc::DesignLink {
        path: "file:///does-not-exist.sc".into(), feature: doc.features[0].id,
        inherited: Vec::new(), file_sha256: None,
    });
    let linked = solidcraft_io::write_design(doc);
    doc.links.clear();
    doc.name = "x".repeat(2 * 1024 * 1024 + 1);
    let expanded = solidcraft_io::write_design_container(doc).unwrap();
    let f = &mut DeliveryChangeFixture::with_delivered_files(
        &[], b"old", b"delivered", false, vec![
            ("Linked.sc".into(), Some(linked)),
            ("Draw.scdwg".into(), Some(b"drawing".to_vec())),
            ("Future.json".into(), Some(br#"{"format":"solidcraft/100000","params":[],"features":[]}"#.to_vec())),
            ("Huge.sc".into(), Some(vec![b'x'; 1024 * 1024 + 1])),
            ("Expanded.sc".into(), Some(expanded)),
            ("Valid.sc".into(), Some(delivered_box(3, false))),
        ],
    );
    let context = f.panel.context();
    let completion = begin_delivery_snapshot(f).run();
    let view = f.panel.complete_delivery_snapshot(completion).unwrap();
    let mut model = |path| {
        let job = f.panel.begin_delivery_snapshot_model(&context, &view.request.id, path)?;
        f.panel.complete_delivery_snapshot_model(job.run())
    };
    for path in ["Linked.sc", "Draw.scdwg", "Future.json"] {
        assert!(matches!(model(path), Err(Error::Unsupported { .. })), "{path}");
    }
    for path in ["Huge.sc", "Expanded.sc"] {
        assert!(matches!(model(path), Err(Error::Limited { .. })), "{path}");
    }
    let blob = f.git.resolve(&format!("{}:Valid.sc", f.commit)).unwrap();
    let path = f.git.git_dir().join("objects").join(&blob[..2]).join(&blob[2..]);
    std::fs::remove_file(path).unwrap();
    assert!(matches!(model("Valid.sc"), Err(Error::Incomplete { .. })));
    let offline = begin_delivery_snapshot(f);
    f.git.text(&["config", "remote.absent.promisor", "true"]).unwrap();
    assert!(matches!(f.panel.complete_delivery_snapshot(offline.run()), Err(Error::Incomplete { .. })));
}

#[test]
fn panel_delivery_snapshot_does_not_return_a_truncated_inventory() {
    use intcad_project::work_items::panel::DeliverySnapshotError;
    let f = &mut DeliveryChangeFixture::with_delivered_files(
        &[], b"old", b"delivered", false, (0..64).map(|i| (
            format!("model{i}.sc"), Some(delivered_box(3, false)),
        )).collect(),
    );
    let completion = begin_delivery_snapshot(f).run();
    assert!(matches!(f.panel.complete_delivery_snapshot(completion), Err(DeliverySnapshotError::Limited { .. })));
}

fn assert_snapshot_json_limit(path: &str, bytes: Vec<u8>, reason: &str) {
    let f = &mut DeliveryChangeFixture::with_delivered_files(
        &[], b"old", b"delivered", false, vec![
            (path.into(), Some(bytes)),
            ("Valid.sc".into(), Some(delivered_box(3, false))),
            ("ordinary.json".into(), Some(br#"{"name":"settings","format":"vendor/1"}"#.to_vec())),
        ],
    );
    let completion = begin_delivery_snapshot(f).run();
    let view = f.panel.complete_delivery_snapshot(completion).unwrap();
    assert_eq!(view.definition.id, f.item);
    assert!(view.activity.iter().any(|row| row.path == f.receipt && row.event.kind == "delivery"));
    assert_eq!(view.models.iter().map(|model| model.path.as_str()).collect::<Vec<_>>(), ["Bracket.sc", "Valid.sc"]);
    let serialized = serde_json::to_value(&view).unwrap();
    assert_eq!(serialized["notices"], json!([{"path":path,"status":"limited","reason":reason}]));
    let context = f.panel.context();
    assert!(f.panel.begin_delivery_snapshot_model(&context, &view.request.id, path).is_err());
    let job = f.panel.begin_delivery_snapshot_model(&context, &view.request.id, "Valid.sc").unwrap();
    assert!(!f.panel.complete_delivery_snapshot_model(job.run()).unwrap().scene.meshes.is_empty());
}

#[test]
fn panel_delivery_snapshot_reports_oversized_json_without_blocking_known_models() {
    let large_json = serde_json::to_vec(&json!({"ordinaryConfig":" ".repeat(1024 * 1024)})).unwrap();
    assert_snapshot_json_limit("Large.json", large_json, "json_blob_size");
}

#[test]
fn panel_delivery_snapshot_preserves_full_model_inventory_alongside_a_notice() {
    let design = delivered_box(3, false);
    let mut files: Vec<_> = (0..63).map(|i| (format!("Model{i:02}.sc"), Some(design.clone()))).collect();
    let large_json = serde_json::to_vec(&json!({"ordinaryConfig":" ".repeat(1024 * 1024)})).unwrap();
    files.push(("ZLarge.json".into(), Some(large_json)));
    let f = &mut DeliveryChangeFixture::with_delivered_files(&[], b"old", b"delivered", false, files);
    let completion = begin_delivery_snapshot(f).run();
    let view = f.panel.complete_delivery_snapshot(completion).unwrap();
    assert_eq!(view.definition.id, f.item);
    assert!(view.activity.iter().any(|row| row.path == f.receipt && row.event.kind == "delivery"));
    assert_eq!(view.models.len(), 64); // 63 added models and the base Bracket.sc.
    assert_eq!(view.models.last().unwrap().path, "Model62.sc");
    let serialized = serde_json::to_value(&view).unwrap();
    assert_eq!(serialized["notices"], json!([{"path":"ZLarge.json","status":"limited","reason":"json_blob_size"}]));
    assert_eq!(serialized["noticesOverflow"], false);
    let job = f.panel.begin_delivery_snapshot_model(&f.panel.context(), &view.request.id, "Model62.sc").unwrap();
    assert!(!f.panel.complete_delivery_snapshot_model(job.run()).unwrap().scene.meshes.is_empty());
}

#[test]
fn panel_delivery_snapshot_caps_notices_and_still_classifies_models_after_overflow() {
    let mut files: Vec<_> = (0..65).map(|i| (format!("Config{i:02}.json"), Some(b"{unclassified}".to_vec()))).collect();
    files.push(("ZModel.json".into(), Some(delivered_box(3, false))));
    let f = &mut DeliveryChangeFixture::with_delivered_files(&[], b"old", b"delivered", false, files);
    let completion = begin_delivery_snapshot(f).run();
    let view = f.panel.complete_delivery_snapshot(completion).unwrap();
    assert_eq!(view.definition.id, f.item);
    assert!(view.activity.iter().any(|row| row.path == f.receipt && row.event.kind == "delivery"));
    assert_eq!(view.models.iter().map(|model| model.path.as_str()).collect::<Vec<_>>(), ["Bracket.sc", "ZModel.json"]);
    let serialized = serde_json::to_value(&view).unwrap();
    assert_eq!(serialized["notices"].as_array().unwrap().len(), 64);
    assert_eq!(serialized["notices"][63]["path"], "Config63.json");
    assert_eq!(serialized["noticesOverflow"], true);
}

#[test]
fn panel_delivery_snapshot_reports_native_json_zip_over_parser_limit() {
    use std::io::{Cursor, Write};
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("container.json", options).unwrap();
    zip.write_all(br#"{"format":"solidcraft-container/1"}"#).unwrap();
    zip.start_file("document.json", options).unwrap();
    zip.write_all(&delivered_box(3, false)).unwrap();
    for i in 0..256 {
        zip.start_file(format!("other/{i}"), options).unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    assert!(bytes.len() < 1024 * 1024);
    assert_snapshot_json_limit("Packed.json", bytes, "json_parser_limit");
}

#[test]
fn panel_delivery_snapshot_bounds_native_parser_input_before_typed_validation() {
    use intcad_project::work_items::panel::DeliverySnapshotError;
    let mut doc: serde_json::Value = serde_json::from_slice(&delivered_box(3, false)).unwrap();
    doc["timeline_groups"] = json!(vec![0; 257]);
    let f = &mut DeliveryChangeFixture::with_delivered_files(
        &[], b"old", b"delivered", false, vec![("ManyGroups.sc".into(), Some(serde_json::to_vec(&doc).unwrap()))],
    );
    let completion = begin_delivery_snapshot(f).run();
    let view = f.panel.complete_delivery_snapshot(completion).unwrap();
    let job = f.panel.begin_delivery_snapshot_model(&f.panel.context(), &view.request.id, "ManyGroups.sc").unwrap();
    assert!(matches!(f.panel.complete_delivery_snapshot_model(job.run()), Err(DeliverySnapshotError::Limited { .. })));
}

#[test]
fn panel_delivery_undo_previews_without_writing_and_preserves_later_decisions() {
    use intcad_project::work_items::{Item, panel::{DeliveryChange, DeliveryChangeOutcome as Outcome}};
    let mut f = DeliveryChangeFixture::new(&[]);
    let checkout = f.git.resolve("HEAD").unwrap();
    let before = |f: &DeliveryChangeFixture| (
        f.git.refs(&["refs"]).unwrap(),
        f.git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"]).unwrap(),
        f.git.text(&["worktree", "list", "--porcelain"]).unwrap(),
        std::fs::read(f.git.git_dir().join("index")).unwrap(),
    );
    let unchanged = before(&f);
    let view = f.preview(DeliveryChange::Undo).unwrap();
    assert_eq!(view.parents[0].number, 1);
    assert_eq!(view.parents[0].commit, f.parent);
    assert_eq!(view.parents[1].number, 2);
    assert!(view.paths.iter().any(|entry| entry.path == CHANGE_FILE));
    assert_eq!(before(&f), unchanged);
    assert!(f.confirm(&view.id, None, true).is_err());
    assert!(f.confirm(&view.id, Some(2), true).is_err());
    assert!(f.confirm(&view.id, Some(1), false).is_err());
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.tip);
    assert_eq!(f.git.text(&["worktree", "list", "--porcelain"]).unwrap(), unchanged.2);
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    let Outcome::Recorded { commit, .. } = outcome else { panic!("{outcome:?}") };
    assert!(f.confirm(&view.id, Some(1), true).is_err());
    assert_eq!(f.git.resolve("HEAD").unwrap(), checkout);
    assert_eq!(f.git.blob(&commit, CHANGE_FILE).unwrap().unwrap(), b"old\n");
    assert!(f.git.blob(&commit, &Item::event_path(&f.item, "later-decision")).unwrap().is_some());
    f.tip = commit;
    f.reload();
    let row = &history_state(&f.panel)["receipts"][0];
    assert_eq!(row["commit"], f.commit);
    assert_eq!(row["undone"], true);
}

#[test]
fn panel_delivery_restore_writes_one_literal_path_without_marking_undo() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion};
    let mut f = DeliveryChangeFixture::new(&[("design1.txt", Some(b"keep\n")), (CHANGE_FILE, Some(b"newer\n"))]);
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation.clone()).unwrap();
    let shown = serde_json::to_value(&view).unwrap();
    assert_eq!(shown["id"], view.id);
    assert_eq!(shown["context"], f.panel.context());
    assert_eq!(shown["target"], CHANGE_TARGET);
    assert_eq!(shown["tip"], f.tip);
    assert_eq!(shown["commit"], f.commit);
    assert_eq!(shown["receiptPath"], f.receipt);
    assert_eq!(shown["operation"], "restore");
    assert_eq!(shown["version"], "target_parent");
    assert_eq!(shown["sourceCommit"], f.parent);
    assert_eq!(shown["paths"][0]["after"]["mode"], "100755");
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    let Outcome::Recorded { commit, .. } = outcome else { panic!("{outcome:?}") };
    assert_eq!(f.git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", &f.tip, &commit]).unwrap(), CHANGE_FILE);
    assert_eq!(f.git.blob(&commit, CHANGE_FILE).unwrap().unwrap(), b"old\n");
    assert_eq!(f.git.blob(&commit, "design1.txt").unwrap().unwrap(), b"keep\n");
    assert_eq!(
        f.git.text(&["--literal-pathspecs", "ls-tree", &commit, "--", CHANGE_FILE]).unwrap(),
        f.git.text(&["--literal-pathspecs", "ls-tree", &f.parent, "--", CHANGE_FILE]).unwrap(),
    );
    f.tip = commit;
    f.reload();
    assert_eq!(history_state(&f.panel)["receipts"][0]["undone"], false);
    let view = f.preview(operation).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::NoChange));
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.tip);
    let another = f.preview(DeliveryChange::Restore {
        version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into(),
    }).unwrap();
    let completion = f.confirm(&another.id, None, true).unwrap().run();
    f.git.text(&["update-ref", CHANGE_TARGET, &f.commit]).unwrap();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::Stale));
}

fn begin_delivery_result(
    f: &mut DeliveryChangeFixture, commit: &str,
) -> intcad_project::work_items::panel::DeliveryResultJob {
    let generation = history_state(&f.panel)["generation"].as_str().unwrap().to_owned();
    f.panel.begin_delivery_result(&f.panel.context(), &generation, commit).unwrap()
}

fn completed_delivery_result(
    f: &mut DeliveryChangeFixture, commit: &str,
) -> Result<intcad_project::work_items::panel::DeliveryResultView,
    intcad_project::work_items::panel::DeliverySnapshotError> {
    let job = begin_delivery_result(f, commit);
    f.panel.complete_delivery_result(job.run())
}

#[test]
fn panel_delivery_result_undo_reopens_the_restored_model_and_preserves_later_decisions() {
    use intcad_project::work_items::{Item, panel::{DeliveryChange, DeliveryChangeOutcome as Outcome}};
    let old = delivered_box(2, false);
    let delivered = delivered_box(3, false);
    let mut f = DeliveryChangeFixture::with_records("Delivered.sc", &[], &old, &delivered, Vec::new());
    let view = f.preview(DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    let Outcome::Recorded { commit, .. } = outcome else { panic!("{outcome:?}") };
    let context = f.panel.context();
    let generation = history_state(&f.panel)["generation"].as_str().unwrap().to_owned();
    assert!(f.panel.begin_delivery_result(&context, &generation, &f.tip).is_err(), "the live tip is not a result");
    assert!(f.panel.begin_delivery_result(&context, &generation, &f.commit).is_err(), "the delivery receipt commit is not a result");
    let head = f.git.resolve("HEAD").unwrap();
    let index = std::fs::read(f.git.git_dir().join("index")).unwrap();
    let before = (
        f.git.refs(&["refs"]).unwrap(),
        f.git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"]).unwrap(),
        f.git.text(&["worktree", "list", "--porcelain"]).unwrap(),
        index,
        f.git.git_dir().join("intcad-work-items/tmp").read_dir().ok().map(|dir| dir.map(|entry| entry.unwrap().file_name()).collect::<std::collections::BTreeSet<_>>()),
    );
    let job = f.panel.begin_delivery_result(&context, &generation, &commit).unwrap();
    assert!(matches!(f.panel.begin_delivery_result(&context, &generation, &commit),
        Err(intcad_project::work_items::panel::DeliverySnapshotError::Busy)));
    let completion = std::thread::spawn(move || job.run()).join().unwrap();
    let result = f.panel.complete_delivery_result(completion).unwrap();
    assert_eq!(result.header.parent, f.tip);
    assert_eq!(result.header.commit, commit);
    assert_eq!(result.header.paths.iter().filter(|path| *path == "Delivered.sc").count(), 1);
    assert!(result.header.paths.contains(&f.receipt));
    assert!(!result.header.partial);
    assert_eq!(result.request.item, f.item);
    assert_eq!(result.request.operation, DeliveryChange::Undo);
    let shown = serde_json::to_value(&result).unwrap();
    assert_eq!(shown["header"]["operation"], "undo");
    assert_eq!(shown["header"]["partial"], false);
    assert_eq!(shown["request"]["operation"], "undo");
    assert_eq!(shown["definition"]["title"], "Read delivery history");
    assert!(result.activity.iter().any(|row| row.path == Item::event_path(&f.item, "later-decision")));
    assert!(!result.activity.iter().any(|row| row.path == f.receipt), "the undone receipt is not in the restored tree");
    assert_eq!(result.models.iter().map(|model| model.path.as_str()).collect::<Vec<_>>(), ["Bracket.sc", "Delivered.sc"]);
    assert_eq!(result.models[1].object, f.git.resolve(&format!("{commit}:Delivered.sc")).unwrap());
    let job = f.panel.begin_delivery_result_model(&context, &result.request.id, "Delivered.sc").unwrap();
    let frame = f.panel.complete_delivery_result_model(job.run()).unwrap();
    assert!((frame.scene.meshes[0].mesh.bounds().diagonal() - 3.0_f64.sqrt() * 2.0).abs() < 1e-6);
    assert_eq!(f.git.resolve("HEAD").unwrap(), head);
    let after = (
        f.git.refs(&["refs"]).unwrap(),
        f.git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"]).unwrap(),
        f.git.text(&["worktree", "list", "--porcelain"]).unwrap(),
        std::fs::read(f.git.git_dir().join("index")).unwrap(),
        f.git.git_dir().join("intcad-work-items/tmp").read_dir().ok().map(|dir| dir.map(|entry| entry.unwrap().file_name()).collect::<std::collections::BTreeSet<_>>()),
    );
    assert_eq!(after, before);
    assert!(f.git.status().unwrap().is_empty());
}

#[test]
fn panel_delivery_result_undo_reports_a_tree_before_the_item_definition() {
    use intcad_project::work_items::Item;
    let mut f = DeliveryChangeFixture::with_change(
        "Delivered.sc", &[], &delivered_box(2, false), &delivered_box(3, false), false, Vec::new(),
    );
    let view = f.preview(intcad_project::work_items::panel::DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    let intcad_project::work_items::panel::DeliveryChangeOutcome::Recorded { commit, .. } = outcome
    else { panic!("{outcome:?}") };
    let result = completed_delivery_result(&mut f, &commit).unwrap();
    assert!(result.definition.is_none(), "a first-delivery undo removes the item definition");
    assert_eq!(result.models.iter().map(|model| model.path.as_str()).collect::<Vec<_>>(), ["Bracket.sc", "Delivered.sc"]);
    assert!(result.activity.iter().any(|row| row.path == Item::event_path(&f.item, "later-decision")));
}

#[test]
fn panel_delivery_result_partial_restore_changes_one_path_and_is_labeled_partial() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion};
    let mut f = DeliveryChangeFixture::with_change(CHANGE_FILE, &[], b"old\n", b"delivered\n", true, Vec::new());
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation.clone()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    let Outcome::Recorded { commit, .. } = outcome else { panic!("{outcome:?}") };
    let result = completed_delivery_result(&mut f, &commit).unwrap();
    assert_eq!(result.header.paths, [CHANGE_FILE]);
    assert!(result.header.partial);
    assert_eq!(result.header.parent, f.tip);
    assert_eq!(result.request.operation, operation);
    let shown = serde_json::to_value(&result).unwrap();
    assert_eq!(shown["header"]["operation"], "restore");
    assert_eq!(shown["header"]["version"], "target_parent");
    assert_eq!(shown["header"]["path"], CHANGE_FILE);
    assert_eq!(shown["header"]["paths"], json!([CHANGE_FILE]));
    assert_eq!(f.git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", &f.tip, &commit]).unwrap(), CHANGE_FILE);
    assert_eq!(f.git.blob(&commit, CHANGE_FILE).unwrap().unwrap(), b"old\n");
}

#[test]
fn panel_delivery_result_evidence_stales_after_undo_and_survives_an_unrelated_restore() {
    use intcad_project::work_items::{CheckResult, check, panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion}};
    let mut stale = DeliveryChangeFixture::with_check(
        "Delivered.sc", &[], &delivered_box(2, false), &delivered_box(3, false),
        vec![("Bracket.sc".into(), Some(delivered_box(3, false)))],
    );
    let measured = check::measure_volume(&stale.root, &human_actor("reported-actor"), &stale.tip, &stale.item, CHECK_REQUIREMENT).unwrap();
    assert_eq!(measured.check.result, CheckResult::Miss);
    assert!((measured.check.measured.unwrap() - 27.0).abs() < 1e-8);
    stale.git.text(&["update-ref", CHANGE_TARGET, &measured.evidence_commit, &stale.tip]).unwrap();
    stale.tip = measured.evidence_commit.clone();
    stale.reload();
    let view = stale.preview(DeliveryChange::Undo).unwrap();
    let completion = stale.confirm(&view.id, Some(1), true).unwrap().run();
    let Outcome::Recorded { commit, .. } = stale.panel.complete_delivery_change_confirmation(&stale.host, completion)
    else { panic!("expected a recorded undo") };
    let result = completed_delivery_result(&mut stale, &commit).unwrap();
    let row = result.evidence.iter().find(|row| row.path == measured.event_path).unwrap();
    assert_eq!(row.kind, "check_measurement");
    assert_eq!(row.actor, "intcad.engine");
    assert_eq!(row.actor_provenance, "reported_unverified");
    let shown = serde_json::to_value(&result).unwrap();
    let row = shown["evidence"].as_array().unwrap().iter()
        .find(|row| row["path"] == measured.event_path).unwrap();
    assert_eq!(row["applicability"]["status"], "stale");
    assert!(row["applicability"]["reasons"].as_array().unwrap().iter()
        .any(|reason| reason.as_str().unwrap().contains("blobs")));
    assert!(row["applicability"].get("check").is_none());

    let mut applicable = DeliveryChangeFixture::with_check(
        CHANGE_FILE, &[], b"old\n", b"delivered\n",
        vec![("Bracket.sc".into(), Some(delivered_box(3, false)))],
    );
    let measured = check::measure_volume(&applicable.root, &human_actor("reported-actor"), &applicable.tip, &applicable.item, CHECK_REQUIREMENT).unwrap();
    applicable.git.text(&["update-ref", CHANGE_TARGET, &measured.evidence_commit, &applicable.tip]).unwrap();
    applicable.tip = measured.evidence_commit.clone();
    applicable.reload();
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = applicable.preview(operation).unwrap();
    let completion = applicable.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } = applicable.panel.complete_delivery_change_confirmation(&applicable.host, completion)
    else { panic!("expected a recorded restore") };
    let result = completed_delivery_result(&mut applicable, &commit).unwrap();
    assert_eq!(result.header.paths, [CHANGE_FILE]);
    let row = result.evidence.iter().find(|row| row.path == measured.event_path).unwrap();
    let shown = serde_json::to_value(row).unwrap();
    assert_eq!(shown["applicability"]["status"], "locally_recomputed");
    assert_eq!(shown["applicability"]["check"]["result"], "miss");
    assert_eq!(shown["applicability"]["check"]["measured"], 27.0);
}

#[test]
fn panel_delivery_result_keeps_forged_and_unverifiable_claims_reported_unverified() {
    use intcad_project::work_items::{Event, Item, check, format, panel::DeliveryChange};
    let mut f = DeliveryChangeFixture::with_check(
        "Delivered.sc", &[], &delivered_box(2, false), &delivered_box(3, false),
        vec![("Bracket.sc".into(), Some(delivered_box(3, false)))],
    );
    let measured = check::measure_volume(&f.root, &human_actor("reported-actor"), &f.tip, &f.item, CHECK_REQUIREMENT).unwrap();
    let original = format::parse_event(&f.git.blob(&measured.evidence_commit, &measured.event_path).unwrap().unwrap()).unwrap();
    let mut forged = original.clone();
    forged.extra.get_mut("check").unwrap()["measured"] = json!(1.0);
    forged.extra.get_mut("check").unwrap()["result"] = json!("pass");
    let mut imported = Event::new("check_measurement", "intcad.engine".into(), None);
    imported.extra.insert("candidate".into(), json!(f.tip));
    imported.extra.insert("max_mm3".into(), json!(20.0));
    imported.extra.insert("check".into(), forged.extra["check"].clone());
    let imported_path = Item::event_path(&f.item, "imported-check");
    let tree = f.git.tree_from(Some(&f.tip), &[
        (measured.event_path.clone(), Some(format::event_bytes(&forged).unwrap())),
        (imported_path.clone(), Some(format::event_bytes(&imported).unwrap())),
    ]).unwrap();
    let tip = f.git.commit_object(&tree, &[f.tip.clone()], "forged and imported evidence").unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &tip]).unwrap();
    f.tip = tip;
    f.reload();
    let view = f.preview(DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    let intcad_project::work_items::panel::DeliveryChangeOutcome::Recorded { commit, .. } = outcome
    else { panic!("{outcome:?}") };
    let result = completed_delivery_result(&mut f, &commit).unwrap();
    let shown = serde_json::to_value(&result).unwrap();
    for path in [&measured.event_path, &imported_path] {
        let row = shown["evidence"].as_array().unwrap().iter().find(|row| row["path"] == *path).unwrap();
        assert_eq!(row["applicability"]["status"], "reported_unverified", "{path}: {row}");
        assert!(row["applicability"].get("check").is_none(), "never surface a forged claim as current evidence");
    }
    assert_eq!(f.git.text(&["for-each-ref", "refs/intcad/checks"]).unwrap().lines().count(), 1);
}

#[test]
fn panel_delivery_result_recomputes_a_recorded_goal_closure() {
    use intcad_project::work_items::{CheckResult, Event, Item, Link, check, format,
        panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion}};
    let mut f = DeliveryChangeFixture::with_change(
        CHANGE_FILE, &[], b"old\n", b"delivered\n", false, Vec::new(),
    );
    let mut goal = Item::new(f.item.clone(), "goal", "Read delivery history".into());
    goal.links.push(Link {
        rel: "requires".into(), id: CHECK_REQUIREMENT.into(), extra: Default::default(),
    });
    let mut rule = Item::new(CHECK_REQUIREMENT.into(), "requirement", "Volume limit".into());
    rule.extra.insert("volume_limit".into(), json!({"path":"Bracket.sc","max_mm3":20.0}));
    let tree = f.git.tree_from(Some(&f.tip), &[
        (Item::path(&f.item), Some(format::item_bytes(&goal).unwrap())),
        (Item::path(CHECK_REQUIREMENT), Some(format::item_bytes(&rule).unwrap())),
        ("Bracket.sc".into(), Some(delivered_box(2, false))),
    ]).unwrap();
    let candidate = f.git.commit_object(&tree, &[f.tip.clone()], "goal candidate").unwrap();
    let check = check::measure_volume(&f.root, &human_actor("reported-actor"), &candidate, &f.item, CHECK_REQUIREMENT).unwrap().check;
    assert_eq!(check.result, CheckResult::Pass);
    let check_id = format::new_id();
    let check_path = Item::event_path(&f.item, &check_id);
    let closure_path = Item::event_path(&f.item, &format::new_id());
    let inputs = check.inputs.clone();
    let mut measurement = Event::new("check_measurement", "intcad.engine".into(), None);
    measurement.extra.insert("candidate".into(), json!(candidate));
    measurement.extra.insert("max_mm3".into(), json!(20.0));
    measurement.extra.insert("check".into(), json!(check));
    let mut decision = Event::new("goal_closure", "alice".into(), None);
    decision.extra.insert("actor_provenance".into(), json!("reported_unverified"));
    decision.extra.insert("goal_ref".into(), json!(format!("refs/heads/task/{}", f.item)));
    decision.extra.insert("candidate".into(), json!(candidate));
    decision.extra.insert("candidate_tree".into(), json!(f.git.commit_tree(&candidate).unwrap()));
    decision.extra.insert("review".into(), json!(check::Review {
        check: check_id,
        decision: "closed".into(),
        inputs: json!(inputs),
    }));
    let tree = f.git.tree_from(Some(&candidate), &[
        (check_path, Some(format::event_bytes(&measurement).unwrap())),
        (closure_path.clone(), Some(format::event_bytes(&decision).unwrap())),
    ]).unwrap();
    let closure = f.git.commit_object(&tree, &[candidate], "closure").unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &closure]).unwrap();
    f.tip = closure;
    f.reload();
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded restore") };
    let result = completed_delivery_result(&mut f, &commit).unwrap();
    let row = result.evidence.iter().find(|row| row.path == closure_path).unwrap();
    assert_eq!(row.kind, "goal_closure");
    assert_eq!(row.actor_provenance, "reported_unverified");
    let shown = serde_json::to_value(row).unwrap();
    assert_eq!(shown["applicability"]["status"], "locally_recomputed", "{shown}");
    assert_eq!(shown["applicability"]["check"]["result"], "pass");
    assert_eq!(shown["applicability"]["check"]["measured"], 8.0);
}

#[test]
fn panel_delivery_result_edge_stale_closure_keeps_its_locally_recomputed_check() {
    use intcad_project::work_items::{Event, Item, Link, check, format,
        panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion}};
    let mut f = DeliveryChangeFixture::with_change(
        CHANGE_FILE, &[], b"old\n", b"delivered\n", false, Vec::new(),
    );
    let mut goal = Item::new(f.item.clone(), "goal", "Read delivery history".into());
    goal.links.push(Link {
        rel: "requires".into(), id: CHECK_REQUIREMENT.into(), extra: Default::default(),
    });
    let mut rule = Item::new(CHECK_REQUIREMENT.into(), "requirement", "Volume limit".into());
    rule.extra.insert("volume_limit".into(), json!({"path":"Bracket.sc","max_mm3":20.0}));
    let tree = f.git.tree_from(Some(&f.tip), &[
        (Item::path(&f.item), Some(format::item_bytes(&goal).unwrap())),
        (Item::path(CHECK_REQUIREMENT), Some(format::item_bytes(&rule).unwrap())),
        ("Bracket.sc".into(), Some(delivered_box(2, false))),
    ]).unwrap();
    let candidate = f.git.commit_object(&tree, &[f.tip.clone()], "goal candidate").unwrap();
    let check = check::measure_volume(&f.root, &human_actor("reported-actor"), &candidate, &f.item, CHECK_REQUIREMENT).unwrap().check;
    let check_id = format::new_id();
    let check_path = Item::event_path(&f.item, &check_id);
    let closure_path = Item::event_path(&f.item, &format::new_id());
    let inputs = check.inputs.clone();
    let mut measurement = Event::new("check_measurement", "intcad.engine".into(), None);
    measurement.extra.insert("candidate".into(), json!(candidate));
    measurement.extra.insert("max_mm3".into(), json!(20.0));
    measurement.extra.insert("check".into(), json!(check));
    let measurement_bytes = format::event_bytes(&measurement).unwrap();
    let evidence_tree = f.git.tree_from(Some(&candidate), &[
        (check_path.clone(), Some(measurement_bytes.clone())),
    ]).unwrap();
    let evidence = f.git.commit_object(&evidence_tree, &[candidate.clone()], "check evidence").unwrap();
    f.git.text(&["update-ref", &format!("refs/intcad/checks/{check_id}"), &evidence]).unwrap();
    let mut decision = Event::new("goal_closure", "alice".into(), None);
    decision.extra.insert("actor_provenance".into(), json!("reported_unverified"));
    decision.extra.insert("goal_ref".into(), json!(format!("refs/heads/task/{}", f.item)));
    decision.extra.insert("candidate".into(), json!(candidate));
    decision.extra.insert("candidate_tree".into(), json!(f.git.commit_tree(&candidate).unwrap()));
    decision.extra.insert("review".into(), json!(check::Review {
        check: check_id,
        decision: "closed".into(),
        inputs: json!(inputs),
    }));
    let tree = f.git.tree_from(Some(&candidate), &[
        (check_path, Some(measurement_bytes)),
        (closure_path.clone(), Some(format::event_bytes(&decision).unwrap())),
    ]).unwrap();
    let closure = f.git.commit_object(&tree, &[candidate], "closure").unwrap();
    let mut malformed = goal;
    malformed.description = "Manual review changed the closure scope".into();
    let tree = f.git.tree_from(Some(&closure), &[
        (Item::path(&f.item), Some(format::item_bytes(&malformed).unwrap())),
    ]).unwrap();
    let changed = f.git.commit_object(&tree, &[closure], "malformed goal definition").unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &changed]).unwrap();
    f.tip = changed;
    f.reload();
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded restore") };
    let result = completed_delivery_result(&mut f, &commit).unwrap();
    assert_eq!(result.evidence.len(), 2, "a stale closure must not hide its check");
    let closure_row = result.evidence.iter().find(|row| row.path == closure_path).unwrap();
    let check_row = result.evidence.iter().find(|row| row.kind == "check_measurement").unwrap();
    let closure_shown = serde_json::to_value(closure_row).unwrap();
    let check_shown = serde_json::to_value(check_row).unwrap();
    assert_eq!(closure_shown["applicability"]["status"], "stale", "{closure_shown}");
    assert_eq!(check_shown["applicability"]["status"], "locally_recomputed", "{check_shown}");
    assert_eq!(check_shown["applicability"]["check"]["result"], "pass");
}

#[test]
fn panel_delivery_result_edge_forged_closure_cannot_consume_the_bound() {
    use intcad_project::work_items::{Event, Item, check, format,
        panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion}};
    let mut f = DeliveryChangeFixture::with_check(
        CHANGE_FILE, &[], b"old\n", b"delivered\n",
        vec![("Bracket.sc".into(), Some(delivered_box(3, false)))],
    );
    let mut records = Vec::new();
    let mut check_id = None;
    for _ in 0..32 {
        let run = check::measure_volume(&f.root, &human_actor("reported-actor"), &f.tip, &f.item, CHECK_REQUIREMENT).unwrap();
        let bytes = f.git.blob(&run.evidence_commit, &run.event_path).unwrap().unwrap();
        check_id.get_or_insert(format::event_id(&run.event_path, &f.item).unwrap());
        records.push((run.event_path, Some(bytes)));
    }
    let closure_path = Item::event_path(&f.item, "forged-closure");
    let mut forged = Event::new("goal_closure", "mallory".into(), None);
    forged.extra.insert("actor_provenance".into(), json!("reported_unverified"));
    forged.extra.insert("goal_ref".into(), json!(format!("refs/heads/task/{}", f.item)));
    forged.extra.insert("candidate".into(), json!(f.commit));
    forged.extra.insert("candidate_tree".into(), json!(f.git.commit_tree(&f.commit).unwrap()));
    forged.extra.insert("review".into(), json!(check::Review {
        check: check_id.unwrap(),
        decision: "closed".into(),
        inputs: json!({}),
    }));
    records.push((closure_path.clone(), Some(format::event_bytes(&forged).unwrap())));
    let tree = f.git.tree_from(Some(&f.tip), &records).unwrap();
    let tip = f.git.commit_object(&tree, &[f.tip.clone()], "32 checks plus a forged closure").unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &tip]).unwrap();
    f.tip = tip;
    f.reload();
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded restore") };
    let result = completed_delivery_result(&mut f, &commit).unwrap();
    assert_eq!(result.evidence.len(), 32);
    assert!(result.evidence.iter().all(|row| row.kind == "check_measurement"));
    assert!(result.evidence.iter().all(|row| matches!(
        &row.applicability, check::VolumeVerification::LocallyRecomputed { .. })));
    let shown = serde_json::to_value(&result).unwrap();
    assert_eq!(shown["evidenceOverflow"], true, "the forged closure must be reported as overflow");
}

#[test]
fn panel_delivery_result_discards_late_close_refresh_and_checkout_completions() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliverySnapshotError as Error};
    let mut f = DeliveryChangeFixture::with_records(
        "Delivered.sc", &[], &delivered_box(2, false), &delivered_box(3, false), Vec::new(),
    );
    let view = f.preview(DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded undo") };
    let context = f.panel.context();
    let generation = history_state(&f.panel)["generation"].as_str().unwrap().to_owned();
    let job = f.panel.begin_delivery_result(&context, &generation, &commit).unwrap();
    assert!(f.panel.close_delivery_result(&context));
    assert!(matches!(f.panel.complete_delivery_result(job.run()), Err(Error::Stale)));
    let job = f.panel.begin_delivery_result(&context, &generation, &commit).unwrap();
    let view = f.panel.complete_delivery_result(job.run()).unwrap();
    let job = f.panel.begin_delivery_result_model(&context, &view.request.id, "Delivered.sc").unwrap();
    assert!(f.panel.refresh(&context));
    settle_read(&mut f.panel);
    assert!(matches!(f.panel.complete_delivery_result_model(job.run()), Err(Error::Stale)));

    let mut f = DeliveryChangeFixture::with_records(
        "Delivered.sc", &[], &delivered_box(2, false), &delivered_box(3, false), Vec::new(),
    );
    let view = f.preview(DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded undo") };
    let context = f.panel.context();
    let generation = history_state(&f.panel)["generation"].as_str().unwrap().to_owned();
    let job = f.panel.begin_delivery_result(&context, &generation, &commit).unwrap();
    let linked = f.root.join("alternate-result-checkout");
    f.git.text(&["worktree", "add", "--detach", linked.to_str().unwrap(), &f.parent]).unwrap();
    f.panel.observe(Some(&linked));
    assert_ne!(f.panel.context(), context);
    assert!(matches!(f.panel.complete_delivery_result(job.run()), Err(Error::Stale)));
    assert!(f.panel.begin_delivery_result(&context, &generation, &commit).is_err());
}

#[test]
fn panel_delivery_result_requires_a_recorded_outcome_and_stays_bounded() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion};
    let mut f = DeliveryChangeFixture::new(&[]);
    let context = f.panel.context();
    let generation = history_state(&f.panel)["generation"].as_str().unwrap().to_owned();
    assert!(f.panel.begin_delivery_result(&context, &generation, &f.tip).is_err(), "no result was recorded");
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation.clone()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    f.git.text(&["update-ref", CHANGE_TARGET, &f.parent]).unwrap();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::Stale));
    assert!(f.panel.begin_delivery_result(&context, &generation, &f.tip).is_err(), "a stale outcome records no result");

    let mut f = DeliveryChangeFixture::with_records(
        CHANGE_FILE, &[], b"old\n", b"delivered\n", Vec::new(),
    );
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation.clone()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded restore") };
    f.tip = commit;
    f.reload();
    let view = f.preview(operation.clone()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::NoChange));
    let context = f.panel.context();
    let generation = history_state(&f.panel)["generation"].as_str().unwrap().to_owned();
    assert!(f.panel.begin_delivery_result(&context, &generation, &f.tip).is_err(), "a no-change outcome records no result");

    let mut f = DeliveryChangeFixture::with_change(
        CHANGE_FILE, &[], b"old\n", b"delivered\n", false,
        (0..65).map(|index| (format!("Model{index:02}.sc"), Some(delivered_box(3, false)))).collect(),
    );
    let view = f.preview(operation).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded restore") };
    let job = begin_delivery_result(&mut f, &commit);
    assert!(matches!(f.panel.complete_delivery_result(job.run()),
        Err(intcad_project::work_items::panel::DeliverySnapshotError::Limited { .. })));
}

#[test]
fn panel_delivery_result_fix_reads_the_declared_evidence_bound() {
    use intcad_project::work_items::{CheckResult, check,
        panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion}};
    let mut f = DeliveryChangeFixture::with_check(
        CHANGE_FILE, &[], b"old\n", b"delivered\n",
        vec![("Bracket.sc".into(), Some(delivered_box(3, false)))],
    );
    let mut records = Vec::new();
    for _ in 0..32 {
        let run = check::measure_volume(&f.root, &human_actor("reported-actor"), &f.tip, &f.item, CHECK_REQUIREMENT).unwrap();
        let bytes = f.git.blob(&run.evidence_commit, &run.event_path).unwrap().unwrap();
        records.push((run.event_path, Some(bytes)));
    }
    let tree = f.git.tree_from(Some(&f.tip), &records).unwrap();
    let tip = f.git.commit_object(&tree, &[f.tip.clone()], "32 recorded checks").unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &tip]).unwrap();
    f.tip = tip;
    f.reload();
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded restore") };
    let result = completed_delivery_result(&mut f, &commit).unwrap();
    assert_eq!(result.evidence.len(), 32);
    assert_eq!(result.evidence.iter().filter(|row| row.kind == "check_measurement").count(), 32);
    for row in &result.evidence {
        assert!(matches!(&row.applicability, check::VolumeVerification::LocallyRecomputed { check }
            if check.result == CheckResult::Miss && check.measured == Some(27.0)), "{}", row.path);
    }
}

#[test]
fn panel_delivery_result_fix_forged_closure_does_not_hide_a_valid_check() {
    use intcad_project::work_items::{Event, Item, check, format,
        panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion}};
    let mut f = DeliveryChangeFixture::with_check(
        CHANGE_FILE, &[], b"old\n", b"delivered\n",
        vec![("Bracket.sc".into(), Some(delivered_box(3, false)))],
    );
    let run = check::measure_volume(&f.root, &human_actor("reported-actor"), &f.tip, &f.item, CHECK_REQUIREMENT).unwrap();
    let event_bytes = f.git.blob(&run.evidence_commit, &run.event_path).unwrap().unwrap();
    let event_id = format::event_id(&run.event_path, &f.item).unwrap();
    let inputs = run.check.inputs.clone();
    let mut forged = Event::new("goal_closure", "mallory".into(), None);
    forged.extra.insert("actor_provenance".into(), json!("reported_unverified"));
    forged.extra.insert("goal_ref".into(), json!(format!("refs/heads/task/{}", f.item)));
    forged.extra.insert("candidate".into(), json!(f.commit));
    forged.extra.insert("candidate_tree".into(), json!(f.git.commit_tree(&f.commit).unwrap()));
    forged.extra.insert("review".into(), json!(check::Review {
        check: event_id,
        decision: "closed".into(),
        inputs: json!(inputs),
    }));
    let closure_path = Item::event_path(&f.item, "forged-closure");
    let tree = f.git.tree_from(Some(&f.tip), &[
        (run.event_path.clone(), Some(event_bytes)),
        (closure_path, Some(format::event_bytes(&forged).unwrap())),
    ]).unwrap();
    let tip = f.git.commit_object(&tree, &[f.tip.clone()], "forged closure").unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &tip]).unwrap();
    f.tip = tip;
    f.reload();
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded restore") };
    let result = completed_delivery_result(&mut f, &commit).unwrap();
    let shown = serde_json::to_value(&result).unwrap();
    let rows = shown["evidence"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{shown}");
    let check_row = rows.iter().find(|row| row["path"] == run.event_path).unwrap();
    assert_eq!(check_row["kind"], "check_measurement");
    assert_eq!(check_row["applicability"]["status"], "locally_recomputed");
    let closure_row = rows.iter().find(|row| row["kind"] == "goal_closure").unwrap();
    assert_eq!(closure_row["applicability"]["status"], "reported_unverified");
}

#[test]
fn panel_delivery_result_fix_readded_goal_closure_stays_verifiable() {
    use intcad_project::work_items::{Event, Item, Link, check, format,
        panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion}};
    let mut f = DeliveryChangeFixture::with_change(
        CHANGE_FILE, &[], b"old\n", b"delivered\n", false, Vec::new(),
    );
    let mut goal = Item::new(f.item.clone(), "goal", "Read delivery history".into());
    goal.links.push(Link {
        rel: "requires".into(), id: CHECK_REQUIREMENT.into(), extra: Default::default(),
    });
    let mut rule = Item::new(CHECK_REQUIREMENT.into(), "requirement", "Volume limit".into());
    rule.extra.insert("volume_limit".into(), json!({"path":"Bracket.sc","max_mm3":20.0}));
    let tree = f.git.tree_from(Some(&f.tip), &[
        (Item::path(&f.item), Some(format::item_bytes(&goal).unwrap())),
        (Item::path(CHECK_REQUIREMENT), Some(format::item_bytes(&rule).unwrap())),
        ("Bracket.sc".into(), Some(delivered_box(2, false))),
    ]).unwrap();
    let candidate = f.git.commit_object(&tree, &[f.tip.clone()], "goal candidate").unwrap();
    let check = check::measure_volume(&f.root, &human_actor("reported-actor"), &candidate, &f.item, CHECK_REQUIREMENT).unwrap().check;
    let check_id = format::new_id();
    let check_path = Item::event_path(&f.item, &check_id);
    let closure_path = Item::event_path(&f.item, &format::new_id());
    let inputs = check.inputs.clone();
    let mut measurement = Event::new("check_measurement", "intcad.engine".into(), None);
    measurement.extra.insert("candidate".into(), json!(candidate));
    measurement.extra.insert("max_mm3".into(), json!(20.0));
    measurement.extra.insert("check".into(), json!(check));
    let mut decision = Event::new("goal_closure", "alice".into(), None);
    decision.extra.insert("actor_provenance".into(), json!("reported_unverified"));
    decision.extra.insert("goal_ref".into(), json!(format!("refs/heads/task/{}", f.item)));
    decision.extra.insert("candidate".into(), json!(candidate));
    decision.extra.insert("candidate_tree".into(), json!(f.git.commit_tree(&candidate).unwrap()));
    decision.extra.insert("review".into(), json!(check::Review {
        check: check_id,
        decision: "closed".into(),
        inputs: json!(inputs),
    }));
    let measurement_bytes = format::event_bytes(&measurement).unwrap();
    let decision_bytes = format::event_bytes(&decision).unwrap();
    let tree = f.git.tree_from(Some(&candidate), &[
        (check_path.clone(), Some(measurement_bytes.clone())),
        (closure_path.clone(), Some(decision_bytes.clone())),
    ]).unwrap();
    let closure = f.git.commit_object(&tree, &[candidate], "closure").unwrap();
    let tree = f.git.tree_from(Some(&closure), &[
        (check_path.clone(), None), (closure_path.clone(), None),
    ]).unwrap();
    let undone = f.git.commit_object(&tree, &[closure], "undo closure").unwrap();
    let tree = f.git.tree_from(Some(&undone), &[
        (check_path, Some(measurement_bytes)), (closure_path.clone(), Some(decision_bytes)),
    ]).unwrap();
    let readded = f.git.commit_object(&tree, &[undone], "restore closure").unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &readded]).unwrap();
    f.tip = readded;
    f.reload();
    let operation = DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(operation).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded restore") };
    let result = completed_delivery_result(&mut f, &commit).unwrap();
    assert_eq!(result.evidence.len(), 1,
        "{}", result.evidence.iter().map(|row| row.path.as_str()).collect::<Vec<_>>().join(","));
    let row = &result.evidence[0];
    assert_eq!(row.path, closure_path);
    assert_eq!(row.kind, "goal_closure");
    let shown = serde_json::to_value(row).unwrap();
    assert_eq!(shown["applicability"]["status"], "locally_recomputed", "{shown}");
    assert_eq!(shown["applicability"]["check"]["result"], "pass");
}

#[test]
fn panel_delivery_result_fix_opening_a_comparison_drops_a_pending_completion() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliverySnapshotError as Error};
    let mut f = DeliveryChangeFixture::with_records(
        "Delivered.sc", &[], &delivered_box(2, false), &delivered_box(3, false), Vec::new(),
    );
    let task = format!("refs/heads/task/{}", f.item);
    let task_tip = f.git.resolve(&task).unwrap();
    let tree = f.git.tree_from(Some(&task_tip), &[
        ("Contribution.txt".into(), Some(b"contribution\n".to_vec())),
    ]).unwrap();
    let source_tip = f.git.commit_object(&tree, &[task_tip], "contribution").unwrap();
    let source = format!("refs/heads/work/{}/{}", f.item, format::new_id());
    f.git.text(&["update-ref", &source, &source_tip]).unwrap();
    f.reload();
    let view = f.preview(DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded undo") };
    let context = f.panel.context();
    let generation = history_state(&f.panel)["generation"].as_str().unwrap().to_owned();
    let job = f.panel.begin_delivery_result(&context, &generation, &commit).unwrap();
    f.panel.start_comparison(&f.host, &context, &source, &source_tip).unwrap();
    assert!(f.panel.has_open_comparison());
    assert!(matches!(f.panel.complete_delivery_result(job.run()), Err(Error::Stale)));
}

#[test]
fn panel_delivery_result_fix_refuses_a_partial_clone() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliverySnapshotError as Error};
    let mut f = DeliveryChangeFixture::with_records(
        "Delivered.sc", &[], &delivered_box(2, false), &delivered_box(3, false), Vec::new(),
    );
    let view = f.preview(DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    let Outcome::Recorded { commit, .. } = f.panel.complete_delivery_change_confirmation(&f.host, completion)
    else { panic!("expected a recorded undo") };
    f.git.text(&["config", "remote.fixture.promisor", "true"]).unwrap();
    let job = begin_delivery_result(&mut f, &commit);
    assert!(matches!(f.panel.complete_delivery_result(job.run()), Err(Error::Incomplete { .. })));
}

#[test]
fn panel_delivery_change_rejects_unverified_receipts_and_unsafe_restore_paths() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion};
    let nested = format!("{CHANGE_FILE}/child");
    let mut f = DeliveryChangeFixture::new(&[(CHANGE_FILE, None), (&nested, Some(b"keep\n"))]);
    let context = f.panel.context();
    let generation = history_state(&f.panel)["generation"].as_str().unwrap().to_owned();
    for (commit, receipt) in [("HEAD", f.receipt.as_str()), (&f.parent, &f.receipt), (&f.commit, CHANGE_FILE)] {
        assert!(f.panel.begin_delivery_change_preview(
            &f.host, &context, &generation, commit, receipt, DeliveryChange::Undo,
        ).is_err());
    }
    for path in [CHANGE_FILE, "design1.txt", "../elsewhere", ":(glob)*", "fake//name", ".GIT/config"] {
        let result = f.preview(DeliveryChange::Restore { version: DeliveryVersion::Delivery, path: path.into() });
        assert!(matches!(result, Err(Outcome::Refused { .. })), "{path}: {result:?}");
    }
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.tip);
    assert_eq!(f.git.blob(&f.tip, &nested).unwrap().unwrap(), b"keep\n");
}

#[test]
fn panel_delivery_undo_reports_overlapping_edits_as_a_conflict_without_publication() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome};
    let mut f = DeliveryChangeFixture::new(&[(CHANGE_FILE, Some(b"overlapping edit\n"))]);
    let worktrees = f.git.text(&["worktree", "list", "--porcelain"]).unwrap();
    let view = f.preview(DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    assert!(matches!(&outcome, Outcome::Conflict { paths } if paths == &[CHANGE_FILE]), "{outcome:?}");
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.tip);
    assert_eq!(f.git.text(&["worktree", "list", "--porcelain"]).unwrap(), worktrees);
}

#[test]
fn panel_delivery_restore_then_undo_accepts_only_proven_mainline_omissions() {
    use intcad_project::work_items::{Item, panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion}};
    let mut f = DeliveryChangeFixture::new(&[]);
    let original_tip = f.tip.clone();
    let tree = f.git.tree_from(Some(&original_tip), &[(f.receipt.clone(), None)]).unwrap();
    f.tip = f.git.commit_object(&tree, &[original_tip.clone()], &format!("Forged partial undo\n\nWork-Items-Reverts: {}\n", f.commit)).unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &f.tip]).unwrap();
    f.reload();
    assert_eq!(history_state(&f.panel)["receipts"][0]["undone"], false);
    assert_eq!(f.git.blob(&f.tip, CHANGE_FILE).unwrap().unwrap(), b"delivered\n");
    let tree = f.git.tree_from(Some(&original_tip), &[(CHANGE_FILE.into(), Some(b"old\n".to_vec()))]).unwrap();
    let wrong_mode = f.git.commit_object(&tree, &[original_tip.clone()], "mainline bytes, different mode").unwrap();
    let tree = f.git.tree_from(Some(&wrong_mode), &[(f.receipt.clone(), None), (Item::path(&f.item), None)]).unwrap();
    f.tip = f.git.commit_object(&tree, &[wrong_mode], &format!("Forged undo omitting a mode change\n\nWork-Items-Reverts: {}\n", f.commit)).unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &f.tip]).unwrap();
    f.reload();
    assert_eq!(history_state(&f.panel)["receipts"][0]["undone"], false);
    f.tip = original_tip;
    f.git.text(&["update-ref", CHANGE_TARGET, &f.tip]).unwrap();
    f.reload();
    let view = f.preview(DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() }).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    let Outcome::Recorded { commit, .. } = outcome else { panic!("{outcome:?}") };
    f.tip = commit;
    f.reload();
    assert_eq!(history_state(&f.panel)["receipts"][0]["undone"], false);
    let view = f.preview(DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&view.id, Some(1), true).unwrap().run();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    let Outcome::Recorded { commit, .. } = outcome else { panic!("{outcome:?}") };
    assert_eq!(f.git.blob(&commit, CHANGE_FILE).unwrap().unwrap(), b"old\n");
    assert!(f.git.blob(&commit, &Item::event_path(&f.item, "later-decision")).unwrap().is_some());
    assert!(!f.git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", &f.tip, &commit]).unwrap().lines().any(|path| path == CHANGE_FILE));
    f.tip = commit;
    f.reload();
    assert_eq!(history_state(&f.panel)["receipts"][0]["undone"], true);
}

#[test]
fn panel_delivery_preview_needs_no_scratch_after_loading_a_text_merged_undo() {
    use intcad_project::work_items::Item;
    let padding = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\n";
    let old = format!("old\n{padding}tail\n");
    let delivered = format!("delivered\n{padding}tail\n");
    let later = format!("delivered\n{padding}later\n");
    let merged = format!("old\n{padding}later\n");
    // Both historical sides are regular non-executable files so history must
    // verify a text merge, not an exact inverse or mode-only change.
    let mut f = DeliveryChangeFixture::with_model(&[(CHANGE_FILE, Some(later.as_bytes()))], old.as_bytes(), delivered.as_bytes(), false);
    let tree = f.git.tree_from(Some(&f.tip), &[
        (CHANGE_FILE.into(), Some(merged.into_bytes())), (f.receipt.clone(), None), (Item::path(&f.item), None),
    ]).unwrap();
    f.tip = f.git.commit_object(&tree, &[f.tip.clone()], &format!("text revert\n\nWork-Items-Reverts: {}\n", f.commit)).unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &f.tip]).unwrap();
    let owner = Temp::new("preview");
    let scratch = owner.join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "panel_delivery_text_undo_scratch_child", "--nocapture"])
        .env("INTCAD_TEST_DELIVERY_ROOT", &f.root).env("INTCAD_TEST_DELIVERY_ITEM", &f.item)
        .env("INTCAD_TEST_DELIVERY_TIP", &f.tip).env("INTCAD_TEST_DELIVERY_COMMIT", &f.commit)
        .env("INTCAD_TEST_DELIVERY_RECEIPT", &f.receipt).env("INTCAD_TEST_DELIVERY_SCRATCH", &scratch)
        .env("TMPDIR", &scratch).env("TMP", &scratch).env("TEMP", &scratch)
        .output().unwrap();
    assert!(result.status.success(), "{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
}

#[test]
#[ignore = "child for panel_delivery_preview_needs_no_scratch_after_loading_a_text_merged_undo"]
fn panel_delivery_text_undo_scratch_child() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryVersion, Panel};
    let env = |key| std::env::var(format!("INTCAD_TEST_DELIVERY_{key}")).unwrap();
    let root = PathBuf::from(env("ROOT"));
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let context = panel.context();
    let item = env("ITEM");
    assert!(panel.open(&context, &item));
    settle_read(&mut panel);
    load_history_targets(&mut panel, &context, &item);
    let job = panel.begin_history(&context, &item, CHANGE_TARGET, &env("TIP")).unwrap();
    assert!(panel.complete_history(job.run()));
    let history = history_state(&panel);
    assert_eq!(history["receipts"][0]["undone"], true, "{history}");
    let scratch = PathBuf::from(env("SCRATCH"));
    std::fs::remove_dir(&scratch).unwrap();
    std::fs::write(&scratch, b"scratch is unavailable").unwrap();
    let host = Host { enabled: true, account: Some(intcad_project::project::tickets::Person {
        account: "reviewer".into(), name: "Reviewer".into(),
    }), ..Default::default() };
    let job = panel.begin_delivery_change_preview(&host, &context, history["generation"].as_str().unwrap(),
        &env("COMMIT"), &env("RECEIPT"),
        DeliveryChange::Restore { version: DeliveryVersion::Delivery, path: CHANGE_FILE.into() },
    ).unwrap();
    panel.complete_delivery_change_preview(&host, job.run()).unwrap();
    assert_eq!(std::fs::read(scratch).unwrap(), b"scratch is unavailable");
}

#[test]
fn panel_delivery_owner_refuses_a_journal_inventory_over_budget() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion};
    let mut f = DeliveryChangeFixture::new(&[]);
    let view = f.preview(DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() }).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let journal = f.git.git_dir().join("intcad-work-items/journal");
    std::fs::create_dir_all(&journal).unwrap();
    for index in 0..1025 {
        std::fs::write(journal.join(format!("{index}.unrelated")), b"").unwrap();
    }
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    assert!(matches!(outcome, Outcome::Limited), "{outcome:?}");
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.tip);
}

#[test]
fn panel_delivery_change_refuses_late_moves_and_symbolic_targets_even_at_the_same_oid() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion};
    let mut f = DeliveryChangeFixture::new(&[]);
    let restore = || DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(restore()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    f.git.text(&["update-ref", CHANGE_TARGET, &f.commit]).unwrap();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::Stale));
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.commit);
    f.git.text(&["update-ref", CHANGE_TARGET, &f.tip]).unwrap();
    let view = f.preview(restore()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    f.git.text(&["update-ref", "refs/heads/referent", &f.tip]).unwrap();
    f.git.text(&["symbolic-ref", CHANGE_TARGET, "refs/heads/referent"]).unwrap();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::Stale));
    assert_eq!(f.git.resolve("refs/heads/referent").unwrap(), f.tip);
    assert_eq!(f.git.text(&["symbolic-ref", CHANGE_TARGET]).unwrap(), "refs/heads/referent");
}

#[test]
fn panel_delivery_change_refuses_a_late_linked_checkout_and_cooperating_writer() {
    use intcad_project::work_items::{Lock, panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion}};
    let mut f = DeliveryChangeFixture::new(&[]);
    let restore = || DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(restore()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let lock = Lock::acquire(&f.git).unwrap();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::Refused { .. }));
    drop(lock);
    let view = f.preview(restore()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let linked = f.root.join("linked");
    f.git.text(&["worktree", "add", linked.to_str().unwrap(), "main"]).unwrap();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::Refused { .. }));
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.tip);
    assert!(matches!(f.preview(restore()), Err(Outcome::Refused { .. })));
    let linked_git = intcad_project::work_items::Git::open(&linked).unwrap();
    f.git.text(&["symbolic-ref", "refs/heads/alias-to-main", CHANGE_TARGET]).unwrap();
    linked_git.text(&["symbolic-ref", "--no-recurse", "HEAD", "refs/heads/alias-to-main"]).unwrap();
    assert!(matches!(f.preview(restore()), Err(Outcome::Refused { .. })));
}

#[test]
fn panel_delivery_change_refuses_a_target_owned_by_a_detached_rebase() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion};
    let mut f = DeliveryChangeFixture::new(&[]);
    let view = f.preview(DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() }).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let linked = f.root.join("linked");
    f.git.text(&["worktree", "add", "--detach", linked.to_str().unwrap(), &f.tip]).unwrap();
    let linked_git = intcad_project::work_items::Git::open(&linked).unwrap();
    let rebase = linked_git.git_dir().join("rebase-merge");
    std::fs::create_dir(&rebase).unwrap();
    std::fs::write(rebase.join("head-name"), format!("{CHANGE_TARGET}\n")).unwrap();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    assert!(matches!(&outcome, Outcome::Refused { error, .. } if error.contains("in-progress rebase")), "{outcome:?}");
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.tip);
}

#[test]
fn panel_delivery_change_discards_late_account_and_selection_and_keeps_one_worker() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion};
    let mut f = DeliveryChangeFixture::new(&[]);
    let restore = || DeliveryChange::Restore { version: DeliveryVersion::TargetParent, path: CHANGE_FILE.into() };
    let view = f.preview(restore()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    let mut different = f.host.clone();
    different.account.as_mut().unwrap().account = "different".into();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&different, completion), Outcome::Refused { .. }));
    assert!(f.confirm(&view.id, None, true).is_err());
    let view = f.preview(restore()).unwrap();
    let job = f.confirm(&view.id, None, true).unwrap();
    assert!(f.panel.cancel_delivery_change(&f.panel.context()));
    assert!(matches!(f.preview(restore()), Err(Outcome::Refused { .. })));
    let completion = job.run();
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::Stale));
    let view = f.preview(restore()).unwrap();
    let completion = f.confirm(&view.id, None, true).unwrap().run();
    f.panel.observe(None);
    assert!(matches!(f.panel.complete_delivery_change_confirmation(&f.host, completion), Outcome::Stale));
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.tip);
}

#[test]
fn panel_delivery_restore_refuses_a_symlink_at_the_exact_selected_path() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion};
    let mut f = DeliveryChangeFixture::new(&[]);
    // Synthesize the symlink directly in the object database, even on
    // platforms where creating a working-tree symlink requires privileges.
    let index = "GIT_INDEX_FILE";
    let path = f.root.join("fixture.index");
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git").args(args).current_dir(&f.root).env(index, &path).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    let link = f.git.write_blob(b"outside").unwrap();
    git(&["read-tree", &f.tip]);
    git(&["update-index", "--add", "--cacheinfo", &format!("120000,{link},{CHANGE_FILE}")]);
    let tree = git(&["write-tree"]);
    f.tip = f.git.commit_object(&tree, &[f.tip.clone()], "symlink at target").unwrap();
    f.git.text(&["update-ref", CHANGE_TARGET, &f.tip]).unwrap();
    f.reload();
    let result = f.preview(DeliveryChange::Restore { version: DeliveryVersion::Delivery, path: CHANGE_FILE.into() });
    assert!(matches!(result, Err(Outcome::Refused { .. })), "{result:?}");
    assert_eq!(f.git.resolve(CHANGE_TARGET).unwrap(), f.tip);
}

#[cfg(unix)]
#[test]
fn panel_delivery_undo_does_not_execute_configured_drivers_or_signers() {
    use intcad_project::work_items::panel::{DeliveryChange, DeliveryChangeOutcome as Outcome};
    let mut f = DeliveryChangeFixture::new(&[(".gitattributes", Some(b"*.txt filter=probe merge=probe\n"))]);
    let called = f.root.join("driver-called");
    let driver = f.root.join("probe");
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(&driver, format!("#!/bin/sh\ntouch '{}'\nexit 99\n", called.display())).unwrap();
    std::fs::set_permissions(&driver, std::fs::Permissions::from_mode(0o700)).unwrap();
    let include = f.git.git_dir().join("fixture.inc");
    std::fs::write(&include, format!("[filter \"probe\"]\n\tsmudge = '{}'\n[merge \"probe\"]\n\tdriver = '{}'\n", driver.display(), driver.display())).unwrap();
    f.git.text(&["config", "--local", "include.path", include.to_str().unwrap()]).unwrap();
    f.git.text(&["config", "--local", "gpg.program", driver.to_str().unwrap()]).unwrap();
    f.git.text(&["config", "--local", "commit.gpgSign", "true"]).unwrap();
    let review = f.preview(DeliveryChange::Undo).unwrap();
    let completion = f.confirm(&review.id, Some(1), true).unwrap().run();
    let outcome = f.panel.complete_delivery_change_confirmation(&f.host, completion);
    // The filter and merge driver are named by repository-local configuration reached through an
    // include, so the undo refuses before Git could run either command.
    let Outcome::Refused { error, .. } = outcome else { panic!("{outcome:?}") };
    assert!(error.contains("local filter.probe.smudge"), "{error}");
    assert!(error.contains("local merge.probe.driver"), "{error}");
    assert!(!called.exists(), "a configured driver ran");
}

#[test]
fn panel_history_refuses_moved_deleted_and_symbolic_targets() {
    let HistoryPanel { root: _root, git, mut panel, item } = history_panel();
    let context = panel.context();
    let target = "refs/heads/release";
    let tip = git.resolve("HEAD").unwrap();
    let moved = git.resolve(&format!("refs/heads/task/{item}")).unwrap();
    let run = |panel: &mut intcad_project::work_items::panel::Panel, next: &[&str]| {
        git.text(&["update-ref", target, &tip]).unwrap();
        assert!(panel.refresh(&context));
        settle_read(panel);
        load_history_targets(panel, &context, &item);
        let job = panel.begin_history(&context, &item, target, &tip).unwrap();
        git.text(next).unwrap();
        assert!(panel.complete_history(job.run()));
        assert_eq!(history_state(panel)["status"], "stale");
    };
    run(&mut panel, &["update-ref", target, &moved]);
    run(&mut panel, &["update-ref", "-d", target]);
    run(&mut panel, &["symbolic-ref", target, "refs/heads/main"]);
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    load_history_targets(&mut panel, &context, &item);
    assert!(panel.begin_history(&context, &item, target, &tip).is_err(), "aliases are not offered as direct targets");
}

#[test]
fn panel_history_drops_late_results_after_close_refresh_reopen_and_checkout_change() {
    let HistoryPanel { root, git, mut panel, item } = history_panel();
    let context = panel.context();
    let target = "refs/heads/main";
    let tip = git.resolve(target).unwrap();
    let start = |panel: &mut intcad_project::work_items::panel::Panel| {
        load_history_targets(panel, &context, &item);
        panel.begin_history(&context, &item, target, &tip).unwrap()
    };
    let job = start(&mut panel);
    assert!(panel.close_history(&context));
    assert!(!panel.complete_history(job.run()));
    let job = start(&mut panel);
    assert!(panel.close(&context));
    assert!(panel.open(&context, &item));
    settle_read(&mut panel);
    let fresh = start(&mut panel);
    assert!(!panel.complete_history(job.run()));
    assert_eq!(history_state(&panel)["status"], "pending");
    assert!(panel.complete_history(fresh.run()));
    assert_eq!(history_state(&panel)["status"], "empty");
    let job = start(&mut panel);
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    assert!(!panel.complete_history(job.run()));
    assert!(history_state(&panel).is_null());
    let job = start(&mut panel);
    let (other, _) = project();
    panel.observe(Some(&other));
    panel.observe(Some(&root));
    assert!(!panel.complete_history(job.run()));
    assert!(history_state(&panel).is_null());
}

#[test]
fn panel_history_distinguishes_limits_and_missing_history_from_empty() {
    use intcad_project::work_items::Item;
    let HistoryPanel { root, git, mut panel, item } = history_panel();
    let context = panel.context();
    let target = "refs/heads/main";
    let run = |panel: &mut intcad_project::work_items::panel::Panel| {
        assert!(panel.refresh(&context));
        settle_read(panel);
        load_history_targets(panel, &context, &item);
        let job = panel.begin_history(&context, &item, target, &git.resolve(target).unwrap()).unwrap();
        assert!(panel.complete_history(job.run()));
        history_state(panel)["status"].as_str().unwrap().to_owned()
    };
    assert_eq!(run(&mut panel), "empty");
    let job = panel.begin_history(&context, &item, target, &git.resolve(target).unwrap()).unwrap();
    git.text(&["config", "remote.origin.promisor", "true"]).unwrap();
    assert!(panel.complete_history(job.run()));
    assert_eq!(history_state(&panel)["status"], "incomplete");
    git.text(&["config", "--unset", "remote.origin.promisor"]).unwrap();
    let marker = git.git_dir().join("objects/pack/pack-unavailable.promisor");
    std::fs::write(&marker, []).unwrap();
    assert_eq!(run(&mut panel), "incomplete");
    std::fs::remove_file(marker).unwrap();
    let tip = git.resolve(target).unwrap();
    std::fs::write(git.git_dir().join("shallow"), format!("{tip}\n")).unwrap();
    assert_eq!(run(&mut panel), "incomplete");
    std::fs::remove_file(git.git_dir().join("shallow")).unwrap();
    let path = Item::event_path(&item, "oversize");
    std::fs::create_dir_all(root.join(&path).parent().unwrap()).unwrap();
    std::fs::write(root.join(&path), vec![b'x'; 1024 * 1024 + 1]).unwrap();
    git.text(&["add", "--", &path]).unwrap();
    git.text(&["commit", "-qm", "oversized event"]).unwrap();
    assert_eq!(run(&mut panel), "limited");
    let tip = git.resolve(target).unwrap();
    let blob = git.resolve(&format!("{tip}:{path}")).unwrap();
    std::fs::remove_file(git.git_dir().join("objects").join(&blob[..2]).join(&blob[2..])).unwrap();
    assert!(!git.output(&["cat-file", "-e", &blob]).unwrap().status.success());
    assert_eq!(run(&mut panel), "incomplete");
}

#[test]
fn panel_history_picker_is_deferred_and_reports_only_complete_choices() {
    let HistoryPanel { root: _root, git, mut panel, item } = history_panel();
    let context = panel.context();
    let main = "refs/heads/main";
    let tip = git.resolve(main).unwrap();
    let status = |panel: &intcad_project::work_items::panel::Panel| {
        serde_json::to_value(panel.snapshot().unwrap()).unwrap()["detail"]["historyTargets"]["status"].clone()
    };
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    assert_eq!(status(&panel), "idle");
    assert!(panel.begin_history(&context, &item, main, &tip).is_err());
    let former = panel.begin_history_targets(&context, &item).unwrap();
    assert_eq!(status(&panel), "pending");
    assert!(panel.close_history(&context));
    assert!(!panel.complete_history_targets(former.run()));

    let former = panel.begin_history_targets(&context, &item).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    let picker = panel.begin_history_targets(&context, &item).unwrap();
    assert!(!panel.complete_history_targets(former.run()));
    assert_eq!(status(&panel), "pending");
    let config = git.git_dir().join("config");
    let original = std::fs::read(&config).unwrap();
    std::fs::write(&config, b"[invalid").unwrap();
    assert!(panel.complete_history_targets(picker.run()));
    assert_eq!(status(&panel), "unavailable");
    std::fs::write(config, original).unwrap();

    let picker = panel.begin_history_targets(&context, &item).unwrap();
    let packed = git.git_dir().join("packed-refs");
    let refs: String = (0..1100).map(|i| format!("{tip} refs/heads/pick-{i:04}\n")).collect();
    let original_packed = std::fs::read(&packed).ok();
    std::fs::write(&packed, refs).unwrap();
    assert!(panel.complete_history_targets(picker.run()));
    assert_eq!(status(&panel), "limited");
    assert!(panel.begin_history(&context, &item, main, &tip).is_err());
    if let Some(original) = original_packed {
        std::fs::write(packed, original).unwrap();
    } else {
        std::fs::remove_file(packed).unwrap();
    }

    let picker = panel.begin_history_targets(&context, &item).unwrap();
    git.text(&["update-ref", "-d", main]).unwrap();
    git.text(&["update-ref", "-d", &format!("refs/heads/task/{item}")]).unwrap();
    assert!(panel.complete_history_targets(picker.run()));
    assert_eq!(status(&panel), "empty");
}

#[test]
fn panel_history_picker_refuses_git_warnings_with_or_without_valid_refs() {
    let HistoryPanel { root: _root, git, mut panel, item } = history_panel();
    let context = panel.context();
    let target = "refs/heads/main";
    let scan = panel.begin_history(&context, &item, target, &git.resolve(target).unwrap()).unwrap();
    let check = |panel: &mut intcad_project::work_items::panel::Panel, valid| {
        let raw = git.output(&["for-each-ref", "--format=%(refname)", "refs/heads"]).unwrap();
        assert!(raw.status.success(), "a broken loose ref is a warning, not an error");
        assert!(!raw.stderr.is_empty(), "the fixture must produce a ref diagnostic");
        assert_eq!(!raw.stdout.is_empty(), valid);
        let picker = panel.begin_history_targets(&context, &item).unwrap();
        assert!(panel.complete_history_targets(picker.run()));
        let snapshot = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["detail"]["historyTargets"], json!({"status":"unavailable"}));
    };
    std::fs::write(git.git_dir().join(target), b"not a ref object\n").unwrap();
    assert!(panel.complete_history(scan.run()));
    assert_eq!(history_state(&panel)["status"], "incomplete");
    check(&mut panel, true);
    git.text(&["update-ref", "-d", &format!("refs/heads/task/{item}")]).unwrap();
    check(&mut panel, false);
}

#[test]
fn panel_history_keeps_the_receipt_when_an_undo_claim_requires_binary_replay() {
    use intcad_project::work_items::{deliver::{self, Confirm}, integrate};
    let HistoryPanel { root, git, mut panel, item } = history_panel();
    let context = panel.context();
    let target = "refs/heads/main";
    let task = format!("refs/heads/task/{item}");
    std::fs::write(root.join("payload.bin"), b"\0initial\n").unwrap();
    git.text(&["add", "--", "payload.bin"]).unwrap();
    git.text(&["commit", "-qm", "binary baseline"]).unwrap();
    let parent = git.resolve(target).unwrap();
    let task_old = git.resolve(&task).unwrap();
    let source_tree = git.tree_from(Some(&parent), &[
        ("payload.bin".into(), Some(b"\0delivered\n".to_vec())),
        (intcad_project::work_items::Item::path(&item), git.blob(&task_old, &intcad_project::work_items::Item::path(&item)).unwrap()),
    ]).unwrap();
    let source = git.commit_object(&source_tree, &[parent.clone()], "deliver binary\n").unwrap();
    git.text(&["update-ref", &task, &source]).unwrap();
    let candidate = integrate::Integration::start(&root, &task, "main").unwrap()
        .finish_review(Some(&item), &human_actor("reported-actor"), "review\n").unwrap();
    let delivery = deliver::deliver(&root, &Confirm {
        item: item.clone(), source, target_ref: target.into(), target: parent,
        candidate: candidate.tree, review: candidate.review,
    }, &human_actor("reported-actor"), "approved").unwrap();
    let later = git.tree_from(Some(&delivery.commit), &[("payload.bin".into(), Some(b"\0later edit\n".to_vec()))]).unwrap();
    let later = git.commit_object(&later, &[delivery.commit.clone()], "later binary edit\n").unwrap();
    let claimed = git.tree_from(Some(&later), &[
        ("payload.bin".into(), Some(b"\0claimed inverse\n".to_vec())),
        (delivery.receipt, None), (intcad_project::work_items::Item::path(&item), None),
    ]).unwrap();
    let tip = git.commit_object(&claimed, &[later], &format!("Work-Items-Reverts: {}\n", delivery.commit)).unwrap();
    git.text(&["update-ref", target, &tip]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    load_history_targets(&mut panel, &context, &item);
    let job = panel.begin_history(&context, &item, target, &tip).unwrap();
    assert!(panel.complete_history(job.run()));
    assert_eq!(history_state(&panel)["status"], "receipts");
    assert_eq!(history_state(&panel)["receipts"][0]["undone"], false);
    assert_eq!(history_state(&panel)["receipts"][0]["commit"], delivery.commit);
}

#[test]
fn panel_history_bounds_work_even_with_many_small_malformed_events() {
    use intcad_project::work_items::Item;
    let HistoryPanel { root, git, mut panel, item } = history_panel();
    let context = panel.context();
    let dir = root.join(Item::event_dir(&item));
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..3000 {
        std::fs::write(dir.join(format!("{i}.json")), b"not an event").unwrap();
    }
    git.text(&["add", "--", &Item::event_dir(&item)]).unwrap();
    git.text(&["commit", "-qm", "many small malformed event files"]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    load_history_targets(&mut panel, &context, &item);
    let job = panel.begin_history(&context, &item, "refs/heads/main", &git.resolve("HEAD").unwrap()).unwrap();
    assert!(panel.complete_history(job.run()));
    assert_eq!(history_state(&panel)["status"], "limited");
}

#[test]
fn panel_delivery_requires_the_reviewed_target_and_human() {
    use intcad_project::work_items::{Git, deliver, panel::Panel};
    let (root, mut session) = project();
    let git = Git::open(&root).unwrap();
    let host = Host { enabled: true, account: Some(intcad_project::project::tickets::Person {
        account: "reviewer".into(), name: "Pat".into(),
    }), ..Default::default() };
    let item = command::execute(&mut session, &host, "work_item.create",
        &json!({"kind":"ticket","title":"Shipping review"})).unwrap().unwrap();
    let item = item["item"]["id"].as_str().unwrap();
    let task = format!("refs/heads/task/{item}");
    let task_start = git.resolve(&task).unwrap();
    let mut design = Session::default();
    design.execute("solid.box", &json!({"length":2,"width":3,"height":4})).unwrap();
    let design_bytes = solidcraft_io::write_design(&design.doc);
    let tree = git.tree_from(Some(&task_start), &[
        ("Bracket.sc".into(), Some(design_bytes.clone())),
        ("Secondary.json".into(), Some(design_bytes)),
        ("settings.json".into(), Some(br#"{"format":"settings/1","theme":"dark"}"#.to_vec())),
    ]).unwrap();
    let source = git.commit_object(&tree, &[task_start.clone()], "reviewed model\n").unwrap();
    git.text(&["update-ref", &task, &source, &task_start]).unwrap();
    let target = "refs/heads/release";
    let old = git.resolve("HEAD").unwrap();
    git.text(&["update-ref", target, &old]).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let context = panel.context();
    assert!(panel.open(&context, item));
    settle_read(&mut panel);
    assert!(panel.start_delivery(&host, &context, &task, &source).is_err());
    panel.start_delivery(&host, &context, target, &old).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();
    assert!(panel.confirm_delivery(&host, &context, cmp, &old, &old).is_err());
    panel.prepare_comparison(&host, &context, cmp).unwrap();
    let frozen = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let c = frozen["comparison"]["candidate"]["tree"].as_str().unwrap();
    let models = frozen["comparison"]["candidate"]["models"].as_array().unwrap();
    assert_eq!(models.iter().filter_map(|entry| entry["path"].as_str()).collect::<Vec<_>>(),
        ["Bracket.sc", "Secondary.json"]);
    assert!(frozen["comparison"]["candidate"]["files"].as_array().unwrap().iter()
        .any(|file| file["path"] == format!(".intcad/work-items/{item}/item.json")));
    let geometry = panel.comparison_geometry(&context, cmp, "Bracket.sc", 4).unwrap();
    assert_eq!(geometry.revision, frozen["comparison"]["candidate"]["commit"]);
    assert_eq!(geometry.object, git.resolve(&format!("{c}:Bracket.sc")).unwrap());
    assert!(!geometry.scene.meshes.is_empty());
    assert_eq!(git.resolve(target).unwrap(), old);
    let agent = Host { agent: Some("claude".into()), ..host.clone() };
    let error = panel.confirm_delivery(&agent, &context, cmp, &old, c).unwrap_err();
    assert!(error.contains("only a person can do this"), "{error}");
    let other = Host { enabled: true, account: Some(intcad_project::project::tickets::Person {
        account: "another-account".into(), name: "Pat".into(),
    }), ..Default::default() };
    assert!(panel.publish_comparison(&host, &context, cmp, frozen["comparison"]["candidate"]["commit"].as_str().unwrap()).is_err());
    assert!(panel.confirm_delivery(&other, &context, cmp, &old, c).is_err());
    assert!(panel.confirm_delivery(&host, "former-checkout", cmp, &old, c).is_err());
    assert!(panel.confirm_delivery(&host, &context, cmp, &old, &source).is_err());
    let moved_tree = git.tree_from(Some(&old), &[("target.txt".into(), Some(b"new target\n".to_vec()))]).unwrap();
    let moved = git.commit_object(&moved_tree, &[old.clone()], "target advanced\n").unwrap();
    git.text(&["update-ref", target, &moved, &old]).unwrap();
    assert!(panel.confirm_delivery(&host, &context, cmp, &old, c).unwrap_err().contains("moved"));
    assert_eq!(git.resolve(target).unwrap(), moved);
    assert!(deliver::history(&root, item, target, &moved).unwrap().receipts.is_empty());
    git.text(&["update-ref", target, &old, &moved]).unwrap();
    assert!(panel.confirm_delivery(&host, &context, cmp, &old, c).is_err(), "a rejected approval cannot be reused");
    git.text(&["update-ref", target, &moved, &old]).unwrap();

    panel.cancel_comparison(&context, cmp).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    panel.start_delivery(&host, &context, target, &moved).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();
    panel.prepare_comparison(&host, &context, cmp).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let c = view["comparison"]["candidate"]["tree"].as_str().unwrap();
    panel.confirm_delivery(&host, &context, cmp, &moved, c).unwrap();
    let recorded = git.resolve(target).unwrap();
    panel.confirm_delivery(&host, &context, cmp, &moved, c).unwrap();
    assert_eq!(git.resolve(target).unwrap(), recorded);
    let history = deliver::history(&root, item, target, &recorded).unwrap();
    assert_eq!(history.receipts.len(), 1);
    let receipt = &history.receipts[0];
    assert_eq!(receipt.event.actor, "reviewer");
    assert_eq!(receipt.event.extra["target"], moved);
    assert_eq!(receipt.event.extra["candidate"], c);
    assert_eq!(git.tree_from(Some(&recorded), &[(receipt.path.clone(), None)]).unwrap(), c);
    assert_eq!(git.resolve(&task).unwrap(), source);
    assert_eq!(git.resolve("HEAD").unwrap(), old);
    assert!(git.status().unwrap().is_empty());
    panel.cancel_comparison(&context, cmp).unwrap();
    panel.start_delivery(&host, &context, target, &recorded).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();
    panel.prepare_comparison(&host, &context, cmp).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let repeated = &view["comparison"]["candidate"];
    assert_eq!(git.parents(repeated["commit"].as_str().unwrap()).unwrap(), [recorded.clone()]);
    assert!(panel.confirm_delivery(&host, &context, cmp, &recorded, repeated["tree"].as_str().unwrap()).is_err());
    assert_eq!(git.resolve(target).unwrap(), recorded);
    panel.cancel_comparison(&context, cmp).unwrap();
    let first = "refs/heads/already-merged";
    git.text(&["update-ref", first, &source]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    panel.start_delivery(&host, &context, first, &source).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();
    panel.prepare_comparison(&host, &context, cmp).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let frozen = &view["comparison"]["candidate"];
    assert!(frozen["files"].as_array().unwrap().is_empty());
    let unchanged = panel.comparison_geometry(&context, cmp, "Bracket.sc", 4).unwrap();
    assert_eq!(unchanged.revision, frozen["commit"]);
    assert_eq!(unchanged.object, git.resolve(&format!("{source}:Bracket.sc")).unwrap());
    panel.confirm_delivery(&host, &context, cmp, &source, frozen["tree"].as_str().unwrap()).unwrap();
    let first_tip = git.resolve(first).unwrap();
    assert_eq!(git.parents(&first_tip).unwrap(), [source.clone()]);
    assert_eq!(deliver::history(&root, item, first, &first_tip).unwrap().receipts.len(), 1);
    panel.cancel_comparison(&context, cmp).unwrap();

    let bad = "refs/heads/invalid-model";
    let mut broken = (*design.doc).clone();
    if let solidcraft_engine::doc::FeatureKind::Box { length, .. } = &mut broken.features[0].kind {
        *length = "parameter_not_defined".into();
    } else { panic!("expected box fixture"); }
    let bytes = solidcraft_io::write_design(&broken);
    assert!(solidcraft_io::read_design(&bytes).is_ok(), "readable but fails Engine evaluation");
    let bad_tree = git.tree_from(Some(&old), &[("Broken.sc".into(), Some(bytes))]).unwrap();
    let bad_tip = git.commit_object(&bad_tree, &[old.clone()], "invalid unchanged model on target\n").unwrap();
    git.text(&["update-ref", bad, &bad_tip]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    panel.start_delivery(&host, &context, bad, &bad_tip).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();
    let error = panel.prepare_comparison(&host, &context, cmp).unwrap_err();
    assert!(error.contains("Broken.sc") && error.contains("evaluate"), "{error}");
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let frozen = &view["comparison"]["candidate"];
    assert!(frozen["files"].as_array().unwrap().iter().all(|path| path["path"] != "Broken.sc"));
    assert!(panel.confirm_delivery(&host, &context, cmp, &bad_tip, frozen["tree"].as_str().unwrap()).is_err());
    assert_eq!(git.resolve(bad).unwrap(), bad_tip);
    assert!(deliver::history(&root, item, bad, &bad_tip).unwrap().receipts.is_empty());
    panel.cancel_comparison(&context, cmp).unwrap();
    let record_path = intcad_project::work_items::Item::path(item);
    let mut definition: serde_json::Value = serde_json::from_slice(&git.blob(&source, &record_path).unwrap().unwrap()).unwrap();
    definition["links"] = json!([{"rel":"requires","id":"missing-requirement"}]);
    let broken_records = git.tree_from(Some(&source), &[(record_path, Some(serde_json::to_vec(&definition).unwrap()))]).unwrap();
    let broken_tip = git.commit_object(&broken_records, &[source.clone()], "unresolved item dependency\n").unwrap();
    let broken_target = "refs/heads/invalid-records";
    git.text(&["update-ref", &task, &broken_tip, &source]).unwrap();
    git.text(&["update-ref", broken_target, &broken_tip]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    panel.start_delivery(&host, &context, broken_target, &broken_tip).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();
    let error = panel.prepare_comparison(&host, &context, cmp).unwrap_err();
    assert!(error.contains("missing-requirement") && error.contains("absent from the candidate"), "{error}");
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert!(panel.confirm_delivery(&host, &context, cmp, &broken_tip,
        view["comparison"]["candidate"]["tree"].as_str().unwrap()).is_err());
    assert!(deliver::history(&root, item, broken_target, &broken_tip).unwrap().receipts.is_empty());
    panel.cancel_comparison(&context, cmp).unwrap();
    let bad_json = "refs/heads/malformed-native-json";
    let malformed_json_tree = git.tree_from(Some(&source), &[
        ("Malformed.json".into(), Some(br#"{"format":"solidcraft/1","name":"Missing timeline"}"#.to_vec())),
    ]).unwrap();
    let malformed_json_tip = git.commit_object(&malformed_json_tree, &[source], "invalid declared native JSON\n").unwrap();
    git.text(&["update-ref", &task, &malformed_json_tip, &broken_tip]).unwrap();
    git.text(&["update-ref", bad_json, &malformed_json_tip]).unwrap();
    assert!(panel.refresh(&context));
    settle_read(&mut panel);
    panel.start_delivery(&host, &context, bad_json, &malformed_json_tip).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let cmp = view["comparison"]["id"].as_str().unwrap();
    assert!(panel.prepare_comparison(&host, &context, cmp).unwrap_err().contains("Malformed.json"));
    assert!(deliver::history(&root, item, bad_json, &malformed_json_tip).unwrap().receipts.is_empty());
}

#[test]
fn panel_publication_moves_only_the_exact_unchecked_out_task() {
    use intcad_project::work_items::{Git, panel::Panel};
    let (root, mut session) = project();
    let git = Git::open(&root).unwrap();
    let host = Host { enabled: true, account: Some(intcad_project::project::tickets::Person {
        account: "fixture".into(), name: "Pat".into(),
    }), ..Default::default() };
    let item = command::execute(&mut session, &host, "work_item.create",
        &json!({"kind":"ticket","title":"Publish this contribution"})).unwrap().unwrap();
    let item = item["item"]["id"].as_str().unwrap();
    let task = format!("refs/heads/task/{item}");
    let work = format!("refs/heads/work/{item}/{}", format::new_id());
    let target = git.resolve(&task).unwrap();
    let tree = git.tree_from(Some(&target), &[("note.txt".into(), Some(b"contribution\n".to_vec()))]).unwrap();
    let source = git.commit_object(&tree, &[target.clone()], "local contribution\n").unwrap();
    git.text(&["update-ref", &work, &source]).unwrap();
    let old_head = git.resolve("HEAD").unwrap();
    let old_status = git.status().unwrap();
    let shared_refs = git.text(&["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads", "refs/remotes"]).unwrap();
    let mut panel = Panel::default();
    panel.observe(Some(&root));
    let context = panel.context();
    assert!(panel.open(&context, item));
    settle_read(&mut panel);
    panel.start_comparison(&host, &context, &work, &source).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let comparison = view["comparison"]["id"].as_str().unwrap();
    assert!(panel.publish_comparison(&host, &context, comparison, &source).is_err());
    panel.prepare_comparison(&host, &context, comparison).unwrap();
    assert_eq!(git.resolve(&task).unwrap(), target, "Prepare must never publish");
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let candidate = view["comparison"]["candidate"]["commit"].as_str().unwrap();
    let reviewed_tree = view["comparison"]["candidate"]["tree"].as_str().unwrap();
    let candidate_ref = git.text(&["for-each-ref", "--format=%(refname)", "refs/intcad/candidates"]).unwrap();
    let review = candidate_ref.rsplit('/').next().unwrap();
    let record_path = git.git_dir().join("intcad-work-items/reviews").join(format!("{review}.json"));
    let publish = |panel: &mut Panel| panel.publish_comparison(&host, &context, comparison, candidate);

    assert!(panel.publish_comparison(&Host::default(), &context, comparison, candidate).is_err());
    assert!(panel.publish_comparison(&host, "former-checkout", comparison, candidate).is_err());
    assert!(panel.publish_comparison(&host, &context, comparison, &source).is_err());
    git.text(&["update-ref", &task, &source, &target]).unwrap();
    assert!(publish(&mut panel).is_err());
    git.text(&["update-ref", &task, &target, &source]).unwrap();
    git.text(&["update-ref", &work, &target, &source]).unwrap();
    assert!(publish(&mut panel).is_err());
    git.text(&["update-ref", &work, &source, &target]).unwrap();
    git.text(&["update-ref", &candidate_ref, &source, candidate]).unwrap();
    assert!(publish(&mut panel).is_err());

    let original = std::fs::read(&record_path).unwrap();
    let mut record: serde_json::Value = serde_json::from_slice(&original).unwrap();
    let substitute = git.commit_object(reviewed_tree, &[target.clone(), source.clone()], "not shown in Tickets\n").unwrap();
    record["commit"] = json!(substitute);
    std::fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();
    git.text(&["update-ref", &candidate_ref, &substitute, &source]).unwrap();
    assert!(publish(&mut panel).is_err(), "a self-consistent replacement is not the displayed candidate");
    std::fs::write(&record_path, original).unwrap();
    git.text(&["update-ref", &candidate_ref, candidate, &substitute]).unwrap();

    let alias = "refs/heads/test-alias";
    git.text(&["update-ref", alias, &source]).unwrap();
    git.text(&["symbolic-ref", &work, alias]).unwrap();
    assert!(publish(&mut panel).is_err(), "an alias to the same commit is not the reviewed branch");
    git.text(&["symbolic-ref", "--delete", &work]).unwrap();
    git.text(&["update-ref", &work, &source]).unwrap();
    git.text(&["update-ref", "-d", alias, &source]).unwrap();

    git.text(&["checkout", "-q", &format!("task/{item}")]).unwrap();
    assert!(publish(&mut panel).is_err());
    assert_eq!(git.resolve("HEAD").unwrap(), target);
    git.text(&["checkout", "-q", "main"]).unwrap();
    let linked = git.private("test-publish").unwrap().join("task-checkout");
    git.text(&["worktree", "add", "--quiet", linked.to_str().unwrap(), &format!("task/{item}")]).unwrap();
    assert!(publish(&mut panel).is_err());
    assert_eq!(Git::open(&linked).unwrap().resolve("HEAD").unwrap(), target);
    git.worktree_remove(&linked).unwrap();
    assert_eq!(git.text(&["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads", "refs/remotes"]).unwrap(), shared_refs);
    let agent = Host { agent: Some("claude".into()), ..host.clone() };
    let refused = panel
        .publish_comparison(&agent, &context, comparison, candidate)
        .unwrap_err();
    assert!(
        refused.contains("an agent can only publish a review it froze"),
        "{refused}"
    );
    publish(&mut panel).unwrap();
    assert_eq!(git.resolve(&task).unwrap(), candidate);
    assert_eq!(git.text(&["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads", "refs/remotes"]).unwrap(),
        shared_refs.replace(&format!("{task} {target}"), &format!("{task} {candidate}")));
    assert_eq!(git.resolve("HEAD").unwrap(), old_head);
    assert_eq!(git.status().unwrap(), old_status);
    assert_eq!(git.commit_tree(candidate).unwrap(), reviewed_tree, "no delivery receipt or extra files");
    assert_eq!(serde_json::to_value(panel.snapshot().unwrap()).unwrap()["comparison"]["published"], true);
    panel.cancel_comparison(&context, comparison).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    assert_eq!(view["detail"]["id"], item);
    let task_location = view["detail"]["locations"].as_array().unwrap().iter()
        .find(|location| location["reference"] == task).unwrap();
    assert_eq!(task_location["tip"], candidate, "closing a successful comparison refreshes the selected task");
}

#[test]
fn task_publication_rejects_stale_refs_and_publishes_only_the_frozen_contribution() {
    let (path, mut session) = project();
    let host = signed_in("fixture");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let call = |session: &mut Session, command, params| command::execute(session, &host, command, &params).unwrap();
    let created = call(&mut session, "work_item.create", json!({"kind":"ticket","title":"Bracket"})).unwrap();
    let item = created["item"]["id"].as_str().unwrap();
    let target_ref = format!("refs/heads/task/{item}");
    let target = git.resolve(&target_ref).unwrap();
    let main = git.resolve("HEAD").unwrap();
    git.text(&["checkout", "-qb", "contributor", &target]).unwrap();
    std::fs::write(path.join("record.txt"), b"contribution\n").unwrap();
    git.text(&["add", "--", "record.txt"]).unwrap();
    git.text(&["commit", "-qm", "contribute"]).unwrap();
    let source = git.resolve("HEAD").unwrap();
    git.text(&["checkout", "-q", "main"]).unwrap();
    let review = call(&mut session, "work_item.integrate", json!({
        "source":"contributor","target":target_ref,"item":item
    })).unwrap();
    let candidate = review["commit"].as_str().unwrap();
    assert_eq!(
        committed_actor(&git, candidate),
        Some(human_actor("fixture"))
    );
    let candidate_ref = format!("refs/intcad/candidates/{}", review["review"].as_str().unwrap());
    assert_eq!(review["expectedTarget"], target);
    let request = json!({"item":item,"review":review["review"],"expectedTarget":review["expectedTarget"]});
    let publish = |session: &mut Session, request| call(session, "work_item.integrate_publish", request);

    let mut wrong = request.clone();
    wrong["expectedTarget"] = json!(source);
    let error = publish(&mut session, wrong).unwrap_err();
    assert!(error.to_string().contains("expected target"), "{error}");
    let mut wrong_item = request.clone();
    wrong_item["item"] = json!("aa9994ea-90ae-44e2-ba69-2189ecab382d");
    assert!(publish(&mut session, wrong_item).is_err());
    git.text(&["update-ref", &target_ref, &source, &target]).unwrap();
    let error = publish(&mut session, request.clone()).unwrap_err();
    assert!(error.to_string().contains("moved"), "{error}");
    assert_eq!(git.resolve(&target_ref).unwrap(), source);
    assert_eq!(git.resolve(&candidate_ref).unwrap(), candidate);
    git.text(&["update-ref", &target_ref, &target, &source]).unwrap();

    let source_ref = "refs/heads/contributor";
    git.text(&["update-ref", source_ref, &target, &source]).unwrap();
    let error = publish(&mut session, request.clone()).unwrap_err();
    assert!(error.to_string().contains("moved"), "{error}");
    assert_eq!(git.resolve(&target_ref).unwrap(), target);
    git.text(&["update-ref", source_ref, &source, &target]).unwrap();
    git.text(&["update-ref", &candidate_ref, &source, candidate]).unwrap();
    assert!(publish(&mut session, request.clone()).is_err());
    assert_eq!(git.resolve(&target_ref).unwrap(), target);
    git.text(&["update-ref", &candidate_ref, candidate, &source]).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for configured in [true, false] {
            let hooks = if configured { git.private("test-hooks").unwrap() } else { git.git_dir().join("hooks") };
            std::fs::create_dir_all(&hooks).unwrap();
            let hook = hooks.join("reference-transaction");
            std::fs::write(&hook, b"#!/bin/sh\nprintf ran > ran-publication-hook\n").unwrap();
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
            if configured { git.text(&["config", "core.hooksPath", hooks.to_str().unwrap()]).unwrap(); }
            let result = publish(&mut session, request.clone());
            assert!(!path.join("ran-publication-hook").exists(), "publication ran a Git hook");
            let error = result.unwrap_err();
            assert!(error.to_string().contains("hook"), "{error}");
            assert_eq!(git.resolve(&target_ref).unwrap(), target);
            if configured { git.text(&["config", "--unset", "core.hooksPath"]).unwrap(); }
            std::fs::remove_file(hook).unwrap();
        }
    }

    let other_checkout = git.private("test-checkouts").unwrap().join("owner");
    git.text(&["worktree", "add", "-q", other_checkout.to_str().unwrap(), &format!("task/{item}")]).unwrap();
    let error = publish(&mut session, request.clone()).unwrap_err();
    assert!(error.to_string().contains("another worktree"), "{error}");
    assert_eq!(git.resolve(&target_ref).unwrap(), target);
    let conflicting_tree = git.tree_from(Some(&main), &[
        (intcad_project::work_items::Item::path(item), Some(b"conflicting task record\n".to_vec())),
    ]).unwrap();
    let conflicting_base = git.commit_object(&conflicting_tree, &[main.clone()], "conflicting base\n").unwrap();
    let rebase = Command::new("git").current_dir(&other_checkout)
        .args(["rebase", "--onto", &conflicting_base, &main])
        .env("GIT_EDITOR", "false").output().unwrap();
    assert!(!rebase.status.success(), "the rebase must stop on a real conflict");
    let admin = Command::new("git").current_dir(&other_checkout)
        .args(["rev-parse", "--absolute-git-dir"]).output().unwrap();
    let admin = PathBuf::from(String::from_utf8(admin.stdout).unwrap().trim());
    assert!(admin.join("rebase-merge/head-name").is_file() || admin.join("rebase-apply/head-name").is_file());
    let error = publish(&mut session, request.clone()).unwrap_err();
    assert!(error.to_string().contains("in-progress"), "{error}");
    assert_eq!(git.resolve(&target_ref).unwrap(), target);
    assert!(Command::new("git").current_dir(&other_checkout).args(["rebase", "--abort"]).output().unwrap().status.success());
    if git.version() >= intcad_project::work_items::git::Version(2, 38, 0) {
        let in_linked_checkout = |args: &[&str]| Command::new("git").current_dir(&other_checkout).args(args)
            .env("GIT_EDITOR", "false").output().unwrap();
        assert!(in_linked_checkout(&["checkout", "-q", "contributor"]).status.success());
        let rebase = in_linked_checkout(&["rebase", "--update-refs", "--onto", &conflicting_base, &main]);
        assert!(!rebase.status.success());
        let pending_refs = std::fs::read_to_string(admin.join("rebase-merge/update-refs")).unwrap();
        assert!(pending_refs.lines().any(|entry| entry == target_ref));
        let error = publish(&mut session, request.clone()).unwrap_err();
        assert!(error.to_string().contains("in-progress"), "{error}");
        assert_eq!(git.resolve(&target_ref).unwrap(), target);
        assert!(in_linked_checkout(&["rebase", "--abort"]).status.success());
    }
    git.worktree_remove(&other_checkout).unwrap();

    let published = publish(&mut session, request).unwrap();
    assert_eq!(published["commit"], candidate);
    assert_eq!(published["recorded"], true);
    assert_eq!(git.resolve(&target_ref).unwrap(), candidate);
    assert_eq!(git.parents(candidate).unwrap(), [target, source.clone()]);
    assert_eq!(git.commit_tree(candidate).unwrap(), review["candidate"].as_str().unwrap());
    assert_eq!(git.resolve(source_ref).unwrap(), source);
    assert_eq!(git.resolve("HEAD").unwrap(), main);
    assert!(!path.join("record.txt").exists());
    assert_eq!(git.text(&["diff-tree", "--no-commit-id", "-r", "--name-only", published["previous"].as_str().unwrap(), candidate]).unwrap(), "record.txt");

    // A task owned by this checkout uses the journaled index/worktree publication path.
    git.text(&["checkout", "-qb", "contributor-2", candidate]).unwrap();
    std::fs::write(path.join("next.txt"), b"second contribution\n").unwrap();
    git.text(&["add", "--", "next.txt"]).unwrap();
    git.text(&["commit", "-qm", "second contribution"]).unwrap();
    git.text(&["checkout", "-q", &format!("task/{item}")]).unwrap();
    assert!(!path.join("next.txt").exists());
    let next = call(&mut session, "work_item.integrate", json!({
        "source":"contributor-2", "target":target_ref, "item":item
    })).unwrap();
    let next_request = json!({"item":item,"review":next["review"],"expectedTarget":next["expectedTarget"]});
    let journal = git.private("journal").unwrap().join("pending-test.json");
    std::fs::write(&journal, b"{}").unwrap();
    let error = publish(&mut session, next_request.clone()).unwrap_err();
    assert!(error.to_string().contains("unfinished action"), "{error}");
    assert_eq!(git.resolve("HEAD").unwrap(), candidate);
    assert!(!path.join("next.txt").exists());
    std::fs::remove_file(journal).unwrap();
    let next_published = publish(&mut session, next_request).unwrap();
    assert_eq!(next_published["commit"], next["commit"]);
    assert_eq!(git.resolve("HEAD").unwrap(), next["commit"].as_str().unwrap());
    assert_eq!(git.text(&["write-tree"]).unwrap(), next["candidate"].as_str().unwrap());
    assert_eq!(std::fs::read(path.join("next.txt")).unwrap(), b"second contribution\n");
    assert_eq!(git.text(&["status", "--porcelain=v1"]).unwrap(), "");
}

#[test]
fn an_agent_integrates_publishes_and_guards_work_records_through_commands() {
    let (path, mut session) = project();
    let agent = agent_host("alice", "claude");
    let human = signed_in("alice");
    let call = |session: &mut Session, host: &Host, command: &str, params| {
        command::execute(session, host, command, &params).unwrap()
    };
    let created = call(
        &mut session,
        &agent,
        "work_item.create",
        json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap();
    let item = created["item"]["id"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let task = format!("refs/heads/task/{item}");
    let base = git.resolve(&task).unwrap();
    let work = format!(
        "refs/heads/work/{item}/{}",
        intcad_project::work_items::format::new_id()
    );
    let tree = git
        .tree_from(
            Some(&base),
            &[("notes.txt".into(), Some(b"contribution\n".to_vec()))],
        )
        .unwrap();
    let source = git
        .commit_object(&tree, &[base.clone()], "contribution\n")
        .unwrap();
    git.text(&["update-ref", &work, &source]).unwrap();
    let review = call(
        &mut session,
        &agent,
        "work_item.integrate",
        json!({"source": work, "target": task, "item": item}),
    )
    .unwrap();
    let published = call(
        &mut session,
        &agent,
        "work_item.integrate_publish",
        json!({
            "item": item, "review": review["review"],
            "expectedTarget": review["expectedTarget"]
        }),
    )
    .unwrap();
    assert_eq!(published["commit"], review["commit"]);
    assert_eq!(git.resolve(&task).unwrap(), review["commit"]);
    assert_eq!(
        committed_actor(&git, review["commit"].as_str().unwrap()),
        Some(agent_actor("alice", "claude"))
    );

    // A contribution cannot rewrite or add a Work Items record the owning branch does not hold.
    let current_tip = git.resolve(&task).unwrap();
    let mut forged_item = intcad_project::work_items::format::parse_item(
        &git.blob(
            &current_tip,
            &intcad_project::work_items::Item::path(&item),
        )
        .unwrap()
        .unwrap(),
    )
    .unwrap();
    forged_item.title = "Forged".into();
    let forged_bytes = intcad_project::work_items::format::item_bytes(&forged_item).unwrap();
    for (label, changes) in [
        (
            "rewrite the ticket",
            vec![(
                intcad_project::work_items::Item::path(&item),
                Some(forged_bytes),
            )],
        ),
        (
            "add another record",
            vec![(
                intcad_project::work_items::Item::path("forged-record"),
                Some(b"{\"v\":1,\"id\":\"forged-record\",\"kind\":\"ticket\",\"title\":\"Forged\"}\n".to_vec()),
            )],
        ),
    ] {
        let current = git.resolve(&task).unwrap();
        let forged_work = format!(
            "refs/heads/work/{item}/{}",
            intcad_project::work_items::format::new_id()
        );
        let forged_tree = git.tree_from(Some(&current), &changes).unwrap();
        let forged = git
            .commit_object(&forged_tree, &[current], "forged contribution\n")
            .unwrap();
        git.text(&["update-ref", &forged_work, &forged]).unwrap();
        let before = git.resolve(&task).unwrap();
        let refused = command::execute(
            &mut session,
            &agent,
            "work_item.integrate",
            &json!({"source": forged_work, "target": task, "item": item}),
        )
        .unwrap()
        .unwrap_err();
        let text = refused.to_string();
        assert!(
            text.contains("automatic integration cannot"),
            "{label}: {text}"
        );
        assert_eq!(git.resolve(&task).unwrap(), before, "{label}: nothing landed");
    }

    // An agent cannot resolve a Work Items record through a conflict choice.
    let current = git.resolve(&task).unwrap();
    let mut edited = intcad_project::work_items::Item::new(item.clone(), "ticket", "Source side".into());
    edited.key = Some("T01".into());
    let source_bytes = intcad_project::work_items::format::item_bytes(&edited).unwrap();
    let conflict_work = format!(
        "refs/heads/work/{item}/{}",
        intcad_project::work_items::format::new_id()
    );
    let conflict_tree = git
        .tree_from(
            Some(&current),
            &[(intcad_project::work_items::Item::path(&item), Some(source_bytes))],
        )
        .unwrap();
    let conflict_source = git
        .commit_object(&conflict_tree, &[current.clone()], "source side\n")
        .unwrap();
    git.text(&["update-ref", &conflict_work, &conflict_source]).unwrap();
    let mut target_item = call(
        &mut session,
        &human,
        "work_item.inspect",
        json!({"id": item}),
    )
    .unwrap()["item"]
        .clone();
    target_item["title"] = json!("Target side");
    let target_bytes = serde_json::to_vec_pretty(&target_item).unwrap();
    let target_tree = git
        .tree_from(
            Some(&current),
            &[(
                intcad_project::work_items::Item::path(&item),
                Some(target_bytes),
            )],
        )
        .unwrap();
    let target_side = git
        .commit_object(&target_tree, &[current.clone()], "target side\n")
        .unwrap();
    git
        .text(&["update-ref", &task, &target_side, &current])
        .unwrap();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.integrate",
        &json!({
            "source": conflict_work, "target": task, "item": item,
            "resolutions": [{
                "path": intcad_project::work_items::Item::path(&item),
                "choice": "incoming"
            }]
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("an agent cannot resolve Work Items records in an integration"),
        "{refused}"
    );
    assert_eq!(git.resolve(&task).unwrap(), target_side, "nothing landed");
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn an_agent_integrates_a_child_ticket_into_its_parent_goal_through_commands() {
    let (path, mut session) = project();
    let agent = agent_host("alice", "claude");
    let goal = command::execute(
        &mut session,
        &agent,
        "work_item.create",
        &json!({"kind": "goal", "title": "Ship the bracket"}),
    )
    .unwrap()
    .unwrap();
    let goal_id = goal["item"]["id"].as_str().unwrap().to_string();
    let ticket = command::execute(
        &mut session,
        &agent,
        "work_item.create",
        &json!({
            "kind": "ticket", "title": "Bracket work",
            "links": [{"rel": "parent", "id": goal_id}]
        }),
    )
    .unwrap()
    .unwrap();
    let ticket_id = ticket["item"]["id"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let ticket_task = format!("refs/heads/task/{ticket_id}");
    let goal_task = format!("refs/heads/task/{goal_id}");
    let ticket_tip = git.resolve(&ticket_task).unwrap();
    let ticket_tree = git
        .tree_from(
            Some(&ticket_tip),
            &[("notes.txt".into(), Some(b"ticket work\n".to_vec()))],
        )
        .unwrap();
    let ticket_work = git
        .commit_object(&ticket_tree, &[ticket_tip.clone()], "ticket work\n")
        .unwrap();
    git
        .text(&["update-ref", &ticket_task, &ticket_work, &ticket_tip])
        .unwrap();

    let review = command::execute(
        &mut session,
        &agent,
        "work_item.integrate",
        &json!({"source": ticket_task, "target": goal_task, "item": goal_id}),
    )
    .unwrap()
    .unwrap();
    let published = command::execute(
        &mut session,
        &agent,
        "work_item.integrate_publish",
        &json!({
            "item": goal_id, "review": review["review"],
            "expectedTarget": review["expectedTarget"]
        }),
    )
    .unwrap()
    .unwrap();
    assert_eq!(published["commit"], review["commit"]);
    let goal_tip = git.resolve(&goal_task).unwrap();
    assert_eq!(goal_tip, review["commit"]);
    assert!(
        git.blob(&goal_tip, &intcad_project::work_items::Item::path(&ticket_id))
            .unwrap()
            .is_some(),
        "the child ticket record is integrated into the goal branch"
    );
    assert_eq!(
        git.blob(&goal_tip, "notes.txt").unwrap().unwrap(),
        b"ticket work\n"
    );

    // Only a child ticket's task may integrate into its parent goal.
    let sibling = format!(
        "refs/heads/sibling/{}",
        intcad_project::work_items::format::new_id()
    );
    let sibling_base = git.resolve("refs/heads/main").unwrap();
    let sibling_tree = git
        .tree_from(Some(&sibling_base), &[("other.txt".into(), Some(b"other\n".to_vec()))])
        .unwrap();
    let sibling_tip = git
        .commit_object(&sibling_tree, &[sibling_base], "sibling\n")
        .unwrap();
    git.text(&["update-ref", &sibling, &sibling_tip]).unwrap();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.integrate",
        &json!({"source": sibling, "target": goal_task, "item": goal_id}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("an agent integrates only its item's contribution into its own task, or a child ticket into its parent goal"),
        "{refused}"
    );
    assert_eq!(git.resolve(&goal_task).unwrap(), goal_tip);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn an_agent_cannot_publish_a_review_a_person_froze() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let created = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap();
    let item = created["item"]["id"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let task = format!("refs/heads/task/{item}");
    let base = git.resolve(&task).unwrap();
    let work = format!(
        "refs/heads/work/{item}/{}",
        intcad_project::work_items::format::new_id()
    );
    let tree = git
        .tree_from(Some(&base), &[("notes.txt".into(), Some(b"person\n".to_vec()))])
        .unwrap();
    let source = git
        .commit_object(&tree, &[base.clone()], "person contribution\n")
        .unwrap();
    git.text(&["update-ref", &work, &source]).unwrap();
    let review = command::execute(
        &mut session,
        &human,
        "work_item.integrate",
        &json!({"source": work, "target": task, "item": item}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        committed_actor(&git, review["commit"].as_str().unwrap()),
        Some(human_actor("alice")),
        "the frozen review belongs to the person"
    );
    let before = git.resolve(&task).unwrap();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.integrate_publish",
        &json!({
            "item": item, "review": review["review"],
            "expectedTarget": review["expectedTarget"]
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("an agent can only publish a review it froze"),
        "{refused}"
    );
    assert_eq!(git.resolve(&task).unwrap(), before, "nothing landed");
    let published = command::execute(
        &mut session,
        &human,
        "work_item.integrate_publish",
        &json!({
            "item": item, "review": review["review"],
            "expectedTarget": review["expectedTarget"]
        }),
    )
    .unwrap()
    .unwrap();
    assert_eq!(published["commit"], review["commit"]);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn integration_command_resumes_only_the_named_checkpoint() {
    let (path, mut session) = project();
    let host = signed_in("fixture");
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
}

#[test]
#[ignore = "run in a fresh process by integration_command_resumes_only_the_named_checkpoint"]
fn resume_checkpoint_in_child() {
    let path = PathBuf::from(std::env::var_os("INTCAD_TEST_RESUME_ROOT").unwrap());
    let mut session = Session::default();
    session.path = Some(path.join("Bracket.sc").to_string_lossy().into_owned());
    let host = signed_in("fixture");
    let request = match std::env::var("INTCAD_TEST_RESUME_ID") {
        Ok(id) => json!({"integrationId":id, "resolutions":[{"path":"first.txt","choice":"incoming"}]}),
        Err(_) => json!({"source":"incoming", "target":"main"}),
    };
    let reply = command::execute(&mut session, &host, "work_item.integrate", &request).unwrap().unwrap();
    println!("RESUMED: {reply}");
}

#[test]
fn initialization_command_requires_the_confirmation_from_its_preview() {
    let (_project, mut session) = project();
    let host = signed_in("fixture");
    let refused = command::execute(&mut session, &host, "work_item.init", &json!({})).unwrap();
    assert!(refused.is_err());

    let preview = command::execute(&mut session, &host, "work_item.init_preview", &json!({})).unwrap().unwrap();
    let confirmation = preview["confirmation"].as_str().unwrap();
    let result = command::execute(
        &mut session, &host, "work_item.init", &json!({"confirmation": confirmation}),
    ).unwrap().unwrap();
    assert!(result["commit"].is_string());
}

#[test]
fn work_items_stay_behind_the_part_tickets_switch() {
    let (_path, mut session) = project();
    let host = Host::default();
    let refused = command::execute(&mut session, &host, "work_item.list", &json!({})).unwrap().unwrap_err();
    assert!(refused.to_string().contains("switched off"), "{refused}");
}

#[test]
fn the_actor_comes_from_the_host_not_the_parameters() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let created = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap();
    let id = created["item"]["id"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let message = git
        .text(&["log", "-1", "--format=%B", created["commit"].as_str().unwrap()])
        .unwrap();
    assert!(message.contains("Work-Items-Actor: alice"), "{message}");
    assert!(!message.contains("Work-Items-Agent:"), "{message}");

    let comment = command::execute(
        &mut session,
        &human,
        "work_item.comment",
        &json!({"id": id, "actor": "mallory", "text": "Clears the screw."}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(comment["actor"], "alice");
    let check = command::execute(
        &mut session,
        &human,
        "work_item.check",
        &json!({"item": id, "actor": "mallory", "paths": ["Bracket.sc"], "result": "pass"}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(check["actor"], "alice");

    let inspected = command::execute(
        &mut session,
        &signed_out(),
        "work_item.inspect",
        &json!({"id": id}),
    )
    .unwrap()
    .unwrap();
    let events = inspected["events"].as_array().unwrap();
    let comment = events.iter().find(|event| event["type"] == "comment").unwrap();
    assert_eq!(comment["actor"], "alice");
    let report = events.iter().find(|event| event["type"] == "check_report").unwrap();
    assert_eq!(report["actor"], "alice");

    let agent = agent_host("alice", "claude");
    let note = command::execute(
        &mut session,
        &agent,
        "work_item.comment",
        &json!({"id": id, "actor": "mallory", "text": "Agent note."}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(note["actor"], "agent claude for alice");
    let inspected = command::execute(
        &mut session,
        &signed_out(),
        "work_item.inspect",
        &json!({"id": id}),
    )
    .unwrap()
    .unwrap();
    let events = inspected["events"].as_array().unwrap();
    let note_event = events
        .iter()
        .find(|event| event["text"] == "Agent note.")
        .unwrap();
    assert_eq!(note_event["actor"], "agent claude for alice");

    let refused = command::execute(
        &mut session,
        &signed_out(),
        "work_item.create",
        &json!({"kind": "ticket", "title": "Unsigned"}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("sign in to record Work Items"),
        "{refused}"
    );
    let listed = command::execute(&mut session, &signed_out(), "work_item.list", &json!({}))
        .unwrap()
        .unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn create_rejects_a_raw_extra() {
    let (path, mut session) = project();
    let refused = command::execute(
        &mut session,
        &signed_in("alice"),
        "work_item.create",
        &json!({"kind": "requirement", "title": "Light", "extra": {"state": "pending"}}),
    )
    .unwrap()
    .unwrap_err();
    assert!(refused.to_string().contains("`extra`"), "{refused}");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    assert_eq!(
        git.text(&["for-each-ref", "refs/heads/task"]).unwrap().trim(),
        ""
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn an_agent_host_cannot_confirm_or_choose() {
    let (path, mut session) = project();
    let agent = agent_host("alice", "claude");
    let human = signed_in("alice");
    let requirement = command::execute(
        &mut session,
        &agent,
        "work_item.create",
        &json!({
            "kind": "requirement", "title": "Keep it light",
            "requirement": {"constraint": {"volume_limit": {"path": "Bracket.sc", "max_mm3": 24000.0}}}
        }),
    )
    .unwrap()
    .unwrap();
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let requirement_tip = requirement["commit"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.confirm_requirement",
        &json!({"id": requirement_id, "seen": requirement_tip}),
    )
    .unwrap()
    .unwrap_err();
    assert!(refused.to_string().contains("only a person can do this"), "{refused}");
    assert_eq!(
        git.resolve(&format!("refs/heads/task/{requirement_id}"))
            .unwrap(),
        requirement_tip
    );

    let decision = command::execute(
        &mut session,
        &agent,
        "work_item.open_decision",
        &json!({
            "title": "Ship anyway", "description": "Accept the bracket as it is",
            "resolves": [requirement_id],
            "alternatives": [{"id": "a1", "title": "Ship", "note": "the bracket is stiff enough"}]
        }),
    )
    .unwrap()
    .unwrap();
    let decision_id = decision["item"]["id"].as_str().unwrap().to_string();
    let decision_tip = decision["commit"].as_str().unwrap().to_string();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.choose_decision",
        &json!({
            "id": decision_id, "seen": decision_tip, "alternative": "a1",
            "reason": "fits"
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(refused.to_string().contains("only a person"), "{refused}");
    assert_eq!(
        git.resolve(&format!("refs/heads/task/{decision_id}")).unwrap(),
        decision_tip
    );

    let open = command::execute(
        &mut session,
        &signed_out(),
        "work_item.open_decisions",
        &json!({"ids": [requirement_id]}),
    )
    .unwrap()
    .unwrap();
    let decisions = open["decisions"].as_array().unwrap();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0]["id"], decision_id);

    let confirmed = command::execute(
        &mut session,
        &human,
        "work_item.confirm_requirement",
        &json!({"id": requirement_id, "seen": requirement_tip}),
    )
    .unwrap()
    .unwrap();
    assert!(confirmed["requirement"]["commit"].is_string());
    let chosen = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": decision_id, "seen": decision_tip, "alternative": "a1",
            "reason": "the bracket fits"
        }),
    )
    .unwrap()
    .unwrap();
    assert!(chosen["commit"].is_string());
    let open = command::execute(
        &mut session,
        &signed_out(),
        "work_item.open_decisions",
        &json!({"ids": [requirement_id]}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(open["decisions"].as_array().unwrap().len(), 0);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn gate_is_a_read() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let goal = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "goal", "title": "Ship the bracket"}),
    )
    .unwrap()
    .unwrap();
    let goal_id = goal["item"]["id"].as_str().unwrap().to_string();
    let goal_tip = goal["commit"].as_str().unwrap().to_string();
    let requirement = command::execute(
        &mut session,
        &agent_host("alice", "claude"),
        "work_item.create",
        &json!({
            "kind": "requirement", "title": "Outer envelope",
            "requirement": {"constraint": {"envelope": {"path": "Bracket.sc", "max_mm": [20.0, 30.0, 40.0]}}}
        }),
    )
    .unwrap()
    .unwrap();
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let requirement_tip = requirement["commit"].as_str().unwrap().to_string();
    command::execute(
        &mut session,
        &human,
        "work_item.confirm_requirement",
        &json!({"id": requirement_id, "seen": requirement_tip}),
    )
    .unwrap()
    .unwrap();
    command::execute(
        &mut session,
        &human,
        "work_item.link_requirement",
        &json!({"goal": goal_id, "requirement": requirement_id, "seen": goal_tip}),
    )
    .unwrap()
    .unwrap();

    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let tip = git.resolve(&format!("refs/heads/task/{goal_id}")).unwrap();
    let refs = git
        .text(&["for-each-ref", "--format=%(refname) %(objectname)"])
        .unwrap();
    let unsigned = signed_out();
    let report = command::execute(
        &mut session,
        &unsigned,
        "work_item.gate",
        &json!({"goal": goal_id}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(report["candidate"], tip);
    assert!(report["satisfied"].is_boolean());
    let requirements = report["requirements"].as_array().unwrap();
    assert_eq!(requirements.len(), 1);
    assert_eq!(requirements[0]["id"], requirement_id);
    assert!(requirements[0]["verdict"].is_string());
    assert!(report["unintegratedTickets"].is_array());
    assert!(report["openDecisions"].is_array());
    assert!(report["unreadableItems"].is_array());
    assert!(report["reasons"].is_array());

    let by_candidate = command::execute(
        &mut session,
        &unsigned,
        "work_item.gate",
        &json!({"goal": goal_id, "candidate": tip}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(by_candidate["candidate"], tip);
    let both = command::execute(
        &mut session,
        &unsigned,
        "work_item.gate",
        &json!({"goal": goal_id, "candidate": tip, "review": "review"}),
    )
    .unwrap()
    .unwrap_err();
    assert!(both.to_string().contains("not both"), "{both}");
    assert_eq!(
        git.text(&["for-each-ref", "--format=%(refname) %(objectname)"])
            .unwrap(),
        refs
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_waiver_round_trip() {
    use intcad_project::work_items::panel::{ClosureEvidenceStatus, read_closure_evidence};

    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };

    // A measurable baseline design, committed before any Work Item branch exists.
    let mut design = Session::default();
    design
        .execute(
            "solid.box",
            &json!({"length": 10, "width": 20, "height": 30}),
        )
        .unwrap();
    std::fs::write(
        path.join("Bracket.sc"),
        solidcraft_io::write_design(&design.doc),
    )
    .unwrap();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    git.text(&["add", "--", "Bracket.sc"]).unwrap();
    git.text(&["commit", "-qm", "measurable baseline"]).unwrap();

    let goal = call(
        &mut session,
        &agent,
        "work_item.create",
        json!({"kind": "goal", "title": "Ship the bracket"}),
    );
    let goal_id = goal["item"]["id"].as_str().unwrap().to_string();
    let goal_tip = goal["commit"].as_str().unwrap().to_string();
    let requirement = call(
        &mut session,
        &agent,
        "work_item.create",
        json!({
            "kind": "requirement", "title": "Small envelope",
            "requirement": {"constraint": {"envelope": {"path": "Bracket.sc", "max_mm": [5.0, 5.0, 5.0]}}}
        }),
    );
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let requirement_tip = requirement["commit"].as_str().unwrap().to_string();
    call(
        &mut session,
        &human,
        "work_item.confirm_requirement",
        json!({"id": requirement_id, "seen": requirement_tip}),
    );
    call(
        &mut session,
        &human,
        "work_item.link_requirement",
        json!({"goal": goal_id, "requirement": requirement_id, "seen": goal_tip}),
    );

    let before = call(
        &mut session,
        &signed_out(),
        "work_item.gate",
        json!({"goal": goal_id}),
    );
    assert!(!before["satisfied"].as_bool().unwrap(), "{before}");
    assert_eq!(before["current"], true, "{before}");
    assert_eq!(before["requirements"][0]["id"], requirement_id, "{before}");
    assert_eq!(before["requirements"][0]["verdict"], "miss", "{before}");
    assert!(
        before["blockers"].as_array().unwrap().iter().any(|reason| {
            reason.as_str().unwrap().contains("misses its limit")
        }),
        "{before}"
    );
    assert_eq!(before["notes"], json!([]), "{before}");

    let review = call(
        &mut session,
        &human,
        "work_item.integrate",
        json!({
            "source": format!("refs/heads/task/{goal_id}"),
            "target": "main",
            "item": goal_id
        }),
    );
    let review_id = review["review"].as_str().unwrap().to_string();
    let decision = call(
        &mut session,
        &agent,
        "work_item.open_decision",
        json!({
            "title": "Accept the envelope miss",
            "description": "The bracket outline is fixed by the enclosure",
            "resolves": [goal_id, requirement_id],
            "alternatives": [{
                "id": "a1", "title": "Ship anyway", "review": review_id,
                "note": "the enclosure is oversized"
            }]
        }),
    );
    let decision_id = decision["item"]["id"].as_str().unwrap().to_string();
    let decision_tip = decision["commit"].as_str().unwrap().to_string();
    call(
        &mut session,
        &human,
        "work_item.choose_decision",
        json!({
            "id": decision_id, "seen": decision_tip, "alternative": "a1",
            "reason": "the enclosure allows it",
            "waive": {"candidate_tree": review["candidate"], "requirements": [requirement_id]}
        }),
    );

    let closed = call(
        &mut session,
        &agent,
        "work_item.close_goal",
        json!({"goal": goal_id, "review": review_id}),
    );
    assert_eq!(closed["report"]["satisfied"], true, "{closed}");
    assert_eq!(closed["report"]["current"], true, "{closed}");
    assert_eq!(
        closed["report"]["requirements"][0]["verdict"], "waived", "{closed}"
    );
    assert_eq!(
        closed["report"]["requirements"][0]["decision"], decision_id, "{closed}"
    );
    assert_eq!(closed["report"]["blockers"], json!([]), "{closed}");

    let actor = intcad_project::work_items::Actor::agent("alice", "claude").unwrap();
    let live: intcad_project::work_items::action::WriteAdmission = std::sync::Arc::new(|| true);
    let delivered = intcad_project::work_items::action::with_write_admission(&live, || {
        intcad_project::work_items::deliver_goal_checked(
            &path,
            &actor,
            &goal_id,
            &review_id,
            review["expectedTarget"].as_str().unwrap(),
        )
    })
    .unwrap();
    let receipt =
        format::parse_event(&git.blob(&delivered.commit, &delivered.receipt).unwrap().unwrap())
            .unwrap();
    assert_eq!(receipt.extra["decision"], "evidence");

    // The historical closure still verifies after the target moves; the current
    // gate report is stale and cannot authorize another delivery.
    git.text(&["commit", "--allow-empty", "-qm", "move the delivery target"])
        .unwrap();
    let stale = call(
        &mut session,
        &signed_out(),
        "work_item.gate",
        json!({"goal": goal_id, "review": review_id}),
    );
    assert_eq!(stale["current"], false, "{stale}");
    assert_eq!(stale["satisfied"], false, "{stale}");
    assert_eq!(stale["requirements"][0]["verdict"], "waived", "{stale}");
    let records =
        read_closure_evidence(&path, &goal_id, closed["commit"].as_str().unwrap()).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].status,
        ClosureEvidenceStatus::Verified,
        "{records:?}"
    );
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.deliver_goal",
        &json!({
            "goal": goal_id, "review": review_id,
            "expectedTarget": review["expectedTarget"]
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("acceptance review"),
        "{refused}"
    );

    // A person may close a goal with no requirement; that is a note, not a blocker.
    let no_requirement = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "goal", "title": "Ship an unconstrained goal"}),
    );
    let no_requirement_id = no_requirement["item"]["id"].as_str().unwrap().to_string();
    let no_requirement_review = call(
        &mut session,
        &human,
        "work_item.integrate",
        json!({
            "source": format!("refs/heads/task/{no_requirement_id}"),
            "target": "main",
            "item": no_requirement_id
        }),
    );
    let closed_empty = call(
        &mut session,
        &human,
        "work_item.close_goal",
        json!({"goal": no_requirement_id, "review": no_requirement_review["review"]}),
    );
    assert_eq!(closed_empty["report"]["current"], true, "{closed_empty}");
    assert_eq!(closed_empty["report"]["satisfied"], true, "{closed_empty}");
    assert_eq!(closed_empty["report"]["blockers"], json!([]), "{closed_empty}");
    assert_eq!(
        closed_empty["report"]["notes"],
        json!(["the goal has no confirmed requirement"]),
        "{closed_empty}"
    );
    let store = intcad_project::work_items::WorkItems::open(&path).unwrap();
    let events = store
        .events_at(
            &no_requirement_id,
            closed_empty["commit"].as_str().unwrap(),
        )
        .unwrap();
    let closure = events
        .iter()
        .find(|event| event.kind == "goal_closure")
        .unwrap();
    assert_eq!(closure.extra["gate"]["blockers"], json!([]));
    assert_eq!(
        closure.extra["gate"]["notes"],
        json!(["the goal has no confirmed requirement"])
    );
    let records = read_closure_evidence(
        &path,
        &no_requirement_id,
        closed_empty["commit"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].status,
        ClosureEvidenceStatus::Verified,
        "{records:?}"
    );
    assert!(records[0].blockers.is_empty(), "{records:?}");

    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_rejects_incomplete_measurement_inputs() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };

    let mut design = Session::default();
    design
        .execute(
            "solid.box",
            &json!({"length": 10, "width": 20, "height": 30}),
        )
        .unwrap();
    std::fs::write(
        path.join("Bracket.sc"),
        solidcraft_io::write_design(&design.doc),
    )
    .unwrap();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    git.text(&["add", "--", "Bracket.sc"]).unwrap();
    git.text(&["commit", "-qm", "measurable baseline"]).unwrap();
    let base = git.resolve("HEAD").unwrap();

    let goal = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "goal", "title": "Measure a local candidate"}),
    );
    let goal_id = goal["item"]["id"].as_str().unwrap().to_string();
    let goal_tip = goal["commit"].as_str().unwrap().to_string();
    let requirement = call(
        &mut session,
        &agent,
        "work_item.create",
        json!({
            "kind": "requirement", "title": "Volume limit",
            "requirement": {"constraint": {"volume_limit": {"path": "Bracket.sc", "max_mm3": 1.0}}}
        }),
    );
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let requirement_tip = requirement["commit"].as_str().unwrap().to_string();
    call(
        &mut session,
        &human,
        "work_item.confirm_requirement",
        json!({"id": requirement_id, "seen": requirement_tip}),
    );
    call(
        &mut session,
        &human,
        "work_item.link_requirement",
        json!({"goal": goal_id, "requirement": requirement_id, "seen": goal_tip}),
    );

    // The candidate copies the goal definition but carries a permissive
    // requirement that is not the definition on the requirement's own branch.
    let goal_bytes = git
        .blob(&goal_tip, &intcad_project::work_items::Item::path(&goal_id))
        .unwrap()
        .unwrap();
    let requirement_tip = git
        .resolve(&format!("refs/heads/task/{requirement_id}"))
        .unwrap();
    let requirement_bytes = git
        .blob(
            &requirement_tip,
            &intcad_project::work_items::Item::path(&requirement_id),
        )
        .unwrap()
        .unwrap();
    let mut forged_requirement: serde_json::Value =
        serde_json::from_slice(&requirement_bytes).unwrap();
    forged_requirement["volume_limit"]["max_mm3"] = json!(999_999.0);
    let forged_tree = git
        .tree_from(
            Some(&base),
            &[
                (
                    intcad_project::work_items::Item::path(&goal_id),
                    Some(goal_bytes),
                ),
                (
                    intcad_project::work_items::Item::path(&requirement_id),
                    Some(serde_json::to_vec(&forged_requirement).unwrap()),
                ),
            ],
        )
        .unwrap();
    let forged = git
        .commit_object(&forged_tree, &[base.clone()], "forged local inputs\n")
        .unwrap();
    let checks_before = git.text(&["for-each-ref", "refs/intcad/checks"]).unwrap();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.measure_volume",
        &json!({
            "item": goal_id, "candidate": forged, "requirement": requirement_id
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("incomplete local measurement input"),
        "{refused}"
    );
    assert_eq!(
        git.text(&["for-each-ref", "refs/intcad/checks"]).unwrap(),
        checks_before,
        "no partial evidence is recorded"
    );

    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_refuses_duplicate_top_level_members() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    for (label, duplicate) in [
        ("kind", "{\"kind\":\"goal\","),
        ("links", "{\"links\":[],\"links\":[],"),
    ] {
        let created = command::execute(
            &mut session,
            &human,
            "work_item.create",
            &json!({"kind": "ticket", "title": format!("Duplicate {label}")}),
        )
        .unwrap()
        .unwrap();
        let id = created["item"]["id"].as_str().unwrap().to_string();
        let tip = created["commit"].as_str().unwrap().to_string();
        let item_path = intcad_project::work_items::Item::path(&id);
        let original = git.blob(&tip, &item_path).unwrap().unwrap();
        let text = String::from_utf8(original).unwrap();
        let broken = format!("{duplicate}{}", &text[1..]);
        let tree = git
            .tree_from(Some(&tip), &[(item_path, Some(broken.into_bytes()))])
            .unwrap();
        let commit = git
            .commit_object(&tree, &[tip.clone()], "duplicate top-level member\n")
            .unwrap();
        git.text(&["update-ref", &format!("refs/heads/task/{id}"), &commit, &tip])
            .unwrap();
        let refused = command::execute(
            &mut session,
            &signed_out(),
            "work_item.inspect",
            &json!({"id": id}),
        )
        .unwrap()
        .unwrap_err();
        let text = refused.to_string();
        assert!(
            text.contains(&format!("`{label}`"))
                && (text.contains("duplicate field") || text.contains("more than once")),
            "{label}: {text}"
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_lists_malformed_decisions_like_the_gate() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let goal = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "goal", "title": "Find every open decision"}),
    )
    .unwrap()
    .unwrap();
    let goal_id = goal["item"]["id"].as_str().unwrap().to_string();
    let decision_id = "mismatched-decision";
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let base = git.resolve("refs/heads/main").unwrap();
    let bytes = serde_json::to_vec(&json!({
        "v": 1,
        "id": "another-decision",
        "kind": "decision",
        "title": "Mismatched identity",
        "links": [{"rel": "resolves", "id": goal_id}],
        "alternatives": [{"id": "a1", "title": "Keep it", "note": "one option"}]
    }))
    .unwrap();
    let tree = git
        .tree_from(
            Some(&base),
            &[(
                intcad_project::work_items::Item::path(decision_id),
                Some(bytes),
            )],
        )
        .unwrap();
    let commit = git
        .commit_object(&tree, &[base], "mismatched decision identity\n")
        .unwrap();
    git.text(&[
        "update-ref",
        &format!("refs/heads/task/{decision_id}"),
        &commit,
    ])
    .unwrap();

    let gate = command::execute(
        &mut session,
        &signed_out(),
        "work_item.gate",
        &json!({"goal": goal_id}),
    )
    .unwrap()
    .unwrap();
    assert!(
        gate["openDecisions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == decision_id),
        "{gate}"
    );
    let opened = command::execute(
        &mut session,
        &signed_out(),
        "work_item.open_decisions",
        &json!({"ids": [goal_id]}),
    )
    .unwrap()
    .unwrap();
    let decisions = opened["decisions"].as_array().unwrap();
    assert_eq!(decisions.len(), 1, "{opened}");
    assert_eq!(decisions[0]["id"], decision_id, "{opened}");
    assert!(
        decisions[0]["error"]
            .as_str()
            .unwrap()
            .contains("does not match"),
        "{opened}"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_preserves_event_actor_and_proposer() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let ticket = call(
        &mut session,
        &agent,
        "work_item.create",
        json!({"kind": "ticket", "title": "Attributed ticket"}),
    );
    let ticket_id = ticket["item"]["id"].as_str().unwrap().to_string();

    let first = call(
        &mut session,
        &agent,
        "work_item.comment",
        json!({"id": ticket_id, "text": "First note", "action": "same-comment"}),
    );
    assert_eq!(first["recorded"], true);
    assert_eq!(first["actor"], "agent claude for alice");
    let repeated = call(
        &mut session,
        &human,
        "work_item.comment",
        json!({"id": ticket_id, "text": "Second note", "action": "same-comment"}),
    );
    assert_eq!(repeated["recorded"], false);
    assert_eq!(
        repeated["actor"], "agent claude for alice",
        "a replay reports the original event's actor"
    );

    let first_check = call(
        &mut session,
        &agent,
        "work_item.check",
        json!({
            "item": ticket_id, "paths": ["Bracket.sc"], "result": "pass",
            "action": "same-check"
        }),
    );
    assert_eq!(first_check["recorded"], true);
    assert_eq!(first_check["actor"], "agent claude for alice");
    let repeated_check = call(
        &mut session,
        &human,
        "work_item.check",
        json!({
            "item": ticket_id, "paths": ["Bracket.sc"], "result": "pass",
            "action": "same-check"
        }),
    );
    assert_eq!(repeated_check["recorded"], false);
    assert_eq!(
        repeated_check["actor"], "agent claude for alice",
        "a replayed check is not credited to its caller"
    );

    let requirement = call(
        &mut session,
        &agent,
        "work_item.create",
        json!({
            "kind": "requirement", "title": "Proposed by the agent",
            "requirement": {"constraint": {"volume_limit": {"path": "Bracket.sc", "max_mm3": 1.0}}}
        }),
    );
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let inspected = call(
        &mut session,
        &signed_out(),
        "work_item.inspect",
        json!({"id": requirement_id}),
    );
    assert_eq!(
        inspected["typed"]["proposedBy"], "agent claude for alice",
        "the proposal names the agent, not only the account"
    );

    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_protects_project_metadata_and_keeps_valid_tasks() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let goal = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "goal", "title": "Protect the project record"}),
    );
    let goal_id = goal["item"]["id"].as_str().unwrap().to_string();
    let goal_tip = goal["commit"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let task = format!("refs/heads/task/{goal_id}");

    // A contribution that changes protected project metadata and adds a
    // non-regular `.intcad` entry must not land through automatic integration.
    let scratch = path.parent().unwrap().join(format!(
        "intcad-wi-provenance-{}",
        intcad_project::work_items::format::new_id()
    ));
    git.worktree_add(&scratch, &goal_tip).unwrap();
    std::fs::write(
        scratch.join(".intcad/project.toml"),
        b"# forged project settings\n",
    )
    .unwrap();
    let head = git.resolve(&goal_tip).unwrap();
    let run_git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(&scratch)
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
    run_git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("160000,{head},.intcad/private-module"),
    ]);
    run_git(&["add", "--", ".intcad/project.toml"]);
    run_git(&["commit", "-qm", "protected metadata"]);
    let bad_commit = {
        let output = Command::new("git")
            .current_dir(&scratch)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    git.text(&["worktree", "remove", "--force", &scratch.to_string_lossy()])
        .unwrap();
    let bad_work = format!("refs/heads/work/{goal_id}/protected");
    git.text(&["update-ref", &bad_work, &bad_commit]).unwrap();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.integrate",
        &json!({"source": bad_work, "target": task, "item": goal_id}),
    )
    .unwrap()
    .unwrap_err();
    let text = refused.to_string();
    assert!(
        text.contains("project metadata") || text.contains("non-regular"),
        "{text}"
    );
    assert_eq!(git.resolve(&task).unwrap(), goal_tip, "nothing landed");

    // A normal contribution still integrates and publishes to the task.
    let valid_tree = git
        .tree_from(
            Some(&goal_tip),
            &[("notes.txt".into(), Some(b"valid contribution\n".to_vec()))],
        )
        .unwrap();
    let valid = git
        .commit_object(&valid_tree, &[goal_tip.clone()], "valid contribution\n")
        .unwrap();
    let valid_work = format!("refs/heads/work/{goal_id}/valid");
    git.text(&["update-ref", &valid_work, &valid]).unwrap();
    let review = call(
        &mut session,
        &agent,
        "work_item.integrate",
        json!({"source": valid_work, "target": task, "item": goal_id}),
    );
    let published = call(
        &mut session,
        &agent,
        "work_item.integrate_publish",
        json!({
            "item": goal_id, "review": review["review"],
            "expectedTarget": review["expectedTarget"]
        }),
    );
    assert_eq!(published["commit"], review["commit"]);
    assert_eq!(git.resolve(&task).unwrap(), review["commit"].as_str().unwrap());
    assert_eq!(
        git.blob(&git.resolve(&task).unwrap(), "notes.txt")
            .unwrap()
            .unwrap(),
        b"valid contribution\n"
    );

    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_waiver_requires_review_for_agent_proposals() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let requirement = call(
        &mut session,
        &human,
        "work_item.create",
        json!({
            "kind": "requirement", "title": "Keep it light",
            "requirement": {"constraint": {"volume_limit": {"path": "Bracket.sc", "max_mm3": 24000.0}}}
        }),
    );
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let ticket = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Raw candidate"}),
    );
    let ticket_tip = ticket["commit"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let candidate_tree = git.commit_tree(&ticket_tip).unwrap();

    // An agent may propose a raw candidate alternative for reading, but a
    // person cannot turn it into a waiver; the waiver needs the app's review.
    let agent_decision = call(
        &mut session,
        &agent,
        "work_item.open_decision",
        json!({
            "title": "Agent proposal",
            "resolves": [requirement_id],
            "alternatives": [{
                "id": "a1", "title": "Raw candidate", "candidate": ticket_tip,
                "note": "not a frozen review"
            }]
        }),
    );
    let agent_decision_id = agent_decision["item"]["id"].as_str().unwrap().to_string();
    let agent_decision_tip = agent_decision["commit"].as_str().unwrap().to_string();
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": agent_decision_id, "seen": agent_decision_tip,
            "alternative": "a1", "reason": "accept the raw candidate",
            "waive": {"candidate_tree": candidate_tree, "requirements": [requirement_id]}
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("reviewed alternative"),
        "{refused}"
    );
    let inspected = call(
        &mut session,
        &signed_out(),
        "work_item.inspect",
        json!({"id": agent_decision_id}),
    );
    assert!(inspected["typed"]["choice"].is_null(), "{inspected}");

    // A person-proposed raw alternative stays readable and may still be
    // waived by a person, preserving the historical flow.
    let person_decision = call(
        &mut session,
        &human,
        "work_item.open_decision",
        json!({
            "title": "Person proposal",
            "resolves": [requirement_id],
            "alternatives": [{
                "id": "a1", "title": "Raw candidate", "candidate": ticket_tip,
                "note": "a person named this candidate"
            }]
        }),
    );
    let person_decision_id = person_decision["item"]["id"].as_str().unwrap().to_string();
    let person_decision_tip = person_decision["commit"].as_str().unwrap().to_string();
    call(
        &mut session,
        &human,
        "work_item.choose_decision",
        json!({
            "id": person_decision_id, "seen": person_decision_tip,
            "alternative": "a1", "reason": "accept this raw candidate",
            "waive": {"candidate_tree": candidate_tree, "requirements": [requirement_id]}
        }),
    );
    let inspected = call(
        &mut session,
        &signed_out(),
        "work_item.inspect",
        json!({"id": person_decision_id}),
    );
    assert_eq!(
        inspected["typed"]["alternatives"][0]["candidate"], ticket_tip,
        "{inspected}"
    );
    assert!(
        inspected["typed"]["alternatives"][0].get("review").is_none(),
        "{inspected}"
    );
    assert_eq!(
        inspected["typed"]["choice"]["waiver"]["requirements"],
        json!([requirement_id]),
        "{inspected}"
    );

    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_waiver_tracks_alternative_authorship() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let requirement = call(
        &mut session,
        &human,
        "work_item.create",
        json!({
            "kind": "requirement", "title": "Keep it light",
            "requirement": {"constraint": {"volume_limit": {"path": "Bracket.sc", "max_mm3": 24000.0}}}
        }),
    );
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let ticket_a = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Human candidate A"}),
    );
    let candidate_a = ticket_a["commit"].as_str().unwrap().to_string();
    let ticket_b = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Raw candidate B"}),
    );
    let candidate_b = ticket_b["commit"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let tree_a = git.commit_tree(&candidate_a).unwrap();
    let tree_b = git.commit_tree(&candidate_b).unwrap();

    // An app-issued delivery review is the only accepted reviewed alternative.
    let goal = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "goal", "title": "Reviewed outcome"}),
    );
    let goal_id = goal["item"]["id"].as_str().unwrap().to_string();
    let review = call(
        &mut session,
        &human,
        "work_item.integrate",
        json!({
            "source": format!("refs/heads/task/{goal_id}"),
            "target": "main",
            "item": goal_id
        }),
    );
    let review_id = review["review"].as_str().unwrap().to_string();
    let review_commit = review["commit"].as_str().unwrap().to_string();
    let review_tree = review["candidate"].as_str().unwrap().to_string();
    let resolves = json!([requirement_id, goal_id]);
    let open = |session: &mut Session, title: &str, alternatives: serde_json::Value| {
        command::execute(
            session,
            &human,
            "work_item.open_decision",
            &json!({"title": title, "resolves": resolves, "alternatives": alternatives}),
        )
        .unwrap()
        .unwrap()
    };

    // A human proposal whose alternative an agent replaced with another raw
    // candidate cannot be waived without the reviewed alternative.
    let replaced = open(
        &mut session,
        "Agent replacement",
        json!([{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}])
    );
    let replaced_id = replaced["item"]["id"].as_str().unwrap().to_string();
    let replaced_tip = replaced["commit"].as_str().unwrap().to_string();
    let edited = call(
        &mut session,
        &agent,
        "work_item.edit",
        json!({
            "id": replaced_id, "seen": replaced_tip,
            "decision": {"alternatives": [{
                "id": "a1", "title": "Agent raw B", "candidate": candidate_b,
                "note": "agent replacement"
            }]}
        }),
    );
    assert_eq!(
        edited["item"]["alternatives"][0]["candidate"], candidate_b,
        "{edited}"
    );
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": replaced_id, "seen": edited["commit"],
            "alternative": "a1", "reason": "accept the agent's raw candidate",
            "waive": {"candidate_tree": tree_b, "requirements": [requirement_id]}
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("reviewed alternative"),
        "{refused}"
    );
    let inspected = call(
        &mut session,
        &signed_out(),
        "work_item.inspect",
        json!({"id": replaced_id}),
    );
    assert!(inspected["typed"]["choice"].is_null(), "{inspected}");

    // The same agent replacement may be chosen without a waiver.
    call(
        &mut session,
        &human,
        "work_item.choose_decision",
        json!({
            "id": replaced_id, "seen": edited["commit"],
            "alternative": "a1", "reason": "no waiver is requested"
        }),
    );

    // An agent editing a title does not relabel an unchanged human alternative.
    let title_only = open(
        &mut session,
        "Unrelated edit",
        json!([{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}])
    );
    let title_only_id = title_only["item"]["id"].as_str().unwrap().to_string();
    let title_only_tip = title_only["commit"].as_str().unwrap().to_string();
    let retitled = call(
        &mut session,
        &agent,
        "work_item.edit",
        json!({
            "id": title_only_id, "seen": title_only_tip,
            "title": "Agent retitled decision"
        }),
    );
    call(
        &mut session,
        &human,
        "work_item.choose_decision",
        json!({
            "id": title_only_id, "seen": retitled["commit"],
            "alternative": "a1", "reason": "the human alternative is unchanged",
            "waive": {"candidate_tree": tree_a, "requirements": [requirement_id]}
        }),
    );

    // An agent may add a reviewed alternative while an unchanged human raw
    // alternative remains waivable.
    let preserved = open(
        &mut session,
        "Preserved human alternative",
        json!([
            {"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"},
            {"id": "a2", "title": "Raw B", "candidate": candidate_b, "note": "human"}
        ])
    );
    let preserved_id = preserved["item"]["id"].as_str().unwrap().to_string();
    let preserved_tip = preserved["commit"].as_str().unwrap().to_string();
    let mut alternatives = preserved["item"]["alternatives"]
        .as_array()
        .unwrap()
        .clone();
    alternatives.push(json!({
        "id": "a3", "title": "Reviewed outcome", "candidate": review_commit,
        "review": review_id, "note": "the app froze this candidate"
    }));
    let preserved_edit = call(
        &mut session,
        &agent,
        "work_item.edit",
        json!({
            "id": preserved_id, "seen": preserved_tip,
            "decision": {"alternatives": alternatives}
        }),
    );
    call(
        &mut session,
        &human,
        "work_item.choose_decision",
        json!({
            "id": preserved_id, "seen": preserved_edit["commit"],
            "alternative": "a1", "reason": "the human alternative is unchanged",
            "waive": {"candidate_tree": tree_a, "requirements": [requirement_id]}
        }),
    );

    // An agent may supply the reviewed alternative itself; choosing it and
    // waiving its exact tree is the legitimate reviewed outcome.
    let reviewed = open(
        &mut session,
        "Reviewed proposal",
        json!([{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}])
    );
    let reviewed_id = reviewed["item"]["id"].as_str().unwrap().to_string();
    let reviewed_tip = reviewed["commit"].as_str().unwrap().to_string();
    let reviewed_edit = call(
        &mut session,
        &agent,
        "work_item.edit",
        json!({
            "id": reviewed_id, "seen": reviewed_tip,
            "decision": {"alternatives": [{
                "id": "a1", "title": "Reviewed outcome", "candidate": review_commit,
                "review": review_id, "note": "the app froze this candidate"
            }]}
        }),
    );
    call(
        &mut session,
        &human,
        "work_item.choose_decision",
        json!({
            "id": reviewed_id, "seen": reviewed_edit["commit"],
            "alternative": "a1", "reason": "the app reviewed this candidate",
            "waive": {"candidate_tree": review_tree, "requirements": [requirement_id]}
        }),
    );

    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_refuses_replaced_and_shallow_history() {
    use intcad_project::work_items::{Git, attributed_message};

    let (path, mut session, human, agent, requirement_id, candidate_a, tree_a, _) =
        window_contract_fixture();
    let git = Git::open(&path).unwrap();
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let candidate_b = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Agent candidate"}),
    )["commit"]
        .as_str()
        .unwrap()
        .to_string();
    let tree_b = git.commit_tree(&candidate_b).unwrap();

    let opened = call(
        &mut session,
        &human,
        "work_item.open_decision",
        json!({
            "title": "Replacement history",
            "resolves": [requirement_id],
            "alternatives": [{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}]
        }),
    );
    let decision_id = opened["item"]["id"].as_str().unwrap().to_string();
    let decision_tip = opened["commit"].as_str().unwrap().to_string();
    let edited = call(
        &mut session,
        &agent,
        "work_item.edit",
        json!({
            "id": decision_id, "seen": decision_tip,
            "decision": {"alternatives": [{
                "id": "a1", "title": "Agent B", "candidate": candidate_b,
                "note": "agent change"
            }]}
        }),
    );
    let agent_commit = edited["commit"].as_str().unwrap().to_string();
    let replacement = git
        .commit_object(
            &git.commit_tree(&agent_commit).unwrap(),
            &git.parents(&agent_commit).unwrap(),
            &attributed_message("Work Items: replacement", &human_actor("alice")).unwrap(),
        )
        .unwrap();
    let replace_ref = format!("refs/replace/{agent_commit}");
    git.text(&["update-ref", &replace_ref, &replacement]).unwrap();
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": decision_id, "seen": agent_commit,
            "alternative": "a1", "reason": "accept the agent candidate",
            "waive": {"candidate_tree": tree_b, "requirements": [requirement_id]}
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("reviewed alternative"),
        "a replace ref hid the agent edit: {refused}"
    );
    git.text(&["update-ref", "-d", &replace_ref]).unwrap();

    let shallow = call(
        &mut session,
        &human,
        "work_item.open_decision",
        json!({
            "title": "Shallow history",
            "resolves": [requirement_id],
            "alternatives": [{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}]
        }),
    );
    let shallow_id = shallow["item"]["id"].as_str().unwrap().to_string();
    let shallow_tip = shallow["commit"].as_str().unwrap().to_string();
    std::fs::write(git.git_dir().join("shallow"), format!("{shallow_tip}\n")).unwrap();
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": shallow_id, "seen": shallow_tip,
            "alternative": "a1", "reason": "accept the human candidate",
            "waive": {"candidate_tree": tree_a, "requirements": [requirement_id]}
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("shallow") || refused.to_string().contains("complete local Git evidence"),
        "{refused}"
    );
    std::fs::remove_file(git.git_dir().join("shallow")).unwrap();

    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_refuses_a_replaced_decision_tip() {
    use intcad_project::work_items::{
        Git, Item, attributed_message, format as item_format, kinds,
    };

    let (path, mut session, human, agent, requirement_id, candidate_a, tree_a, _) =
        window_contract_fixture();
    let git = Git::open(&path).unwrap();
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let candidate_b = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Agent candidate"}),
    )["commit"]
        .as_str()
        .unwrap()
        .to_string();
    let opened = call(
        &mut session,
        &human,
        "work_item.open_decision",
        json!({
            "title": "Replaced decision tip",
            "resolves": [requirement_id],
            "alternatives": [{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}]
        }),
    );
    let decision_id = opened["item"]["id"].as_str().unwrap().to_string();
    let decision_tip = opened["commit"].as_str().unwrap().to_string();
    let edited = call(
        &mut session,
        &agent,
        "work_item.edit",
        json!({
            "id": decision_id, "seen": decision_tip,
            "decision": {"alternatives": [{
                "id": "a1", "title": "Agent B", "candidate": candidate_b,
                "note": "agent change"
            }]}
        }),
    );
    let agent_commit = edited["commit"].as_str().unwrap().to_string();
    let path_in_repo = Item::path(&decision_id);
    let bytes = git.blob(&agent_commit, &path_in_repo).unwrap().unwrap();
    let mut item = item_format::parse_item(&bytes).unwrap();
    let mut spec = kinds::decision(&bytes).unwrap();
    spec.alternatives[0].candidate = Some(candidate_a.clone());
    spec.alternatives[0].title = "Human replacement view".into();
    spec.alternatives[0].note = "human".into();
    kinds::set_decision(&mut item, &spec);
    let replacement_tree = git
        .tree_from(
            Some(&agent_commit),
            &[(
                path_in_repo,
                Some(item_format::item_bytes(&item).unwrap()),
            )],
        )
        .unwrap();
    let replacement = git
        .commit_object(
            &replacement_tree,
            &git.parents(&agent_commit).unwrap(),
            &attributed_message("Work Items: replacement", &human_actor("alice")).unwrap(),
        )
        .unwrap();
    let replace_ref = format!("refs/replace/{agent_commit}");
    git.text(&["update-ref", &replace_ref, &replacement]).unwrap();
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": decision_id, "seen": agent_commit,
            "alternative": "a1", "reason": "accept the displayed candidate",
            "waive": {"candidate_tree": tree_a, "requirements": [requirement_id]}
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("reload"),
        "a replace ref made the displayed decision differ from the exact tip: {refused}"
    );
    assert_eq!(
        git.resolve(&format!("refs/heads/task/{decision_id}")).unwrap(),
        agent_commit,
        "a mismatched choice records nothing"
    );
    git.text(&["update-ref", "-d", &replace_ref]).unwrap();
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_refuses_a_displayed_candidate_the_exact_tip_lacks() {
    use intcad_project::work_items::{Git, Item, attributed_message, format as item_format, kinds};

    let (path, mut session, human, agent, requirement_id, candidate_a, _tree_a, _) =
        window_contract_fixture();
    let git = Git::open(&path).unwrap();
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let displayed = call(
        &mut session,
        &agent,
        "work_item.create",
        json!({"kind": "ticket", "title": "Agent displayed candidate"}),
    );
    let displayed_candidate = displayed["commit"].as_str().unwrap().to_string();
    let displayed_tree = git.commit_tree(&displayed_candidate).unwrap();
    let opened = call(
        &mut session,
        &human,
        "work_item.open_decision",
        json!({
            "title": "Display-only candidate",
            "resolves": [requirement_id],
            "alternatives": [{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}]
        }),
    );
    let decision_id = opened["item"]["id"].as_str().unwrap().to_string();
    let human_tip = opened["commit"].as_str().unwrap().to_string();
    let path_in_repo = Item::path(&decision_id);
    let bytes = git.blob(&human_tip, &path_in_repo).unwrap().unwrap();
    let mut item = item_format::parse_item(&bytes).unwrap();
    let mut spec = kinds::decision(&bytes).unwrap();
    spec.alternatives[0].candidate = Some(displayed_candidate);
    spec.alternatives[0].title = "Displayed agent candidate".into();
    spec.alternatives[0].note = "shown but not in the exact tip".into();
    kinds::set_decision(&mut item, &spec);
    let replacement_tree = git
        .tree_from(
            Some(&human_tip),
            &[(
                path_in_repo,
                Some(item_format::item_bytes(&item).unwrap()),
            )],
        )
        .unwrap();
    let replacement = git
        .commit_object(
            &replacement_tree,
            &git.parents(&human_tip).unwrap(),
            &attributed_message("Work Items: display replacement", &human_actor("alice")).unwrap(),
        )
        .unwrap();
    let replace_ref = format!("refs/replace/{human_tip}");
    git.text(&["update-ref", &replace_ref, &replacement]).unwrap();
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": decision_id, "seen": human_tip,
            "alternative": "a1", "reason": "accept the displayed agent candidate",
            "waive": {"candidate_tree": displayed_tree, "requirements": [requirement_id]}
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("reload"),
        "the plain view showed a candidate the exact tip does not have: {refused}"
    );
    assert_eq!(
        git.resolve(&format!("refs/heads/task/{decision_id}")).unwrap(),
        human_tip,
        "a displayed candidate outside the exact tip records nothing"
    );
    git.text(&["update-ref", "-d", &replace_ref]).unwrap();
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_refuses_unattributed_alternative_changes() {
    use intcad_project::work_items::{Git, Item, format as item_format, kinds};

    let (path, mut session, human, _agent, requirement_id, candidate_a, _tree_a, _) =
        window_contract_fixture();
    let git = Git::open(&path).unwrap();
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let candidate_b = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Unattributed candidate"}),
    )["commit"]
        .as_str()
        .unwrap()
        .to_string();
    let tree_b = git.commit_tree(&candidate_b).unwrap();
    let opened = call(
        &mut session,
        &human,
        "work_item.open_decision",
        json!({
            "title": "Unattributed history",
            "resolves": [requirement_id],
            "alternatives": [{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}]
        }),
    );
    let decision_id = opened["item"]["id"].as_str().unwrap().to_string();
    let decision_tip = opened["commit"].as_str().unwrap().to_string();
    let task = format!("refs/heads/task/{decision_id}");
    let path_in_repo = Item::path(&decision_id);
    let bytes = git.blob(&decision_tip, &path_in_repo).unwrap().unwrap();
    let mut item = item_format::parse_item(&bytes).unwrap();
    let mut spec = kinds::decision(&bytes).unwrap();
    spec.alternatives[0].candidate = Some(candidate_b);
    spec.alternatives[0].note = "unattributed change".into();
    kinds::set_decision(&mut item, &spec);
    let tree = git
        .tree_from(
            Some(&decision_tip),
            &[(path_in_repo, Some(item_format::item_bytes(&item).unwrap()))],
        )
        .unwrap();
    let changed = git
        .commit_object(&tree, &[decision_tip.clone()], "unattributed change\n")
        .unwrap();
    git.text(&["update-ref", &task, &changed, &decision_tip])
        .unwrap();
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": decision_id, "seen": changed,
            "alternative": "a1", "reason": "accept the unattributed change",
            "waive": {"candidate_tree": tree_b, "requirements": [requirement_id]}
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("reviewed alternative"),
        "{refused}"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_requires_candidate_authorship_not_cosmetic_edits() {
    let (path, mut session, human, agent, requirement_id, candidate_a, tree_a, _) =
        window_contract_fixture();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let candidate_b = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Agent candidate"}),
    )["commit"]
        .as_str()
        .unwrap()
        .to_string();
    let tree_b = git.commit_tree(&candidate_b).unwrap();
    let opened = call(
        &mut session,
        &human,
        "work_item.open_decision",
        json!({
            "title": "Cosmetic edits",
            "resolves": [requirement_id],
            "alternatives": [{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}]
        }),
    );
    let decision_id = opened["item"]["id"].as_str().unwrap().to_string();
    let decision_tip = opened["commit"].as_str().unwrap().to_string();
    let edited = call(
        &mut session,
        &agent,
        "work_item.edit",
        json!({
            "id": decision_id, "seen": decision_tip,
            "decision": {"alternatives": [{
                "id": "a1", "title": "Agent B", "candidate": candidate_b,
                "note": "agent change"
            }]}
        }),
    );
    let agent_commit = edited["commit"].as_str().unwrap().to_string();
    let cosmetic = call(
        &mut session,
        &human,
        "work_item.edit",
        json!({
            "id": decision_id, "seen": agent_commit,
            "decision": {"alternatives": [{
                "id": "a1", "title": "Person wording", "candidate": candidate_b,
                "note": "person wording"
            }]}
        }),
    );
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": decision_id, "seen": cosmetic["commit"],
            "alternative": "a1", "reason": "accept the agent candidate",
            "waive": {"candidate_tree": tree_b, "requirements": [requirement_id]}
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("reviewed alternative"),
        "a cosmetic human edit relabeled the agent candidate: {refused}"
    );

    // A person may reassert a raw candidate; that candidate is then waivable.
    let restored = call(
        &mut session,
        &human,
        "work_item.edit",
        json!({
            "id": decision_id, "seen": cosmetic["commit"],
            "decision": {"alternatives": [{
                "id": "a1", "title": "Person A", "candidate": candidate_a,
                "note": "person restored the human candidate"
            }]}
        }),
    );
    call(
        &mut session,
        &human,
        "work_item.choose_decision",
        json!({
            "id": decision_id, "seen": restored["commit"],
            "alternative": "a1", "reason": "the person reasserted this candidate",
            "waive": {"candidate_tree": tree_a, "requirements": [requirement_id]}
        }),
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[cfg(feature = "test-support")]
#[test]
fn window_contract_provenance_bounds_history_and_spawns() {
    use intcad_project::work_items::{Actor, Git, Item, attributed_message, format as item_format, kinds};
    use intcad_project::work_items::git::{reset_test_spawn_count, test_spawn_count};

    fn append_human_revisions(
        git: &Git,
        task: &str,
        path: &str,
        candidate_a: &str,
        candidate_b: &str,
        edits: usize,
    ) -> String {
        let mut tip = git.resolve(task).unwrap();
        let bytes = git.blob(&tip, path).unwrap().unwrap();
        let mut item = item_format::parse_item(&bytes).unwrap();
        let mut spec = kinds::decision(&bytes).unwrap();
        for index in 0..edits {
            spec.alternatives[0].candidate = Some(
                if index % 2 == 0 {
                    candidate_b.to_string()
                } else {
                    candidate_a.to_string()
                },
            );
            spec.alternatives[0].note = format!("human revision {index}");
            kinds::set_decision(&mut item, &spec);
            let tree = git
                .tree_from(
                    Some(&tip),
                    &[(path.into(), Some(item_format::item_bytes(&item).unwrap()))],
                )
                .unwrap();
            let message = attributed_message(
                &format!("Work Items: test provenance {index}"),
                &Actor::human("alice").unwrap(),
            )
            .unwrap();
            let commit = git.commit_object(&tree, &[tip.clone()], &message).unwrap();
            git.text(&["update-ref", task, &commit, &tip]).unwrap();
            tip = commit;
        }
        tip
    }

    let (path, mut session, human, _agent, requirement_id, candidate_a, tree_a, _) =
        window_contract_fixture();
    let git = Git::open(&path).unwrap();
    let call = |session: &mut Session, host: &Host, name: &str, params: serde_json::Value| {
        command::execute(session, host, name, &params).unwrap().unwrap()
    };
    let candidate_b = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Alternate candidate"}),
    )["commit"]
        .as_str()
        .unwrap()
        .to_string();
    let tree_b = git.commit_tree(&candidate_b).unwrap();
    let open = |session: &mut Session, title: &str| {
        command::execute(
            session,
            &human,
            "work_item.open_decision",
            &json!({
                "title": title,
                "resolves": [requirement_id],
                "alternatives": [{"id": "a1", "title": "Human A", "candidate": candidate_a, "note": "human"}]
            }),
        )
        .unwrap()
        .unwrap()
    };

    let near = open(&mut session, "Near the bound");
    let near_id = near["item"]["id"].as_str().unwrap().to_string();
    let near_task = format!("refs/heads/task/{near_id}");
    let near_path = Item::path(&near_id);
    let near_tip = append_human_revisions(
        &git,
        &near_task,
        &near_path,
        &candidate_a,
        &candidate_b,
        63,
    );
    reset_test_spawn_count();
    call(
        &mut session,
        &human,
        "work_item.choose_decision",
        json!({
            "id": near_id, "seen": near_tip,
            "alternative": "a1", "reason": "the human kept changing the candidate",
            "waive": {"candidate_tree": tree_b, "requirements": [requirement_id]}
        }),
    );
    let spawns = test_spawn_count();
    eprintln!("window_contract waiver provenance used {spawns} Git spawns near the bound");
    assert!(
        spawns < 250,
        "one waiver used {spawns} Git spawns, over the normal-operation budget"
    );

    let over = open(&mut session, "Over the bound");
    let over_id = over["item"]["id"].as_str().unwrap().to_string();
    let over_task = format!("refs/heads/task/{over_id}");
    let over_path = Item::path(&over_id);
    let over_tip = append_human_revisions(
        &git,
        &over_task,
        &over_path,
        &candidate_a,
        &candidate_b,
        64,
    );
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.choose_decision",
        &json!({
            "id": over_id, "seen": over_tip,
            "alternative": "a1", "reason": "history is too long to prove",
            "waive": {"candidate_tree": tree_a, "requirements": [requirement_id]}
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("reviewed alternative"),
        "{refused}"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn window_contract_provenance_replay_refuses_unreadable_events() {
    let (path, mut session, human, _agent, _requirement_id, _candidate, _tree, ticket_id) =
        window_contract_fixture();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let task = format!("refs/heads/task/{ticket_id}");
    let tip = git.resolve(&task).unwrap();
    let malformed = b"{\"v\":1,\"type\":".to_vec();
    let tree = git
        .tree_from(
            Some(&tip),
            &[
                (
                    intcad_project::work_items::Item::event_path(&ticket_id, "broken-comment"),
                    Some(malformed.clone()),
                ),
                (
                    intcad_project::work_items::Item::event_path(&ticket_id, "broken-check"),
                    Some(malformed),
                ),
            ],
        )
        .unwrap();
    let commit = git
        .commit_object(&tree, &[tip.clone()], "unreadable action events\n")
        .unwrap();
    git.text(&["update-ref", &task, &commit, &tip]).unwrap();

    for (name, params) in [
        (
            "work_item.comment",
            json!({"id": ticket_id, "text": "replayed", "action": "broken-comment"}),
        ),
        (
            "work_item.check",
            json!({
                "item": ticket_id, "paths": ["Bracket.sc"], "result": "pass",
                "action": "broken-check"
            }),
        ),
    ] {
        let refused = command::execute(&mut session, &human, name, &params)
            .unwrap()
            .unwrap_err();
        assert!(
            refused.to_string().contains("recorded action event"),
            "{name}: {refused}"
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn inspect_shows_the_typed_members_and_a_malformed_reason() {
    let (path, mut session) = project();
    let created = command::execute(
        &mut session,
        &agent_host("alice", "claude"),
        "work_item.create",
        &json!({
            "kind": "requirement", "title": "Keep it light",
            "requirement": {
                "constraint": {"volume_limit": {"path": "Bracket.sc", "max_mm3": 24000.0}},
                "source": {"kind": "project_file", "path": "design.md", "locator": "line 3"}
            }
        }),
    )
    .unwrap()
    .unwrap();
    let id = created["item"]["id"].as_str().unwrap().to_string();
    let inspected = command::execute(
        &mut session,
        &signed_out(),
        "work_item.inspect",
        &json!({"id": id}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(inspected["typed"]["kind"], "requirement");
    assert_eq!(inspected["typed"]["state"], "pending");
    assert_eq!(
        inspected["typed"]["constraint"]["volumeLimit"]["maxMm3"],
        24000.0
    );
    assert_eq!(inspected["typed"]["source"]["locator"], "line 3");
    assert!(inspected.get("malformed").is_none(), "{inspected}");

    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let reference = format!("refs/heads/task/{id}");
    let tip = git.resolve(&reference).unwrap();
    let path_in_repo = intcad_project::work_items::Item::path(&id);
    let mut definition: serde_json::Value =
        serde_json::from_slice(&git.blob(&tip, &path_in_repo).unwrap().unwrap()).unwrap();
    definition["state"] = json!(3);
    let tree = git
        .tree_from(Some(&tip), &[(path_in_repo, Some(serde_json::to_vec(&definition).unwrap()))])
        .unwrap();
    let broken = git.commit_object(&tree, &[tip.clone()], "break the state member\n").unwrap();
    git.text(&["update-ref", &reference, &broken, &tip]).unwrap();
    let inspected = command::execute(
        &mut session,
        &signed_out(),
        "work_item.inspect",
        &json!({"id": id}),
    )
    .unwrap()
    .unwrap();
    assert!(inspected["typed"].is_null(), "{inspected}");
    assert!(
        inspected["malformed"].as_str().unwrap().contains("`state`"),
        "{inspected}"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn an_agent_cannot_commit_work_item_records_directly() {
    let (path, mut session) = project();
    let agent = agent_host("alice", "claude");
    let human = signed_in("alice");
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.commit",
        &json!({
            "message": "forge a record",
            "changes": [{"path": ".intcad/work-items/record/item.json", "text": "{}\n"}]
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("project settings and Work Items records change only through the app"),
        "{refused}"
    );
    let refused = command::execute(
        &mut session,
        &signed_out(),
        "work_item.commit",
        &json!({
            "message": "forge without a signed-in actor",
            "changes": [{"path": ".intcad/work-items/record/item.json", "text": "{}\n"}]
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("sign in to record Work Items"),
        "{refused}"
    );

    let allowed = command::execute(
        &mut session,
        &human,
        "work_item.commit",
        &json!({
            "message": "a person records a file",
            "changes": [{"path": ".intcad/work-items/record/item.json", "text": "{}\n"}]
        }),
    )
    .unwrap()
    .unwrap();
    assert!(allowed["commit"].is_string());
    let normal = command::execute(
        &mut session,
        &agent,
        "work_item.commit",
        &json!({
            "message": "record the model",
            "changes": [{"path": "Bracket.sc", "text": "{}\n"}]
        }),
    )
    .unwrap()
    .unwrap();
    assert!(normal["commit"].is_string());
    std::fs::remove_dir_all(path).unwrap();
}

fn committed_actor(
    git: &intcad_project::work_items::Git,
    commit: &str,
) -> Option<intcad_project::work_items::Actor> {
    intcad_project::work_items::actor_of_commit(
        &git.text(&["log", "-1", "--format=%B", commit]).unwrap(),
    )
}

fn human_actor(account: &str) -> intcad_project::work_items::Actor {
    intcad_project::work_items::Actor::human(account).unwrap()
}

fn agent_actor(account: &str, agent: &str) -> intcad_project::work_items::Actor {
    intcad_project::work_items::Actor::agent(account, agent).unwrap()
}

#[test]
fn every_work_item_write_needs_a_signed_in_actor_except_init_recover_and_fetch() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let created = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap();
    let id = created["item"]["id"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let head = git.resolve("HEAD").unwrap();
    let unsigned = signed_out();
    let writes = [
        ("work_item.create", json!({"kind": "ticket", "title": "No"})),
        ("work_item.comment", json!({"id": id, "text": "No"})),
        ("work_item.edit", json!({"id": id, "title": "No"})),
        ("work_item.check", json!({"item": id, "paths": ["Bracket.sc"], "result": "pass"})),
        ("work_item.commit", json!({"message": "No", "changes": [{"path": "notes.txt", "text": "x"}]})),
        ("work_item.restore", json!({"ref": "main", "revision": "HEAD", "paths": ["Bracket.sc"], "message": "No"})),
        ("work_item.revert", json!({"ref": "main", "commit": head})),
        ("work_item.migrate", json!({"confirmation": "No"})),
        ("work_item.integrate", json!({"source": "main", "target": "main"})),
        ("work_item.integrate_cancel", json!({"integrationId": "No"})),
        ("work_item.integrate_publish", json!({"item": id, "review": "No", "expectedTarget": head})),
        ("work_item.publish", json!({"remote": "origin", "refspecs": ["main:main"]})),
        ("work_item.deliver", json!({"review": "No", "item": id, "source": head,
            "target": "main", "expectedTarget": head, "candidate": head, "decision": "approved"})),
        ("work_item.measure_volume", json!({"item": id, "candidate": head, "requirement": "No"})),
        ("work_item.confirm_requirement", json!({"id": "No", "seen": head})),
        ("work_item.link_requirement", json!({"goal": id, "requirement": "No", "seen": head})),
        ("work_item.carry_requirement", json!({"goal": id, "requirement": "No", "seen": head})),
        ("work_item.open_decision", json!({"title": "No", "resolves": [id],
            "alternatives": [{"id": "a", "title": "A", "note": "n"}]})),
        ("work_item.choose_decision", json!({"id": "No", "seen": head, "alternative": "a", "reason": "r"})),
        ("work_item.set_delivery_target", json!({"goal": id, "seen": head, "target": "main"})),
        ("work_item.close_goal", json!({"goal": id, "review": "No"})),
        ("work_item.deliver_goal", json!({"goal": id, "review": "No", "expectedTarget": head})),
    ];
    for (command, params) in writes {
        let refused = command::execute(&mut session, &unsigned, command, &params)
            .unwrap()
            .unwrap_err();
        assert!(
            refused.to_string().contains("sign in to record Work Items"),
            "{command}: {refused}"
        );
    }

    let init = command::execute(&mut session, &unsigned, "work_item.init", &json!({}))
        .unwrap()
        .unwrap_err();
    assert!(!init.to_string().contains("sign in"), "{init}");
    command::execute(&mut session, &unsigned, "work_item.recover", &json!({}))
        .unwrap()
        .unwrap();
    let fetch = command::execute(&mut session, &unsigned, "work_item.fetch", &json!({"remote": "missing"}))
        .unwrap()
        .unwrap_err();
    assert!(!fetch.to_string().contains("sign in"), "{fetch}");

    for (command, params) in [
        ("work_item.list", json!({})),
        ("work_item.inspect", json!({"id": id})),
        ("work_item.gate", json!({"goal": id})),
        ("work_item.open_decisions", json!({"ids": [id]})),
        ("work_item.init_preview", json!({})),
        ("work_item.migrate_preview", json!({})),
        ("work_item.history", json!({"item": id})),
        ("work_item.verify_volume", json!({"item": id, "current": head, "evidence": head,
            "event": "e", "requirement": "r"})),
    ] {
        let result = command::execute(&mut session, &unsigned, command, &params).unwrap();
        if let Err(error) = result {
            assert!(
                !error.to_string().contains("sign in to record Work Items"),
                "{command}: {error}"
            );
        }
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn an_agent_host_is_refused_where_only_a_person_may_act() {
    let (path, mut session) = project();
    let agent = agent_host("alice", "claude");
    let requirement = command::execute(
        &mut session,
        &agent,
        "work_item.create",
        &json!({"kind": "requirement", "title": "Keep it light",
            "requirement": {"constraint": {"volume_limit": {"path": "Bracket.sc", "max_mm3": 24000.0}}}}),
    )
    .unwrap()
    .unwrap();
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let requirement_tip = requirement["commit"].as_str().unwrap().to_string();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.confirm_requirement",
        &json!({"id": requirement_id, "seen": requirement_tip}),
    )
    .unwrap()
    .unwrap_err();
    assert!(refused.to_string().contains("only a person can do this"), "{refused}");

    let decision = command::execute(
        &mut session,
        &agent,
        "work_item.open_decision",
        &json!({"title": "Ship anyway", "resolves": [requirement_id],
            "alternatives": [{"id": "a1", "title": "Ship", "note": "stiff enough"}]}),
    )
    .unwrap()
    .unwrap();
    let decision_id = decision["item"]["id"].as_str().unwrap().to_string();
    let decision_tip = decision["commit"].as_str().unwrap().to_string();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.choose_decision",
        &json!({"id": decision_id, "seen": decision_tip, "alternative": "a1", "reason": "fits"}),
    )
    .unwrap()
    .unwrap_err();
    assert!(refused.to_string().contains("only a person"), "{refused}");

    let goal = command::execute(
        &mut session,
        &agent,
        "work_item.create",
        &json!({"kind": "goal", "title": "Ship the bracket"}),
    )
    .unwrap()
    .unwrap();
    let goal_id = goal["item"]["id"].as_str().unwrap().to_string();
    let goal_tip = goal["commit"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let head = git.resolve("HEAD").unwrap();
    git.text(&["update-ref", "refs/heads/release", &head]).unwrap();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.set_delivery_target",
        &json!({"goal": goal_id, "seen": goal_tip, "target": "refs/heads/release"}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("only a person sets a goal's delivery target"),
        "{refused}"
    );

    for (command, params) in [
        ("work_item.restore", json!({"ref": "main", "revision": "HEAD", "paths": ["Bracket.sc"], "message": "x"})),
        ("work_item.revert", json!({"ref": "main", "commit": head})),
        ("work_item.migrate", json!({"confirmation": "x"})),
        ("work_item.publish", json!({"remote": "origin", "refspecs": ["main:main"]})),
    ] {
        let refused = command::execute(&mut session, &agent, command, &params)
            .unwrap()
            .unwrap_err();
        assert!(
            refused.to_string().contains("only a person can do this"),
            "{command}: {refused}"
        );
    }
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.deliver",
        &json!({"review": "x", "item": goal_id, "source": head, "target": "main",
            "expectedTarget": head, "candidate": head, "decision": "approved"}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("an agent delivers a goal through deliver_goal"),
        "{refused}"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn an_agent_commits_outside_dot_intcad_with_trailers() {
    let (path, mut session) = project();
    let agent = agent_host("alice", "claude");
    let human = signed_in("alice");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.commit",
        &json!({"message": "project settings", "changes": [{"path": ".intcad/project.toml", "text": "# synthetic\n"}]}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused.to_string().contains("project settings and Work Items records change only through the app"),
        "{refused}"
    );
    let allowed = command::execute(
        &mut session,
        &agent,
        "work_item.commit",
        &json!({"message": "record the model", "changes": [{"path": "notes.txt", "text": "agent\n"}]}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        committed_actor(&git, allowed["commit"].as_str().unwrap()),
        Some(agent_actor("alice", "claude"))
    );
    let person = command::execute(
        &mut session,
        &human,
        "work_item.commit",
        &json!({"message": "a person records settings", "changes": [{"path": ".intcad/project.toml", "text": "# person\n"}]}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        committed_actor(&git, person["commit"].as_str().unwrap()),
        Some(human_actor("alice"))
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn comment_and_check_commits_end_with_their_actor() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let created = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap();
    let id = created["item"]["id"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    for (host, actor) in [
        (&human, human_actor("alice")),
        (&agent, agent_actor("alice", "claude")),
    ] {
        let comment = command::execute(
            &mut session,
            host,
            "work_item.comment",
            &json!({"id": id, "text": "A note"}),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            committed_actor(&git, comment["commit"].as_str().unwrap()),
            Some(actor.clone())
        );
        let action = format!("check-{}", actor.label().replace(' ', "-"));
        let report = command::execute(
            &mut session,
            host,
            "work_item.check",
            &json!({"item": id, "paths": ["Bracket.sc"], "result": "pass", "action": action}),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            committed_actor(&git, report["commit"].as_str().unwrap()),
            Some(actor)
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn restore_and_revert_commits_end_with_their_actor() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    std::fs::write(path.join("Bracket.sc"), b"first change\n").unwrap();
    git.text(&["add", "--", "Bracket.sc"]).unwrap();
    git.text(&["commit", "-qm", "first change"]).unwrap();
    let change = git.resolve("HEAD").unwrap();
    let undo = command::execute(
        &mut session,
        &human,
        "work_item.revert",
        &json!({"ref": "main", "commit": change}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        committed_actor(&git, undo["commit"].as_str().unwrap()),
        Some(human_actor("alice"))
    );
    let restored = command::execute(
        &mut session,
        &human,
        "work_item.restore",
        &json!({"ref": "main", "revision": change, "paths": ["Bracket.sc"],
            "message": "restore the first change"}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        committed_actor(&git, restored["commit"].as_str().unwrap()),
        Some(human_actor("alice"))
    );
    let forged = command::execute(
        &mut session,
        &human,
        "work_item.restore",
        &json!({"ref": "main", "revision": change, "paths": ["Bracket.sc"],
            "message": "restore\n\nWork-Items-Actor: someone"}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        forged.to_string().contains("a commit message cannot contain Work-Items trailers"),
        "{forged}"
    );
    let forged_commit = command::execute(
        &mut session,
        &human,
        "work_item.commit",
        &json!({"message": "record\n\nWork-Items-Actor: someone",
            "changes": [{"path": "notes.txt", "text": "x"}]}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        forged_commit.to_string().contains("a commit message cannot contain Work-Items trailers"),
        "{forged_commit}"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn a_person_restore_of_a_requirement_is_seen_as_a_person() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let goal = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "goal", "title": "Ship the bracket"}),
    )
    .unwrap()
    .unwrap();
    let goal_id = goal["item"]["id"].as_str().unwrap().to_string();
    let requirement = command::execute(
        &mut session,
        &agent,
        "work_item.create",
        &json!({"kind": "requirement", "title": "Volume limit",
            "requirement": {"constraint": {"volume_limit": {"path": "Bracket.sc", "max_mm3": 24000.0}}}}),
    )
    .unwrap()
    .unwrap();
    let requirement_id = requirement["item"]["id"].as_str().unwrap().to_string();
    let requirement_tip = requirement["commit"].as_str().unwrap().to_string();
    let confirmed = command::execute(
        &mut session,
        &human,
        "work_item.confirm_requirement",
        &json!({"id": requirement_id, "seen": requirement_tip}),
    )
    .unwrap()
    .unwrap();
    let confirmed_commit = confirmed["requirement"]["commit"].as_str().unwrap().to_string();
    let edited = command::execute(
        &mut session,
        &human,
        "work_item.edit",
        &json!({"id": requirement_id, "title": "Renamed limit", "seen": confirmed_commit}),
    )
    .unwrap()
    .unwrap();
    let edited_tip = edited["commit"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let restored = command::execute(
        &mut session,
        &human,
        "work_item.restore",
        &json!({"ref": format!("refs/heads/task/{requirement_id}"),
            "revision": confirmed_commit,
            "paths": [intcad_project::work_items::Item::path(&requirement_id)],
            "message": "restore the confirmed requirement"}),
    )
    .unwrap()
    .unwrap();
    assert_ne!(restored["commit"], edited_tip);
    assert_eq!(
        committed_actor(&git, restored["commit"].as_str().unwrap()),
        Some(human_actor("alice"))
    );
    command::execute(
        &mut session,
        &human,
        "work_item.link_requirement",
        &json!({"goal": goal_id, "requirement": requirement_id, "seen": goal["commit"]}),
    )
    .unwrap()
    .unwrap();
    let report = command::execute(
        &mut session,
        &human,
        "work_item.gate",
        &json!({"goal": goal_id}),
    )
    .unwrap()
    .unwrap();
    let verdict = &report["requirements"][0]["verdict"];
    assert!(
        !verdict.to_string().contains("agent"),
        "a person's restore must not look agent-written: {verdict}"
    );
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.restore",
        &json!({"ref": format!("refs/heads/task/{requirement_id}"),
            "revision": confirmed_commit,
            "paths": [intcad_project::work_items::Item::path(&requirement_id)],
            "message": "an agent must not restore"}),
    )
    .unwrap()
    .unwrap_err();
    assert!(refused.to_string().contains("only a person"), "{refused}");
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn legacy_delivery_commit_ends_with_its_actor_and_refuses_an_agent() {
    let (path, mut session) = project();
    let human = signed_in("fixture");
    let agent = agent_host("fixture", "claude");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let call = |session: &mut Session, host: &Host, command, params| {
        command::execute(session, host, command, &params).unwrap()
    };
    let created = call(
        &mut session,
        &human,
        "work_item.create",
        json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap();
    let item = created["item"]["id"].as_str().unwrap().to_string();
    let task_ref = format!("refs/heads/task/{item}");
    let task_tip = git.resolve(&task_ref).unwrap();
    let work_ref = format!(
        "refs/heads/work/{item}/{}",
        intcad_project::work_items::format::new_id()
    );
    let tree = git
        .tree_from(
            Some(&task_tip),
            &[("Notes.txt".into(), Some(b"contribution\n".to_vec()))],
        )
        .unwrap();
    let source = git
        .commit_object(&tree, &[task_tip], "contribution\n")
        .unwrap();
    git.text(&["update-ref", &work_ref, &source]).unwrap();
    let review = call(
        &mut session,
        &human,
        "work_item.integrate",
        json!({"source": work_ref, "target": "main", "item": item}),
    )
    .unwrap();
    let source_tip = git.resolve(review["source"].as_str().unwrap()).unwrap();
    let confirm = json!({
        "review": review["review"], "item": item, "source": source_tip,
        "target": "main", "expectedTarget": review["expectedTarget"],
        "candidate": review["candidate"], "decision": "approved"
    });
    let delivery = call(&mut session, &human, "work_item.deliver", confirm.clone()).unwrap();
    assert_eq!(
        committed_actor(&git, delivery["commit"].as_str().unwrap()),
        Some(human_actor("fixture"))
    );
    let refused = command::execute(&mut session, &agent, "work_item.deliver", &confirm)
        .unwrap()
        .unwrap_err();
    assert!(
        refused.to_string().contains("an agent delivers a goal through deliver_goal"),
        "{refused}"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
#[cfg(feature = "test-support")]
fn a_human_edit_without_seen_keeps_a_concurrent_person_s_edits() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let created = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap();
    let id = created["item"]["id"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let reference = format!("refs/heads/task/{id}");
    let seen = git.resolve(&reference).unwrap();
    let concurrent = id.clone();
    let concurrent_reference = reference.clone();
    let concurrent_root = path.to_path_buf();
    intcad_project::work_items::set_test_before_edit_load(Box::new(move || {
        let store = intcad_project::work_items::WorkItems::open(&concurrent_root).unwrap();
        let mut item = store.load(&concurrent).unwrap().item.unwrap();
        item.title = "Edited by the other person".into();
        store
            .edit_as(
                &intcad_project::work_items::Actor::human("bob").unwrap(),
                &item,
                Some(&seen),
                None,
            )
            .unwrap();
        assert_ne!(
            store.git().resolve(&concurrent_reference).unwrap(),
            seen,
            "the hook must move the branch"
        );
    }));
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.edit",
        &json!({"id": id, "title": "Edited by this person"}),
    )
    .unwrap()
    .unwrap_err();
    let text = refused.to_string();
    assert!(
        text.contains("moved from") && text.contains("reload the item before recording"),
        "{text}"
    );
    let tip = git.resolve(&reference).unwrap();
    let bytes = git
        .blob(&tip, &intcad_project::work_items::Item::path(&id))
        .unwrap()
        .unwrap();
    let item = intcad_project::work_items::format::parse_item(&bytes).unwrap();
    assert_eq!(
        item.title, "Edited by the other person",
        "the concurrent person's edit is preserved"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[cfg(feature = "test-support")]
#[test]
fn a_parent_link_is_fixed_at_creation_for_every_caller() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let create = |session: &mut Session, host: &Host, body: serde_json::Value| {
        command::execute(session, host, "work_item.create", &body).unwrap().unwrap()
    };
    let first = create(&mut session, &human, json!({"kind": "goal", "title": "First goal"}))
        ["item"]["id"].as_str().unwrap().to_string();
    let second = create(&mut session, &human, json!({"kind": "goal", "title": "Second goal"}))
        ["item"]["id"].as_str().unwrap().to_string();
    let ticket = create(
        &mut session, &human,
        json!({"kind": "ticket", "title": "Bracket", "links": [{"rel": "parent", "id": first}]}),
    )["item"]["id"].as_str().unwrap().to_string();
    let reference = format!("refs/heads/task/{ticket}");
    let before = git.resolve(&reference).unwrap();
    for host in [human.clone(), agent_host("alice", "claude")] {
        let refused = command::execute(
            &mut session, &host, "work_item.edit",
            &json!({"id": ticket, "seen": before, "links": [
                {"rel": "parent", "id": first}, {"rel": "parent", "id": second}]}),
        )
        .unwrap()
        .unwrap_err();
        assert!(refused.to_string().contains("parent"), "{refused}");
        assert_eq!(git.resolve(&reference).unwrap(), before, "a refused re-parent moved a ref");
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[cfg(feature = "test-support")]
#[test]
fn a_revocation_after_the_tree_but_before_the_ref_moves_nothing() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let (path, mut session) = project();
    let human = signed_in("alice");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let goal = command::execute(
        &mut session, &human, "work_item.create", &json!({"kind": "goal", "title": "Bracket goal"}),
    )
    .unwrap()
    .unwrap()["item"]["id"].as_str().unwrap().to_string();
    let revoked = Arc::new(AtomicBool::new(false));
    let hook = revoked.clone();
    intcad_project::work_items::set_test_after_shared_tree(Box::new(move || {
        hook.store(true, Ordering::Release);
    }));
    let admission: WriteAdmission = {
        let revoked = revoked.clone();
        Arc::new(move || !revoked.load(Ordering::Acquire))
    };
    let before_refs = git.text(&["show-ref"]).unwrap();
    let refused = command::execute_window_create(
        &session, &human,
        &json!({"kind": "ticket", "title": "Created after the switch"}),
        &goal, None, &admission,
    )
    .unwrap_err();
    assert!(refused.to_string().contains("no longer authorized"), "{refused}");
    assert_eq!(git.text(&["show-ref"]).unwrap(), before_refs, "a refused write moved a ref");
    std::fs::remove_dir_all(path).unwrap();
}

#[cfg(feature = "test-support")]
#[test]
fn window_record_writes_recheck_the_admitted_writer_at_the_shared_boundary() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let (path, mut session) = project();
    let human = signed_in("alice");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let objects = || {
        git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"])
            .unwrap()
    };
    let refs = || git.text(&["show-ref"]).unwrap();
    let create = |session: &mut Session, host, body: serde_json::Value| {
        command::execute(session, host, "work_item.create", &body).unwrap().unwrap()
    };
    let goal = create(&mut session, &human, json!({"kind": "goal", "title": "Bracket goal"}))
        ["item"]["id"].as_str().unwrap().to_string();
    let requirement = create(
        &mut session,
        &human,
        json!({"kind": "requirement", "title": "Size",
            "requirement": {"constraint": {"envelope": {"path": "Bracket.sc", "max_mm": [20.0, 30.0, 40.0]}}}}),
    )["item"]["id"].as_str().unwrap().to_string();
    let ticket = create(&mut session, &human, json!({"kind": "ticket", "title": "Bracket"}))
        ["item"]["id"].as_str().unwrap().to_string();
    let goal_tip = git.resolve(&format!("refs/heads/task/{goal}")).unwrap();

    // The account changes after admission and before the shared writer creates its first object.
    let refused_after_switch = |run: &dyn Fn(&WriteAdmission) -> Result<serde_json::Value, solidcraft_engine::EngineError>| {
        let revoked = Arc::new(AtomicBool::new(false));
        let hook = revoked.clone();
        intcad_project::work_items::set_test_before_shared_commit(Box::new(move || {
            hook.store(true, Ordering::Release)
        }));
        let admission: WriteAdmission = {
            let revoked = revoked.clone();
            Arc::new(move || !revoked.load(Ordering::Acquire))
        };
        let before_objects = objects();
        let before_refs = refs();
        intcad_project::work_items::action::reset_test_admission_checks();
        let refused = run(&admission).unwrap_err();
        assert!(refused.to_string().contains("no longer authorized"), "{refused}");
        assert!(
            intcad_project::work_items::action::test_admission_checks() > 0,
            "the shared boundary never consulted the admitted writer"
        );
        assert_eq!(objects(), before_objects, "a refused write created an object");
        assert_eq!(refs(), before_refs, "a refused write moved a ref");
    };

    refused_after_switch(&|admit| {
        command::execute_window_create(
            &session,
            &human,
            &json!({"kind": "ticket", "title": "Second bracket"}),
            &goal,
            None,
            admit,
        )
    });
    refused_after_switch(&|admit| {
        command::execute_window_edit(
            &session,
            &human,
            &json!({"id": ticket, "title": "Edited after the switch"}),
            admit,
        )
    });
    let write = |id: &str, params: serde_json::Value, admit: &WriteAdmission| {
        command::execute_window_write(&session, &human, id, &params, admit)
            .expect("a window record write")
    };
    for (id, params) in [
        ("work_item.comment", json!({"id": goal, "text": "Recorded after the switch"})),
        ("work_item.check", json!({"item": ticket, "paths": ["Bracket.sc"], "result": "pass"})),
        ("work_item.link_requirement", json!({"goal": goal, "requirement": requirement, "seen": goal_tip})),
        ("work_item.open_decision", json!({"title": "Choose", "resolves": [goal],
            "alternatives": [{"id": "a", "title": "A", "note": "n"}]})),
    ] {
        refused_after_switch(&|admit| write(id, params.clone(), admit));
    }

    // The same boundary still records when the writer is live.
    let live: WriteAdmission = Arc::new(|| true);
    intcad_project::work_items::action::reset_test_admission_checks();
    let recorded = write(
        "work_item.comment",
        json!({"id": goal, "text": "The writer stayed signed in"}),
        &live,
    )
    .unwrap();
    assert_eq!(recorded["recorded"], true, "{recorded}");
    assert!(intcad_project::work_items::action::test_admission_checks() > 0);
    std::fs::remove_dir_all(path).unwrap();
}

#[cfg(feature = "test-support")]
#[test]
fn window_integration_rechecks_the_admitted_writer_before_it_writes() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let (path, mut session) = project();
    let human = signed_in("alice");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let objects = || {
        git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"])
            .unwrap()
    };
    let refs = || git.text(&["show-ref"]).unwrap();
    let ticket = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap()["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let target = format!("refs/heads/task/{ticket}");
    let tip = git.resolve(&target).unwrap();
    git.text(&["checkout", "-qb", "clean", &tip]).unwrap();
    std::fs::write(path.join("clean.txt"), b"clean\n").unwrap();
    git.text(&["add", "--", "clean.txt"]).unwrap();
    git.text(&["commit", "-qm", "clean contribution"]).unwrap();
    git.text(&["checkout", "-q", "main"]).unwrap();
    git.text(&["checkout", "-qb", "conflict", &tip]).unwrap();
    std::fs::write(path.join("Bracket.sc"), b"incoming\n").unwrap();
    git.text(&["add", "--", "Bracket.sc"]).unwrap();
    git.text(&["commit", "-qm", "incoming change"]).unwrap();
    git.text(&["checkout", "-q", "main"]).unwrap();
    let moved_tree = git
        .tree_from(Some(&tip), &[("Bracket.sc".into(), Some(b"current\n".to_vec()))])
        .unwrap();
    let moved = git.commit_object(&moved_tree, &[tip.clone()], "current change").unwrap();
    git.text(&["update-ref", &target, &moved, &tip]).unwrap();

    let run = |source: &str, admit: &WriteAdmission| {
        command::execute_window_write(
            &session,
            &human,
            "work_item.integrate",
            &json!({"source": source, "target": target, "item": ticket}),
            admit,
        )
        .expect("a window record write")
    };
    let revoked_after_admission = || {
        let revoked = Arc::new(AtomicBool::new(false));
        let hook = revoked.clone();
        intcad_project::work_items::set_test_before_integrate_write(Box::new(move || {
            hook.store(true, Ordering::Release)
        }));
        let admission: WriteAdmission = {
            let revoked = revoked.clone();
            Arc::new(move || !revoked.load(Ordering::Acquire))
        };
        admission
    };
    for source in ["clean", "conflict"] {
        let admission = revoked_after_admission();
        let before_objects = objects();
        let before_refs = refs();
        intcad_project::work_items::action::reset_test_admission_checks();
        let refused = run(source, &admission).unwrap_err();
        assert!(refused.to_string().contains("no longer authorized"), "{source}: {refused}");
        assert!(
            intcad_project::work_items::action::test_admission_checks() > 0,
            "{source}: the boundary never consulted the admitted writer"
        );
        assert_eq!(objects(), before_objects, "{source}: a refused integration created an object");
        assert_eq!(refs(), before_refs, "{source}: a refused integration moved a ref");
    }

    // The conflicting merge is scratch work; the checkpoint it would record is not.
    let revoked = Arc::new(AtomicBool::new(false));
    let hook = revoked.clone();
    intcad_project::work_items::set_test_before_integrate_checkpoint(Box::new(move || {
        hook.store(true, Ordering::Release)
    }));
    let admission: WriteAdmission = {
        let revoked = revoked.clone();
        Arc::new(move || !revoked.load(Ordering::Acquire))
    };
    let before_refs = refs();
    intcad_project::work_items::action::reset_test_admission_checks();
    let refused = run("conflict", &admission).unwrap_err();
    assert!(refused.to_string().contains("no longer authorized"), "{refused}");
    assert!(intcad_project::work_items::action::test_admission_checks() > 0);
    assert_eq!(refs(), before_refs, "a refused integration moved a ref");
    let worktrees = git.private("worktrees").unwrap();
    assert!(
        !std::fs::read_dir(worktrees)
            .unwrap()
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "json")),
        "a refused integration recorded a conflict checkpoint"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[cfg(feature = "test-support")]
#[test]
fn window_integration_refuses_after_the_candidate_tree_is_written() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let (path, mut session) = project();
    let human = signed_in("alice");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let ticket = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap()["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let target = format!("refs/heads/task/{ticket}");
    let tip = git.resolve(&target).unwrap();
    git.text(&["checkout", "-qb", "clean", &tip]).unwrap();
    std::fs::write(path.join("clean.txt"), b"clean\n").unwrap();
    git.text(&["add", "--", "clean.txt"]).unwrap();
    git.text(&["commit", "-qm", "clean contribution"]).unwrap();
    git.text(&["checkout", "-q", "main"]).unwrap();

    let revoked = Arc::new(AtomicBool::new(false));
    let hook = revoked.clone();
    intcad_project::work_items::set_test_after_integrate_tree(Box::new(move || {
        hook.store(true, Ordering::Release)
    }));
    let admission: WriteAdmission = {
        let revoked = revoked.clone();
        Arc::new(move || !revoked.load(Ordering::Acquire))
    };
    let refs = || git.text(&["show-ref"]).unwrap();
    let before_refs = refs();
    let refused = command::execute_window_write(
            &session,
            &human,
            "work_item.integrate",
            &json!({"source": "clean", "target": target, "item": ticket}),
            &admission,
        )
        .expect("a window record write")
        .unwrap_err();
    assert!(refused.to_string().contains("no longer authorized"), "{refused}");
    assert_eq!(refs(), before_refs, "a refused integration moved a ref");
    assert!(
        git.refs(&["refs/intcad/candidates"]).unwrap().is_empty(),
        "a refused integration published a candidate ref"
    );
    if let Ok(reviews) = git.private("reviews") {
        assert!(
            !std::fs::read_dir(reviews)
                .unwrap()
                .flatten()
                .any(|entry| entry.path().extension().is_some_and(|ext| ext == "json")),
            "a refused integration recorded a frozen review"
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[cfg(feature = "test-support")]
#[test]
fn window_integration_cancel_removes_the_checkpoint() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;

    let (path, mut session) = project();
    let human = signed_in("alice");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let ticket = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap()["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let target = format!("refs/heads/task/{ticket}");
    let tip = git.resolve(&target).unwrap();
    git.text(&["checkout", "-qb", "conflict", &tip]).unwrap();
    std::fs::write(path.join("Bracket.sc"), b"incoming\n").unwrap();
    git.text(&["add", "--", "Bracket.sc"]).unwrap();
    git.text(&["commit", "-qm", "incoming change"]).unwrap();
    git.text(&["checkout", "-q", "main"]).unwrap();
    let moved_tree = git
        .tree_from(Some(&tip), &[("Bracket.sc".into(), Some(b"current\n".to_vec()))])
        .unwrap();
    let moved = git.commit_object(&moved_tree, &[tip], "current change").unwrap();
    let target_tip = git.ref_target(&target).unwrap();
    git.text(&["update-ref", &target, &moved, &target_tip.unwrap()]).unwrap();

    let live: WriteAdmission = Arc::new(|| true);
    let started = command::execute_window_write(
            &session,
            &human,
            "work_item.integrate",
            &json!({"source": "conflict", "target": target, "item": ticket}),
            &live,
        )
        .expect("a window record write")
        .unwrap();
    let id = started["integrationId"].as_str().expect("a conflict checkpoint").to_string();
    let checkpoint = git.private("worktrees").unwrap().join(format!("{id}.json"));
    assert!(checkpoint.exists(), "the conflicting integration recorded its checkpoint");
    let refs = || git.text(&["show-ref"]).unwrap();
    let before_refs = refs();
    intcad_project::work_items::action::reset_test_admission_checks();
    let cancelled = command::execute_window_write(
            &session,
            &human,
            "work_item.integrate_cancel",
            &json!({"integrationId": id}),
            &live,
        )
        .expect("a window record write")
        .unwrap();
    assert_eq!(cancelled["cancelled"], true, "{cancelled}");
    assert!(!checkpoint.exists(), "a cancelled integration kept its checkpoint");
    assert_eq!(refs(), before_refs, "cancelling moved a ref");
    assert!(intcad_project::work_items::action::test_admission_checks() > 0);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn an_agent_edit_needs_the_revision_it_read() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let created = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap();
    let id = created["item"]["id"].as_str().unwrap().to_string();
    let refused = command::execute(
        &mut session,
        &agent,
        "work_item.edit",
        &json!({"id": id, "title": "Agent revision"}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("an agent edit needs the revision it read"),
        "{refused}"
    );
    let edited = command::execute(
        &mut session,
        &agent,
        "work_item.edit",
        &json!({"id": id, "title": "Agent revision", "seen": created["commit"]}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(edited["item"]["title"], "Agent revision");
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn titles_and_reasons_cannot_inject_work_item_trailers() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    for host in [&human, &agent] {
        let refused = command::execute(
            &mut session,
            host,
            "work_item.create",
            &json!({"kind": "ticket", "title": "Bracket\n\nWork-Items-Actor: mallory"}),
        )
        .unwrap()
        .unwrap_err();
        assert!(
            refused
                .to_string()
                .contains("a commit message cannot contain Work-Items trailers"),
            "{refused}"
        );
    }
    let created = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "ticket", "title": "Bracket"}),
    )
    .unwrap()
    .unwrap();
    let id = created["item"]["id"].as_str().unwrap().to_string();
    let seen = created["commit"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let reference = format!("refs/heads/task/{id}");
    for host in [&human, &agent] {
        let refused = command::execute(
            &mut session,
            host,
            "work_item.edit",
            &json!({
                "id": id, "seen": seen,
                "why": "the bracket is stiff\n\nWork-Items-Actor: mallory"
            }),
        )
        .unwrap()
        .unwrap_err();
        assert!(
            refused
                .to_string()
                .contains("a commit message cannot contain Work-Items trailers"),
            "{refused}"
        );
    }
    assert_eq!(
        git.resolve(&reference).unwrap(),
        seen,
        "a refused message records nothing"
    );

    // Legacy data that already carries such a line stays readable.
    let mut legacy = intcad_project::work_items::Item::new(
        "legacy-trailer".into(),
        "ticket",
        "Old title\n\nWork-Items-Actor: mallory".into(),
    );
    legacy.key = Some("T09".into());
    let bytes = intcad_project::work_items::format::item_bytes(&legacy).unwrap();
    let tree = git
        .tree_from(
            Some(&seen),
            &[(intcad_project::work_items::Item::path(&legacy.id), Some(bytes))],
        )
        .unwrap();
    let tip = git
        .commit_object(&tree, &[seen.clone()], "legacy record\n")
        .unwrap();
    git
        .text(&["update-ref", "refs/heads/task/legacy-trailer", &tip])
        .unwrap();
    let inspected = command::execute(
        &mut session,
        &human,
        "work_item.inspect",
        &json!({"id": "legacy-trailer"}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(inspected["item"]["title"], legacy.title);
    let _ = intcad_project::work_items::WorkItems::open(&path)
        .unwrap()
        .load("legacy-trailer")
        .unwrap();
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn edit_refuses_a_goal_delivery_target() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let goal = command::execute(
        &mut session,
        &human,
        "work_item.create",
        &json!({"kind": "goal", "title": "Ship the bracket"}),
    )
    .unwrap()
    .unwrap();
    let id = goal["item"]["id"].as_str().unwrap();
    let refused = command::execute(
        &mut session,
        &human,
        "work_item.edit",
        &json!({"id": id, "goal": {"deliveryTarget": "refs/heads/main"}}),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("`goal` is not a work_item.edit parameter"),
        "{refused}"
    );
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn panel_undo_and_one_file_restore_name_the_person_and_refuse_an_agent() {
    use intcad_project::work_items::{
        deliver,
        panel::{DeliveryChange, DeliveryChangeOutcome as Outcome, DeliveryVersion},
    };
    let mut undo = DeliveryChangeFixture::new(&[]);
    let view = undo.preview(DeliveryChange::Undo).unwrap();
    let completion = undo.confirm(&view.id, Some(1), true).unwrap().run();
    let Outcome::Recorded { commit, .. } =
        undo.panel.complete_delivery_change_confirmation(&undo.host, completion)
    else {
        panic!("expected a recorded undo")
    };
    let message = undo
        .git
        .text(&["show", "-s", "--format=%B", &commit])
        .unwrap();
    assert!(message.contains("Work-Items-Reverts: "), "{message}");
    assert_eq!(
        intcad_project::work_items::actor_of_commit(&message),
        Some(human_actor("reviewer"))
    );
    let history = deliver::history(&undo.root, &undo.item, CHANGE_TARGET, &commit).unwrap();
    assert!(
        history.receipts.iter().any(|receipt| receipt.undone),
        "{history:?}"
    );

    let mut agent_undo = DeliveryChangeFixture::new(&[]);
    agent_undo.host.agent = Some("claude".into());
    let refused = agent_undo.preview(DeliveryChange::Undo).unwrap_err();
    let Outcome::Refused { error, .. } = refused else {
        panic!("an agent must not undo a delivery")
    };
    assert!(error.contains("only a person can do this"), "{error}");

    let operation = DeliveryChange::Restore {
        version: DeliveryVersion::TargetParent,
        path: CHANGE_FILE.into(),
    };
    let mut restore = DeliveryChangeFixture::new(&[]);
    let view = restore.preview(operation.clone()).unwrap();
    let completion = restore.confirm(&view.id, None, true).unwrap().run();
    let Outcome::Recorded { commit, .. } =
        restore.panel.complete_delivery_change_confirmation(&restore.host, completion)
    else {
        panic!("expected a recorded restore")
    };
    let message = restore
        .git
        .text(&["show", "-s", "--format=%B", &commit])
        .unwrap();
    assert!(
        message.starts_with("Work Items: restore one file from "),
        "{message}"
    );
    assert_eq!(
        intcad_project::work_items::actor_of_commit(&message),
        Some(human_actor("reviewer"))
    );

    let mut agent_restore = DeliveryChangeFixture::new(&[]);
    agent_restore.host.agent = Some("claude".into());
    let refused = agent_restore.preview(operation).unwrap_err();
    let Outcome::Refused { error, .. } = refused else {
        panic!("an agent must not restore a file")
    };
    assert!(error.contains("only a person can do this"), "{error}");
}

#[test]
fn an_agent_panel_comment_is_allowed_and_attributed() {
    use intcad_project::work_items::WorkItems;
    let HistoryPanel { root, git, mut panel, item } = history_panel();
    let git_actor = agent_host("fixture", "claude");
    let task = format!("refs/heads/task/{item}");
    let tip = git.resolve(&task).unwrap();
    panel.submit_comment(&git_actor, &panel.context(), &item, &tip, "agent-comment", "Agent note");
    let reply = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["comment"].clone();
    assert_eq!(reply["status"], "recorded", "{reply}");
    let message = git
        .text(&["show", "-s", "--format=%B", reply["commit"].as_str().unwrap()])
        .unwrap();
    assert_eq!(
        intcad_project::work_items::actor_of_commit(&message),
        Some(agent_actor("fixture", "claude"))
    );
    let event = WorkItems::open(&root)
        .unwrap()
        .events(&item)
        .unwrap()
        .into_iter()
        .find(|event| event.text.as_deref() == Some("Agent note"))
        .unwrap();
    assert_eq!(event.actor, "agent claude for fixture");

    let person = signed_in("fixture");
    let tip = git.resolve(&task).unwrap();
    panel.submit_comment(&person, &panel.context(), &item, &tip, "person-comment", "Person note");
    let reply = serde_json::to_value(panel.snapshot().unwrap()).unwrap()["comment"].clone();
    assert_eq!(reply["status"], "recorded", "{reply}");
    let message = git
        .text(&["show", "-s", "--format=%B", reply["commit"].as_str().unwrap()])
        .unwrap();
    assert_eq!(
        intcad_project::work_items::actor_of_commit(&message),
        Some(human_actor("fixture"))
    );
}

#[test]
#[cfg(feature = "test-support")]
fn a_revoked_contribution_start_creates_no_branch_or_worktree() {
    use intcad_project::work_items::{contribution, action::{WriteAdmission, with_write_admission}};
    use std::sync::Arc;
    let HistoryPanel { root, git, item, .. } = history_panel();
    let folder = root.parent().unwrap().join(format!("revoked-{}", format::new_id()));
    let plan = contribution::plan_contribution(&git, &item, "person", Some(&folder)).unwrap();
    let admission: WriteAdmission = Arc::new(|| false);
    let refused = with_write_admission(&admission, || {
        let scoped = intcad_project::work_items::Git::open(&root).unwrap();
        contribution::start_contribution_checked_at(&scoped, &human_actor("fixture"), &plan, None, || true)
    })
    .unwrap_err();
    assert!(!refused.to_string().is_empty(), "a revoked contribution must refuse");
    assert!(!folder.exists(), "a refused contribution created its folder");
    assert!(!git.text(&["for-each-ref", "--format=%(refname)", "refs/heads/work"]).unwrap().contains(&plan.reference),
        "a refused contribution created its branch");
}

#[test]
#[cfg(feature = "test-support")]
fn a_contribution_start_refuses_a_design_not_in_the_copy() {
    use intcad_project::work_items::contribution;
    let HistoryPanel { root, git, item, .. } = history_panel();
    let folder = root.parent().unwrap().join(format!("missing-design-{}", format::new_id()));
    let plan = contribution::plan_contribution(&git, &item, "person", Some(&folder)).unwrap();
    let refused = contribution::start_contribution_checked_at(
        &git, &human_actor("fixture"), &plan, Some("Missing.sc"), || true,
    )
    .unwrap_err();
    assert!(refused.to_string().contains("recorded design"), "{refused}");
    assert!(!git.text(&["for-each-ref", "--format=%(refname)", "refs/heads/work"]).unwrap().contains(&plan.reference));
}

#[test]
fn an_agent_starts_a_contribution_only_under_its_own_name() {
    use intcad_project::work_items::{contribution, panel::ContributionStartOutcome};
    let HistoryPanel { root, git, mut panel, item } = history_panel();
    let task = format!("refs/heads/task/{item}");
    let tip = git.resolve(&task).unwrap();
    let context = panel.context();
    let agent = agent_host("fixture", "claude");
    let refused_folder = root.parent().unwrap().join(format!("agent-refused-{}", format::new_id()));
    let refused = panel
        .begin_contribution_start(
            &agent,
            &context,
            &item,
            "agent work",
            refused_folder.to_str().unwrap(),
            &tip,
            "agent-refused",
        )
        .err()
        .expect("the wrong label must be refused");
    assert!(
        refused.contains("an agent starts a contribution under its own name"),
        "{refused}"
    );
    assert!(!refused_folder.exists());
    assert!(!git
        .text(&["for-each-ref", "--format=%(refname)", "refs/heads/work"])
        .unwrap()
        .contains("agent-refused"));

    let plan = contribution::plan_contribution(
        &git,
        &item,
        "agent work",
        Some(&refused_folder),
    )
    .unwrap();
    let inner = contribution::start_contribution(
        &git,
        &agent_actor("fixture", "claude"),
        &plan,
    )
    .unwrap_err();
    assert!(
        inner.to_string().contains("an agent starts a contribution under its own name"),
        "{inner}"
    );
    assert!(!refused_folder.exists());
    assert!(!git
        .text(&["for-each-ref", "--format=%(refname)", "refs/heads/work"])
        .unwrap()
        .contains(&plan.reference));

    let agent_folder = root.parent().unwrap().join(format!("agent-own-{}", format::new_id()));
    let job = panel
        .begin_contribution_start(
            &agent,
            &context,
            &item,
            "claude",
            agent_folder.to_str().unwrap(),
            &tip,
            "agent-own",
        )
        .unwrap();
    let ContributionStartOutcome::Started { started, .. } =
        panel.complete_contribution_start(job.run())
    else {
        panic!("an agent starts a contribution under its own name")
    };
    let message = git
        .text(&["show", "-s", "--format=%B", &started.start_commit])
        .unwrap();
    assert!(
        message.contains("IntCAD-Contribution-Label: claude"),
        "{message}"
    );
    assert_eq!(
        intcad_project::work_items::actor_of_commit(&message),
        Some(agent_actor("fixture", "claude"))
    );
    git.worktree_remove(&agent_folder).unwrap();

    let person_folder = root.parent().unwrap().join(format!("person-any-{}", format::new_id()));
    let person = signed_in("fixture");
    let job = panel
        .begin_contribution_start(
            &person,
            &context,
            &item,
            "person work",
            person_folder.to_str().unwrap(),
            &tip,
            "person-any",
        )
        .unwrap();
    let ContributionStartOutcome::Started { started, .. } =
        panel.complete_contribution_start(job.run())
    else {
        panic!("a person may choose any contribution label")
    };
    let message = git
        .text(&["show", "-s", "--format=%B", &started.start_commit])
        .unwrap();
    assert!(
        message.contains("IntCAD-Contribution-Label: person work"),
        "{message}"
    );
    assert_eq!(
        intcad_project::work_items::actor_of_commit(&message),
        Some(human_actor("fixture"))
    );
    git.worktree_remove(&person_folder).unwrap();
}

#[test]
fn remote_only_item_inspect_reads_events_from_the_fetched_tip() {
    let (path, mut session) = project();
    let host = signed_in("fixture");
    let created = command::execute(
        &mut session, &host, "work_item.create",
        &json!({"kind":"ticket","title":"Recorded elsewhere"}),
    ).unwrap().unwrap();
    let item = created["item"]["id"].as_str().unwrap().to_string();
    let recorded = command::execute(
        &mut session, &host, "work_item.comment",
        &json!({"id":item, "actor":"alice", "text":"Only the fetched tip holds this."}),
    ).unwrap().unwrap();
    let tip = recorded["commit"].as_str().unwrap().to_string();
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let local = format!("refs/heads/task/{item}");
    let fetched = format!("refs/remotes/origin/task/{item}");
    git.text(&["update-ref", &fetched, &tip]).unwrap();
    assert_eq!(git.ref_target(&local).unwrap(), Some(tip.clone()));
    git.text(&["update-ref", "-d", &local]).unwrap();
    assert_eq!(git.ref_target(&local).unwrap(), None);

    let inspected = command::execute(
        &mut session, &host, "work_item.inspect", &json!({"id":item}),
    ).unwrap().unwrap();
    assert_eq!(inspected["item"]["id"], item.as_str());
    let events = inspected["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["type"], "comment");
    assert_eq!(events[0]["text"], "Only the fetched tip holds this.");
    assert_eq!(inspected["tips"][0]["ref"], fetched.as_str());
}

#[test]
fn task_mutations_refuse_a_checked_out_task_branch() {
    use intcad_project::work_items::{Git, WorkItems, action};

    let (path, mut session) = project();
    let host = signed_in("fixture");
    let created = command::execute(
        &mut session, &host, "work_item.create",
        &json!({"kind":"ticket","title":"Open elsewhere"}),
    ).unwrap().unwrap();
    let item = created["item"]["id"].as_str().unwrap().to_string();
    let reference = format!("refs/heads/task/{item}");
    let git = Git::open(&path).unwrap();
    let tip = git.resolve(&reference).unwrap();
    let tree = git.commit_tree(&tip).unwrap();
    git.text(&["checkout", "-q", &format!("task/{item}")]).unwrap();
    assert_eq!(git.text(&["symbolic-ref", "HEAD"]).unwrap(), reference);
    assert!(git.status().unwrap().is_empty());

    let comment = command::execute(
        &mut session, &host, "work_item.comment",
        &json!({"id":item, "actor":"alice", "text":"Do not record this while open"}),
    );
    let edit = command::execute(
        &mut session, &host, "work_item.edit",
        &json!({"id":item, "title":"Changed while open", "seen":tip}),
    );
    let check = command::execute(
        &mut session, &host, "work_item.check",
        &json!({"item":item, "actor":"alice", "paths":["Bracket.sc"], "result":"manual"}),
    );
    for refused in [comment, edit, check] {
        let error = refused.unwrap().unwrap_err().to_string();
        assert!(error.contains("checked out"), "{error}");
        assert!(error.contains("switch off the task branch"), "{error}");
        assert_eq!(git.ref_target(&reference).unwrap(), Some(tip.clone()));
        assert_eq!(git.resolve("HEAD").unwrap(), tip);
        assert_eq!(git.text(&["write-tree"]).unwrap(), tree);
        assert_eq!(git.commit_tree(&tip).unwrap(), tree);
        assert!(git.status().unwrap().is_empty());
        {
            let _writer = action::Writer::begin(&git).expect("the open task branch stays clean");
        }
    }
    let store = WorkItems::open(&path).unwrap();
    assert!(store.events_at(&item, &tip).unwrap().is_empty(), "a refused mutation records no event");

    git.text(&["checkout", "-q", "main"]).unwrap();
    let owner = Temp::new("linked");
    let linked = owner.join("checkout");
    git.text(&["worktree", "add", "-q", linked.to_str().unwrap(), &format!("task/{item}")]).unwrap();
    let error = command::execute(
        &mut session, &host, "work_item.comment",
        &json!({"id":item, "actor":"alice", "text":"Owned by the linked checkout"}),
    ).unwrap().unwrap_err().to_string();
    assert!(error.contains("another worktree"), "{error}");
    assert_eq!(git.ref_target(&reference).unwrap(), Some(tip));
    assert!(Git::open(&linked).unwrap().status().unwrap().is_empty());
    git.text(&["worktree", "remove", "--force", linked.to_str().unwrap()]).unwrap();
}

/// A window create and the links its recorded item carries.
fn window_create(
    session: &Session, host: &Host, goal: &str, body: serde_json::Value,
) -> Result<Vec<(String, String)>, solidcraft_engine::EngineError> {
    let admission: intcad_project::work_items::action::WriteAdmission = std::sync::Arc::new(|| true);
    let created = command::execute_window_create(session, host, &body, goal, None, &admission)?;
    Ok(created["item"]["links"]
        .as_array()
        .expect("a created item lists its links")
        .iter()
        .map(|link| (link["rel"].as_str().unwrap().to_owned(), link["id"].as_str().unwrap().to_owned()))
        .collect())
}

#[test]
fn a_window_create_accepts_a_parent_link_that_names_its_own_goal() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let goal = command::execute(
        &mut session, &human, "work_item.create", &json!({"kind": "goal", "title": "Bracket goal"}),
    )
    .unwrap()
    .unwrap()["item"]["id"].as_str().unwrap().to_string();
    let parent = vec![("parent".to_string(), goal.clone())];

    // The window supplies the goal: a create that names no parent is recorded under it.
    let plain = window_create(&session, &agent, &goal, json!({"kind": "ticket", "title": "Plain"})).unwrap();
    assert_eq!(plain, parent);

    // Naming that same goal says nothing new. It is accepted and recorded exactly once.
    let before = git.text(&["show-ref"]).unwrap().lines().count();
    let named = window_create(&session, &agent, &goal, json!({"kind": "ticket", "title": "Named",
        "links": [{"rel": "parent", "id": goal}]}))
    .unwrap();
    assert_eq!(named, plain, "the redundant parent link changed what was recorded");
    assert_eq!(git.text(&["show-ref"]).unwrap().lines().count(), before + 1, "one ticket was recorded");

    // Said twice, it is still one parent; other links keep their place before it.
    let twice = window_create(&session, &agent, &goal, json!({"kind": "ticket", "title": "Twice",
        "links": [{"rel": "parent", "id": goal}, {"rel": "requires", "id": "elsewhere"}, {"rel": "parent", "id": goal}]}))
    .unwrap();
    let with_other = window_create(&session, &agent, &goal, json!({"kind": "ticket", "title": "Other",
        "links": [{"rel": "requires", "id": "elsewhere"}]}))
    .unwrap();
    assert_eq!(twice, with_other);
    assert_eq!(twice.iter().filter(|(rel, _)| rel == "parent").collect::<Vec<_>>(), [&parent[0]]);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn a_window_create_refuses_a_parent_link_that_names_anything_else() {
    let (path, mut session) = project();
    let human = signed_in("alice");
    let agent = agent_host("alice", "claude");
    let git = intcad_project::work_items::Git::open(&path).unwrap();
    let mut goal = |title: &str| {
        command::execute(&mut session, &human, "work_item.create", &json!({"kind": "goal", "title": title}))
            .unwrap()
            .unwrap()["item"]["id"].as_str().unwrap().to_string()
    };
    let (bound, other) = (goal("Bracket goal"), goal("Another goal"));
    let before = git.text(&["show-ref"]).unwrap();
    for links in [
        json!([{"rel": "parent", "id": other}]),
        // Naming the window's goal as well does not make another parent acceptable.
        json!([{"rel": "parent", "id": bound}, {"rel": "parent", "id": other}]),
        json!([{"rel": "parent", "id": "no-such-item"}]),
    ] {
        let refused = window_create(&session, &agent, &bound,
            json!({"kind": "ticket", "title": "Elsewhere", "links": links.clone()}))
        .expect_err("a parent the window did not supply is refused");
        assert!(matches!(refused, solidcraft_engine::EngineError::BadParams { .. }), "{links}: {refused}");
        assert_eq!(git.text(&["show-ref"]).unwrap(), before, "{links}: a refused create moved a ref");
    }
    std::fs::remove_dir_all(path).unwrap();
}
