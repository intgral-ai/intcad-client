use std::path::PathBuf;

use intcad_project::{
    project::tickets::{Host, Person},
    work_items::{
        Actor, CheckResult, Git, Item, Link, actor_of_commit, format,
        panel::{GoalPublication, GoalReviewView, Panel, read_goal_history},
    },
};
use serde_json::json;
use solidcraft_engine::Session;

const GOAL: &str = "goal";
const REQUIREMENT: &str = "volume";
const REFERENCE: &str = "refs/heads/task/goal";

struct Project {
    root: PathBuf,
    git: Git,
    head: String,
    tip: String,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn requirement(limit: f64) -> Item {
    let mut rule = Item::new(REQUIREMENT.into(), "requirement", "Volume limit".into());
    rule.extra
        .insert("volume_limit".into(), json!({"path":"Bracket.sc","max_mm3":limit}));
    rule
}

fn goal() -> Item {
    let mut goal = Item::new(GOAL.into(), "goal", "Bracket fits volume limit".into());
    goal.links.push(Link {
        rel: "requires".into(),
        id: REQUIREMENT.into(),
        extra: Default::default(),
    });
    goal
}

fn def(item: &Item) -> (String, Option<Vec<u8>>) {
    (Item::path(&item.id), Some(format::item_bytes(item).unwrap()))
}

fn design(width: u32, additional_feature: bool) -> Vec<u8> {
    let mut engine = Session::default();
    engine
        .execute("solid.box", &json!({"length":2,"width":width,"height":4}))
        .unwrap();
    if additional_feature {
        engine
            .execute("solid.box", &json!({"length":1,"width":1,"height":1}))
            .unwrap();
    }
    solidcraft_io::write_design(&engine.doc)
}

impl Project {
    fn new(limit: f64) -> Self {
        let root = std::env::temp_dir().join(format!("intcad-goal-{}", format::new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let init = std::process::Command::new("git")
            .current_dir(&root)
            .args(["init", "-qb", "main"])
            .output()
            .unwrap();
        assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
        let git = Git::open(&root).unwrap();
        git.text(&["config", "user.name", "Goal Test"]).unwrap();
        git.text(&["config", "user.email", "goal@example.invalid"]).unwrap();
        git.text(&["config", "gc.auto", "0"]).unwrap();
        git.text(&["config", "maintenance.auto", "false"]).unwrap();
        let live = root.join("Bracket.sc");
        std::fs::write(&live, design(1, false)).unwrap();
        intcad_project::project::attach(&live).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "checkout baseline"]).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let tree = git
            .tree_from(
                Some(&head),
                &[
                    def(&goal()),
                    def(&requirement(limit)),
                    ("Bracket.sc".into(), Some(design(3, false))),
                ],
            )
            .unwrap();
        let tip = git
            .commit_object(&tree, std::slice::from_ref(&head), "goal candidate")
            .unwrap();
        git.text(&["update-ref", REFERENCE, &tip]).unwrap();
        Self { root, git, head, tip }
    }

    fn advance(&mut self, changes: &[(String, Option<Vec<u8>>)]) {
        let tree = self.git.tree_from(Some(&self.tip), changes).unwrap();
        let commit = self
            .git
            .commit_object(&tree, std::slice::from_ref(&self.tip), "advance goal")
            .unwrap();
        self.git.text(&["update-ref", REFERENCE, &commit, &self.tip]).unwrap();
        self.tip = commit;
    }

    fn panel(&self) -> Panel {
        let mut panel = Panel::default();
        panel.observe(Some(&self.root));
        assert!(panel.open(&panel.context(), GOAL));
        panel
    }

    fn refs(&self) -> String {
        self.git
            .text(&["for-each-ref", "--format=%(refname):%(objectname)"])
            .unwrap()
    }

    fn objects(&self) -> String {
        self.git.text(&["count-objects", "-v"]).unwrap()
    }

