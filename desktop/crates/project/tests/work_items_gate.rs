//! Real-Git fixtures for the evidence gate.

mod common;

use common::Temp;
use std::process::Command;

use intcad_project::work_items::{
    CheckResult, Event, Git, Item, Link, format, gate, kinds, policy,
};
use serde_json::json;
use solidcraft_engine::Session;

const GOAL: &str = "goal-1";
const REQUIREMENT: &str = "requirement-1";
const SECOND: &str = "requirement-2";
const TICKET: &str = "ticket-1";
const DECISION: &str = "decision-1";

struct Project {
    git: Git,
    base: String,
    // Fields drop in declaration order; the folder outlives the Git handle.
    root: Temp,
}

impl Project {
    fn new(label: &str) -> Self {
        let root = Temp::new(&format!("gate-{label}"));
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
        run(&["config", "user.name", "Gate Test"]);
        run(&["config", "user.email", "gate@example.invalid"]);
        run(&["config", "gc.auto", "0"]);
        run(&["config", "maintenance.auto", "false"]);
        std::fs::write(root.join("Bracket.sc"), box_design(20, 30, 40)).unwrap();
        run(&["add", "-A"]);
        run(&["commit", "-q", "-m", "baseline"]);
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        Self { root, git, base }
    }

    /// A new `task/<id>` branch from `base` holding one definition.
    fn task(&self, id: &str, base: &str, item: &Item, trailers: &str) -> String {
        self.task_bytes(
            id,
            base,
            &format::item_bytes(item).unwrap(),
            trailers,
        )
    }

    fn task_bytes(&self, id: &str, base: &str, bytes: &[u8], trailers: &str) -> String {
        let tree = self
            .git
            .tree_from(Some(base), &[(Item::path(id), Some(bytes.to_vec()))])
            .unwrap();
        let message = message(&format!("Work Items: create {id}"), trailers);
        let commit = self
            .git
            .commit_object(&tree, &[base.to_string()], &message)
            .unwrap();
        self.git
            .text(&["update-ref", &format!("refs/heads/task/{id}"), &commit])
            .unwrap();
        commit
    }

    /// One more commit on an existing task branch.
    fn advance(&self, id: &str, changes: &[(String, Option<Vec<u8>>)], trailers: &str) -> String {
        let ref_name = format!("refs/heads/task/{id}");
        let tip = self.git.ref_target(&ref_name).unwrap().unwrap();
        let tree = self.git.tree_from(Some(&tip), changes).unwrap();
        let message = message(&format!("Work Items: edit {id}"), trailers);
        let commit = self
            .git
            .commit_object(&tree, std::slice::from_ref(&tip), &message)
            .unwrap();
        self.git
            .text(&["update-ref", &ref_name, &commit, &tip])
            .unwrap();
        commit
    }

    /// A candidate commit with one optional parent, not on any task ref.
    fn candidate(&self, base: &str, changes: &[(String, Option<Vec<u8>>)]) -> (String, String) {
        let tree = self.git.tree_from(Some(base), changes).unwrap();
        let commit = self
            .git
            .commit_object(&tree, &[base.to_string()], "candidate\n")
            .unwrap();
        (commit, tree)
    }

    /// A task ref whose item.json is a symlink, built without touching the checkout.
    fn symlink_item(&self, id: &str) {
        let blob = self
            .git
            .output_stdin(&["hash-object", "-w", "--stdin"], b"../../outside")
            .unwrap();
        assert!(blob.status.success());
        let blob = String::from_utf8_lossy(&blob.stdout).trim().to_string();
        let index = self
            .root
            .join(format!(".git/gate-index-{}", format::new_id()));
        let run = |args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(&self.root)
                .env("GIT_INDEX_FILE", &index)
                .args(args)
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env("LC_ALL", "C")
                .output()
                .expect("git runs");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim_end().to_string()
        };
        run(&["read-tree", &self.base]);
        run(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("120000,{blob},{}", Item::path(id)),
        ]);
        let tree = run(&["write-tree"]);
        let commit = self
            .git
            .commit_object(&tree, std::slice::from_ref(&self.base), "symlink item\n")
            .unwrap();
        self.git
            .text(&["update-ref", &format!("refs/heads/task/{id}"), &commit])
            .unwrap();
        let _ = std::fs::remove_file(index);
    }

    /// Write one loose ref file directly, including a ref whose object is not a commit.
    fn ref_to_object(&self, id: &str, object: &str) {
        let path = self.root.join(".git/refs/heads/task").join(id);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("{object}\n")).unwrap();
    }

    /// A merge of `side` into the task branch, with `side`'s tree.
    fn merge_task(&self, id: &str, mainline: &str, side: &str, trailers: &str) -> String {
        let tree = self.git.tree_from(Some(side), &[]).unwrap();
        let commit = self
            .git
            .commit_object(
                &tree,
                &[mainline.to_string(), side.to_string()],
                &message("Work Items: merge decision", trailers),
            )
            .unwrap();
        self.git
            .text(&["update-ref", &format!("refs/heads/task/{id}"), &commit])
            .unwrap();
        commit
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

fn sketch_design() -> Vec<u8> {
    let mut design = Session::default();
    design
        .execute("sketch.create", &json!({"plane": "XY"}))
        .unwrap();
    design
        .execute(
            "sketch.rectangle.two_point",
            &json!({"p0": [0, 0], "p1": [20, 30]}),
        )
        .unwrap();
    solidcraft_io::write_design(&design.doc)
}

fn item_change(item: &Item) -> (String, Option<Vec<u8>>) {
    (
        Item::path(&item.id),
        Some(format::item_bytes(item).unwrap()),
    )
}

fn requirement(id: &str, state: kinds::RequirementState, constraint: kinds::Constraint) -> Item {
    let mut item = Item::new(id.into(), "requirement", "Measured limit".into());
    kinds::set_requirement(
        &mut item,
        &kinds::RequirementSpec {
            state,
            constraint,
            source: None,
            proposed_by: None,
            confirmed_by: None,
        },
    );
    item
}

fn confirmed(id: &str, constraint: kinds::Constraint) -> Item {
    requirement(id, kinds::RequirementState::Confirmed, constraint)
}

fn envelope(limit: [f64; 3]) -> kinds::Constraint {
    kinds::Constraint::Envelope {
        path: "Bracket.sc".into(),
        max_mm: limit,
    }
}

fn goal_with(requires: &[&str]) -> Item {
    let mut item = Item::new(GOAL.into(), "goal", "Ship the bracket".into());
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

fn decision(resolves: &[&str], choice: Option<kinds::Choice>) -> Item {
    let mut item = Item::new(DECISION.into(), "decision", "Which bracket".into());
    item.links = resolves
        .iter()
        .map(|id| Link {
            rel: "resolves".into(),
            id: (*id).into(),
            extra: Default::default(),
        })
        .collect();
    kinds::set_decision(
        &mut item,
        &kinds::DecisionSpec {
            alternatives: vec![kinds::Alternative {
                id: "a1".into(),
                title: "Thin bracket".into(),
                candidate: None,
                review: None,
                note: "it is enough".into(),
            }],
            choice,
        },
    );
    item
}

fn waiver(tree: &str, requirements: &[&str]) -> kinds::Choice {
    kinds::Choice {
        alternative: Some("a1".into()),
        by: "alice".into(),
        reason: "the goal only needs stiffness".into(),
        waiver: Some(kinds::Waiver {
            candidate_tree: tree.into(),
            requirements: requirements.iter().map(|id| (*id).into()).collect(),
        }),
    }
}

fn report_for<'a>(
    report: &'a gate::GateReport,
    id: &str,
) -> &'a (String, gate::RequirementVerdict, Option<intcad_project::work_items::Check>) {
    report
        .requirements
        .iter()
        .find(|(requirement, _, _)| requirement == id)
        .unwrap_or_else(|| panic!("`{id}` is not in the report"))
}

