//! Real-Git fixtures for gated goal closure and delivery: the gate's verdict, the actor a
//! record names, and the delivery target a person chooses.

mod common;

use common::Temp;
use std::process::Command;

use intcad_project::command;
use intcad_project::project::tickets::{Host, Person};
use intcad_project::work_items::{
    Actor, Check, CheckResult, CreateDraft, Event, Git, Item, Link, WorkItems, close_goal,
    deliver_goal_checked, format, gate, kinds,
};
use serde_json::{Value, json};
use solidcraft_engine::Session;

const GOAL: &str = "goal-1";
const VOLUME: &str = "requirement-1";
const ENVELOPE: &str = "requirement-2";
const TICKET: &str = "ticket-1";

struct Project {
    git: Git,
    base: String,
    store: WorkItems,
    // Fields drop in declaration order; the folder outlives the Git handle and store.
    root: Temp,
}

impl Project {
    fn new(label: &str) -> Self {
        let root = Temp::new(&format!("closure-{label}"));
        let run = |args: &[&str]| {
            let output = Command::new("git")
                .current_dir(&root)
                .args(args)
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env_remove("GIT_INDEX_FILE")
                .env("LC_ALL", "C")
                .output()
                .expect("git runs");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        run(&["init", "-q", "-b", "main", "."]);
        run(&["config", "user.name", "Closure Test"]);
        run(&["config", "user.email", "closure@example.invalid"]);
        run(&["config", "gc.auto", "0"]);
        run(&["config", "maintenance.auto", "false"]);
        std::fs::write(root.join("Bracket.sc"), box_design(20, 30, 40)).unwrap();
        intcad_project::project::attach(&root.join("Bracket.sc")).unwrap();
        run(&["add", "-A"]);
        run(&["commit", "-q", "-m", "baseline"]);
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let store = WorkItems::open(&root).unwrap();
        Self {
            root,
            git,
            base,
            store,
        }
    }

    /// A task branch from `parent` holding one definition.
    fn task(&self, id: &str, parent: &str, item: &Item, trailers: &str) -> String {
        self.task_bytes(
            id,
            parent,
            &[(
                Item::path(&item.id),
                Some(format::item_bytes(item).unwrap()),
            )],
            trailers,
        )
    }

    fn task_bytes(
        &self,
        id: &str,
        parent: &str,
        changes: &[(String, Option<Vec<u8>>)],
        trailers: &str,
    ) -> String {
        let ref_name = format!("refs/heads/task/{id}");
        let old = self
            .git
            .ref_target(&ref_name)
            .unwrap()
            .unwrap_or_else(|| "0".repeat(40));
        let tree = self.git.tree_from(Some(parent), changes).unwrap();
        let commit = self
            .git
            .commit_object(
                &tree,
                &[parent.to_string()],
                &message("Work Items: create", trailers),
            )
            .unwrap();
        self.git
            .text(&["update-ref", &ref_name, &commit, &old])
            .unwrap();
        commit
    }

    fn advance(
        &self,
        id: &str,
        changes: &[(String, Option<Vec<u8>>)],
        subject: &str,
        trailers: &str,
    ) -> String {
        let ref_name = format!("refs/heads/task/{id}");
        let tip = self.git.ref_target(&ref_name).unwrap().unwrap();
        let tree = self.git.tree_from(Some(&tip), changes).unwrap();
        let commit = self
            .git
            .commit_object(
                &tree,
                std::slice::from_ref(&tip),
                &message(subject, trailers),
            )
            .unwrap();
        self.git
            .text(&["update-ref", &ref_name, &commit, &tip])
            .unwrap();
        commit
    }

    fn freeze(&self, goal: &str, target: &str) -> intcad_project::work_items::Candidate {
        let mut integration = intcad_project::work_items::Integration::start(
            &self.root,
            &WorkItems::task_ref_for(goal),
            target,
        )
        .unwrap();
        integration
            .finish_review(Some(goal), &human_actor(), "Freeze the delivery review\n")
            .unwrap()
    }

    fn events(&self, item: &str, tip: &str) -> Vec<Event> {
        self.store.events_at(item, tip).unwrap()
    }

    fn closure(&self, tip: &str) -> Event {
        self.events(GOAL, tip)
            .into_iter()
            .find(|event| event.kind == "goal_closure")
            .expect("the goal has a closure event")
    }

    fn receipt(&self, delivery: &intcad_project::work_items::Delivery) -> Event {
        format::parse_event(
            &self
                .git
                .blob(&delivery.commit, &delivery.receipt)
                .unwrap()
                .expect("the delivery commit holds its receipt"),
        )
        .unwrap()
    }
}

fn message(subject: &str, trailers: &str) -> String {
    format!("{subject}\n\n{trailers}")
}

fn human() -> &'static str {
    "Work-Items-Actor: alice\n"
}

fn agent() -> &'static str {
    "Work-Items-Actor: alice\nWork-Items-Agent: claude\n"
}

fn human_actor() -> Actor {
    Actor::human("alice").unwrap()
}

fn agent_actor() -> Actor {
    Actor::agent("alice", "claude").unwrap()
}

/// The admitted window writer: these fixtures exercise the writer itself, which every real
/// window reaches with its live writer check.
fn deliver_checked(
    root: &std::path::Path,
    actor: &Actor,
    goal: &str,
    review: &str,
    target: &str,
) -> Result<intcad_project::work_items::Delivery, intcad_project::work_items::DeliveryError> {
    assert!(actor.is_agent(), "the evidence writer is the Assistant's");
    let live: intcad_project::work_items::action::WriteAdmission = std::sync::Arc::new(|| true);
    intcad_project::work_items::action::with_write_admission(&live, || {
        deliver_goal_checked(root, actor, goal, review, target)
    })
}

fn box_design(length: u32, width: u32, height: u32) -> Vec<u8> {
    let mut design = Session::default();
    design
        .execute(
            "solid.box",
            &json!({"length": length, "width": width, "height": height}),
        )
        .unwrap();
    solidcraft_io::write_design(&design.doc)
}

fn confirmed(id: &str, constraint: kinds::Constraint) -> Item {
    let mut item = Item::new(id.into(), "requirement", "Measured limit".into());
    kinds::set_requirement(
        &mut item,
        &kinds::RequirementSpec {
            state: kinds::RequirementState::Confirmed,
            constraint,
            source: None,
            proposed_by: None,
            confirmed_by: None,
        },
    );
    item
}

fn pending(id: &str, constraint: kinds::Constraint) -> Item {
    let mut item = Item::new(id.into(), "requirement", "Measured limit".into());
    kinds::set_requirement(
        &mut item,
        &kinds::RequirementSpec {
            state: kinds::RequirementState::Pending,
            constraint,
            source: None,
            proposed_by: Some("agent claude for alice".into()),
            confirmed_by: None,
        },
    );
    item
}

fn goal(requires: &[&str], target: Option<&str>) -> Item {
    let mut item = Item::new(GOAL.into(), "goal", "Ship the bracket".into());
    kinds::set_goal(
        &mut item,
        &kinds::GoalSpec {
            delivery_target: target.map(str::to_owned),
            design_path: None,
            removed_requirements: Vec::new(),
        },
    );
    item.links = requires
        .iter()
        .map(|id| Link {
            rel: "requires".into(),
            id: (*id).into(),
            extra: Default::default(),
        })
        .collect();
    item
}

fn ticket(parent: &str) -> Item {
    let mut item = Item::new(TICKET.into(), "ticket", "Rework the bracket".into());
    item.links.push(Link {
        rel: "parent".into(),
        id: parent.into(),
        extra: Default::default(),
    });
    item
}

fn envelope(limit: [f64; 3]) -> kinds::Constraint {
    kinds::Constraint::Envelope {
        path: "Bracket.sc".into(),
        max_mm: limit,
    }
}

fn volume(limit: f64) -> kinds::Constraint {
    kinds::Constraint::VolumeLimit {
        path: "Bracket.sc".into(),
        max_mm3: limit,
    }
}

/// A passing volume and envelope goal. With a ticket, the goal branch advances on top of the
/// ticket so its tip is an ancestor of the frozen candidate.
fn build_passing(
    project: &Project,
    target: &str,
    with_ticket: bool,
) -> (String, intcad_project::work_items::Candidate) {
    let volume_tip = project.task(
        VOLUME,
        &project.base,
        &confirmed(VOLUME, volume(24_000.0)),
        human(),
    );
    let envelope_tip = project.task(
        ENVELOPE,
        &volume_tip,
        &confirmed(ENVELOPE, envelope([20.0, 30.0, 40.0])),
        human(),
    );
    let goal_tip = project.task(
        GOAL,
        &envelope_tip,
        &goal(&[VOLUME, ENVELOPE], Some(target)),
        human(),
    );
    let goal_tip = if with_ticket {
        let ticket_tip = project.task(TICKET, &goal_tip, &ticket(GOAL), human());
        // The goal branch continues from the ticket tip, so the ticket is an ancestor of the
        // frozen candidate rather than a sibling branch.
        project
            .git
            .text(&[
                "update-ref",
                "refs/heads/task/goal-1",
                &ticket_tip,
                &goal_tip,
            ])
            .unwrap();
        let comment = format::event_bytes(&Event::new(
            "comment",
            "alice".into(),
            Some("the ticket is integrated".into()),
        ))
        .unwrap();
        project.advance(
            GOAL,
            &[(Item::event_path(GOAL, "ticket-integrated"), Some(comment))],
            "Work Items: comment on goal-1",
            human(),
        )
    } else {
        goal_tip
    };
    let candidate = project.freeze(GOAL, target);
    (goal_tip, candidate)
}

#[test]
fn panel_accept_delivery_binds_checks_to_review() {
    let project = Project::new("panel-accept");
    let measured = project.task(VOLUME, &project.base, &confirmed(VOLUME, volume(24_000.0)), human());
    let manual = "surface-finish";
    let manual_tip = project.task(manual, &measured, &confirmed(manual, kinds::Constraint::Manual), human());
    project.task(GOAL, &manual_tip, &goal(&[VOLUME, manual], Some("refs/heads/main")), human());
    let candidate = project.freeze(GOAL, "refs/heads/main");
    let actor = Actor::human("alice").unwrap();
    let accept = |checked: &[String]| intcad_project::work_items::deliver::accept_and_deliver_goal(
        &project.root, &actor, GOAL, &candidate.review, &project.base, checked,
    );
    for checked in [vec![], vec![manual.into(), manual.into()], vec![manual.into(), VOLUME.into()]] {
        assert!(accept(&checked).is_err(), "only the exact manual check set can be accepted: {checked:?}");
        assert_eq!(project.git.resolve("main").unwrap(), project.base);
    }
    let accepted = accept(&[manual.into()]).unwrap();
    let receipt = project.receipt(&accepted);
    assert_eq!(receipt.extra.get("acceptance").and_then(|value| value["review"].as_str()), Some(candidate.review.as_str()),
        "panel_accept_delivery: the delivery receipt names the exact human review");
    assert_eq!(receipt.extra["acceptance"]["candidate_tree"], candidate.tree);
    assert_eq!(receipt.extra["acceptance"]["reviewer"], actor.label());
    assert_eq!(receipt.extra["acceptance"]["checked"], json!([manual]));
    assert!(receipt.extra["acceptance"]["verdicts"].as_array().unwrap().iter()
        .any(|row| row["id"] == VOLUME && row["verdict"] == "pass" && row["check"]["measured"].is_number()));
    assert_eq!(project.git.tree_from(Some(&accepted.commit), &[(accepted.receipt, None)]).unwrap(), candidate.tree);
}