    fn review(&self, panel: &mut Panel) -> GoalReviewView {
        let job = panel
            .begin_goal_review(&host("alice"), &panel.context(), GOAL, &self.tip)
            .unwrap();
        panel.complete_goal_review(&host("alice"), job.run()).unwrap()
    }
}

fn host(id: &str) -> Host {
    Host {
        enabled: true,
        account: Some(Person {
            account: id.into(),
            name: "Display Name".into(),
        }),
        ..Default::default()
    }
}

fn confirm(panel: &mut Panel, host: &Host, review: &GoalReviewView) -> GoalPublication {
    match panel.begin_goal_confirmation(host, &panel.context(), &review.id, GOAL, &review.tip, &review.tree) {
        Ok(job) => panel.complete_goal_confirmation(host, job.run()),
        Err(result) => result,
    }
}

#[test]
fn a_read_only_review_and_affirmative_confirmation_record_exact_evidence_once() {
    let mut repo = Project::new(24.0);
    let mut panel = repo.panel();
    let (refs, objects) = (repo.refs(), repo.objects());
    let review = repo.review(&mut panel);
    let check = review.check.as_ref().unwrap();
    assert_eq!(check.result, CheckResult::Pass);
    assert_eq!(check.measured, Some(24.0));
    assert_eq!(check.inputs.method, "intcad.engine.single_box_volume");
    assert_eq!(check.inputs.units, "mm3");
    assert_eq!(check.inputs.selection, json!("whole_design"));
    assert_eq!(check.inputs.paths[0].path, "Bracket.sc");
    assert_eq!(
        check.inputs.paths[0].blob,
        repo.git.resolve(&format!("{}:Bracket.sc", repo.tip)).unwrap()
    );
    assert_eq!(check.inputs.requirements[0].id, REQUIREMENT);
    assert_eq!(
        check.inputs.requirements[0].blob,
        repo.git
            .resolve(&format!("{}:{}", repo.tip, Item::path(REQUIREMENT)))
            .unwrap()
    );
    assert_eq!(repo.refs(), refs);
    assert_eq!(repo.objects(), objects);
    assert!(read_goal_history(&repo.root, GOAL, &repo.tip).unwrap().is_empty());

    let GoalPublication::Recorded { receipt } = confirm(&mut panel, &host("alice"), &review) else {
        panic!("expected a native receipt");
    };
    assert_eq!(repo.git.resolve(REFERENCE).unwrap(), receipt.commit);
    assert_eq!(repo.git.parents(&receipt.commit).unwrap(), [repo.tip.as_str()]);
    let changes = repo
        .git
        .text(&["diff-tree", "--no-commit-id", "--name-status", "-r", &receipt.commit])
        .unwrap();
    assert_eq!(changes.lines().count(), 2);
    assert!(
        changes
            .lines()
            .all(|line| line.starts_with("A\t.intcad/work-items/goal/events/"))
    );
    assert_eq!(repo.git.resolve("HEAD").unwrap(), repo.head);
    assert!(repo.git.status().unwrap().is_empty());
    assert!(repo.git.refs(&["refs/intcad"]).unwrap().is_empty());
    assert!(!matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Recorded { .. }
    ));

    repo.tip = receipt.commit.clone();
    let comment = Item::event_path(GOAL, "later-comment");
    repo.advance(&[(
        comment,
        Some(format::event_bytes(&format::Event::new("comment", "Other".into(), Some("note".into()))).unwrap()),
    )]);
    let records = read_goal_history(&repo.root, GOAL, &repo.tip).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].commit, receipt.commit);
    assert_eq!(records[0].actor, "alice");
    assert_eq!(records[0].actor_provenance, "reported_unverified");
    assert_eq!(records[0].check, *check);
    assert!(records[0].applicable);
    let mut reopened = repo.panel();
    let reconsidered = repo.review(&mut reopened);
    assert!(!matches!(
        confirm(&mut reopened, &host("alice"), &reconsidered),
        GoalPublication::Recorded { .. }
    ));

    repo.advance(&[("Bracket.sc".into(), Some(design(4, false)))]);
    let records = read_goal_history(&repo.root, GOAL, &repo.tip).unwrap();
    assert_eq!(records.len(), 1);
    assert!(!records[0].applicable);
}