#[test]
fn all_confirmed_requirements_pass() {
    let project = Project::new("all-pass");
    let volume = confirmed(
        REQUIREMENT,
        kinds::Constraint::VolumeLimit {
            path: "Bracket.sc".into(),
            max_mm3: 24_000.0,
        },
    );
    project.task(REQUIREMENT, &project.base, &volume, human());
    let bounds = confirmed(SECOND, envelope([20.0, 30.0, 40.0]));
    project.task(SECOND, &project.base, &bounds, human());
    let goal = goal_with(&[REQUIREMENT, SECOND]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let ticket = ticket(GOAL);
    let ticket_tip = project.task(TICKET, &goal_tip, &ticket, human());
    let (candidate, tree) = project.candidate(
        &ticket_tip,
        &[item_change(&volume), item_change(&bounds)],
    );

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.candidate, candidate);
    assert_eq!(report.candidate_tree, tree);
    assert_eq!(report.requirements.len(), 2);
    assert_eq!(report_for(&report, REQUIREMENT).1, gate::RequirementVerdict::Pass);
    assert!(report_for(&report, REQUIREMENT).2.is_some());
    assert_eq!(report_for(&report, SECOND).1, gate::RequirementVerdict::Pass);
    assert!(report.unintegrated_tickets.is_empty());
    assert!(report.open_decisions.is_empty());
    assert_eq!(report.confirmed_requirements, 2);
    assert!(report.satisfied, "{:?}", report.reasons());
    assert!(report.reasons().is_empty(), "{:?}", report.reasons());
    assert_eq!(
        report.summary(),
        policy::GateSummary {
            satisfied: true,
            confirmed_requirements: 2,
        }
    );
}

#[test]
fn a_miss_is_unsatisfied_until_waived_for_this_tree() {
    let project = Project::new("waive");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );

    let miss = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(miss.requirements[0].1, gate::RequirementVerdict::Miss);
    assert!(!miss.satisfied);
    assert!(
        miss.reasons().contains(&format!(
            "requirement {REQUIREMENT} misses its limit"
        )),
        "{:?}",
        miss.reasons()
    );
    assert_eq!(
        miss.requirements[0].2.as_ref().unwrap().result,
        CheckResult::Miss
    );

    let decision = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    project.task(DECISION, &project.base, &decision, human());
    let waived = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        waived.requirements[0].1,
        gate::RequirementVerdict::Waived {
            decision: DECISION.into()
        }
    );
    assert!(waived.satisfied, "{:?}", waived.reasons());
    assert_eq!(waived.confirmed_requirements, 1);
    assert!(
        waived.requirements[0].2.is_some(),
        "the measured miss stays in the report"
    );
    assert_eq!(
        waived.requirements[0].2.as_ref().unwrap().result,
        CheckResult::Miss
    );
}

#[test]
fn a_waiver_for_another_tree_does_not_count() {
    let project = Project::new("waive-tree");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );
    let decision = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    project.task(DECISION, &project.base, &decision, human());
    let waived = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(waived.satisfied, "{:?}", waived.reasons());

    // The same waiver does not cover a different candidate tree.
    let (other, other_tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 42))),
        ],
    );
    assert_ne!(other_tree, tree);
    let miss = gate::evaluate(&project.git, GOAL, &other).unwrap();
    assert_eq!(miss.requirements[0].1, gate::RequirementVerdict::Miss);
    assert!(!miss.satisfied);
}

#[test]
fn a_pending_requirement_is_listed_and_not_counted() {
    let project = Project::new("pending");
    let requirement = requirement(
        REQUIREMENT,
        kinds::RequirementState::Pending,
        envelope([20.0, 30.0, 40.0]),
    );
    project.task(REQUIREMENT, &project.base, &requirement, agent());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.requirements[0].1, gate::RequirementVerdict::Pending);
    assert!(report.requirements[0].2.is_none());
    assert_eq!(report.confirmed_requirements, 0);
    assert!(
        report.satisfied,
        "a pending requirement is not a constraint yet: {:?}",
        report.reasons()
    );
    assert_eq!(
        report.reasons(),
        vec!["the goal has no confirmed requirement".to_string()]
    );
}