#[test]
fn panel_delivery_result_keeps_recorded_checks_and_refuses_unavailable_evidence() {
    use intcad_project::work_items::{deliver::{accept_and_deliver_goal, latest_receipt_for_tip}, panel::delivery_evidence};
    let project = Project::new("delivery-result-readback");
    let measured = project.task(VOLUME, &project.base, &confirmed(VOLUME, volume(24_000.0)), human());
    let manual = "surface-finish";
    let manual_tip = project.task(manual, &measured, &confirmed(manual, kinds::Constraint::Manual), human());
    let unchecked = "colour";
    let pending_tip = project.task(unchecked, &manual_tip, &pending(unchecked, kinds::Constraint::Manual), human());
    project.task(GOAL, &pending_tip, &goal(&[VOLUME, manual, unchecked], Some("refs/heads/main")), human());
    let frozen = project.freeze(GOAL, "refs/heads/main");
    let actor = Actor::human("alice").unwrap();
    let delivered = accept_and_deliver_goal(&project.root, &actor, GOAL, &frozen.review, &project.base, &[manual.into()]).unwrap();
    let read = |tip: &str| {
        let receipt = latest_receipt_for_tip(&project.git, GOAL, "refs/heads/main", tip).unwrap().unwrap();
        serde_json::to_value(delivery_evidence(&project.git, GOAL, &receipt)).unwrap()
    };
    let evidence = read(&delivered.commit);
    assert_eq!(evidence["reviewer"], "alice");
    let rows = evidence["rows"].as_array().unwrap();
    assert!(rows.iter().any(|row| row["kind"] == "measured" && row["measured"] == 24_000.0));
    assert!(rows.iter().any(|row| row["kind"] == "accepted"));
    assert!(rows.iter().any(|row| row["kind"] == "unchecked"));

    // Independently valid delivery receipts can still lack usable evidence.
    let mut event = project.receipt(&delivered);
    let acceptance = event.extra.remove("acceptance").unwrap();
    let parents = project.git.text(&["show", "-s", "--format=%P", &delivered.commit]).unwrap();
    let parents: Vec<_> = parents.split_whitespace().map(str::to_owned).collect();
    let record = |event: &Event| {
        let tree = project.git.tree_from(Some(&frozen.tree), &[
            (delivered.receipt.clone(), Some(format::event_bytes(event).unwrap())),
        ]).unwrap();
        project.git.commit_object(&tree, &parents, &format!("Test delivered evidence\n\n{}", actor.trailers())).unwrap()
    };
    assert!(read(&record(&event)).is_null(), "older receipts have no verified evidence");
    event.extra.insert("acceptance".into(), json!("unreadable"));
    assert!(read(&record(&event)).is_null(), "malformed acceptance must not be used");
    event.extra.insert("acceptance".into(), acceptance);
    event.extra.get_mut("acceptance").unwrap()["candidate_tree"] = json!("stale-tree");
    assert!(read(&record(&event)).is_null(), "evidence for another candidate must not be used");
}

#[test]
fn panel_accept_delivery_child_cannot_use_legacy_delivery() {
    use intcad_project::work_items::{Confirm, deliver::deliver};
    let project = Project::new("child-delivery");
    let limit = project.task(VOLUME, &project.base, &confirmed(VOLUME, volume(1.0)), human());
    let goal_tip = project.task(GOAL, &limit, &goal(&[VOLUME], Some("refs/heads/main")), human());
    let child = "child";
    let mut ticket = Item::new(child.into(), "ticket", "Child ticket".into());
    ticket.links.push(Link { rel: "parent".into(), id: GOAL.into(), extra: Default::default() });
    let child_tip = project.task(child, &goal_tip, &ticket, human());
    let candidate = project.freeze(child, "refs/heads/main");
    let confirm = Confirm { item: child.into(), review: candidate.review, source: child_tip, target: project.base.clone(),
        target_ref: "refs/heads/main".into(), candidate: candidate.tree };
    let result = deliver(&project.root, &confirm, &human_actor(), "approved");
    let error = result.expect_err("panel_accept_delivery: a child cannot publish the goal's inherited measured miss");
    assert_eq!(error.to_string(), "This ticket is part of the goal ‘Ship the bracket’. Merge it into the goal, then accept the goal.");
    assert_eq!(project.git.resolve("main").unwrap(), project.base);
}

#[test]
fn panel_accept_delivery_parentless_ticket_cannot_deliver_a_goal_copy() {
    use intcad_project::work_items::{Confirm, deliver::deliver};
    let project = Project::new("parentless-goal-copy");
    let goal_tip = project.task(GOAL, &project.base, &goal(&[], Some("refs/heads/main")), human());
    let ticket = Item::new("t01".into(), "ticket", "Rework the bracket".into());
    let ticket_tip = project.task("t01", &goal_tip, &ticket, human());
    let candidate = project.freeze("t01", "refs/heads/main");
    assert!(project.git.blob(&candidate.tree, &Item::path(GOAL)).unwrap().is_some(),
        "the fixture's ticket copy carries the goal definition");
    let confirm = Confirm { item: "t01".into(), review: candidate.review, source: ticket_tip.clone(),
        target: project.base.clone(), target_ref: "refs/heads/main".into(), candidate: candidate.tree };
    let error = deliver(&project.root, &confirm, &human_actor(), "approved")
        .expect_err("panel_accept_delivery: a parentless copy of the goal cannot deliver the goal's work");
    assert!(error.to_string().contains("Ship the bracket"), "{error}");
    assert_eq!(project.git.resolve("main").unwrap(), project.base, "the refusal wrote nothing");
    assert_eq!(project.git.resolve("refs/heads/task/t01").unwrap(), ticket_tip);
}

#[test]
fn panel_accept_delivery_reparented_ticket_cannot_deliver_a_goal_copy() {
    use intcad_project::work_items::{Confirm, deliver::deliver};
    let project = Project::new("reparented-goal-copy");
    let goal_tip = project.task(GOAL, &project.base, &goal(&[], Some("refs/heads/main")), human());
    project.task(TICKET, &goal_tip, &ticket(GOAL), human());
    let mut detached = ticket(GOAL);
    detached.links.clear();
    let ticket_tip = project.advance(TICKET,
        &[(Item::path(TICKET), Some(format::item_bytes(&detached).unwrap()))],
        "Work Items: remove the parent", human());
    let candidate = project.freeze(TICKET, "refs/heads/main");
    let confirm = Confirm { item: TICKET.into(), review: candidate.review, source: ticket_tip.clone(),
        target: project.base.clone(), target_ref: "refs/heads/main".into(), candidate: candidate.tree };
    let error = deliver(&project.root, &confirm, &human_actor(), "approved")
        .expect_err("panel_accept_delivery: removing the parent link cannot let the goal's copy leave");
    assert!(error.to_string().contains("Ship the bracket"), "{error}");
    assert_eq!(project.git.resolve("main").unwrap(), project.base);
    assert_eq!(project.git.resolve(&WorkItems::task_ref_for(TICKET)).unwrap(), ticket_tip);
}

#[test]
fn panel_accept_delivery_goal_cannot_use_legacy_delivery() {
    use intcad_project::work_items::{Confirm, deliver::deliver};
    let project = Project::new("goal-legacy-delivery");
    let goal_tip = project.task(GOAL, &project.base, &goal(&[], Some("refs/heads/main")), human());
    let candidate = project.freeze(GOAL, "refs/heads/main");
    let confirm = Confirm { item: GOAL.into(), review: candidate.review, source: goal_tip.clone(),
        target: project.base.clone(), target_ref: "refs/heads/main".into(), candidate: candidate.tree };
    let error = deliver(&project.root, &confirm, &human_actor(), "approved")
        .expect_err("panel_accept_delivery: a goal is delivered only through its acceptance page");
    assert!(error.to_string().contains("acceptance"), "{error}");
    assert_eq!(project.git.resolve("main").unwrap(), project.base);
    assert_eq!(project.git.resolve(&WorkItems::task_ref_for(GOAL)).unwrap(), goal_tip);
}

#[test]
fn panel_accept_delivery_standalone_ticket_still_delivers() {
    use intcad_project::work_items::{Confirm, deliver::deliver};
    let project = Project::new("standalone-ticket");
    let ticket = Item::new("t01".into(), "ticket", "Rework the bracket".into());
    let ticket_tip = project.task("t01", &project.base, &ticket, human());
    let candidate = project.freeze("t01", "refs/heads/main");
    let confirm = Confirm { item: "t01".into(), review: candidate.review, source: ticket_tip,
        target: project.base.clone(), target_ref: "refs/heads/main".into(), candidate: candidate.tree };
    let delivery = deliver(&project.root, &confirm, &human_actor(), "approved").unwrap();
    assert_eq!(project.git.resolve("main").unwrap(), delivery.commit, "a task made from the destination still delivers");
    assert_eq!(project.git.tree_from(Some(&delivery.commit), &[(delivery.receipt.clone(), None)]).unwrap(),
        confirm.candidate);
    let receipt = format::parse_event(&project.git.blob(&delivery.commit, &delivery.receipt).unwrap().unwrap()).unwrap();
    assert_eq!(receipt.extra["source"], confirm.source, "the receipt names the delivered task version");
}

#[test]
fn panel_accept_delivery_goal_work_refusal_is_plain_text() {
    use intcad_project::work_items::panel::Panel;
    let project = Project::new("goal-work-plain-text");
    let goal_tip = project.task(GOAL, &project.base, &goal(&[], Some("refs/heads/main")), human());
    let ticket = Item::new("t01".into(), "ticket", "Rework the bracket".into());
    project.task("t01", &goal_tip, &ticket, human());
    let host = Host { enabled: true, account: Some(Person {
        account: "alice".into(), name: "Alice".into(),
    }), ..Default::default() };
    let mut panel = Panel::default();
    panel.observe(Some(&project.root));
    let context = panel.context();
    assert!(panel.open(&context, "t01"));
    if let Some(job) = panel.take_read_job() {
        assert!(panel.complete_read(job.run()));
    }
    panel.start_delivery(&host, &context, "refs/heads/main", &project.base).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let review = view["comparison"]["id"].as_str().unwrap().to_string();
    panel.prepare_comparison(&host, &context, &review).unwrap();
    let view = serde_json::to_value(panel.snapshot().unwrap()).unwrap();
    let tree = view["comparison"]["candidate"]["tree"].as_str().unwrap();
    let failure = panel.confirm_delivery_failure(&host, &context, &review, &project.base, tree)
        .expect_err("panel_accept_delivery: the page refuses the same goal work the writer refuses");
    let (summary, next) = failure.error.localized(false);
    assert_eq!(summary, "This change includes work of the goal \u{2068}Ship the bracket\u{2069} that has not been accepted.");
    assert_eq!(next, "Add it to the goal, then accept the goal.");
    assert_eq!(failure.error.situation().code(), "refused", "{}", failure.error.details());
    assert!(failure.error.details().contains("Ship the bracket"), "{:?}", failure.error.details());
    assert_eq!(project.git.resolve("main").unwrap(), project.base);
}

#[test]
fn panel_accept_delivery_refuses_a_warning_in_the_locked_task_ref_scan() {
    let project = Project::new("panel-accept-strict-refs");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    std::fs::write(project.root.join(".git/refs/heads/task/unreadable"), "a broken ref\n").unwrap();
    let result = intcad_project::work_items::deliver::accept_and_deliver_goal(
        &project.root, &Actor::human("alice").unwrap(), GOAL, &candidate.review, &project.base, &[],
    );
    assert!(result.is_err(), "panel_accept_delivery: an incomplete task ref list cannot authorize delivery");
    assert_eq!(project.git.resolve("main").unwrap(), project.base);
}

#[test]
fn panel_accept_delivery_refuses_a_moved_source_or_destination_and_a_dirty_checkout() {
    use intcad_project::work_items::deliver::accept_and_deliver_goal;
    for movement in ["goal", "destination", "dirty"] {
        let project = Project::new(movement);
        let (_, candidate) = build_passing(&project, "refs/heads/main", false);
        let actor = Actor::human("alice").unwrap();
        match movement {
            "goal" => {
                let bytes = format::event_bytes(&Event::new("comment", actor.label(), Some("A new observation".into()))).unwrap();
                project.advance(GOAL, &[(Item::event_path(GOAL, "new-observation"), Some(bytes))], "Move the goal", human());
            }
            "destination" => {
                project.git.text(&["commit", "--allow-empty", "-m", "Move the destination"]).unwrap();
            }
            _ => std::fs::write(project.root.join("Bracket.sc"), b"unrecorded design").unwrap(),
        }
        let before = project.git.resolve("main").unwrap();
        assert!(accept_and_deliver_goal(&project.root, &actor, GOAL, &candidate.review, &project.base, &[]).is_err(),
            "acceptance must refuse a {movement} change");
        assert_eq!(project.git.resolve("main").unwrap(), before);
    }
}