#[test]
fn a_forged_pass_with_exact_inputs_does_not_override_a_measured_miss() {
    let mut repo = Project::new(20.0);
    let first = repo.review(&mut repo.panel()).check.unwrap();
    let mut forged = first;
    forged.result = CheckResult::Pass;
    forged.measured = Some(1.0);
    let mut event = format::Event::new("check_measurement", "intcad.engine".into(), None);
    event.extra.insert("check".into(), json!(forged));
    repo.advance(&[(
        Item::event_path(GOAL, "forged"),
        Some(format::event_bytes(&event).unwrap()),
    )]);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    assert_eq!(review.check.as_ref().unwrap().result, CheckResult::Miss);
    assert_eq!(review.check.as_ref().unwrap().measured, Some(24.0));
    let (refs, objects) = (repo.refs(), repo.objects());
    assert!(!matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Recorded { .. }
    ));
    assert_eq!((repo.refs(), repo.objects()), (refs, objects));
}

#[test]
fn unsupported_obligations_missing_definitions_and_incoming_work_do_not_close() {
    let mut repo = Project::new(100.0);
    let rejected = |repo: &Project| {
        let (refs, objects) = (repo.refs(), repo.objects());
        let mut panel = repo.panel();
        let review = repo.review(&mut panel);
        assert!(!review.can_confirm);
        assert!(!matches!(
            confirm(&mut panel, &host("alice"), &review),
            GoalPublication::Recorded { .. }
        ));
        assert_eq!((repo.refs(), repo.objects()), (refs, objects));
    };
    repo.advance(&[("Bracket.sc".into(), Some(design(3, true)))]);
    rejected(&repo);
    repo.advance(&[
        ("Bracket.sc".into(), Some(design(3, false))),
        (Item::path(REQUIREMENT), None),
    ]);
    rejected(&repo);
    let mut manual = requirement(100.0);
    manual.extra.insert("manual_check".into(), json!("Inspect draft angle"));
    rejected_after(&mut repo, &[def(&manual)], &rejected);
    let mut mass = requirement(100.0);
    mass.extra.remove("volume_limit");
    mass.extra.insert("mass_limit".into(), json!({"max_g":5.0}));
    rejected_after(&mut repo, &[def(&mass)], &rejected);
    let mut duplicate = goal();
    duplicate.links.push(duplicate.links[0].clone());
    rejected_after(&mut repo, &[def(&duplicate), def(&requirement(100.0))], &rejected);
    repo.advance(&[def(&goal())]);
    let mut child = Item::new("child".into(), "ticket", "Unfinished ticket".into());
    child.links.push(Link {
        rel: "parent".into(),
        id: GOAL.into(),
        extra: Default::default(),
    });
    let child_tree = repo.git.tree_from(Some(&repo.head), &[def(&child)]).unwrap();
    let child_tip = repo
        .git
        .commit_object(&child_tree, std::slice::from_ref(&repo.head), "child candidate")
        .unwrap();
    repo.git
        .text(&["update-ref", "refs/heads/task/child", &child_tip])
        .unwrap();
    rejected(&repo);
}

#[test]
fn prose_obligations_are_outside_the_supported_scope() {
    let mut repo = Project::new(100.0);
    let mut manual_goal = goal();
    manual_goal.description = "Manually verify fit and obtain a second signature".into();
    repo.advance(&[def(&manual_goal)]);
    assert!(!repo.review(&mut repo.panel()).can_confirm);
    let mut manual_limit = requirement(100.0);
    manual_limit.description = "Inspect the mating surface as well as the volume.".into();
    repo.advance(&[def(&goal()), def(&manual_limit)]);
    assert!(!repo.review(&mut repo.panel()).can_confirm);
}