#[test]
fn an_unintegrated_ticket_blocks() {
    let project = Project::new("ticket");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    project.task(TICKET, &goal_tip, &ticket(GOAL), human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.unintegrated_tickets, vec![TICKET.to_string()]);
    assert!(!report.satisfied);
    assert!(
        report
            .reasons()
            .contains(&format!("ticket {TICKET} is not integrated")),
        "{:?}",
        report.reasons()
    );
}

/// INT-1664: the Assistant opened a decision on a reviewed candidate, then commented on its own
/// ticket. A comment is activity, not work: the ticket stays integrated, so the gate does not ask
/// for it to be brought in, and the waiver chosen for the reviewed tree stays in force. Work on
/// the ticket after the review, or a record for another item, still counts as work to bring in.
#[test]
fn a_comment_on_an_integrated_ticket_is_not_work_to_bring_in() {
    let project = Project::new("ticket-comment");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let ticket_tip = project.task(TICKET, &goal_tip, &ticket(GOAL), agent());
    let (candidate, tree) = project.candidate(
        &ticket_tip,
        &[item_change(&requirement), ("Bracket.sc".into(), Some(box_design(20, 30, 41)))],
    );
    let decision = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    project.task(DECISION, &project.base, &decision, human());
    let before = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(before.unintegrated_tickets.is_empty());
    assert!(before.satisfied, "{:?}", before.reasons());

    let comment = format!("{}/blocked.json", Item::event_dir(TICKET));
    project.advance(TICKET, &[(comment, Some(br#"{"kind":"comment","text":"waiting for the person"}"#.to_vec()))], agent());
    let commented = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(commented.unintegrated_tickets.is_empty(), "a comment is not work: {:?}", commented.reasons());
    assert_eq!(
        commented.requirements[0].1,
        gate::RequirementVerdict::Waived { decision: DECISION.into() },
        "the waiver for the reviewed tree stays in force"
    );
    assert!(commented.satisfied, "{:?}", commented.reasons());

    let other = format!("{}/note.json", Item::event_dir(GOAL));
    project.advance(TICKET, &[(other, Some(b"{}".to_vec()))], agent());
    let foreign = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(foreign.unintegrated_tickets, vec![TICKET.to_string()], "a record for another item is work");
    assert!(!foreign.satisfied);
}

#[test]
fn work_on_a_ticket_after_the_review_is_still_brought_in() {
    let project = Project::new("ticket-work");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let ticket_tip = project.task(TICKET, &goal_tip, &ticket(GOAL), agent());
    let (candidate, _) = project.candidate(&ticket_tip, &[item_change(&requirement)]);
    let comment = format!("{}/c1.json", Item::event_dir(TICKET));
    project.advance(TICKET, &[(comment, Some(b"{}".to_vec()))], agent());
    project.advance(TICKET, &[("Bracket.sc".into(), Some(box_design(20, 30, 39)))], agent());

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.unintegrated_tickets, vec![TICKET.to_string()], "a design change after the review is work");
    assert!(!report.satisfied);
}

#[test]
fn an_open_decision_blocks() {
    let project = Project::new("open-decision");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    project.task(DECISION, &project.base, &decision(&[REQUIREMENT], None), human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.open_decisions, vec![DECISION.to_string()]);
    assert!(!report.satisfied);
    assert!(
        report
            .reasons()
            .contains(&format!("decision {DECISION} is open")),
        "{:?}",
        report.reasons()
    );
}

/// A person who takes none of a decision's alternatives has answered it. The decision no longer
/// holds the goal, and nothing is excused: the miss it was about still counts.
#[test]
fn a_declined_decision_is_answered_and_excuses_nothing() {
    let project = Project::new("declined-decision");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );
    let declined = kinds::Choice {
        alternative: None,
        by: "alice".into(),
        reason: "keep the limit".into(),
        waiver: None,
    };
    project.task(DECISION, &project.base, &decision(&[REQUIREMENT], Some(declined)), human());

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(report.open_decisions.is_empty(), "the decision is answered: {:?}", report.open_decisions);
    assert_eq!(report.requirements[0].1, gate::RequirementVerdict::Miss, "nothing is excused");
    assert!(!report.satisfied);
    assert_eq!(
        report.reasons(),
        vec![format!("requirement {REQUIREMENT} misses its limit")],
        "the miss is the only thing left"
    );
}

#[test]
fn a_requirement_missing_from_the_candidate_is_reported() {
    let project = Project::new("missing");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.requirements[0].1,
        gate::RequirementVerdict::NotInCandidate
    );
    assert_eq!(report.confirmed_requirements, 0);
    assert!(!report.satisfied);
    assert!(
        report
            .reasons()
            .contains(&format!("requirement {REQUIREMENT} is not in the candidate")),
        "{:?}",
        report.reasons()
    );
}

#[test]
fn a_legacy_embedded_requirement_reports_a_missing_task_branch() {
    let project = Project::new("legacy-embedded");
    let mut requirement = Item::new(REQUIREMENT.into(), "requirement", "Volume limit".into());
    requirement
        .extra
        .insert("volume_limit".into(), json!({"path": "Bracket.sc", "max_mm3": 24_000.0}));
    let goal = goal_with(&[REQUIREMENT]);
    // The legacy panel writer put both definitions on the goal branch and never made a
    // requirement task branch. The gate must say exactly that instead of misreporting the
    // requirement as absent from the candidate.
    let tree = project
        .git
        .tree_from(
            Some(&project.base),
            &[item_change(&goal), item_change(&requirement)],
        )
        .unwrap();
    let tip = project
        .git
        .commit_object(&tree, std::slice::from_ref(&project.base), "legacy goal candidate\n")
        .unwrap();
    project
        .git
        .text(&["update-ref", &format!("refs/heads/task/{GOAL}"), &tip])
        .unwrap();

    let report = gate::evaluate(&project.git, GOAL, &tip).unwrap();
    let (_, verdict, check) = report_for(&report, REQUIREMENT);
    assert_eq!(verdict, &gate::RequirementVerdict::MissingTaskBranch);
    assert!(check.is_none());
    assert_eq!(report.confirmed_requirements, 0);
    assert!(!report.satisfied);
    assert!(
        report
            .reasons()
            .contains(&format!("requirement {REQUIREMENT} has no task branch")),
        "{:?}",
        report.reasons()
    );
}

#[test]
fn a_requirement_edited_only_on_the_goal_branch_is_refused() {
    let project = Project::new("shadow");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    // The candidate carries a weaker definition that exists only on the goal side.
    let relaxed = confirmed(REQUIREMENT, envelope([100.0, 100.0, 100.0]));
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&relaxed)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(
        matches!(
            report.requirements[0].1,
            gate::RequirementVerdict::Malformed(_)
        ),
        "{:?}",
        report.requirements[0].1
    );
    assert!(report.requirements[0].2.is_none());
    assert!(!report.satisfied);
}