#[test]
fn panel_accept_delivery_refuses_automatic_misses_unsupported_checks_and_open_decisions() {
    use intcad_project::work_items::deliver::accept_and_deliver_goal;
    for blocker in ["miss", "unsupported", "decision"] {
        let project = Project::new(blocker);
        let constraint = match blocker {
            "miss" => volume(1.0),
            "unsupported" => kinds::Constraint::VolumeLimit { path: "Missing.sc".into(), max_mm3: 24_000.0 },
            _ => volume(24_000.0),
        };
        let requirement = project.task(VOLUME, &project.base, &confirmed(VOLUME, constraint), human());
        let goal_tip = project.task(GOAL, &requirement, &goal(&[VOLUME], Some("refs/heads/main")), human());
        let candidate = project.freeze(GOAL, "refs/heads/main");
        if blocker == "decision" {
            project.store.open_decision(&agent_actor(), "Choose the finish", "", &[GOAL.into()], vec![
                kinds::Alternative { id: "current".into(), title: "Current finish".into(), note: String::new(),
                    candidate: Some(candidate.commit.clone()), review: Some(candidate.review.clone()) },
            ]).unwrap();
        }
        let actor = Actor::human("alice").unwrap();
        let result = accept_and_deliver_goal(&project.root, &actor, GOAL, &candidate.review, &project.base, &[]);
        assert!(matches!(result, Err(intcad_project::work_items::DeliveryError::GateBlocked(..))), "{blocker}: {result:?}");
        assert!(accept_and_deliver_goal(&project.root, &actor, GOAL, &candidate.review, &project.base, &[VOLUME.into()]).is_err());
        assert_eq!(project.git.resolve("main").unwrap(), project.base);
        assert_eq!(project.git.resolve(&WorkItems::task_ref_for(GOAL)).unwrap(), goal_tip);
    }
}

fn verdict<'a>(closure: &'a Event, id: &str) -> &'a Value {
    closure.extra["gate"]["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|requirement| requirement["id"] == id)
        .unwrap_or_else(|| panic!("`{id}` is not in the closure gate"))
}

fn measurement(project: &Project, closure_commit: &str, method: &str) -> Check {
    project
        .events(GOAL, closure_commit)
        .into_iter()
        .filter(|event| event.kind == "check_measurement")
        .map(|event| serde_json::from_value::<Check>(event.extra["check"].clone()).unwrap())
        .find(|check| check.inputs.method == method)
        .unwrap_or_else(|| panic!("no `{method}` measurement event"))
}

#[test]
fn panel_delivery_result_an_agent_closes_and_delivers_when_everything_passes() {
    let project = Project::new("agent-passes");
    let (goal_tip, candidate) = build_passing(&project, "refs/heads/main", true);
    let report = gate::evaluate(&project.git, GOAL, &candidate.commit).unwrap();
    assert!(report.satisfied, "{:?}", report.reasons());
    assert_eq!(report.confirmed_requirements, 2);

    let closed = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    assert_eq!(closed.report, report);
    assert_eq!(
        project.git.parents(&closed.commit).unwrap(),
        [goal_tip.as_str()]
    );
    let message = project
        .git
        .text(&["log", "-1", "--format=%B", &closed.commit])
        .unwrap();
    assert!(message.starts_with("Work Items: close goal\n"), "{message}");
    assert!(message.contains("Work-Items-Actor: alice"), "{message}");
    assert!(message.contains("Work-Items-Agent: claude"), "{message}");

    let closure = project.closure(&closed.commit);
    assert_eq!(closure.actor, "agent claude for alice");
    assert_eq!(
        closure.extra["actor_provenance"],
        "agent_reported_unverified"
    );
    assert_eq!(closure.extra["candidate"], json!(candidate.commit));
    assert_eq!(closure.extra["candidate_tree"], json!(candidate.tree));
    assert_eq!(closure.extra["review"], json!(candidate.review));
    assert_eq!(closure.extra["gate"]["satisfied"], json!(true));
    assert_eq!(verdict(&closure, VOLUME)["verdict"], "pass");
    assert_eq!(verdict(&closure, ENVELOPE)["verdict"], "pass");

    let volume_check = measurement(&project, &closed.commit, check::VOLUME_METHOD);
    assert_eq!(volume_check.result, CheckResult::Pass);
    assert_eq!(volume_check.extents_mm, None);
    let envelope_check = measurement(&project, &closed.commit, check::ENVELOPE_METHOD);
    assert_eq!(envelope_check.result, CheckResult::Pass);
    assert_eq!(envelope_check.extents_mm, Some([20.0, 30.0, 40.0]));

    let delivery = deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        &candidate.review,
        &project.base,
    )
    .unwrap();
    assert_eq!(
        project.git.parents(&delivery.commit).unwrap(),
        candidate.parents,
        "the delivery keeps the frozen review's parents"
    );
    let receipt = project.receipt(&delivery);
    assert_eq!(receipt.kind, "delivery");
    assert_eq!(receipt.actor, "agent claude for alice");
    assert_eq!(receipt.extra["decision"], "evidence");
    let mut history = intcad_project::work_items::deliver::latest_receipt_for_tip(
        &project.git, GOAL, "refs/heads/main", &delivery.commit,
    ).unwrap().unwrap();
    let evidence = serde_json::to_value(intcad_project::work_items::panel::delivery_evidence(&project.git, GOAL, &history)).unwrap();
    assert_eq!(evidence["rows"].as_array().map(Vec::len), Some(2),
        "panel_delivery_result: deliver the checks from the matching verified goal closure");
    assert!(evidence["rows"].as_array().unwrap().iter().all(|row| row["kind"] == "measured"), "{evidence}");
    history.event.extra.remove("closure_commit");
    assert!(intcad_project::work_items::panel::delivery_evidence(&project.git, GOAL, &history).is_none(),
        "an unpinned legacy receipt says its evidence is unavailable");
    assert_eq!(receipt.extra["candidate"], json!(candidate.tree));
    assert_eq!(receipt.extra["target_ref"], "refs/heads/main");
    assert_eq!(receipt.extra["source"], json!(goal_tip));
    assert_eq!(
        project.git.ref_target("refs/heads/main").unwrap().unwrap(),
        delivery.commit
    );

    // The typed evidence reader returns the exact frozen candidate the person or agent closed
    // and delivered, with the recorded actor, verdicts, blockers and measurements.
    let evidence = intcad_project::work_items::panel::read_closure_evidence(
        &project.root,
        GOAL,
        &closed.commit,
    )
    .unwrap();
    assert_eq!(evidence.len(), 1);
    let record = &evidence[0];
    assert_eq!(
        record.status,
        intcad_project::work_items::panel::ClosureEvidenceStatus::Verified,
        "{record:?}"
    );
    assert_eq!(record.commit, closed.commit);
    assert_eq!(record.candidate, candidate.commit);
    assert_eq!(record.candidate_tree, candidate.tree);
    assert_eq!(record.review, candidate.review);
    assert_eq!(record.actor, "agent claude for alice");
    assert_eq!(record.actor_provenance, "agent_reported_unverified");
    assert!(record.blockers.is_empty(), "{record:?}");
    assert_eq!(record.verdicts.len(), 2);
    assert!(
        record
            .verdicts
            .iter()
            .all(|verdict| verdict.verdict == "pass"),
        "{record:?}"
    );
    assert_eq!(record.measurements.len(), 2);
    assert!(
        record
            .measurements
            .iter()
            .any(|check| check.inputs.method == check::VOLUME_METHOD),
        "{record:?}"
    );
    assert!(
        record
            .measurements
            .iter()
            .any(|check| check.inputs.method == check::ENVELOPE_METHOD),
        "{record:?}"
    );
}

#[test]
fn closure_evidence_distinguishes_malformed_and_stale_records() {
    use intcad_project::work_items::panel::{ClosureEvidenceStatus, read_closure_evidence};

    let project = Project::new("closure-evidence-status");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    let closed = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let evidence = read_closure_evidence(&project.root, GOAL, &closed.commit).unwrap();
    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0].status, ClosureEvidenceStatus::Verified);

    // A closure event without the gate or verification fields is malformed, never verified.
    let malformed = Event::new("goal_closure", "alice".into(), None);
    let bytes = format::event_bytes(&malformed).unwrap();
    project.advance(
        GOAL,
        &[(Item::event_path(GOAL, "malformed-closure"), Some(bytes))],
        "Work Items: comment on goal-1",
        human(),
    );
    let tip = project
        .git
        .ref_target(&WorkItems::task_ref_for(GOAL))
        .unwrap()
        .unwrap();
    let evidence = read_closure_evidence(&project.root, GOAL, &tip).unwrap();
    assert_eq!(evidence.len(), 2);
    assert!(
        matches!(
            evidence[1].status,
            ClosureEvidenceStatus::Malformed(_)
        ),
        "{evidence:?}"
    );

    // A frozen review that no longer matches its candidate ref is stale, not verified.
    let stale = Project::new("closure-evidence-stale");
    let (_, stale_candidate) = build_passing(&stale, "refs/heads/main", false);
    let stale_closed = close_goal(&stale.root, &agent_actor(), GOAL, &stale_candidate.review).unwrap();
    stale
        .git
        .text(&[
            "update-ref",
            "-d",
            &format!("refs/intcad/candidates/{}", stale_candidate.review),
        ])
        .unwrap();
    let evidence = read_closure_evidence(&stale.root, GOAL, &stale_closed.commit).unwrap();
    assert_eq!(evidence.len(), 1);
    assert!(
        matches!(
            evidence[0].status,
            ClosureEvidenceStatus::Stale(ref reason) if reason.contains("frozen review") || reason.contains("candidate")
        ),
        "{evidence:?}"
    );
}

#[test]
fn foundation_closure_evidence_classifies_a_candidate_read_failure() {
    use intcad_project::work_items::panel::{ClosureEvidenceStatus, read_closure_evidence};

    let project = Project::new("closure-evidence-missing-candidate-object");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    let closed = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let mut event = project.closure(&closed.commit);
    event.extra.insert("candidate".into(), json!("0".repeat(candidate.commit.len())));
    let tip = project.advance(
        GOAL, &[(Item::event_path(GOAL, "bad-candidate"), Some(format::event_bytes(&event).unwrap()))],
        "Record an unreadable candidate claim", human(),
    );
    let evidence = read_closure_evidence(&project.root, GOAL, &tip).unwrap();
    assert!(matches!(evidence[0].status, ClosureEvidenceStatus::Verified), "{evidence:?}");
    assert!(matches!(evidence[1].status, ClosureEvidenceStatus::Malformed(_)), "{evidence:?}");
}

#[test]
fn foundation_closure_evidence_classifies_review_io_failure() {
    use intcad_project::work_items::panel::{ClosureEvidenceStatus, read_closure_evidence};

    let project = Project::new("closure-evidence-review-io");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    let closed = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let directory = project.git.git_dir().join("intcad-work-items/reviews");
    std::fs::rename(&directory, directory.with_extension("saved")).unwrap();
    std::fs::write(&directory, "fixture: no directory here").unwrap();
    let evidence = read_closure_evidence(&project.root, GOAL, &closed.commit).unwrap();
    assert_eq!(evidence.len(), 1, "{evidence:?}");
    assert!(matches!(evidence[0].status, ClosureEvidenceStatus::Stale(_)), "{evidence:?}");
}