#[test]
fn duplicate_volume_limit_keys_cannot_select_the_passing_value() {
    let mut repo = Project::new(100.0);
    for bytes in [
        br#"{"v":1,"id":"volume","kind":"requirement","title":"Limit","volume_limit":{"path":"Bracket.sc","max_mm3":1,"max_mm3":100}}"#.as_slice(),
        br#"{"v":1,"id":"volume","kind":"requirement","title":"Limit","volume_limit":{"path":"Bracket.sc","max_mm3":1},"volume_limit":{"path":"Bracket.sc","max_mm3":100}}"#.as_slice(),
    ] {
        repo.advance(&[(Item::path(REQUIREMENT), Some(bytes.to_vec()))]);
        assert!(!repo.review(&mut repo.panel()).can_confirm);
    }
}

#[test]
fn packaged_resources_are_outside_the_supported_scope() {
    let mut repo = Project::new(100.0);
    let mut bytes: serde_json::Value = serde_json::from_slice(&design(3, false)).unwrap();
    bytes["canvases"] = json!([{
        "id":10, "name":"drawing", "format":"png",
        "data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jR1kAAAAASUVORK5CYII=",
        "pixels":[1,1], "plane":{"type":"origin","name":"XY"}, "center":[0,0], "width":1
    }]);
    let doc = solidcraft_io::read_design(&serde_json::to_vec(&bytes).unwrap()).unwrap();
    let package = solidcraft_io::write_design_container(&doc).unwrap();
    repo.advance(&[("Bracket.sc".into(), Some(package))]);
    let view = repo.review(&mut repo.panel());
    assert_eq!(view.check.as_ref().unwrap().result, CheckResult::NotChecked);
    assert!(!view.can_confirm);
}

#[test]
fn clean_box_container_is_still_measured_and_same_oid_checkout_switch_refuses_confirmation() {
    let mut repo = Project::new(100.0);
    let doc = solidcraft_io::read_design(&design(3, false)).unwrap();
    let package = solidcraft_io::write_design_container(&doc).unwrap();
    repo.advance(&[("Bracket.sc".into(), Some(package))]);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    assert_eq!(review.check.unwrap().measured, Some(24.0));
    let review = repo.review(&mut panel);
    let completion = panel
        .begin_goal_confirmation(
            &host("alice"),
            &panel.context(),
            &review.id,
            GOAL,
            &review.tip,
            &review.tree,
        )
        .unwrap()
        .run();
    repo.git.text(&["checkout", "-qb", "same-head"]).unwrap();
    assert_eq!(repo.git.resolve("HEAD").unwrap(), repo.head);
    let before = (repo.refs(), repo.objects());
    assert!(matches!(
        panel.complete_goal_confirmation(&host("alice"), completion),
        GoalPublication::Stale
    ));
    assert_eq!((repo.refs(), repo.objects()), before);
}

#[test]
fn a_portable_lookalike_with_a_forged_value_is_not_historical_evidence() {
    let mut repo = Project::new(100.0);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    let GoalPublication::Recorded { receipt } = confirm(&mut panel, &host("alice"), &review) else {
        panic!("expected a receipt")
    };
    let bytes = |path| repo.git.blob(&receipt.commit, path).unwrap().unwrap();
    let mut check = format::parse_event(&bytes(&receipt.check_path)).unwrap();
    check.extra.get_mut("check").unwrap()["measured"] = json!(1.0);
    let closure = bytes(&receipt.closure_path);
    // Model an imported history with the same parent but fabricated evidence.
    repo.git
        .text(&["update-ref", REFERENCE, &repo.tip, &receipt.commit])
        .unwrap();
    repo.advance(&[
        (receipt.check_path.clone(), Some(format::event_bytes(&check).unwrap())),
        (receipt.closure_path.clone(), Some(closure)),
    ]);
    assert!(read_goal_history(&repo.root, GOAL, &repo.tip).unwrap().is_empty());
}