#[test]
fn a_waiver_chosen_by_an_agent_does_not_count() {
    let project = Project::new("agent-waiver");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );
    let decision = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    project.task(DECISION, &project.base, &decision, agent());

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.requirements[0].1, gate::RequirementVerdict::Miss);
    assert!(!report.satisfied);
}

#[test]
fn a_waiver_for_a_requirement_the_decision_does_not_resolve_does_not_count() {
    let project = Project::new("unresolved-waiver");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );
    let decision = decision(&[GOAL], Some(waiver(&tree, &[REQUIREMENT])));
    project.task(DECISION, &project.base, &decision, human());

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.requirements[0].1, gate::RequirementVerdict::Miss);
    assert!(!report.satisfied);
}

#[test]
fn an_agent_choice_stays_agent_written_after_a_person_edits_the_decision() {
    let project = Project::new("agent-choice-edit");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );
    let agent_choice = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    project.task(DECISION, &project.base, &agent_choice, agent());
    // A person edits an unrelated member later. The latest change is human, but the choice
    // itself was introduced by the agent and must not become a waiver.
    let mut renamed = agent_choice.clone();
    renamed.title = "Which bracket, reviewed".into();
    project.advance(DECISION, &[item_change(&renamed)], human());

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.requirements[0].1, gate::RequirementVerdict::Miss);
    assert!(!report.satisfied);
}

#[test]
fn a_waiver_on_a_remote_ref_does_not_count() {
    let project = Project::new("remote-waiver");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );
    let decision = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    let tree = project
        .git
        .tree_from(Some(&project.base), &[item_change(&decision)])
        .unwrap();
    let commit = project
        .git
        .commit_object(&tree, std::slice::from_ref(&project.base), "remote decision\n")
        .unwrap();
    project
        .git
        .text(&[
            "update-ref",
            "refs/remotes/origin/task/decision-1",
            &commit,
        ])
        .unwrap();

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.requirements[0].1, gate::RequirementVerdict::Miss);
    assert!(!report.satisfied);
}

#[test]
fn a_malformed_decision_blocks() {
    let project = Project::new("malformed-decision");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let mut broken = decision(&[REQUIREMENT], None);
    broken.extra.insert("choice".into(), json!({}));
    project.task(DECISION, &project.base, &broken, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.open_decisions, vec![DECISION.to_string()]);
    assert!(!report.satisfied);
}

#[test]
fn a_candidate_whose_goal_definition_dropped_a_requirement_is_unsatisfied() {
    let project = Project::new("dropped");
    let first = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &first, human());
    let second = confirmed(SECOND, envelope([20.0, 30.0, 40.0]));
    project.task(SECOND, &project.base, &second, human());
    let goal = goal_with(&[REQUIREMENT, SECOND]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let reduced = goal_with(&[REQUIREMENT]);
    let (candidate, _) = project.candidate(
        &goal_tip,
        &[
            item_change(&reduced),
            item_change(&first),
            item_change(&second),
        ],
    );

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.requirements[0].1,
        gate::RequirementVerdict::Pass
    );
    assert_eq!(
        report_for(&report, SECOND).1,
        gate::RequirementVerdict::Malformed(
            "the candidate drops a requirement of the goal".into()
        )
    );
    assert!(!report.satisfied);
    assert_eq!(report.confirmed_requirements, 1);
}

#[test]
fn an_agent_check_report_does_not_turn_a_miss_into_a_pass() {
    let project = Project::new("check-report");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let mut event = Event::new("check_report", "agent claude for alice".into(), None);
    event.extra.insert(
        "check".into(),
        json!({
            "inputs": {},
            "measured": 1.0,
            "uncovered": [],
            "result": "pass"
        }),
    );
    let (candidate, _) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
            (
                Item::event_path(REQUIREMENT, "claim-1"),
                Some(format::event_bytes(&event).unwrap()),
            ),
        ],
    );

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.requirements[0].1, gate::RequirementVerdict::Miss);
    assert_eq!(
        report.requirements[0].2.as_ref().unwrap().result,
        CheckResult::Miss
    );
    assert!(!report.satisfied);
}

#[test]
fn an_envelope_requirement_passes_and_misses_through_the_gate() {
    let project = Project::new("envelope");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (passing, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);
    let passed = gate::evaluate(&project.git, GOAL, &passing).unwrap();
    assert_eq!(
        passed.requirements[0].1,
        gate::RequirementVerdict::Pass
    );
    assert!(passed.satisfied, "{:?}", passed.reasons());
    let check = passed.requirements[0].2.as_ref().unwrap();
    assert_eq!(check.result, CheckResult::Pass);
    assert_eq!(check.extents_mm, Some([20.0, 30.0, 40.0]));

    let (missing, _) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );
    let missed = gate::evaluate(&project.git, GOAL, &missing).unwrap();
    assert_eq!(
        missed.requirements[0].1,
        gate::RequirementVerdict::Miss
    );
    assert!(!missed.satisfied);
}