#[test]
fn foundation_closure_evidence_keeps_the_classified_carried_merge() {
    use intcad_project::work_items::panel::{ClosureEvidenceStatus, read_closure_evidence};

    let project = Project::new("closure-evidence-carried-merge");
    let (goal_tip, candidate) = build_passing(&project, "refs/heads/main", false);
    let closed = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let side = project.git.commit_object(&project.git.commit_tree(&goal_tip).unwrap(), &[goal_tip], "Side").unwrap();
    let merged = project.git.commit_object(
        &project.git.commit_tree(&closed.commit).unwrap(), &[closed.commit.clone(), side], "Carry closure through a merge",
    ).unwrap();
    let evidence = read_closure_evidence(&project.root, GOAL, &merged).unwrap();
    assert!(evidence.iter().any(|row| row.commit == closed.commit && row.status == ClosureEvidenceStatus::Verified), "{evidence:?}");
    assert!(evidence.iter().any(|row| row.commit == merged && matches!(row.status, ClosureEvidenceStatus::Malformed(_))), "{evidence:?}");
}

/// INT-1639. The Assistant's window work freezes its reviews through the project's own checkout.
/// A person opens the decision from whichever design is open; an editing copy is a linked worktree
/// with a private Git directory of its own, and must still show the reviewed option and record
/// the choice.
#[test]
fn a_decision_reviewed_in_the_project_is_read_and_chosen_from_an_editing_copy() {
    use intcad_project::work_items::panel::decision_option_evidence;

    let project = Project::new("decision-from-copy");
    let requirement_tip = project.task(
        ENVELOPE,
        &project.base,
        &confirmed(ENVELOPE, envelope([20.0, 30.0, 39.0])),
        human(),
    );
    let goal_tip = project.task(
        GOAL,
        &requirement_tip,
        &goal(&[ENVELOPE], Some("refs/heads/main")),
        human(),
    );
    let candidate = project.freeze(GOAL, "refs/heads/main");
    let opened = project
        .store
        .open_decision(
            &agent_actor(),
            "Accept the miss",
            "",
            &[GOAL.to_string(), ENVELOPE.to_string()],
            vec![kinds::Alternative {
                id: "a1".into(),
                title: "Ship anyway".into(),
                candidate: Some(candidate.commit.clone()),
                review: Some(candidate.review.clone()),
                note: "the goal only needs stiffness".into(),
            }],
        )
        .unwrap();
    let decision = opened.item.id.clone();

    let copies = Temp::new("closure-decision-from-copy-copies");
    let copy = copies.join("copy");
    project
        .git
        .text(&["worktree", "add", "--detach", copy.to_str().unwrap(), "refs/heads/main"])
        .unwrap();
    let copy_git = Git::open(&copy).unwrap();
    assert_ne!(
        copy_git.git_dir(),
        project.git.git_dir(),
        "an editing copy has a Git directory of its own"
    );
    let record = format!("intcad-work-items/reviews/{}.json", candidate.review);
    assert!(project.git.git_dir().join(&record).is_file(), "the review was frozen in the project");
    assert!(!copy_git.git_dir().join(&record).exists(), "the copy holds no record of its own");

    for root in [&*project.root, copy.as_path()] {
        let options =
            decision_option_evidence(root, (GOAL, &goal_tip), (&decision, &opened.commit)).unwrap();
        assert_eq!(options.len(), 1, "one option from {}", root.display());
        let evidence = options[0]
            .evidence
            .as_ref()
            .unwrap_or_else(|| panic!("the reviewed option is verified from {}", root.display()));
        assert!(evidence.requirements_current, "from {}", root.display());
        assert_eq!(
            evidence.waiver.as_ref().map(|waiver| waiver.requirements.clone()),
            Some(vec![ENVELOPE.to_string()]),
            "the option may excuse the missed requirement, from {}",
            root.display()
        );
    }

    let chosen = WorkItems::open(&copy)
        .unwrap()
        .choose_decision(
            &human_actor(),
            &decision,
            &opened.commit,
            "a1",
            "the goal only needs stiffness",
            Some(kinds::Waiver {
                candidate_tree: candidate.tree.clone(),
                requirements: vec![ENVELOPE.to_string()],
            }),
        )
        .unwrap();
    let chosen_bytes = project
        .git
        .blob(&chosen.commit, &Item::path(&decision))
        .unwrap()
        .unwrap();
    let choice = kinds::decision(&chosen_bytes)
        .unwrap()
        .choice
        .expect("the person chose from the copy");
    assert_eq!(choice.alternative.as_deref(), Some("a1"));
    assert_eq!(
        choice.waiver.as_ref().map(|waiver| waiver.candidate_tree.as_str()),
        Some(candidate.tree.as_str())
    );
    project
        .git
        .text(&["worktree", "remove", "--force", copy.to_str().unwrap()])
        .unwrap();
}

/// INT-1640. One reviewed design, one option. `open_decision` writes no decision with two
/// alternatives on one frozen review, but an edit of an open decision still can. Neither is then
/// shown as choosable, and neither can be chosen: both would excuse the same thing whatever they
/// are called. The person can still take none of them.
#[test]
fn alternatives_that_share_a_frozen_review_cannot_be_chosen() {
    use intcad_project::work_items::panel::decision_option_evidence;

    let project = Project::new("decision-shared-review");
    let requirement_tip = project.task(
        ENVELOPE,
        &project.base,
        &confirmed(ENVELOPE, envelope([20.0, 30.0, 39.0])),
        human(),
    );
    let goal_tip = project.task(
        GOAL,
        &requirement_tip,
        &goal(&[ENVELOPE], Some("refs/heads/main")),
        human(),
    );
    let candidate = project.freeze(GOAL, "refs/heads/main");
    let on_review = |id: &str, title: &str| kinds::Alternative {
        id: id.into(),
        title: title.into(),
        candidate: Some(candidate.commit.clone()),
        review: Some(candidate.review.clone()),
        note: "the same reviewed design".into(),
    };
    let opened = project
        .store
        .open_decision(
            &agent_actor(),
            "Deliver the taller bracket",
            "",
            &[GOAL.to_string(), ENVELOPE.to_string()],
            vec![on_review("deliver_as_is", "Deliver it as it is")],
        )
        .unwrap();
    let decision = opened.item.id.clone();
    let bytes = project
        .git
        .blob(&opened.commit, &Item::path(&decision))
        .unwrap()
        .unwrap();
    let mut item = format::parse_item(&bytes).unwrap();
    kinds::set_decision(
        &mut item,
        &kinds::DecisionSpec {
            alternatives: vec![
                on_review("deliver_as_is", "Deliver it as it is"),
                on_review("keep_the_limit", "Keep the size limit"),
            ],
            choice: None,
        },
    );
    let edited = project
        .store
        .edit_as(&agent_actor(), &item, Some(&opened.commit), None)
        .unwrap();
    let tip = edited.commit.commit.clone();

    let options =
        decision_option_evidence(&project.root, (GOAL, &goal_tip), (&decision, &tip)).unwrap();
    assert_eq!(options.len(), 2);
    assert!(
        options.iter().all(|option| option.evidence.is_none()),
        "neither alternative is shown as choosable"
    );

    for alternative in ["deliver_as_is", "keep_the_limit"] {
        let error = project
            .store
            .choose_decision(
                &human_actor(),
                &decision,
                &tip,
                alternative,
                "either would excuse it",
                Some(kinds::Waiver {
                    candidate_tree: candidate.tree.clone(),
                    requirements: vec![ENVELOPE.to_string()],
                }),
            )
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "two alternatives name the same frozen review; offer one alternative for each reviewed design"
        );
    }
    assert_eq!(
        project.git.ref_target(&opened.branch).unwrap().unwrap(),
        tip,
        "nothing was recorded"
    );
    let declined = project
        .store
        .decline_decision(&human_actor(), &decision, &tip, "one option for one design")
        .unwrap();
    assert!(declined.recorded, "the person can still take none of them");
}

#[test]
fn panel_delivery_result_an_agent_is_refused_on_a_miss_and_succeeds_after_a_waiver() {
    let project = Project::new("miss-waiver");
    let requirement_tip = project.task(
        ENVELOPE,
        &project.base,
        &confirmed(ENVELOPE, envelope([20.0, 30.0, 39.0])),
        human(),
    );
    let goal_tip = project.task(
        GOAL,
        &requirement_tip,
        &goal(&[ENVELOPE], Some("refs/heads/main")),
        human(),
    );
    let candidate = project.freeze(GOAL, "refs/heads/main");

    let refused = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap_err();
    let text = refused.to_string();
    assert!(
        text.starts_with("the evidence gate is not satisfied; open a decision: "),
        "{text}"
    );
    assert!(
        text.contains(&format!("requirement {ENVELOPE} misses its limit")),
        "{text}"
    );
    assert_eq!(
        project
            .git
            .ref_target("refs/heads/task/goal-1")
            .unwrap()
            .unwrap(),
        goal_tip,
        "a refused closure records nothing"
    );

    // The frozen delivery candidate is the alternative, not a caller's assertion.
    let association = project.store.open_decision(
        &agent_actor(),
        "Accept the miss",
        "",
        std::slice::from_ref(&ENVELOPE.to_string()),
        vec![kinds::Alternative {
            id: "a1".into(),
            title: "Ship anyway".into(),
            candidate: Some(candidate.commit.clone()),
            review: Some(candidate.review.clone()),
            note: "the goal only needs stiffness".into(),
        }],
    );
    assert!(
        association
            .as_ref()
            .map_err(|error| error.to_string())
            .unwrap_err()
            .contains("a frozen review alternative must belong to one of the decision's work items"),
        "{association:?}"
    );

    let opened = project
        .store
        .open_decision(
            &agent_actor(),
            "Accept the miss",
            "",
            &[GOAL.to_string(), ENVELOPE.to_string()],
            vec![kinds::Alternative {
                id: "a1".into(),
                title: "Ship anyway".into(),
                candidate: Some(candidate.commit.clone()),
                review: Some(candidate.review.clone()),
                note: "the goal only needs stiffness".into(),
            }],
        )
        .unwrap();
    let decision = opened.item.id.clone();
    let chosen = project
        .store
        .choose_decision(
            &human_actor(),
            &decision,
            &opened.commit,
            "a1",
            "the goal only needs stiffness",
            Some(kinds::Waiver {
                candidate_tree: candidate.tree.clone(),
                requirements: vec![ENVELOPE.to_string()],
            }),
        )
        .unwrap();
    let chosen_bytes = project
        .git
        .blob(&chosen.commit, &Item::path(&decision))
        .unwrap()
        .unwrap();
    let spec = kinds::decision(&chosen_bytes).unwrap();
    let choice = spec.choice.expect("the person chose");
    assert_eq!(choice.alternative.as_deref(), Some("a1"));
    assert_eq!(
        choice.waiver.as_ref().map(|waiver| waiver.candidate_tree.as_str()),
        Some(candidate.tree.as_str()),
        "the waiver names the review's exact candidate tree"
    );

    let closed = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    assert!(closed.report.satisfied, "{:?}", closed.report.reasons());
    let closure = project.closure(&closed.commit);
    assert_eq!(verdict(&closure, ENVELOPE)["verdict"], "waived");
    assert_eq!(verdict(&closure, ENVELOPE)["decision"], decision);

    let delivery = deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        &candidate.review,
        &project.base,
    )
    .unwrap();
    assert_eq!(project.receipt(&delivery).extra["decision"], "evidence");
    let history = intcad_project::work_items::deliver::latest_receipt_for_tip(
        &project.git, GOAL, "refs/heads/main", &delivery.commit,
    ).unwrap().unwrap();
    let evidence = serde_json::to_value(intcad_project::work_items::panel::delivery_evidence(&project.git, GOAL, &history)).unwrap();
    assert_eq!(evidence["rows"][0]["reason"], "the goal only needs stiffness",
        "panel_delivery_result: read the waiver from the verified decision version");
    assert_eq!(evidence["rows"][0]["actor"], "alice");
}