fn rejected_after(repo: &mut Project, changes: &[(String, Option<Vec<u8>>)], rejected: &impl Fn(&Project)) {
    repo.advance(changes);
    rejected(repo);
}

#[test]
fn account_context_pin_and_cancellation_are_not_transferable() {
    let repo = Project::new(100.0);
    let mut panel = repo.panel();
    assert!(
        panel
            .begin_goal_review(&Host::default(), &panel.context(), GOAL, &repo.tip)
            .is_err()
    );
    assert!(
        panel
            .begin_goal_review(&host("alice"), &panel.context(), GOAL, "HEAD")
            .is_err()
    );
    let review = repo.review(&mut panel);
    assert!(!matches!(
        confirm(&mut panel, &host("bob"), &review),
        GoalPublication::Recorded { .. }
    ));
    let review = repo.review(&mut panel);
    assert!(
        panel
            .begin_goal_confirmation(
                &host("alice"),
                "wrong-context",
                &review.id,
                GOAL,
                &review.tip,
                &review.tree
            )
            .is_err()
    );
    assert!(
        panel
            .begin_goal_confirmation(
                &host("alice"),
                &panel.context(),
                &review.id,
                GOAL,
                &review.tip,
                &repo.tip
            )
            .is_err()
    );
    let review = repo.review(&mut panel);
    assert!(panel.cancel_goal_review(&panel.context()));
    assert!(!matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Recorded { .. }
    ));
    let job = panel
        .begin_goal_review(&host("alice"), &panel.context(), GOAL, &repo.tip)
        .unwrap();
    panel.observe(None);
    panel.observe(Some(&repo.root));
    assert!(panel.complete_goal_review(&host("alice"), job.run()).is_err());
    assert_eq!(repo.git.resolve(REFERENCE).unwrap(), repo.tip);
}

#[test]
fn moved_symbolic_or_checked_out_goal_refs_cannot_publish() {
    let mut repo = Project::new(100.0);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    repo.advance(&[]);
    let objects = repo.objects();
    assert!(matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Stale
    ));
    assert_eq!(repo.git.resolve(REFERENCE).unwrap(), repo.tip);
    assert_eq!(repo.objects(), objects);

    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    repo.git
        .text(&["update-ref", "refs/heads/alias-target", &repo.tip])
        .unwrap();
    repo.git
        .text(&["symbolic-ref", REFERENCE, "refs/heads/alias-target"])
        .unwrap();
    assert!(!matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Recorded { .. }
    ));
    assert_eq!(repo.git.resolve("refs/heads/alias-target").unwrap(), repo.tip);
    repo.git.text(&["symbolic-ref", "--delete", REFERENCE]).unwrap();
    repo.git.text(&["update-ref", REFERENCE, &repo.tip]).unwrap();

    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    let linked = repo.root.join("other-checkout");
    repo.git
        .text(&["worktree", "add", linked.to_str().unwrap(), "task/goal"])
        .unwrap();
    assert!(!matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Recorded { .. }
    ));
    assert_eq!(repo.git.resolve(REFERENCE).unwrap(), repo.tip);
    repo.git
        .text(&["worktree", "remove", linked.to_str().unwrap()])
        .unwrap();

    let review = repo.review(&mut panel);
    repo.git.text(&["checkout", "-q", "task/goal"]).unwrap();
    assert!(!matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Recorded { .. }
    ));
    assert_eq!(repo.git.resolve("HEAD").unwrap(), repo.tip);
}