#[test]
fn a_non_primitive_design_is_uncovered_not_an_error() {
    let project = Project::new("sketch");
    let requirement = confirmed(
        REQUIREMENT,
        kinds::Constraint::Envelope {
            path: "Sketch.sc".into(),
            max_mm: [20.0, 30.0, 40.0],
        },
    );
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Sketch.sc".into(), Some(sketch_design())),
        ],
    );

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    let (_, verdict, check) = report_for(&report, REQUIREMENT);
    let gate::RequirementVerdict::Uncovered(text) = verdict else {
        panic!("expected an uncovered verdict, got {verdict:?}");
    };
    assert!(
        text.contains("the local envelope method only covers a design with one box feature"),
        "{text}"
    );
    let check = check.as_ref().expect("the check stays in the report");
    assert_eq!(check.result, CheckResult::NotChecked);
    assert!(!report.satisfied);
}

#[test]
fn an_unparseable_decision_mentioning_the_goal_blocks() {
    let project = Project::new("broken-decision");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let raw = format!("{{\"v\": 1, \"id\": \"{DECISION}\", \"note\": \"{GOAL}\"");
    project.task_bytes(DECISION, &project.base, raw.as_bytes(), human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.open_decisions, vec![DECISION.to_string()]);
    assert!(!report.satisfied);
}

#[test]
fn a_decision_with_a_mismatched_id_mentioning_the_goal_blocks() {
    let project = Project::new("mismatched-decision");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let mut wrong = decision(&[REQUIREMENT], None);
    wrong.id = "other-decision".into();
    project.task(DECISION, &project.base, &wrong, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.open_decisions, vec![DECISION.to_string()]);
    assert!(!report.satisfied);
}

#[test]
fn a_goal_with_no_requirements_is_satisfied_but_has_no_confirmed_requirement() {
    let project = Project::new("empty");
    let goal = goal_with(&[]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());

    let report = gate::evaluate(&project.git, GOAL, &goal_tip).unwrap();
    assert!(report.requirements.is_empty());
    assert_eq!(report.confirmed_requirements, 0);
    assert!(report.satisfied);
    assert_eq!(
        report.reasons(),
        vec!["the goal has no confirmed requirement".to_string()]
    );
    assert_eq!(
        report.summary(),
        policy::GateSummary {
            satisfied: true,
            confirmed_requirements: 0,
        },
        "the policy, not the gate, stops an agent here"
    );
}

#[test]
fn a_malformed_requirement_makes_the_gate_unsatisfied() {
    let project = Project::new("malformed");
    let mut requirement = Item::new(REQUIREMENT.into(), "requirement", "Broken".into());
    requirement.extra.insert(
        "volume_limit".into(),
        json!({"path": "Bracket.sc", "max_mm3": 1.0}),
    );
    requirement.extra.insert(
        "envelope".into(),
        json!({"path": "Bracket.sc", "max_mm": [1.0, 1.0, 1.0]}),
    );
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(
        matches!(
            report.requirements[0].1,
            gate::RequirementVerdict::Malformed(_)
        ),
        "{:?}",
        report.requirements[0].1
    );
    assert!(report.requirements[0].2.is_none());
    assert!(!report.satisfied);
}

#[test]
fn an_unreadable_requirement_makes_the_gate_unsatisfied() {
    let project = Project::new("unreadable");
    let raw = b"{ this is not a definition";
    project.task_bytes(REQUIREMENT, &project.base, raw, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(
        &goal_tip,
        &[(Item::path(REQUIREMENT), Some(raw.to_vec()))],
    );

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(
        matches!(
            report.requirements[0].1,
            gate::RequirementVerdict::Malformed(_)
        ),
        "{:?}",
        report.requirements[0].1
    );
    assert!(!report.satisfied);
}

#[test]
fn an_agent_written_requirement_definition_is_refused() {
    let project = Project::new("agent-requirement");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let weakened = confirmed(REQUIREMENT, envelope([100.0, 100.0, 100.0]));
    project.advance(REQUIREMENT, &[item_change(&weakened)], agent());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&weakened)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(
        matches!(
            report.requirements[0].1,
            gate::RequirementVerdict::Malformed(_)
        ),
        "an agent-authored confirmed definition must not count: {:?}",
        report.requirements[0].1
    );
    assert!(!report.satisfied);
}

#[test]
fn a_manual_requirement_blocks_until_a_person_waives_it() {
    let project = Project::new("manual");
    let requirement = confirmed(REQUIREMENT, kinds::Constraint::Manual);
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(&goal_tip, &[item_change(&requirement)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.requirements[0].1,
        gate::RequirementVerdict::Uncovered("no measurable constraint".into())
    );
    assert!(!report.satisfied);
    assert!(
        report.reasons().contains(&format!(
            "requirement {REQUIREMENT} is not covered: no measurable constraint"
        )),
        "{:?}",
        report.reasons()
    );
    assert_eq!(
        report.requirements[0].2.as_ref().unwrap().result,
        CheckResult::Manual
    );
    assert_eq!(
        report.requirements[0]
            .2
            .as_ref()
            .unwrap()
            .inputs
            .method,
        "intcad.manual"
    );

    let decision = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    project.task(DECISION, &project.base, &decision, human());
    let waived = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        waived.requirements[0].1,
        gate::RequirementVerdict::Waived {
            decision: DECISION.into()
        }
    );
    assert!(waived.satisfied, "{:?}", waived.reasons());
}

#[test]
fn a_partial_clone_is_refused() {
    let project = Project::new("partial");
    // A promisor remote is the marker open_local_evidence refuses, even without a checkout.
    project
        .git
        .text(&["config", "remote.origin.promisor", "true"])
        .unwrap();
    let error = gate::evaluate(&project.git, GOAL, &project.base).unwrap_err();
    assert!(
        error.to_string().contains("partial clone"),
        "{error}"
    );
}