#[test]
fn panel_delivery_result_does_not_guess_an_unpinned_legacy_closure() {
    let project = Project::new("unpinned-closure");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let delivery = deliver_checked(&project.root, &agent_actor(), GOAL, &candidate.review, &project.base).unwrap();
    let mut event = project.receipt(&delivery);
    assert!(event.extra.remove("closure_commit").is_some(), "the delivery pinned its closure");
    let parents = project.git.parents(&delivery.commit).unwrap();
    let tree = project.git.tree_from(Some(&candidate.tree),
        &[(delivery.receipt.clone(), Some(format::event_bytes(&event).unwrap()))]).unwrap();
    let legacy = project.git.commit_object(&tree, &parents, "Test legacy receipt\n").unwrap();
    let history = intcad_project::work_items::deliver::latest_receipt_for_tip(
        &project.git, GOAL, "refs/heads/main", &legacy).unwrap().unwrap();
    assert!(intcad_project::work_items::panel::delivery_evidence(&project.git, GOAL, &history).is_none(),
        "an unpinned legacy receipt says its evidence is unavailable instead of guessing a closure");
}

#[test]
fn panel_delivery_result_reads_a_manual_waiver_from_its_decision() {
    let project = Project::new("manual-waiver");
    let manual = "surface-finish";
    let tip = project.task(manual, &project.base, &confirmed(manual, kinds::Constraint::Manual), human());
    project.task(GOAL, &tip, &goal(&[manual], Some("refs/heads/main")), human());
    let candidate = project.freeze(GOAL, "refs/heads/main");
    let opened = project.store.open_decision(&agent_actor(), "Return the finish", "",
        &[GOAL.to_string(), manual.to_string()],
        vec![kinds::Alternative { id: "a1".into(), title: "Return it".into(),
            candidate: Some(candidate.commit.clone()), review: Some(candidate.review.clone()),
            note: "inspected by hand".into() }]).unwrap();
    let decision = opened.item.id.clone();
    project.store.choose_decision(&human_actor(), &decision, &opened.commit, "a1",
        "the finish is acceptable",
        Some(kinds::Waiver { candidate_tree: candidate.tree.clone(), requirements: vec![manual.to_string()] })).unwrap();
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let delivery = deliver_checked(&project.root, &agent_actor(), GOAL, &candidate.review, &project.base).unwrap();
    let history = intcad_project::work_items::deliver::latest_receipt_for_tip(
        &project.git, GOAL, "refs/heads/main", &delivery.commit).unwrap().unwrap();
    let evidence = serde_json::to_value(intcad_project::work_items::panel::delivery_evidence(&project.git, GOAL, &history)).unwrap();
    let row = evidence["rows"].as_array().unwrap().first()
        .unwrap_or_else(|| panic!("panel_delivery_result: the manual waiver row is kept: {evidence}"));
    assert_eq!(row["kind"], "waived", "{evidence}");
    assert_eq!(row["actor"], "alice", "the waiver names who decided");
    assert_eq!(row["reason"], "the finish is acceptable", "the waiver names the recorded reason");
}

#[test]
fn a_changed_candidate_cannot_reuse_a_waiver() {
    let project = Project::new("changed-waiver");
    let requirement_tip = project.task(
        ENVELOPE,
        &project.base,
        &confirmed(ENVELOPE, envelope([20.0, 30.0, 39.0])),
        human(),
    );
    let _goal_tip = project.task(
        GOAL,
        &requirement_tip,
        &goal(&[ENVELOPE], Some("refs/heads/main")),
        human(),
    );
    let candidate = project.freeze(GOAL, "refs/heads/main");
    let opened = project
        .store
        .open_decision(
            &agent_actor(),
            "Accept the miss",
            "",
            &[GOAL.to_string(), ENVELOPE.to_string()],
            vec![kinds::Alternative {
                id: "a1".into(),
                title: "Ship anyway".into(),
                candidate: Some(candidate.commit.clone()),
                review: Some(candidate.review.clone()),
                note: "the goal only needs stiffness".into(),
            }],
        )
        .unwrap();
    project
        .store
        .choose_decision(
            &human_actor(),
            &opened.item.id,
            &opened.commit,
            "a1",
            "the goal only needs stiffness",
            Some(kinds::Waiver {
                candidate_tree: candidate.tree.clone(),
                requirements: vec![ENVELOPE.to_string()],
            }),
        )
        .unwrap();
    assert!(gate::evaluate(&project.git, GOAL, &candidate.commit).unwrap().satisfied);

    // One more commit on the goal branch changes the frozen candidate's tree.
    project.advance(
        GOAL,
        &[(
            Item::event_path(GOAL, "after-the-waiver"),
            Some(
                format::event_bytes(&Event::new("comment", "alice".into(), Some("changed".into())))
                    .unwrap(),
            ),
        )],
        "Work Items: comment on goal-1",
        human(),
    );
    let changed = project.freeze(GOAL, "refs/heads/main");
    let moved_goal = project
        .git
        .ref_target(&WorkItems::task_ref_for(GOAL))
        .unwrap()
        .unwrap();
    assert_ne!(changed.tree, candidate.tree);
    let report = gate::evaluate(&project.git, GOAL, &changed.commit).unwrap();
    assert!(
        report.requirements.iter().any(|(id, verdict, _)| {
            id == ENVELOPE && verdict == &gate::RequirementVerdict::Miss
        }),
        "the old waiver does not cover the changed tree: {report:?}"
    );
    let refused = close_goal(&project.root, &agent_actor(), GOAL, &changed.review).unwrap_err();
    assert!(
        refused.to_string().contains("misses its limit"),
        "{refused}"
    );
    assert_eq!(
        project
            .git
            .ref_target(&WorkItems::task_ref_for(GOAL))
            .unwrap()
            .unwrap(),
        moved_goal,
        "the refused closure leaves the goal branch alone"
    );
}

#[test]
fn an_agent_is_refused_with_no_confirmed_requirement_and_a_person_is_not() {
    let project = Project::new("no-confirmed");
    let requirement_tip = project.task(
        ENVELOPE,
        &project.base,
        &pending(ENVELOPE, envelope([20.0, 30.0, 40.0])),
        agent(),
    );
    let goal_tip = project.task(
        GOAL,
        &requirement_tip,
        &goal(&[ENVELOPE], Some("refs/heads/main")),
        human(),
    );
    let candidate = project.freeze(GOAL, "refs/heads/main");

    let refused = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the evidence gate is not satisfied; open a decision: the goal has no confirmed requirement"
    );
    assert_eq!(
        project
            .git
            .ref_target("refs/heads/task/goal-1")
            .unwrap()
            .unwrap(),
        goal_tip,
        "a refused closure records nothing"
    );

    let closed = close_goal(&project.root, &human_actor(), GOAL, &candidate.review).unwrap();
    assert_eq!(closed.report.confirmed_requirements, 0);
    assert!(closed.report.satisfied);
    let closure = project.closure(&closed.commit);
    assert_eq!(closure.actor, "alice");
    assert_eq!(
        closure.extra["actor_provenance"],
        "human_reported_unverified"
    );
    assert_eq!(verdict(&closure, ENVELOPE)["verdict"], "pending");
}

#[test]
fn delivery_goes_only_to_the_goals_target() {
    let project = Project::new("target");
    let requirement_tip = project.task(
        VOLUME,
        &project.base,
        &confirmed(VOLUME, volume(24_000.0)),
        human(),
    );
    let goal_tip = project.task(GOAL, &requirement_tip, &goal(&[VOLUME], None), human());
    project
        .git
        .text(&["update-ref", "refs/heads/release", &project.base])
        .unwrap();
    let main_review = project.freeze(GOAL, "refs/heads/main");

    let refused = project
        .store
        .set_delivery_target(&agent_actor(), GOAL, &goal_tip, "refs/heads/release")
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "only a person sets a goal's delivery target"
    );
    let refused = project
        .store
        .set_delivery_target(&human_actor(), GOAL, &goal_tip, "refs/heads/task/other")
        .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("must name a branch under `refs/heads/`"),
        "{refused}"
    );
    let refused = project
        .store
        .set_delivery_target(&human_actor(), GOAL, &goal_tip, "refs/heads/missing")
        .unwrap_err();
    assert!(
        refused.to_string().contains("is not a local branch"),
        "{refused}"
    );

    let target_commit = project
        .store
        .set_delivery_target(&human_actor(), GOAL, &goal_tip, "refs/heads/release")
        .unwrap();
    assert_eq!(
        project.git.parents(&target_commit.commit).unwrap(),
        [goal_tip.as_str()]
    );
    let message = project
        .git
        .text(&["log", "-1", "--format=%B", &target_commit.commit])
        .unwrap();
    assert!(
        message.starts_with("Work Items: set delivery target\n"),
        "{message}"
    );
    assert!(message.contains("Work-Items-Actor: alice"), "{message}");

    let refused = close_goal(&project.root, &agent_actor(), GOAL, &main_review.review).unwrap_err();
    assert_eq!(refused.to_string(), "this review is for another target");
    let refused = deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        &main_review.review,
        &project.base,
    )
    .unwrap_err();
    assert_eq!(refused.to_string(), "this review is for another target");

    let release_review = project.freeze(GOAL, "refs/heads/release");
    close_goal(&project.root, &agent_actor(), GOAL, &release_review.review).unwrap();
    let delivery = deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        &release_review.review,
        &project.base,
    )
    .unwrap();
    assert_eq!(
        project.git.ref_target("refs/heads/main").unwrap().unwrap(),
        project.base
    );
    assert_eq!(
        project
            .git
            .ref_target("refs/heads/release")
            .unwrap()
            .unwrap(),
        delivery.commit
    );
    assert_eq!(
        project.receipt(&delivery).extra["target_ref"],
        "refs/heads/release"
    );
}

#[test]
fn a_moved_target_invalidates_the_review() {
    let project = Project::new("moved");
    let requirement_tip = project.task(
        VOLUME,
        &project.base,
        &confirmed(VOLUME, volume(24_000.0)),
        human(),
    );
    let goal_tip = project.task(
        GOAL,
        &requirement_tip,
        &goal(&[VOLUME], Some("refs/heads/main")),
        human(),
    );
    let candidate = project.freeze(GOAL, "refs/heads/main");

    // A moved goal branch invalidates the review.
    project.advance(
        GOAL,
        &[(
            Item::event_path(GOAL, "later"),
            Some(
                format::event_bytes(&Event::new("comment", "alice".into(), Some("later".into())))
                    .unwrap(),
            ),
        )],
        "Work Items: comment on goal-1",
        human(),
    );
    let refused = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the goal or its target changed; review it again"
    );
    let refused = deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        &candidate.review,
        &project.base,
    )
    .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the goal or its target changed; review it again"
    );
    let moved_goal = project
        .git
        .ref_target("refs/heads/task/goal-1")
        .unwrap()
        .unwrap();
    assert_ne!(moved_goal, goal_tip);
    project
        .git
        .text(&[
            "update-ref",
            "refs/heads/task/goal-1",
            &goal_tip,
            &moved_goal,
        ])
        .unwrap();

    // A moved delivery target invalidates the review too.
    let tree = project.git.commit_tree(&project.base).unwrap();
    let moved = project
        .git
        .commit_object(
            &tree,
            std::slice::from_ref(&project.base),
            "move the target\n",
        )
        .unwrap();
    project
        .git
        .text(&["update-ref", "refs/heads/main", &moved, &project.base])
        .unwrap();
    let refused = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the goal or its target changed; review it again"
    );
    let refused = deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        &candidate.review,
        &project.base,
    )
    .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the goal or its target changed; review it again"
    );
    assert_eq!(
        project.git.ref_target("refs/heads/main").unwrap().unwrap(),
        moved
    );

    // The legacy confirmation path still fires its own stale-target guard.
    let confirm = intcad_project::work_items::Confirm {
        review: candidate.review.clone(),
        item: GOAL.into(),
        source: goal_tip.clone(),
        target_ref: "refs/heads/main".into(),
        target: project.base.clone(),
        candidate: candidate.tree.clone(),
    };
    let stale =
        intcad_project::work_items::deliver::deliver(&project.root, &confirm, &human_actor(), "approved")
            .unwrap_err();
    assert!(
        matches!(
            stale,
            intcad_project::work_items::deliver::DeliveryError::Stale { .. }
        ),
        "{stale}"
    );
}