#[test]
fn dirty_checkout_and_late_linked_work_are_refused_before_publication() {
    let repo = Project::new(100.0);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    std::fs::write(repo.root.join("scratch.txt"), "unsaved").unwrap();
    let before = (repo.refs(), repo.objects());
    assert!(matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Refused { .. }
    ));
    assert_eq!((repo.refs(), repo.objects()), before);
    assert_eq!(
        std::fs::read_to_string(repo.root.join("scratch.txt")).unwrap(),
        "unsaved"
    );
    std::fs::remove_file(repo.root.join("scratch.txt")).unwrap();

    let review = repo.review(&mut panel);
    let mut child = Item::new("child".into(), "ticket", "Late linked ticket".into());
    child.links.push(Link {
        rel: "parent".into(),
        id: GOAL.into(),
        extra: Default::default(),
    });
    let tree = repo.git.tree_from(Some(&repo.head), &[def(&child)]).unwrap();
    let child_tip = repo
        .git
        .commit_object(&tree, std::slice::from_ref(&repo.head), "linked work arrived")
        .unwrap();
    repo.git
        .text(&["update-ref", "refs/remotes/origin/task/child", &child_tip])
        .unwrap();
    let before = (repo.refs(), repo.objects());
    assert!(matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Refused { .. }
    ));
    assert_eq!((repo.refs(), repo.objects()), before);
}

#[test]
fn owned_requirement_refs_can_block_but_cannot_replace_the_reviewed_limit() {
    let repo = Project::new(100.0);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    let path = Item::event_path(REQUIREMENT, "manual-verification");
    let manual = format::Event::new("manual_check", "Other".into(), Some("Check fit".into()));
    let tree = repo
        .git
        .tree_from(Some(&repo.tip), &[(path, Some(format::event_bytes(&manual).unwrap()))])
        .unwrap();
    let tip = repo
        .git
        .commit_object(&tree, std::slice::from_ref(&repo.tip), "new requirement activity")
        .unwrap();
    let fetched = "refs/remotes/origin/task/volume";
    repo.git.text(&["update-ref", fetched, &tip]).unwrap();
    assert!(
        !repo.review(&mut repo.panel()).can_confirm,
        "the same definition with conflicting activity must not close"
    );
    let before = (repo.refs(), repo.objects());
    assert!(matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Refused { .. }
    ));
    assert_eq!((repo.refs(), repo.objects()), before);

    repo.git.text(&["update-ref", "-d", fetched, &tip]).unwrap();
    let tree = repo.git.tree_from(Some(&repo.tip), &[def(&requirement(1.0))]).unwrap();
    let tip = repo
        .git
        .commit_object(&tree, std::slice::from_ref(&repo.tip), "competing limit")
        .unwrap();
    repo.git.text(&["update-ref", "refs/heads/task/volume", &tip]).unwrap();
    let review = repo.review(&mut repo.panel());
    assert!(!review.can_confirm);
    assert_eq!(
        review.max_mm3,
        Some(100.0),
        "the peer ref is a conflict, never a measurement input"
    );
}

#[test]
fn closure_from_a_second_parent_survives_readback_and_blocks_reclose_after_removal() {
    let mut repo = Project::new(100.0);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    let GoalPublication::Recorded { receipt } = confirm(&mut panel, &host("alice"), &review) else {
        panic!("expected a receipt")
    };
    let base = repo.git.commit_tree(&repo.tip).unwrap();
    let first = repo
        .git
        .commit_object(&base, std::slice::from_ref(&repo.tip), "first parent without closure")
        .unwrap();
    let merged_tree = repo.git.commit_tree(&receipt.commit).unwrap();
    let merged = repo
        .git
        .commit_object(
            &merged_tree,
            &[first, receipt.commit.clone()],
            "merge closure from side branch",
        )
        .unwrap();
    repo.git
        .text(&["update-ref", REFERENCE, &merged, &receipt.commit])
        .unwrap();
    repo.tip = merged;
    let readback = read_goal_history(&repo.root, GOAL, &repo.tip).unwrap();
    assert_eq!(readback.len(), 1);
    assert_eq!(readback[0].commit, receipt.commit);
    assert_eq!(readback[0].actor_provenance, "reported_unverified");
    assert!(readback[0].present);

    repo.advance(&[(receipt.check_path, None), (receipt.closure_path, None)]);
    let readback = read_goal_history(&repo.root, GOAL, &repo.tip).unwrap();
    assert_eq!(readback.len(), 1);
    assert_eq!(readback[0].commit, receipt.commit);
    assert!(!readback[0].present);
    assert!(readback[0].applicable);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    assert!(!review.can_confirm);
    assert!(!matches!(
        confirm(&mut panel, &host("alice"), &review),
        GoalPublication::Recorded { .. }
    ));
}