#[test]
fn a_shallow_or_promisor_repository_cannot_evaluate_evidence() {
    let project = Project::new("incomplete-evidence");
    let goal = goal_with(&[]);
    let tip = project.task(GOAL, &project.base, &goal, human());
    let report = gate::evaluate(&project.git, GOAL, &tip).unwrap();
    assert!(report.satisfied, "{:?}", report.reasons());

    std::fs::write(project.git.git_dir().join("shallow"), format!("{tip}\n")).unwrap();
    let error = gate::evaluate(&project.git, GOAL, &tip).unwrap_err();
    assert!(
        error.to_string().contains("shallow"),
        "a shallow repository has incomplete evidence: {error}"
    );
    std::fs::remove_file(project.git.git_dir().join("shallow")).unwrap();

    let marker = project
        .git
        .git_dir()
        .join("objects/pack/pack-unavailable.promisor");
    std::fs::write(&marker, []).unwrap();
    let error = gate::evaluate(&project.git, GOAL, &tip).unwrap_err();
    assert!(
        error.to_string().contains("promisor"),
        "a promisor pack has incomplete evidence: {error}"
    );
    std::fs::remove_file(marker).unwrap();
    assert!(gate::evaluate(&project.git, GOAL, &tip).unwrap().satisfied);
}

#[test]
fn a_candidate_not_on_the_goal_branch_is_refused() {
    let project = Project::new("off-branch");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(
        &project.base,
        &[item_change(&goal), item_change(&requirement)],
    );

    let error = gate::evaluate(&project.git, GOAL, &candidate).unwrap_err();
    assert!(
        error.to_string().contains("not on the goal branch"),
        "{error}"
    );
}

#[test]
fn an_uncovered_measurement_error_is_waivable_by_a_person() {
    let project = Project::new("missing-waiver");
    let requirement = confirmed(
        REQUIREMENT,
        kinds::Constraint::Envelope {
            path: "Missing.sc".into(),
            max_mm: [20.0, 30.0, 40.0],
        },
    );
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(&goal_tip, &[item_change(&requirement)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    let (_, verdict, check) = report_for(&report, REQUIREMENT);
    let gate::RequirementVerdict::Uncovered(text) = verdict else {
        panic!("expected an uncovered verdict, got {verdict:?}");
    };
    assert!(text.contains("does not exist"), "{text}");
    assert!(check.is_none(), "a measurement error has no check");
    assert!(!report.satisfied);

    let decision = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    project.task(DECISION, &project.base, &decision, human());
    let waived = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        waived.requirements[0].1,
        gate::RequirementVerdict::Waived {
            decision: DECISION.into()
        }
    );
    assert!(waived.satisfied, "{:?}", waived.reasons());
}

#[test]
fn a_non_primitive_design_is_waivable_by_a_person() {
    let project = Project::new("sketch-waiver");
    let requirement = confirmed(
        REQUIREMENT,
        kinds::Constraint::Envelope {
            path: "Sketch.sc".into(),
            max_mm: [20.0, 30.0, 40.0],
        },
    );
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Sketch.sc".into(), Some(sketch_design())),
        ],
    );

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(
        matches!(
            report.requirements[0].1,
            gate::RequirementVerdict::Uncovered(_)
        ),
        "{:?}",
        report.requirements[0].1
    );
    assert!(!report.satisfied);

    let decision = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    project.task(DECISION, &project.base, &decision, human());
    let waived = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        waived.requirements[0].1,
        gate::RequirementVerdict::Waived {
            decision: DECISION.into()
        }
    );
    assert!(waived.satisfied, "{:?}", waived.reasons());
}

#[test]
fn a_goal_with_one_waived_requirement_and_the_rest_passed_is_ready_for_a_person() {
    let project = Project::new("waived-and-passed");
    let volume = confirmed(
        REQUIREMENT,
        kinds::Constraint::VolumeLimit { path: "Bracket.sc".into(), max_mm3: 24_000.0 },
    );
    project.task(REQUIREMENT, &project.base, &volume, human());
    // A limit on a design the app does not measure: not checked, so not the person's to tick.
    let bounds = confirmed(
        SECOND,
        kinds::Constraint::Envelope { path: "Sketch.sc".into(), max_mm: [20.0, 30.0, 40.0] },
    );
    project.task(SECOND, &project.base, &bounds, human());
    let goal = goal_with(&[REQUIREMENT, SECOND]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[item_change(&volume), item_change(&bounds), ("Sketch.sc".into(), Some(sketch_design()))],
    );

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report_for(&report, REQUIREMENT).1, gate::RequirementVerdict::Pass);
    assert!(matches!(report_for(&report, SECOND).1, gate::RequirementVerdict::Uncovered(_)));
    assert!(!report.ready_for_human_acceptance(), "an unmeasured limit keeps the goal from review");

    let decision = decision(&[SECOND], Some(waiver(&tree, &[SECOND])));
    project.task(DECISION, &project.base, &decision, human());
    let waived = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report_for(&waived, REQUIREMENT).1, gate::RequirementVerdict::Pass);
    assert_eq!(report_for(&waived, SECOND).1, gate::RequirementVerdict::Waived { decision: DECISION.into() });
    assert!(waived.satisfied, "{:?}", waived.reasons());
    assert!(waived.ready_for_human_acceptance(), "a waived row and a passed row are ready for the person's review");
    // The reply the Assistant reads names that row `waived`.
    let rows = serde_json::to_value(&waived.requirements).unwrap();
    assert!(rows.to_string().contains("\"waived\""), "{rows}");
}