#[test]
fn window_delivery_reports_the_gate_before_a_missing_closure() {
    let project = Project::new("blocked-no-closure");
    project.task(GOAL, &project.base, &goal(&[], Some("refs/heads/main")), human());
    let candidate = project.freeze(GOAL, "refs/heads/main");
    let error = deliver_checked(&project.root, &agent_actor(), GOAL, &candidate.review, &project.base)
        .unwrap_err();
    assert!(
        error.to_string().contains("the goal has no confirmed requirement"),
        "{error}"
    );
    assert_eq!(project.git.resolve("refs/heads/main").unwrap(), project.base);
}

#[test]
fn an_agent_delivery_without_a_closure_is_refused() {
    let project = Project::new("no-closure");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    let refused = deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        &candidate.review,
        &project.base,
    )
    .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "close the goal for this candidate before delivering"
    );
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        &candidate.review,
        &project.base,
    )
    .unwrap();
}

#[test]
fn a_person_delivers_only_through_acceptance_and_says_approved() {
    let project = Project::new("person-delivers");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    let delivery = intcad_project::work_items::deliver::accept_and_deliver_goal(
        &project.root,
        &human_actor(),
        GOAL,
        &candidate.review,
        &project.base,
        &[],
    )
    .unwrap();
    let receipt = project.receipt(&delivery);
    assert_eq!(receipt.actor, "alice");
    assert_eq!(receipt.extra["decision"], "approved");
}

#[test]
fn a_second_closure_for_the_same_candidate_is_refused() {
    let project = Project::new("reclose");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let refused = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "this goal is already closed for this candidate"
    );
}

#[test]
fn a_goal_with_no_target_is_refused_for_both_actors() {
    let project = Project::new("no-target");
    let requirement_tip = project.task(
        VOLUME,
        &project.base,
        &confirmed(VOLUME, volume(24_000.0)),
        human(),
    );
    project.task(GOAL, &requirement_tip, &goal(&[VOLUME], None), human());
    let candidate = project.freeze(GOAL, "refs/heads/main");
    for actor in [human_actor(), agent_actor()] {
        let refused = close_goal(&project.root, &actor, GOAL, &candidate.review).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "this goal has no delivery target; a person sets it"
        );
        let refused = if actor.is_agent() {
            let live: intcad_project::work_items::action::WriteAdmission = std::sync::Arc::new(|| true);
            intcad_project::work_items::action::with_write_admission(&live, || {
                deliver_goal_checked(&project.root, &actor, GOAL, &candidate.review, &project.base)
            })
        } else {
            intcad_project::work_items::deliver::accept_and_deliver_goal(
                &project.root, &actor, GOAL, &candidate.review, &project.base, &[],
            )
        }
        .unwrap_err();
        assert_eq!(
            refused.to_string(),
            "this goal has no delivery target; a person sets it"
        );
    }
}

#[test]
fn a_deleted_destination_is_refused_instead_of_redirected() {
    let project = Project::new("deleted-target");
    let requirement_tip = project.task(
        VOLUME,
        &project.base,
        &confirmed(VOLUME, volume(24_000.0)),
        human(),
    );
    project
        .git
        .text(&["update-ref", "refs/heads/release", &project.base])
        .unwrap();
    let goal_tip = project.task(
        GOAL,
        &requirement_tip,
        &goal(&[VOLUME], Some("refs/heads/release")),
        human(),
    );
    let candidate = project.freeze(GOAL, "refs/heads/release");
    let before_main = project.git.ref_target("refs/heads/main").unwrap();
    project
        .git
        .text(&["update-ref", "-d", "refs/heads/release"])
        .unwrap();

    for actor in [human_actor(), agent_actor()] {
        let refused = close_goal(&project.root, &actor, GOAL, &candidate.review).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "the goal or its target changed; review it again"
        );
        let refused = if actor.is_agent() {
            let live: intcad_project::work_items::action::WriteAdmission = std::sync::Arc::new(|| true);
            intcad_project::work_items::action::with_write_admission(&live, || {
                deliver_goal_checked(&project.root, &actor, GOAL, &candidate.review, &project.base)
            })
        } else {
            intcad_project::work_items::deliver::accept_and_deliver_goal(
                &project.root, &actor, GOAL, &candidate.review, &project.base, &[],
            )
        }
        .unwrap_err();
        assert_eq!(
            refused.to_string(),
            "the goal or its target changed; review it again"
        );
    }
    assert_eq!(
        project.git.ref_target("refs/heads/main").unwrap(),
        before_main,
        "a missing destination never falls back to main"
    );
    assert_eq!(
        project
            .git
            .ref_target(&WorkItems::task_ref_for(GOAL))
            .unwrap()
            .unwrap(),
        goal_tip
    );
}

#[test]
fn the_receipt_says_evidence_and_names_the_agent() {
    let project = Project::new("receipt");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let delivery = deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        &candidate.review,
        &project.base,
    )
    .unwrap();
    let receipt = project.receipt(&delivery);
    assert_eq!(receipt.actor, "agent claude for alice");
    assert_eq!(receipt.extra["decision"], "evidence");
    assert_ne!(
        receipt.actor,
        human_actor().label(),
        "an agent is never recorded as its person"
    );
}

#[test]
fn a_persons_edit_of_a_confirmed_requirement_is_carried_to_the_goal() {
    let project = Project::new("edit-carry");
    let mut requirement = CreateDraft {
        kind: "requirement".into(),
        title: "Volume limit".into(),
        ..Default::default()
    };
    requirement.extra.insert(
        "volume_limit".into(),
        json!({"path": "Bracket.sc", "max_mm3": 24_000.0}),
    );
    let requirement = project
        .store
        .create_as(&human_actor(), requirement)
        .unwrap();
    let goal = project
        .store
        .create_as(
            &human_actor(),
            CreateDraft {
                kind: "goal".into(),
                title: "Ship the bracket".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let target = project
        .store
        .set_delivery_target(
            &human_actor(),
            &goal.item.id,
            &goal.commit,
            "refs/heads/main",
        )
        .unwrap();
    let linked = project
        .store
        .link_requirement(
            &human_actor(),
            &goal.item.id,
            &requirement.item.id,
            &target.commit,
        )
        .unwrap();
    let candidate = project.freeze(&goal.item.id, "refs/heads/main");

    let mut edited = requirement.item.clone();
    edited.title = "Volume limit, revised".into();
    let edited = project
        .store
        .edit_as(&human_actor(), &edited, Some(&requirement.commit), None)
        .unwrap();
    assert!(edited.skipped.is_empty(), "{:?}", edited.skipped);
    let goal_tip = project
        .git
        .ref_target(&WorkItems::task_ref_for(&goal.item.id))
        .unwrap()
        .unwrap();
    assert_ne!(
        goal_tip, linked.commit,
        "the edit carries the definition to the goal"
    );
    assert_eq!(
        project
            .git
            .blob(&goal_tip, &Item::path(&requirement.item.id))
            .unwrap()
            .unwrap(),
        project
            .git
            .blob(&edited.commit.commit, &Item::path(&requirement.item.id))
            .unwrap()
            .unwrap(),
        "the goal holds the edited confirmed definition"
    );

    let refused = deliver_checked(
        &project.root,
        &agent_actor(),
        &goal.item.id,
        &candidate.review,
        &project.base,
    )
    .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the goal or its target changed; review it again"
    );
    let refused = close_goal(
        &project.root,
        &agent_actor(),
        &goal.item.id,
        &candidate.review,
    )
    .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the goal or its target changed; review it again"
    );
}

#[test]
fn an_agent_goal_delivery_review_flows_through_the_integrate_command() {
    let project = Project::new("goal-integrate");
    let (_goal_tip, _first_candidate) = build_passing(&project, "refs/heads/main", true);
    let mut session = Session::default();
    session.path = Some(
        project
            .root
            .join("Bracket.sc")
            .to_string_lossy()
            .into_owned(),
    );
    let host = command_host(Some("claude"));
    let source = WorkItems::task_ref_for(GOAL);
    let review = command::execute(
        &mut session,
        &host,
        "work_item.integrate",
        &json!({"source": source, "target": "refs/heads/main", "item": GOAL}),
    )
    .unwrap()
    .unwrap();
    let report = command::execute(
        &mut session,
        &host,
        "work_item.gate",
        &json!({"goal": GOAL, "review": review["review"]}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(report["candidate"], review["commit"]);
    assert_eq!(report["satisfied"], true, "{report}");
    let closed = command::execute(
        &mut session,
        &host,
        "work_item.close_goal",
        &json!({"goal": GOAL, "review": review["review"]}),
    )
    .unwrap()
    .unwrap();
    let delivered = deliver_checked(
        &project.root,
        &agent_actor(),
        GOAL,
        review["review"].as_str().unwrap(),
        &project.base,
    )
    .unwrap();
    assert_eq!(project.receipt(&delivered).extra["decision"], "evidence");
    assert_ne!(closed["commit"], delivered.commit);

    // The goal -> destination review is review-only; it never publishes onto a task.
    let refused = command::execute(
        &mut session,
        &host,
        "work_item.integrate_publish",
        &json!({
            "item": GOAL, "review": review["review"],
            "expectedTarget": review["expectedTarget"]
        }),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("does not belong to the named task branch"),
        "{refused}"
    );
    assert_eq!(
        project
            .git
            .ref_target(&WorkItems::task_ref_for(GOAL))
            .unwrap()
            .unwrap(),
        closed["commit"].as_str().unwrap(),
        "the goal branch holds the review candidate plus its closure"
    );
}

#[cfg(feature = "test-support")]
#[test]
fn a_revoked_writer_cannot_create_delivery_objects() {
    let project = Project::new("revoked-delivery-objects");
    let (_goal_tip, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let revoked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let before_objects = revoked.clone();
    intcad_project::work_items::set_test_before_delivery_objects(Box::new(move || {
        before_objects.store(true, std::sync::atomic::Ordering::Release)
    }));
    let objects = || project.git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname)"]).unwrap();
    let before = objects();
    let target = project.git.ref_target("refs/heads/main").unwrap();
    let error = intcad_project::work_items::action::with_write_admission(
        &{
            let revoked = revoked.clone();
            std::sync::Arc::new(move || !revoked.load(std::sync::atomic::Ordering::Acquire))
                as intcad_project::work_items::action::WriteAdmission
        },
        || {
            intcad_project::work_items::deliver_goal_checked(
                &project.root,
                &agent_actor(),
                GOAL,
                &candidate.review,
                &project.base,
            )
        },
    )
    .unwrap_err();
    assert!(matches!(error, intcad_project::work_items::DeliveryError::WriterRevoked), "{error}");
    assert_eq!(objects(), before, "a revoked writer created delivery objects");
    assert_eq!(project.git.ref_target("refs/heads/main").unwrap(), target);
}

#[cfg(feature = "test-support")]
#[test]
fn window_contract_provenance_refuses_a_task_moved_during_delivery() {
    let project = Project::new("moved-task-delivery");
    let (_goal_tip, candidate) = build_passing(&project, "refs/heads/main", false);
    let mut session = Session::default();
    session.path = Some(
        project
            .root
            .join("Bracket.sc")
            .to_string_lossy()
            .into_owned(),
    );
    let host = command_host(Some("claude"));
    let closed = command::execute(
        &mut session,
        &host,
        "work_item.close_goal",
        &json!({"goal": GOAL, "review": candidate.review}),
    )
    .unwrap()
    .unwrap();

    let root = project.root.to_path_buf();
    let requirement_ref = WorkItems::task_ref_for(ENVELOPE);
    let moved_to = candidate.commit.clone();
    intcad_project::work_items::set_test_before_delivery_publication(Box::new(move || {
        let git = Git::open(&root).unwrap();
        let old = git.ref_target(&requirement_ref).unwrap().unwrap();
        git.text(&["update-ref", &requirement_ref, &moved_to, &old])
            .unwrap();
    }));
    let main_before = project.git.ref_target("refs/heads/main").unwrap();
    let live: intcad_project::work_items::action::WriteAdmission = std::sync::Arc::new(|| true);
    let refused = intcad_project::work_items::action::with_write_admission(&live, || {
        intcad_project::work_items::deliver_goal_checked(
            &project.root,
            &agent_actor(),
            GOAL,
            &candidate.review,
            &project.base,
        )
    })
    .unwrap_err();
    assert!(
        refused.to_string().contains("changed during delivery"),
        "{refused}"
    );
    assert_eq!(
        project.git.ref_target("refs/heads/main").unwrap(),
        main_before,
        "the target is not published"
    );
    assert_eq!(
        project
            .git
            .ref_target(&WorkItems::task_ref_for(GOAL))
            .unwrap()
            .unwrap(),
        closed["commit"].as_str().unwrap(),
        "the goal branch is unchanged"
    );
}

#[test]
fn a_promisor_pack_blocks_delivery_before_publication() {
    let project = Project::new("delivery-promisor");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    let main_before = project.git.ref_target("refs/heads/main").unwrap();
    let marker = project
        .git
        .git_dir()
        .join("objects/pack/pack-unavailable.promisor");
    std::fs::write(&marker, []).unwrap();
    let refused = intcad_project::work_items::deliver::accept_and_deliver_goal(
        &project.root,
        &human_actor(),
        GOAL,
        &candidate.review,
        &project.base,
        &[],
    )
    .unwrap_err();
    assert!(
        refused.to_string().contains("promisor"),
        "delivery must fail closed on incomplete evidence: {refused}"
    );
    assert_eq!(
        project.git.ref_target("refs/heads/main").unwrap(),
        main_before,
        "nothing is published before the evidence prerequisite holds"
    );
    std::fs::remove_file(marker).unwrap();
    intcad_project::work_items::deliver::accept_and_deliver_goal(
        &project.root,
        &human_actor(),
        GOAL,
        &candidate.review,
        &project.base,
        &[],
    )
    .unwrap();
}

#[test]
#[cfg(feature = "test-support")]
fn closure_revoked_before_its_ref_moves_nothing() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let project = Project::new("closure-revoked");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    let reference = WorkItems::task_ref_for(GOAL);
    let before = project.git.resolve(&reference).unwrap();
    let revoked = Arc::new(AtomicBool::new(false));
    let hook = revoked.clone();
    intcad_project::work_items::set_test_before_shared_ref(Box::new(move || {
        hook.store(true, Ordering::Release);
    }));
    let admission: WriteAdmission = {
        let revoked = revoked.clone();
        Arc::new(move || !revoked.load(Ordering::Acquire))
    };
    let refused = intcad_project::work_items::action::with_write_admission(&admission, || {
        close_goal(&project.root, &agent_actor(), GOAL, &candidate.review)
    })
    .unwrap_err();
    assert!(!refused.to_string().is_empty(), "a revoked closure must refuse");
    assert_eq!(
        project.git.resolve(&reference).unwrap(),
        before,
        "a revoked closure moved the goal ref"
    );
}

#[test]
#[cfg(feature = "test-support")]
fn checked_out_delivery_revoked_before_install_moves_nothing() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let project = Project::new("delivery-revoked");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let before = project.git.resolve("refs/heads/main").unwrap();
    let revoked = Arc::new(AtomicBool::new(false));
    let hook = revoked.clone();
    intcad_project::work_items::set_test_before_publication_install(Box::new(move || {
        hook.store(true, Ordering::Release);
    }));
    let admission: WriteAdmission = {
        let revoked = revoked.clone();
        Arc::new(move || !revoked.load(Ordering::Acquire))
    };
    let refused = intcad_project::work_items::action::with_write_admission(&admission, || {
        deliver_goal_checked(&project.root, &agent_actor(), GOAL, &candidate.review, &project.base)
    })
    .unwrap_err();
    assert!(!refused.to_string().is_empty(), "a revoked delivery must refuse before install");
    assert_eq!(
        project.git.resolve("refs/heads/main").unwrap(),
        before,
        "a pre-install refusal moved the destination ref"
    );
}