#[test]
fn confirmation_worker_cannot_publish_and_live_account_or_cancel_revokes_authority() {
    let repo = Project::new(100.0);
    let mut panel = repo.panel();
    let approve = |panel: &mut Panel| {
        let review = repo.review(panel);
        panel
            .begin_goal_confirmation(
                &host("alice"),
                &panel.context(),
                &review.id,
                GOAL,
                &review.tip,
                &review.tree,
            )
            .unwrap()
    };
    let job = approve(&mut panel);
    assert!(
        panel
            .begin_goal_review(&host("alice"), &panel.context(), GOAL, &repo.tip)
            .is_err()
    );
    let refs = repo.refs();
    let completion = std::thread::spawn(move || job.run()).join().unwrap();
    assert_eq!(repo.refs(), refs, "the worker cannot advance any ref");
    assert!(matches!(
        panel.complete_goal_confirmation(&host("bob"), completion),
        GoalPublication::Refused { .. }
    ));
    assert_eq!(repo.refs(), refs);

    let cancelled = approve(&mut panel).run();
    assert!(panel.cancel_goal_review(&panel.context()));
    let new = approve(&mut panel).run();
    assert!(matches!(
        panel.complete_goal_confirmation(&host("alice"), cancelled),
        GoalPublication::Refused { .. }
    ));
    assert_eq!(repo.refs(), refs, "a late completion cannot spend newer authority");
    assert!(matches!(
        panel.complete_goal_confirmation(&host("alice"), new),
        GoalPublication::Recorded { .. }
    ));
}

#[test]
fn requirement_arrival_after_confirmation_preparation_invalidates_publication() {
    let repo = Project::new(100.0);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    let job = panel
        .begin_goal_confirmation(
            &host("alice"),
            &panel.context(),
            &review.id,
            GOAL,
            &review.tip,
            &review.tree,
        )
        .unwrap();
    let prepared = job.run();
    let conflict = format::Event::new("decision", "Peer".into(), Some("Requires manual signoff".into()));
    let activity = Item::event_path(REQUIREMENT, "decision");
    let tree = repo
        .git
        .tree_from(
            Some(&repo.tip),
            &[(activity, Some(format::event_bytes(&conflict).unwrap()))],
        )
        .unwrap();
    let late = repo
        .git
        .commit_object(&tree, std::slice::from_ref(&repo.tip), "late requirement")
        .unwrap();
    repo.git.text(&["update-ref", "refs/heads/task/volume", &late]).unwrap();
    let before = (repo.refs(), repo.objects());
    assert!(matches!(
        panel.complete_goal_confirmation(&host("alice"), prepared),
        GoalPublication::Stale
    ));
    assert_eq!((repo.refs(), repo.objects()), before);
}

#[test]
fn a_refreshed_displayed_pin_revokes_an_older_worker_even_if_the_ref_moves_back() {
    let mut repo = Project::new(100.0);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    let completion = panel
        .begin_goal_confirmation(
            &host("alice"),
            &panel.context(),
            &review.id,
            GOAL,
            &review.tip,
            &review.tree,
        )
        .unwrap()
        .run();
    repo.advance(&[]);
    assert!(panel.refresh(&panel.context()));
    repo.git
        .text(&["update-ref", REFERENCE, &review.tip, &repo.tip])
        .unwrap();
    assert!(matches!(
        panel.complete_goal_confirmation(&host("alice"), completion),
        GoalPublication::Stale
    ));
    assert_eq!(repo.git.resolve(REFERENCE).unwrap(), review.tip);
}