#[test]
fn an_older_confirmed_requirement_does_not_count_until_carried_again() {
    let project = Project::new("older-definition");
    let older = confirmed(REQUIREMENT, envelope([30.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &older, human());
    let tightened = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.advance(REQUIREMENT, &[item_change(&tightened)], human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());

    let (older_candidate, _) = project.candidate(&goal_tip, &[item_change(&older)]);
    let refused = gate::evaluate(&project.git, GOAL, &older_candidate).unwrap();
    assert_eq!(
        refused.requirements[0].1,
        gate::RequirementVerdict::Malformed(
            "the candidate carries an older definition of this requirement; carry it again".into()
        )
    );
    assert!(!refused.satisfied);
    assert!(refused.requirements[0].2.is_none());

    let (carried, _) = project.candidate(&goal_tip, &[item_change(&tightened)]);
    let passed = gate::evaluate(&project.git, GOAL, &carried).unwrap();
    assert_eq!(
        passed.requirements[0].1,
        gate::RequirementVerdict::Pass,
        "the tightened definition is carried"
    );
    assert!(passed.satisfied, "{:?}", passed.reasons());
}

#[test]
fn a_requirement_definition_never_on_its_branch_is_refused() {
    let project = Project::new("foreign-definition");
    let declared = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &declared, human());
    let foreign = confirmed(REQUIREMENT, envelope([25.0, 30.0, 40.0]));
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&foreign)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.requirements[0].1,
        gate::RequirementVerdict::Malformed(
            "the candidate's definition of this requirement is not from its own branch".into()
        )
    );
    assert!(!report.satisfied);
}

#[test]
fn a_deleted_item_definition_blocks() {
    let project = Project::new("deleted-item");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);
    let (missing, _) = project.candidate(&project.base, &[]);
    project
        .git
        .text(&["update-ref", "refs/heads/task/corrupt-deleted", &missing])
        .unwrap();

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.unreadable_items,
        vec!["corrupt-deleted".to_string()]
    );
    assert!(!report.satisfied);
    assert!(
        report.reasons().contains(
            &"work item corrupt-deleted cannot be read; repair or remove the branch task/corrupt-deleted"
                .to_string()
        ),
        "{:?}",
        report.reasons()
    );
}

#[test]
fn a_symlinked_item_definition_blocks() {
    let project = Project::new("symlink-item");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);
    project.symlink_item("corrupt-symlink");

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.unreadable_items,
        vec!["corrupt-symlink".to_string()]
    );
    assert!(!report.satisfied);
    assert!(
        report.reasons().contains(
            &"work item corrupt-symlink cannot be read; repair or remove the branch task/corrupt-symlink"
                .to_string()
        ),
        "{:?}",
        report.reasons()
    );
}

#[test]
fn an_unreadable_goal_ref_makes_the_gate_report_it() {
    let project = Project::new("unreadable-goal");
    let goal_tip = project.task(GOAL, &project.base, &goal_with(&[]), human());
    // The task ref now names an object that is not a commit. The candidate itself is a valid
    // goal commit, so the whole evaluation must report the unreadable ref rather than fail.
    let blob = project.git.write_blob(b"not a commit").unwrap();
    project.ref_to_object(GOAL, &blob);

    let report = gate::evaluate(&project.git, GOAL, &goal_tip).unwrap();
    assert_eq!(report.unreadable_items, vec![GOAL.to_string()]);
    assert!(!report.satisfied);
    assert!(
        report.reasons().contains(&format!(
            "work item {GOAL} cannot be read; repair or remove the branch task/{GOAL}"
        )),
        "{:?}",
        report.reasons()
    );
}

#[test]
fn a_requirement_introduced_by_an_agent_side_commit_merged_by_a_person_is_refused() {
    let project = Project::new("agent-requirement-side");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    let requirement_tip = project.task(REQUIREMENT, &project.base, &requirement, human());
    // An agent writes a weaker definition on a side branch; a person merges it without editing.
    let weakened = confirmed(REQUIREMENT, envelope([100.0, 100.0, 100.0]));
    let side_tree = project
        .git
        .tree_from(Some(&project.base), &[item_change(&weakened)])
        .unwrap();
    let side = project
        .git
        .commit_object(
            &side_tree,
            std::slice::from_ref(&project.base),
            &message("Work Items: agent requirement rewrite", agent()),
        )
        .unwrap();
    let merged = project.merge_task(REQUIREMENT, &requirement_tip, &side, human());
    let goal_tip = project.task(GOAL, &merged, &goal_with(&[REQUIREMENT]), human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&weakened)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(
        matches!(
            report.requirements[0].1,
            gate::RequirementVerdict::Malformed(_)
        ),
        "an agent-attributed side definition must stay refused after a person's merge: {:?}",
        report.requirements[0].1
    );
    assert!(!report.satisfied);
}