#[test]
#[cfg(feature = "test-support")]
fn a_revoked_writer_cannot_create_the_delivery_commit() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let project = Project::new("delivery-revoked-commit");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let before = project.git.resolve("refs/heads/main").unwrap();
    let commits = || {
        project.git.text(&["cat-file", "--batch-all-objects", "--batch-check=%(objectname) %(objecttype)"])
            .unwrap()
            .lines()
            .filter(|line| line.ends_with(" commit"))
            .count()
    };
    let before_commits = commits();
    let revoked = Arc::new(AtomicBool::new(false));
    let hook = revoked.clone();
    intcad_project::work_items::set_test_before_delivery_commit(Box::new(move || {
        hook.store(true, Ordering::Release);
    }));
    let admission: WriteAdmission = {
        let revoked = revoked.clone();
        Arc::new(move || !revoked.load(Ordering::Acquire))
    };
    let refused = intcad_project::work_items::action::with_write_admission(&admission, || {
        deliver_goal_checked(&project.root, &agent_actor(), GOAL, &candidate.review, &project.base)
    })
    .unwrap_err();
    assert!(matches!(refused, intcad_project::work_items::DeliveryError::WriterRevoked), "{refused}");
    assert_eq!(commits(), before_commits, "a revoked writer created the delivery commit");
    assert_eq!(project.git.resolve("refs/heads/main").unwrap(), before,
        "a revoked delivery commit moved the destination ref");
}

#[test]
#[cfg(feature = "test-support")]
fn checked_out_delivery_revoked_after_verification_moves_nothing() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let project = Project::new("delivery-revoked-after-verification");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let before = project.git.resolve("refs/heads/main").unwrap();
    let goal_before = project.git.resolve(&WorkItems::task_ref_for(GOAL)).unwrap();
    let revoked = Arc::new(AtomicBool::new(false));
    let hook = revoked.clone();
    intcad_project::work_items::set_test_before_checkout_install(Box::new(move || {
        hook.store(true, Ordering::Release);
    }));
    let admission: WriteAdmission = {
        let revoked = revoked.clone();
        Arc::new(move || !revoked.load(Ordering::Acquire))
    };
    let refused = intcad_project::work_items::action::with_write_admission(&admission, || {
        deliver_goal_checked(&project.root, &agent_actor(), GOAL, &candidate.review, &project.base)
    })
    .unwrap_err();
    assert!(!refused.to_string().is_empty(), "a revoked delivery must refuse before install");
    assert_eq!(project.git.resolve("refs/heads/main").unwrap(), before,
        "a refusal after verification moved the destination ref");
    assert_eq!(project.git.resolve(&WorkItems::task_ref_for(GOAL)).unwrap(), goal_before);
    assert_eq!(project.git.text(&["status", "--porcelain"]).unwrap(), "",
        "a refusal after verification installed files");
}

#[test]
#[cfg(feature = "test-support")]
fn checked_out_delivery_revoked_after_install_completes() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let project = Project::new("delivery-complete-after-install");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let before = project.git.resolve("refs/heads/main").unwrap();
    let revoked = Arc::new(AtomicBool::new(false));
    let hook = revoked.clone();
    intcad_project::work_items::set_test_before_publication_ref(Box::new(move || {
        hook.store(true, Ordering::Release);
    }));
    let admission: WriteAdmission = {
        let revoked = revoked.clone();
        Arc::new(move || !revoked.load(Ordering::Acquire))
    };
    let delivery = intcad_project::work_items::action::with_write_admission(&admission, || {
        deliver_goal_checked(&project.root, &agent_actor(), GOAL, &candidate.review, &project.base)
    })
    .expect("installation that started finishes");
    assert_ne!(project.git.resolve("refs/heads/main").unwrap(), before,
        "the started installation advanced its destination");
    assert_eq!(project.git.resolve("refs/heads/main").unwrap(), delivery.commit);
}

#[test]
#[cfg(feature = "test-support")]
fn reconcile_delivery_reads_the_exact_receipt_no_effect_and_uncertain() {
    use intcad_project::work_items::{DeliveryAttempt, ReconciledDelivery, reconcile_delivery};

    let project = Project::new("delivery-reconcile");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let live: intcad_project::work_items::action::WriteAdmission = std::sync::Arc::new(|| true);
    let delivery = intcad_project::work_items::action::with_write_admission(&live, || {
        deliver_goal_checked(&project.root, &agent_actor(), GOAL, &candidate.review, &project.base)
    }).unwrap();
    let recorded = reconcile_delivery(&project.root, GOAL, &DeliveryAttempt {
        target: "refs/heads/main".into(),
        commit: delivery.commit.clone(),
        receipt: delivery.receipt.clone(),
        base: project.base.clone(),
        checked_out: delivery.checked_out,
    });
    assert!(matches!(recorded, ReconciledDelivery::Recorded(_)), "the exact receipt reads recorded");

    let current = project.git.resolve("refs/heads/main").unwrap();
    let no_effect = reconcile_delivery(&project.root, GOAL, &DeliveryAttempt {
        target: "refs/heads/main".into(),
        commit: project.base.clone(),
        receipt: "refs/intcad/deliveries/absent".into(),
        base: current.clone(),
        checked_out: false,
    });
    assert!(matches!(no_effect, ReconciledDelivery::NoEffect), "an unchanged destination with no receipt is no effect");

    let moved = reconcile_delivery(&project.root, GOAL, &DeliveryAttempt {
        target: "refs/heads/main".into(),
        commit: project.base.clone(),
        receipt: "refs/intcad/deliveries/absent".into(),
        base: project.base.clone(),
        checked_out: false,
    });
    assert!(matches!(moved, ReconciledDelivery::Uncertain), "a moved destination is never no effect");

    intcad_project::work_items::set_test_delivery_readback_fail(&project.root);
    let uncertain = reconcile_delivery(&project.root, GOAL, &DeliveryAttempt {
        target: "refs/heads/main".into(),
        commit: delivery.commit.clone(),
        receipt: delivery.receipt.clone(),
        base: project.base.clone(),
        checked_out: false,
    });
    assert!(matches!(uncertain, ReconciledDelivery::Uncertain), "an unreadable read-back is uncertain");

    let journal = Git::open(&project.root).unwrap().private("journal").unwrap()
        .join("uncertain-delivery.json");
    std::fs::write(&journal, serde_json::to_vec(&json!({
        "kind": "install", "action": "test", "branch": "main", "base": current.clone(),
        "commit": project.base.clone(), "tree": project.base.clone(), "paths": [],
        "started_unix_nanos": 0,
        "publication": {"reference": "refs/heads/main", "old": current, "new": project.base.clone()}
    })).unwrap()).unwrap();
    let journal_uncertain = reconcile_delivery(&project.root, GOAL, &DeliveryAttempt {
        target: "refs/heads/main".into(),
        commit: project.base.clone(),
        receipt: "refs/intcad/deliveries/absent".into(),
        base: project.git.resolve("refs/heads/main").unwrap(),
        checked_out: false,
    });
    assert!(matches!(journal_uncertain, ReconciledDelivery::Uncertain),
        "a pending journal is never no effect");
}

#[test]
#[cfg(feature = "test-support")]
fn closure_pins_the_destination_ref_it_prechecked() {
    let project = Project::new("closure-destination-pin");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    let goal_reference = WorkItems::task_ref_for(GOAL);
    let goal_before = project.git.resolve(&goal_reference).unwrap();
    let root = project.root.to_path_buf();
    intcad_project::work_items::set_test_after_shared_tree(Box::new(move || {
        let git = Git::open(&root).unwrap();
        let old = git.resolve("refs/heads/main").unwrap();
        let tree = git.commit_tree(&old).unwrap();
        let moved = git.commit_object(&tree, std::slice::from_ref(&old), "destination moved\n").unwrap();
        git.text(&["update-ref", "refs/heads/main", &moved, &old]).unwrap();
    }));
    let refused = match close_goal(&project.root, &agent_actor(), GOAL, &candidate.review) {
        Ok(_) => panic!("the closure published over a destination that moved after its precheck"),
        Err(error) => error,
    };
    assert!(refused.to_string().contains("changed") || refused.to_string().contains("moved"), "{refused}");
    assert_eq!(
        project.git.ref_target(&goal_reference).unwrap(),
        Some(goal_before),
        "the closure must not publish over a destination that moved after its precheck"
    );
}