#[test]
fn a_treesame_merge_that_omits_the_second_parent_closure_does_not_erase_it() {
    let mut repo = Project::new(100.0);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    let GoalPublication::Recorded { receipt } = confirm(&mut panel, &host("alice"), &review) else {
        panic!("expected a receipt");
    };
    let first_tree = repo.git.commit_tree(&repo.tip).unwrap();
    let first = repo
        .git
        .commit_object(
            &first_tree,
            std::slice::from_ref(&repo.tip),
            "first parent without closure",
        )
        .unwrap();
    let omitted = repo
        .git
        .commit_object(
            &first_tree,
            &[first, receipt.commit.clone()],
            "merge retaining first parent's event tree",
        )
        .unwrap();
    repo.git
        .text(&["update-ref", REFERENCE, &omitted, &receipt.commit])
        .unwrap();
    repo.tip = omitted;

    assert!(repo.git.blob(&repo.tip, &receipt.closure_path).unwrap().is_none());
    assert!(repo.git.blob(&receipt.commit, &receipt.closure_path).unwrap().is_some());
    let history = read_goal_history(&repo.root, GOAL, &repo.tip).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].commit, receipt.commit);
    assert!(!history[0].present);
    assert_eq!(history[0].actor_provenance, "reported_unverified");
    let mut panel = repo.panel();
    let shown = repo.review(&mut panel);
    assert!(!shown.can_confirm);
    assert!(matches!(
        confirm(&mut panel, &host("alice"), &shown),
        GoalPublication::Refused { .. }
    ));
    assert_eq!(repo.git.resolve(REFERENCE).unwrap(), repo.tip);
}

/// A project from before the agent-first plan: one standalone goal with a legacy
/// `volume_limit` requirement and no typed `state` member. The native panel path must keep
/// closing it for a person exactly as before; the new gated entry points are additions.
#[test]
fn a_legacy_volume_goal_still_closes_through_the_panel_path() {
    let repo = Project::new(24.0);
    let mut panel = repo.panel();
    let review = repo.review(&mut panel);
    assert!(review.can_confirm);
    let check = review.check.clone().expect("the legacy volume check");
    assert_eq!(check.result, CheckResult::Pass);
    assert_eq!(check.measured, Some(24.0));

    let GoalPublication::Recorded { receipt } = confirm(&mut panel, &host("alice"), &review) else {
        panic!("a legacy volume goal still closes for a person");
    };
    assert_eq!(repo.git.resolve(REFERENCE).unwrap(), receipt.commit);
    assert_eq!(
        repo.git.parents(&receipt.commit).unwrap(),
        [repo.tip.as_str()]
    );
    let history = read_goal_history(&repo.root, GOAL, &receipt.commit).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].commit, receipt.commit);
    assert_eq!(history[0].actor, "alice");
    assert!(history[0].check.result == CheckResult::Pass);
    let message = repo
        .git
        .text(&["show", "-s", "--format=%B", &receipt.commit])
        .unwrap();
    assert_eq!(
        actor_of_commit(&message),
        Some(Actor::human("alice").unwrap())
    );
}

#[test]
fn an_agent_closes_a_satisfied_legacy_goal_and_is_attributed() {
    let repo = Project::new(24.0);
    let mut panel = repo.panel();
    let agent = Host {
        enabled: true,
        agent: Some("claude".into()),
        ..host("alice")
    };
    let job = panel
        .begin_goal_review(&agent, &panel.context(), GOAL, &repo.tip)
        .unwrap();
    let review = panel.complete_goal_review(&agent, job.run()).unwrap();
    assert!(review.can_confirm);
    let GoalPublication::Recorded { receipt } = confirm(&mut panel, &agent, &review) else {
        panic!("an agent may close a satisfied legacy goal")
    };
    let message = repo
        .git
        .text(&["show", "-s", "--format=%B", &receipt.commit])
        .unwrap();
    assert_eq!(
        actor_of_commit(&message),
        Some(Actor::agent("alice", "claude").unwrap())
    );
}