#[cfg(feature = "test-support")]
#[test]
fn a_small_goal_evaluation_stays_within_the_command_budget() {
    let project = Project::new("spawn-budget");
    let older = confirmed(REQUIREMENT, envelope([30.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &older, human());
    let passing = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.advance(REQUIREMENT, &[item_change(&passing)], human());
    let missing = confirmed(SECOND, envelope([20.0, 30.0, 39.0]));
    project.task(SECOND, &project.base, &missing, human());
    let goal = goal_with(&[REQUIREMENT, SECOND]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let first_ticket = project.task(TICKET, &goal_tip, &ticket(GOAL), human());
    let mut second = ticket(GOAL);
    second.id = "ticket-2".into();
    let second_ticket = project.task("ticket-2", &first_ticket, &second, human());
    let (candidate, tree) = project.candidate(
        &second_ticket,
        &[item_change(&passing), item_change(&missing)],
    );
    let first_decision = decision(&[SECOND], Some(waiver(&tree, &[SECOND])));
    project.task(DECISION, &project.base, &first_decision, human());

    intcad_project::work_items::git::reset_test_spawn_count();
    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    let confirmed_spawns = intcad_project::work_items::git::test_spawn_count();
    println!("gate Git spawns (all confirmed): {confirmed_spawns}");
    assert!(
        confirmed_spawns < 80,
        "the gate spawned {confirmed_spawns} Git commands; the budget is 80"
    );
    assert!(report.satisfied, "{:?}", report.reasons());

    // The same goal with one requirement carried at its older definition: the refusal path
    // must also stay inside the budget.
    let (older_candidate, older_tree) = project.candidate(
        &second_ticket,
        &[item_change(&older), item_change(&missing)],
    );
    let replacement = decision(&[SECOND], Some(waiver(&older_tree, &[SECOND])));
    project.advance(DECISION, &[item_change(&replacement)], human());

    intcad_project::work_items::git::reset_test_spawn_count();
    let older_report = gate::evaluate(&project.git, GOAL, &older_candidate).unwrap();
    let older_spawns = intcad_project::work_items::git::test_spawn_count();
    println!("gate Git spawns (older definition): {older_spawns}");
    assert!(
        older_spawns < 80,
        "the gate spawned {older_spawns} Git commands on the older-definition path; the budget is 80"
    );
    assert!(
        matches!(
            older_report.requirements[0].1,
            gate::RequirementVerdict::Malformed(_)
        ),
        "{:?}",
        older_report.requirements[0].1
    );
}

#[test]
fn the_requirement_branch_tip_is_the_measured_limit() {
    let project = Project::new("tip-measured");
    let older = confirmed(REQUIREMENT, envelope([30.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &older, human());
    let tightened = confirmed(REQUIREMENT, envelope([20.0, 30.0, 39.0]));
    project.advance(REQUIREMENT, &[item_change(&tightened)], human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&tightened)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.requirements[0].1,
        gate::RequirementVerdict::Miss,
        "the tightened tip limit [20,30,39] must measure the 40 mm Z extent as a miss"
    );
    assert!(!report.satisfied);
}

#[test]
fn a_confirmed_requirement_flipped_to_pending_blocks() {
    let project = Project::new("confirmed-to-pending");
    let confirmed = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &confirmed, human());
    let pending = requirement(
        REQUIREMENT,
        kinds::RequirementState::Pending,
        envelope([20.0, 30.0, 40.0]),
    );
    // A raw or legacy commit flips the confirmed definition to pending.
    project.advance(REQUIREMENT, &[item_change(&pending)], "");
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&pending)]);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.requirements[0].1,
        gate::RequirementVerdict::Malformed(
            "this requirement was confirmed and is now pending; a person must confirm it again"
                .into()
        )
    );
    assert!(report.requirements[0].2.is_none());
    assert!(!report.satisfied);
}

#[test]
fn an_agent_side_choice_does_not_count_after_a_person_merges_it() {
    let project = Project::new("agent-side-choice");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );

    let open = decision(&[REQUIREMENT], None);
    let mainline = project.task(DECISION, &project.base, &open, human());
    let chosen = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    let side_tree = project
        .git
        .tree_from(Some(&project.base), &[item_change(&chosen)])
        .unwrap();
    let side = project
        .git
        .commit_object(
            &side_tree,
            std::slice::from_ref(&project.base),
            &message("Work Items: agent choice on a side branch", agent()),
        )
        .unwrap();
    project.merge_task(DECISION, &mainline, &side, human());

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.requirements[0].1,
        gate::RequirementVerdict::Miss,
        "an agent-attributed side choice must not become a person's waiver"
    );
    assert!(!report.satisfied);
}

#[test]
fn a_person_side_choice_counts_after_a_person_merges_it() {
    let project = Project::new("person-side-choice");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, tree) = project.candidate(
        &goal_tip,
        &[
            item_change(&requirement),
            ("Bracket.sc".into(), Some(box_design(20, 30, 41))),
        ],
    );

    let open = decision(&[REQUIREMENT], None);
    let mainline = project.task(DECISION, &project.base, &open, human());
    let chosen = decision(&[REQUIREMENT], Some(waiver(&tree, &[REQUIREMENT])));
    let side_tree = project
        .git
        .tree_from(Some(&project.base), &[item_change(&chosen)])
        .unwrap();
    let side = project
        .git
        .commit_object(
            &side_tree,
            std::slice::from_ref(&project.base),
            &message("Work Items: person choice on a side branch", human()),
        )
        .unwrap();
    project.merge_task(DECISION, &mainline, &side, human());

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(
        report.requirements[0].1,
        gate::RequirementVerdict::Waived {
            decision: DECISION.into()
        }
    );
    assert!(report.satisfied, "{:?}", report.reasons());
}

#[test]
fn a_non_commit_task_tip_blocks_without_an_error() {
    let project = Project::new("non-commit-tip");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);
    let blob = project.git.write_blob(b"not a commit").unwrap();
    project.ref_to_object("corrupt-blob", &blob);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert_eq!(report.unreadable_items, vec!["corrupt-blob".to_string()]);
    assert!(!report.satisfied);
    assert!(
        report.reasons().contains(
            &"work item corrupt-blob cannot be read; repair or remove the branch task/corrupt-blob"
                .to_string()
        ),
        "{:?}",
        report.reasons()
    );
}

#[test]
fn a_nested_task_ref_is_not_a_work_item() {
    let project = Project::new("nested-ref");
    let requirement = confirmed(REQUIREMENT, envelope([20.0, 30.0, 40.0]));
    project.task(REQUIREMENT, &project.base, &requirement, human());
    let goal = goal_with(&[REQUIREMENT]);
    let goal_tip = project.task(GOAL, &project.base, &goal, human());
    let (candidate, _) = project.candidate(&goal_tip, &[item_change(&requirement)]);
    let blob = project.git.write_blob(b"not a commit").unwrap();
    project.ref_to_object("nested/ref", &blob);

    let report = gate::evaluate(&project.git, GOAL, &candidate).unwrap();
    assert!(report.unreadable_items.is_empty(), "{:?}", report.unreadable_items);
    assert!(report.satisfied, "{:?}", report.reasons());
}