#[test]
#[cfg(feature = "test-support")]
fn closure_revalidates_its_inputs_under_the_writer_lock() {
    let project = Project::new("closure-revalidate");
    let (goal_tip, candidate) = build_passing(&project, "refs/heads/main", false);
    let requirement_reference = WorkItems::task_ref_for(VOLUME);
    let requirement_tip = project.git.resolve(&requirement_reference).unwrap();
    let requirement_path = Item::path(VOLUME);
    let root = project.root.to_path_buf();
    intcad_project::work_items::set_test_before_closure_commit(Box::new(move || {
        let git = Git::open(&root).unwrap();
        let bytes = git
            .blob(&requirement_tip, &requirement_path)
            .unwrap()
            .unwrap();
        let mut item = format::parse_item(&bytes).unwrap();
        item.title = "A concurrent person's revision".into();
        let tree = git
            .tree_from(
                Some(&requirement_tip),
                &[(requirement_path, Some(format::item_bytes(&item).unwrap()))],
            )
            .unwrap();
        let moved = git
            .commit_object(&tree, std::slice::from_ref(&requirement_tip), "concurrent edit\n")
            .unwrap();
        git
            .text(&["update-ref", &requirement_reference, &moved, &requirement_tip])
            .unwrap();
    }));
    let refused = close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("the Work Items evidence changed during closure"),
        "{refused}"
    );
    assert_eq!(
        project
            .git
            .ref_target(&WorkItems::task_ref_for(GOAL))
            .unwrap()
            .unwrap(),
        goal_tip,
        "a refused closure records nothing"
    );
    assert!(
        project
            .store
            .events_at(GOAL, &goal_tip)
            .unwrap()
            .iter()
            .all(|event| event.kind != "goal_closure"),
        "no closure claim lands"
    );
}

mod check {
    pub const VOLUME_METHOD: &str = "intcad.engine.single_box_volume";
    pub const ENVELOPE_METHOD: &str = "intcad.engine.single_box_envelope";
}

fn command_host(agent: Option<&str>) -> Host {
    Host {
        enabled: true,
        account: Some(Person {
            account: "alice".into(),
            name: "Alice".into(),
        }),
        agent: agent.map(str::to_string),
        ..Default::default()
    }
}

#[test]
fn the_goal_commands_close_and_deliver_on_evidence() {
    let project = Project::new("goal-commands");
    let (_goal_tip, candidate) = build_passing(&project, "refs/heads/main", true);
    let mut session = Session::default();
    session.path = Some(
        project
            .root
            .join("Bracket.sc")
            .to_string_lossy()
            .into_owned(),
    );
    let host = command_host(Some("claude"));
    let report = command::execute(
        &mut session,
        &host,
        "work_item.gate",
        &json!({"goal": GOAL, "review": candidate.review}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(report["candidate"], candidate.commit);
    assert_eq!(report["satisfied"], true);
    let closed = command::execute(
        &mut session,
        &host,
        "work_item.close_goal",
        &json!({"goal": GOAL, "review": candidate.review}),
    )
    .unwrap()
    .unwrap();
    assert!(closed["commit"].is_string());
    assert_eq!(closed["report"]["satisfied"], true);
    let delivered = command::execute(
        &mut session,
        &host,
        "work_item.deliver_goal",
        &json!({
            "goal": GOAL, "review": candidate.review,
            "expectedTarget": project.base
        }),
    )
    .unwrap();
    let refused = delivered.expect_err("a command delivery is not the acceptance writer");
    assert!(
        refused.to_string().contains("acceptance review"),
        "{refused}"
    );
}

#[test]
fn goal_delivery_outside_the_acceptance_writer_is_refused_for_every_caller() {
    use intcad_project::work_items::deliver::accept_and_deliver_goal;
    for agent in [false, true] {
        let project = Project::new(if agent { "deliver-command-agent" } else { "deliver-command-human" });
        let (_goal_tip, candidate) = build_passing(&project, "refs/heads/main", false);
        let mut session = Session::default();
        session.path = Some(project.root.join("Bracket.sc").to_string_lossy().into_owned());
        let host = command_host(agent.then_some("claude"));
        let closed = command::execute(
            &mut session,
            &host,
            "work_item.close_goal",
            &json!({"goal": GOAL, "review": candidate.review}),
        )
        .unwrap()
        .unwrap();
        assert_eq!(closed["report"]["satisfied"], true, "{closed}");
        let refs = project.git.text(&["show-ref"]).unwrap();
        let target = project.git.ref_target("refs/heads/main").unwrap();
        let status = project.git.text(&["status", "--porcelain"]).unwrap();
        let delivered = command::execute(
            &mut session,
            &host,
            "work_item.deliver_goal",
            &json!({"goal": GOAL, "review": candidate.review, "expectedTarget": project.base}),
        )
        .unwrap();
        assert!(
            delivered.is_err(),
            "a {agent} command delivery did not go through acceptance: {delivered:?}"
        );
        let refused = delivered.unwrap_err();
        assert!(refused.to_string().contains("acceptance review"), "{refused}");
        assert_eq!(project.git.text(&["show-ref"]).unwrap(), refs, "a refused command delivery moved a ref");
        assert_eq!(project.git.ref_target("refs/heads/main").unwrap(), target);
        assert_eq!(project.git.text(&["status", "--porcelain"]).unwrap(), status);
    }

    let project = Project::new("deliver-acceptance-only");
    let (_goal_tip, candidate) = build_passing(&project, "refs/heads/main", false);
    let delivered = accept_and_deliver_goal(
        &project.root, &human_actor(), GOAL, &candidate.review, &project.base, &[],
    )
    .unwrap();
    assert_eq!(
        project.git.ref_target("refs/heads/main").unwrap().unwrap(),
        delivered.commit,
        "acceptance still delivers"
    );
}

#[cfg(feature = "test-support")]
#[test]
fn a_person_cannot_use_the_assistant_evidence_writer() {
    use intcad_project::work_items::deliver::accept_and_deliver_goal;

    let project = Project::new("person-not-evidence");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    let refs = || project.git.text(&["show-ref"]).unwrap();
    let before = refs();
    let refused = intcad_project::work_items::deliver_goal_checked(
        &project.root,
        &human_actor(),
        GOAL,
        &candidate.review,
        &project.base,
    )
    .unwrap_err();
    assert!(
        refused.to_string().contains("Assistant") || refused.to_string().contains("person accepts"),
        "{refused}"
    );
    assert_eq!(refs(), before, "a person's refused evidence delivery moved a ref");
    let delivery = accept_and_deliver_goal(
        &project.root,
        &human_actor(),
        GOAL,
        &candidate.review,
        &project.base,
        &[],
    )
    .unwrap();
    assert_eq!(
        project.git.ref_target("refs/heads/main").unwrap().unwrap(),
        delivery.commit,
        "acceptance still delivers for a person"
    );
}

#[cfg(feature = "test-support")]
#[test]
fn assistant_delivery_consults_its_admitted_writer() {
    use intcad_project::work_items::action::WriteAdmission;
    use std::sync::Arc;

    let project = Project::new("assistant-delivery-admission");
    let (_, candidate) = build_passing(&project, "refs/heads/main", false);
    close_goal(&project.root, &agent_actor(), GOAL, &candidate.review).unwrap();
    let live: WriteAdmission = Arc::new(|| true);
    intcad_project::work_items::action::reset_test_admission_checks();
    intcad_project::work_items::action::with_write_admission(&live, || {
        intcad_project::work_items::deliver_goal_checked(
            &project.root,
            &agent_actor(),
            GOAL,
            &candidate.review,
            &project.base,
        )
        .unwrap()
    });
    assert!(
        intcad_project::work_items::action::test_admission_checks() > 0,
        "the delivery never consulted its admitted writer"
    );
}

#[cfg(feature = "test-support")]
#[test]
fn window_budget_12_and_50() {
    use intcad_project::work_items::git::{reset_test_spawn_count, set_test_spawn_cost, test_spawn_count};
    use std::time::Duration;

    let mut over = Vec::new();
    for cost in [0, 200] {
        for size in [12, 50] {
            let project = Project::new(&format!("window-budget-{size}-{cost}"));
            build_passing(&project, "refs/heads/main", true);
            let proposed_id = "pending-link";
            let proposal = project.task(proposed_id, &project.base, &pending(proposed_id, volume(24000.0)), agent());
            let linked = ["linked-a", "linked-b"];
            for id in linked {
                let mut item = goal(&[proposed_id], Some("refs/heads/main"));
                item.id = id.into();
                project.task(id, &project.base, &item, human());
            }
            let decision = project.store.open_decision(
                &agent_actor(), "Linked decision", "", &[linked[0].into()],
                vec![kinds::Alternative {
                    id: "a".into(), title: "Inspect the bracket".into(), candidate: None,
                    review: None, note: String::new(),
                }],
            ).unwrap();
            for index in 8..size {
                let id = format!("unrelated-{index}");
                let item = Item::new(id.clone(), "ticket", "Other work".into());
                project.task(&id, &project.base, &item, human());
            }
            let note = format::event_bytes(&Event::new("comment", "alice".into(), Some("Note".into()))).unwrap();
            let events: Vec<_> = (0..size)
                .map(|index| (Item::event_path(GOAL, &format!("note-{index}")), Some(note.clone())))
                .collect();
            project.advance(GOAL, &events, "Fixture comments", human());
            let candidate = project.freeze(GOAL, "refs/heads/main");
            let mut session = Session::default();
            session.path = Some(project.root.join("Bracket.sc").to_string_lossy().into_owned());
            let mut run = |label, id, params, host: &Host| {
                reset_test_spawn_count();
                set_test_spawn_cost(Duration::from_millis(cost));
                let result = command::execute(&mut session, host, id, &params).unwrap();
                set_test_spawn_cost(Duration::ZERO);
                let spawns = test_spawn_count();
                eprintln!("{size} items ({cost} ms/spawn) {label}: {spawns} spawns");
                if spawns > 250 {
                    over.push(format!("{size} items ({cost} ms/spawn) {label}: {spawns}"));
                }
                result.unwrap_or_else(|error| panic!("{label}: {error}"))
            };

            let agent_host = command_host(Some("claude"));
            let human_host = command_host(None);
            assert_eq!(run("gate", "work_item.gate", json!({"goal": GOAL, "review": candidate.review}), &agent_host)["satisfied"], true);
            let inspect = run("inspect", "work_item.inspect", json!({"id": GOAL}), &agent_host);
            assert_eq!(inspect["events"].as_array().unwrap().len(), size + 1);
            let open = run("open decisions", "work_item.open_decisions", json!({"ids": linked}), &agent_host);
            assert_eq!(open["decisions"][0]["id"], decision.item.id);
            run("close", "work_item.close_goal", json!({"goal": GOAL, "review": candidate.review}), &agent_host);
            // Delivery is not a command-entry operation: it runs only through the acceptance
            // writer, whose window budget is measured in the host's deliver_goal test.
            let confirmed = run("confirm", "work_item.confirm_requirement", json!({"id": proposed_id, "seen": proposal}), &human_host);
            assert_eq!(confirmed["carried"].as_array().unwrap().len(), linked.len());
            assert!(confirmed["skipped"].as_array().unwrap().is_empty(), "{confirmed}");
        }
    }
    assert!(over.is_empty(), "normal operations exceeded 250 spawns: {over:?}");
}

#[cfg(feature = "test-support")]
#[test]
fn window_budget_refuses_oversized_event_history_without_a_partial_list() {
    use intcad_project::work_items::{GitError, StoreError};

    let project = Project::new("window-budget-over-limit");
    let (tip, _) = build_passing(&project, "refs/heads/main", false);
    let events: Vec<_> = (0..18).map(|index| {
        let event = Event::new("comment", "alice".into(), Some(format!("{index} {}", "x".repeat(1024 * 1024))));
        (Item::event_path(GOAL, &format!("big-{index}")), Some(format::event_bytes(&event).unwrap()))
    }).collect();
    assert!(project.store.events_at(GOAL, &tip).unwrap().is_empty());
    let advanced = project.advance(GOAL, &events, "Oversized fixture event history", human());
    assert!(matches!(
        project.store.events_at(GOAL, &advanced),
        Err(StoreError::Git(GitError::ReadLimited))
    ));
}
