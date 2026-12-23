//! Git-backed Work Items: creation, discovery, recording, migration, integration and delivery.

mod common;

use common::Temp;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use intcad_project::project;
use intcad_project::work_items::{
    self, Actor, Confirm, CreateDraft, Git, Item, Link, WorkItems, action, actor_of_commit, deliver,
    format, integrate, kinds, migrate, store,
};
use serde_json::json;

struct Repo {
    path: Temp,
}

impl Repo {
    fn new(label: &str) -> Self {
        let repo = Self { path: Temp::new(label) };
        repo.run(&["init", "-q", "-b", "main", "."]);
        repo.run(&["config", "user.name", "IntCAD Test"]);
        repo.run(&["config", "user.email", "test@example.invalid"]);
        repo.run(&["config", "gc.auto", "0"]);
        repo.run(&["config", "maintenance.auto", "false"]);
        std::fs::write(repo.path.join("README.md"), b"# Synthetic project\n").unwrap();
        repo.run(&["add", "README.md"]);
        repo.run(&["commit", "-q", "-m", "baseline"]);
        repo
    }

    fn run(&self, args: &[&str]) -> String {
        let output = self.try_run(args);
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_string()
    }

    fn try_run(&self, args: &[&str]) -> std::process::Output {
        Command::new("git")
            .current_dir(&self.path)
            .args(args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env("LC_ALL", "C")
            .output()
            .expect("git runs")
    }

    fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.path.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, bytes).unwrap();
    }

    fn read(&self, path: &str) -> Vec<u8> {
        std::fs::read(self.path.join(path)).unwrap()
    }

    fn commit_all(&self, message: &str) -> String {
        self.run(&["add", "-A"]);
        self.run(&["commit", "-q", "-m", message]);
        self.run(&["rev-parse", "HEAD"])
    }
}

fn project(label: &str) -> (Repo, Git) {
    let repo = Repo::new(label);
    let made = project::attach(&repo.path.join("README.md"))
        .expect("a project can be attached beside the design");
    let _ = made;
    repo.commit_all("project files");
    let git = Git::open(&repo.path).expect("the repository opens");
    (repo, git)
}

fn item_draft(kind: &str, title: &str) -> CreateDraft {
    CreateDraft {
        kind: kind.into(),
        title: title.into(),
        ..Default::default()
    }
}

fn open_store(git: &Git) -> WorkItems {
    WorkItems::open(git.root()).unwrap()
}

#[test]
fn create_commits_a_definition_and_its_task_ref() {
    let (repo, git) = project("create");
    let store = open_store(&git);
    let created = store
        .create_as(&human(), item_draft("ticket", "Revise the bracket"))
        .unwrap();
    let id = created.item.id.clone();
    assert_eq!(created.branch, format!("refs/heads/task/{id}"));
    assert_eq!(created.item.key.as_deref(), Some("T01"));
    let tip = git
        .ref_target(&format!("refs/heads/task/{id}"))
        .unwrap()
        .unwrap();
    assert_eq!(tip, created.commit);
    let bytes = git.blob(&tip, &Item::path(&id)).unwrap().unwrap();
    let read = format::parse_item(&bytes).unwrap();
    assert_eq!(read, created.item);
    assert_eq!(
        git.parents(&created.commit).unwrap(),
        vec![git.resolve("HEAD").unwrap()]
    );
    assert!(
        repo.read("README.md") == b"# Synthetic project\n",
        "creation does not touch the work tree"
    );
    // A fresh store sees the same item.
    assert_eq!(
        open_store(&git).load(&id).unwrap().item.unwrap(),
        created.item
    );
    let discoveries = open_store(&git).discover().unwrap();
    assert_eq!(discoveries.len(), 1);
    assert!(
        discoveries[0]
            .found
            .iter()
            .all(|found| found.source == store::Source::Local)
    );
}

fn human() -> Actor {
    Actor::human("alice").unwrap()
}

fn agent() -> Actor {
    Actor::agent("alice", "claude").unwrap()
}

fn message(git: &Git, commit: &str) -> String {
    git.text(&["log", "-1", "--format=%B", commit]).unwrap()
}

fn pending_requirement(store: &WorkItems, title: &str) -> store::Created {
    let mut draft = item_draft("requirement", title);
    draft.extra.insert("state".into(), json!("pending"));
    store.create_as(&agent(), draft).unwrap()
}

fn goal_requiring(store: &WorkItems, title: &str, requirement: &str) -> store::Created {
    let mut draft = item_draft("goal", title);
    draft.links.push(Link {
        rel: "requires".into(),
        id: requirement.into(),
        extra: Default::default(),
    });
    store.create_as(&human(), draft).unwrap()
}

#[test]
fn a_ticket_under_a_goal_starts_from_the_goal_branch() {
    let (_repo, git) = project("base-goal");
    let store = open_store(&git);
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();
    let mut draft = item_draft("ticket", "Revise the bracket");
    draft.links.push(Link {
        rel: "parent".into(),
        id: goal.item.id.clone(),
        extra: Default::default(),
    });
    let ticket = store.create_as(&human(), draft).unwrap();
    assert_eq!(
        git.parents(&ticket.commit).unwrap(),
        vec![goal.commit.clone()],
        "the ticket starts at the goal's task tip"
    );
}

#[test]
fn a_goal_starts_from_its_target() {
    let (repo, git) = project("base-target");
    let main_tip = git.resolve("HEAD").unwrap();
    repo.write("release.txt", b"release work\n");
    let release_tip = repo.commit_all("release work");
    repo.run(&["branch", "release"]);
    repo.run(&["reset", "--hard", main_tip.as_str()]);
    let store = open_store(&git);
    let mut draft = item_draft("goal", "Ship the release");
    draft
        .extra
        .insert("delivery_target".into(), json!("refs/heads/release"));
    let goal = store.create_as(&human(), draft).unwrap();
    assert_ne!(release_tip, main_tip);
    assert_eq!(git.parents(&goal.commit).unwrap(), vec![release_tip]);
}

#[test]
fn a_goal_without_a_target_starts_from_the_main_worktrees_branch() {
    let (repo, git) = project("base-main-worktree");
    let main_tip = git.resolve("HEAD").unwrap();
    repo.run(&["switch", "-c", "side"]);
    repo.write("side.txt", b"side work\n");
    let side_tip = repo.commit_all("side work");
    repo.run(&["switch", "main"]);
    assert_ne!(side_tip, main_tip);
    let linked = repo.path.join("linked");
    repo.run(&[
        "worktree",
        "add",
        "-q",
        linked.to_str().unwrap(),
        "side",
    ]);
    let linked_store = WorkItems::open(&linked).unwrap();
    let created = linked_store
        .create_as(&human(), item_draft("requirement", "From the linked worktree"))
        .unwrap();
    assert_eq!(
        git.parents(&created.commit).unwrap(),
        vec![main_tip],
        "the base is the main worktree's attached branch, not this linked one"
    );
}

#[test]
fn a_new_goal_persists_the_default_delivery_target_once() {
    let (repo, git) = project("goal-default-target");
    let store = open_store(&git);
    let main = git.resolve("refs/heads/main").unwrap();
    let created = store
        .create_as(&agent(), item_draft("goal", "Ship the bracket"))
        .unwrap();
    let bytes = git
        .blob(&created.commit, &Item::path(&created.item.id))
        .unwrap()
        .unwrap();
    let spec = kinds::goal(&bytes).unwrap();
    assert_eq!(
        spec.delivery_target.as_deref(),
        Some("refs/heads/main"),
        "the app resolves and persists the project default once"
    );
    assert_eq!(
        git.parents(&created.commit).unwrap(),
        vec![main.clone()],
        "the branch starts from the same commit the recorded target names"
    );
    assert_eq!(
        created.item.extra.get("delivery_target").and_then(|value| value.as_str()),
        Some("refs/heads/main")
    );

    // A later checkout change cannot change what this goal already recorded.
    repo.run(&["switch", "-c", "side"]);
    repo.write("side.txt", b"side work\n");
    let side = repo.commit_all("side work");
    assert_ne!(side, main);
    let reread = open_store(&git)
        .load_at(&created.item.id, &created.commit)
        .unwrap();
    assert_eq!(
        kinds::goal(&format::item_bytes(&reread).unwrap())
            .unwrap()
            .delivery_target
            .as_deref(),
        Some("refs/heads/main"),
        "the target is read from the goal, not from the current checkout"
    );
}

#[test]
fn an_agent_cannot_choose_a_goals_delivery_target_at_creation() {
    let (_repo, git) = project("goal-agent-target");
    let store = open_store(&git);
    let mut draft = item_draft("goal", "Ship the release");
    draft
        .extra
        .insert("delivery_target".into(), json!("refs/heads/main"));
    let error = store.create_as(&agent(), draft).unwrap_err();
    assert_eq!(
        error.to_string(),
        "only a person sets a goal's delivery target"
    );
    assert!(git.refs(&["refs/heads/task"]).unwrap().is_empty());
}

#[test]
fn a_detached_main_worktree_has_no_default_branch() {
    let (repo, git) = project("detached-main");
    let store = open_store(&git);
    repo.run(&["checkout", "--detach"]);
    let error = store
        .create_as(&human(), item_draft("requirement", "No base"))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "the project has no default branch checked out"
    );
}

#[test]
fn an_agent_created_requirement_is_pending_and_attributed() {
    let (_repo, git) = project("agent-requirement");
    let store = open_store(&git);
    let actor = agent();
    let mut draft = item_draft("requirement", "Keep the bracket light");
    draft.extra.insert("state".into(), json!("pending"));
    let created = store.create_as(&actor, draft).unwrap();
    let bytes = git
        .blob(&created.commit, &Item::path(&created.item.id))
        .unwrap()
        .unwrap();
    assert_eq!(
        kinds::requirement(&bytes).unwrap().state,
        kinds::RequirementState::Pending
    );
    let message = message(&git, &created.commit);
    assert_eq!(actor_of_commit(&message), Some(actor));
    assert!(
        message.starts_with("Work Items: create requirement "),
        "{message}"
    );
}

#[test]
fn an_agent_cannot_edit_a_confirmed_requirement() {
    let (_repo, git) = project("agent-edit-confirmed");
    let store = open_store(&git);
    let created = store
        .create_as(&human(), item_draft("requirement", "Must fit"))
        .unwrap();
    let mut changed = created.item.clone();
    changed.title = "May not fit".into();
    let error = store
        .edit_as(&agent(), &changed, None, None)
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "an agent cannot change a confirmed requirement; open a decision"
    );
    assert_eq!(
        git.ref_target(&created.branch).unwrap().unwrap(),
        created.commit,
        "a refused edit leaves the branch unchanged"
    );
}

#[test]
fn an_agent_cannot_remove_a_requires_link() {
    let (_repo, git) = project("agent-remove-requires");
    let store = open_store(&git);
    let mut draft = item_draft("goal", "Ship the bracket");
    draft.links = vec![
        Link {
            rel: "requires".into(),
            id: "requirement-one".into(),
            extra: Default::default(),
        },
        Link {
            rel: "requires".into(),
            id: "requirement-two".into(),
            extra: Default::default(),
        },
    ];
    let created = store.create_as(&human(), draft).unwrap();
    let mut changed = created.item.clone();
    changed.links.retain(|link| link.id != "requirement-one");
    let error = store
        .edit_as(&agent(), &changed, None, None)
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "only a person can remove a goal's requirement"
    );
    assert_eq!(
        git.ref_target(&created.branch).unwrap().unwrap(),
        created.commit,
        "a refused edit leaves the branch unchanged"
    );
}

#[test]
fn an_edit_as_refuses_a_kind_change_for_both_actors() {
    let (_repo, git) = project("edit-kind");
    let store = open_store(&git);
    let created = store
        .create_as(&human(), item_draft("ticket", "Keep the kind"))
        .unwrap();
    let mut changed = created.item.clone();
    changed.kind = "goal".into();
    for actor in [human(), agent()] {
        let error = store.edit_as(&actor, &changed, None, None).unwrap_err();
        assert_eq!(error.to_string(), "a Work Item's kind cannot change");
    }
    assert_eq!(git.ref_target(&created.branch).unwrap().unwrap(), created.commit);
}

#[test]
fn an_edit_as_never_policies_a_definition_for_another_item() {
    let (_repo, git) = project("edit-other-item");
    let store = open_store(&git);
    let created = store
        .create_as(&human(), item_draft("ticket", "Mine"))
        .unwrap();
    let mut other = created.item.clone();
    other.id = "some-other-item".into();
    let bytes = format::item_bytes(&other).unwrap();
    action::commit_on_ref(
        &git,
        &created.branch,
        None,
        &[(Item::path(&created.item.id), Some(bytes))],
        "a hostile branch rewrites the definition\n",
        false,
    )
    .unwrap();
    let error = store
        .edit_as(&human(), &created.item, None, None)
        .unwrap_err();
    assert_eq!(error.to_string(), "this definition is for another Work Item");
}

#[test]
fn a_draft_extra_cannot_set_a_core_member() {
    let (_repo, git) = project("create-core-extra");
    let store = open_store(&git);
    for member in ["v", "id", "kind", "title", "key", "description", "links"] {
        let mut draft = item_draft("ticket", "Ticket");
        draft.extra.insert(member.into(), json!("other"));
        let error = store.create_as(&human(), draft).unwrap_err();
        assert_eq!(error.to_string(), format!("extra cannot set {member}"));
    }
    assert!(
        store.discover().unwrap().is_empty(),
        "a refused draft creates no task branch"
    );
}

#[test]
fn existing_create_still_bases_on_head_for_the_panel() {
    let (repo, git) = project("panel-create");
    repo.write("later.txt", b"later work\n");
    let head = repo.commit_all("later work");
    let store = open_store(&git);
    let created = store.create_as(&human(), item_draft("ticket", "Panel ticket")).unwrap();
    assert_eq!(git.parents(&created.commit).unwrap(), vec![head]);
    let message = message(&git, &created.commit);
    assert_eq!(
        actor_of_commit(&message),
        Some(human()),
        "the attributed create path names the actor"
    );
}

#[test]
fn discovery_groups_every_tip_and_refuses_to_choose_between_different_ones() {
    let (_repo, git) = project("discover");
    let store = open_store(&git);
    let created = store.create_as(&human(), item_draft("ticket", "Same title")).unwrap();
    let id = created.item.id.clone();
    let remote_ref = format!("refs/remotes/origin/task/{id}");
    // A second definition with the same id at a different tip.
    let mut other = created.item.clone();
    other.title = "Changed elsewhere".into();
    let bytes = format::item_bytes(&other).unwrap();
    let tree = git
        .tree_from(Some(&created.commit), &[(Item::path(&id), Some(bytes))])
        .unwrap();
    let commit = git
        .commit_object(&tree, std::slice::from_ref(&created.commit), "elsewhere\n")
        .unwrap();
    git.update_ref(&intcad_project::work_items::git::RefUpdate {
        name: remote_ref.clone(),
        new: commit,
        old: "0".repeat(40),
    })
    .unwrap();
    let discoveries = store.discover().unwrap();
    assert_eq!(discoveries.len(), 1);
    assert!(discoveries[0].divergent());
    let error = store.load(&id).unwrap_err();
    assert!(
        matches!(error, store::StoreError::Ambiguous { .. }),
        "{error}"
    );
    // A contributor ref is not a task definition.
    git.update_ref(&intcad_project::work_items::git::RefUpdate {
        name: format!("refs/heads/work/{id}/alice"),
        new: created.commit.clone(),
        old: "0".repeat(40),
    })
    .unwrap();
    let discoveries = store.discover().unwrap();
    assert_eq!(discoveries.len(), 1);
}

#[test]
fn a_malformed_definition_is_reported_and_never_repaired_on_open() {
    let (repo, git) = project("malformed");
    let store = open_store(&git);
    let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let base = git.resolve("HEAD").unwrap();
    let tree = git
        .tree_from(
            Some(&base),
            &[(Item::path(id), Some(b"{ not json }".to_vec()))],
        )
        .unwrap();
    let commit = git.commit_object(&tree, &[base], "malformed\n").unwrap();
    git.update_ref(&intcad_project::work_items::git::RefUpdate {
        name: format!("refs/heads/task/{id}"),
        new: commit.clone(),
        old: "0".repeat(40),
    })
    .unwrap();
    let discoveries = store.discover().unwrap();
    let found = &discoveries[0].found[0];
    assert!(found.error.is_some());
    assert!(found.item.is_none());
    assert_eq!(
        git.resolve(&format!("refs/heads/task/{id}")).unwrap(),
        commit,
        "opening does not rewrite the ref"
    );
    assert_eq!(
        git.blob(&commit, &Item::path(id)).unwrap().unwrap(),
        b"{ not json }"
    );
    let _ = repo;
}

#[test]
fn an_action_records_one_commit_for_every_changed_path() {
    let (repo, git) = project("action");
    let mut writer = action::Writer::begin(&git).unwrap();
    let base = writer.base().to_string();
    let result = writer
        .commit(
            "edit the bracket",
            &[
                ("bracket.sc".into(), Some(b"model v1".to_vec())),
                (
                    ".intcad/work-items/aa/item.json".into(),
                    Some(b"{}\n".to_vec()),
                ),
            ],
        )
        .unwrap();
    assert!(result.recorded);
    assert_eq!(git.parents(&result.commit).unwrap(), vec![base]);
    assert_eq!(repo.read("bracket.sc"), b"model v1");
    assert_eq!(repo.read(".intcad/work-items/aa/item.json"), b"{}\n");
    assert_eq!(git.text(&["status", "--porcelain"]).unwrap(), "");
    assert_eq!(git.text(&["rev-list", "--count", "HEAD"]).unwrap(), "3");
}

#[test]
fn an_action_with_no_tree_change_makes_no_commit() {
    let (_repo, git) = project("nochange");
    let before = git.resolve("HEAD").unwrap();
    let mut writer = action::Writer::begin(&git).unwrap();
    let result = writer
        .commit(
            "select only",
            &[("README.md".into(), Some(b"# Synthetic project\n".to_vec()))],
        )
        .unwrap();
    assert!(!result.recorded);
    assert_eq!(git.resolve("HEAD").unwrap(), before);
    assert_eq!(git.text(&["rev-list", "--count", "HEAD"]).unwrap(), "2");
}

#[test]
fn a_dirty_work_tree_stops_before_mutation_but_runtime_cache_does_not() {
    let (repo, git) = project("dirty");
    repo.write("uncommitted.txt", b"mine");
    let error = action::Writer::begin(&git).unwrap_err();
    assert!(matches!(error, action::ActionError::OtherChanges(_)), "an untracked note is not a saved change Record now can record: {error}");
    std::fs::remove_file(repo.path.join("uncommitted.txt")).unwrap();
    repo.write(".intcad/cache/temp.bin", b"cache");
    let writer = action::Writer::begin(&git);
    assert!(writer.is_ok(), "a cache file is runtime-only");
}

#[test]
fn an_action_restores_the_work_tree_when_the_ref_moves_under_it() {
    let (repo, git) = project("raced");
    std::fs::write(repo.path.join("README.md"), b"# Changed\n").unwrap();
    repo.commit_all("changed");
    let mut writer = action::Writer::begin(&git).unwrap();
    // Another writer moves the branch after this writer captured its base. Work Items' own lock
    // prevents this inside the app; the test simulates an external tool.
    let base = git.resolve("HEAD").unwrap();
    git.update_ref(&intcad_project::work_items::git::RefUpdate {
        name: "refs/heads/main".into(),
        new: base.clone(),
        old: base.clone(),
    })
    .unwrap();
    // Rewrite the branch to a different commit through a tree change.
    let tree = git
        .tree_from(
            Some(&base),
            &[("external.txt".into(), Some(b"external".to_vec()))],
        )
        .unwrap();
    let external = git
        .commit_object(&tree, std::slice::from_ref(&base), "external\n")
        .unwrap();
    git.update_ref(&intcad_project::work_items::git::RefUpdate {
        name: "refs/heads/main".into(),
        new: external.clone(),
        old: base.clone(),
    })
    .unwrap();
    let outcome = writer.commit("mine", &[("README.md".into(), Some(b"# Mine\n".to_vec()))]);
    assert!(
        outcome.is_err(),
        "an expected-old failure is not a recorded action"
    );
    drop(writer);
    assert_eq!(
        repo.read("README.md"),
        b"# Changed\n",
        "the old bytes are restored"
    );
    assert_eq!(
        git.resolve("HEAD").unwrap(),
        external,
        "the external tip is kept"
    );
    let journals = std::fs::read_dir(git.git_dir().join("intcad-work-items/journal"))
        .unwrap()
        .count();
    assert_eq!(journals, 1, "the pending journal is kept for inspection");
    let recovered = action::recover(&git).unwrap();
    let [action::Recovery::Manual { directory, .. }] = recovered.as_slice() else {
        panic!("a moved ref must preserve the action for manual recovery: {recovered:?}");
    };
    assert_eq!(std::fs::read(archived(directory, "old", b"# Changed\n")).unwrap(), b"# Changed\n");
    assert_eq!(std::fs::read(archived(directory, "new", b"# Mine\n")).unwrap(), b"# Mine\n");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.join("action.json")).unwrap()).unwrap();
    assert!(manifest["files"].as_array().unwrap().iter().any(|file| {
        file["path"] == "README.md" && file["label"] == "old" && file["kind"] == "install"
    }));
    let after = std::fs::read_dir(git.git_dir().join("intcad-work-items/journal"))
        .unwrap()
        .count();
    assert_eq!(after, 0, "recovery resolves the journal");
    assert_eq!(repo.read("README.md"), b"# Changed\n");
}

#[test]
fn an_action_does_not_overwrite_a_later_edit_before_installation() {
    let (repo, git) = project("action-later-edit");
    let mut writer = action::Writer::begin(&git).unwrap();
    let base = writer.base().to_string();
    repo.write("README.md", b"external edit before installation\n");

    let result = writer.commit("pending", &[("README.md".into(), Some(b"candidate\n".to_vec()))]);

    assert!(result.is_err());
    assert_eq!(repo.read("README.md"), b"external edit before installation\n");
    assert_eq!(git.resolve("HEAD").unwrap(), base);
}

#[test]
fn a_pending_journal_prevents_new_actions_until_recovery() {
    let (_repo, git) = project("action-pending-gate");
    interrupted_action_at_its_original_base(&git);

    let error = action::Writer::begin(&git).unwrap_err();

    assert!(error.to_string().contains("unfinished action"));
}

#[test]
fn recovery_does_not_replace_a_later_worktree_edit_when_head_matches_the_journal() {
    let (repo, git) = project("recovery-later-edit");
    let writer = interrupted_action_at_its_original_base(&git);
    repo.write("README.md", b"external worktree edit\n");

    let recovered = action::recover(&git).unwrap();

    assert!(matches!(recovered.as_slice(), [action::Recovery::Manual { .. }]));
    assert_eq!(repo.read("README.md"), b"external worktree edit\n");
    assert_eq!(git.resolve("HEAD").unwrap(), writer);
}

#[test]
fn recovery_does_not_remove_an_external_create_that_matches_the_pending_bytes() {
    let (repo, git) = project("recovery-identical-external");
    let mut writer = action::Writer::begin(&git).unwrap();
    repo.write("new-note.md", b"unrelated draft\n");
    assert!(writer.commit("pending", &[("new-note.md".into(), Some(b"same bytes\n".to_vec()))]).is_err());
    drop(writer);
    repo.write("new-note.md", b"same bytes\n");

    let recovered = action::recover(&git).unwrap();

    assert!(matches!(recovered.as_slice(), [action::Recovery::Manual { .. }]));
    assert_eq!(repo.read("new-note.md"), b"same bytes\n");
}

#[test]
fn recovery_keeps_the_pending_payload_when_the_original_is_intact() {
    let (repo, git) = project("recovery-pending");
    interrupted_action_at_its_original_base(&git);
    let recovered = action::recover(&git).unwrap();

    let [action::Recovery::OriginalIntact { action: id, .. }] = recovered.as_slice() else {
        panic!("the original branch and index should permit automatic archival: {recovered:?}");
    };
    let pending = git.git_dir().join("intcad-work-items/pending").join(id);
    assert_eq!(std::fs::read(archived(&pending, "new", b"pending action\n")).unwrap(), b"pending action\n");
    assert!(pending.join("action.json").is_file());
    assert_eq!(repo.read("README.md"), b"# Synthetic project\n");
}

#[test]
fn dropping_a_writer_does_not_remove_a_replacement_lock_with_the_same_pid() {
    let (_repo, git) = project("replacement-writer");
    let original = work_items::lock::Lock::acquire(&git).unwrap();
    let path = original.path().to_path_buf();
    let replacement = work_items::lock::Held {
        pid: original.pid(),
        started_unix_nanos: 0,
    };
    let bytes = serde_json::to_vec(&replacement).unwrap();
    std::fs::write(&path, &bytes).unwrap();

    drop(original);
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn recovery_reports_an_unreadable_journal_instead_of_a_clean_result() {
    let (_repo, git) = project("recovery-invalid-journal");
    let path = git.private("journal").unwrap().join("truncated.json");
    std::fs::write(&path, b"{\"action\":").unwrap();

    let error = action::recover(&git).unwrap_err();
    assert!(error.to_string().contains("truncated.json"), "{error}");
    assert_eq!(std::fs::read(path).unwrap(), b"{\"action\":");
}

#[test]
fn recovery_keeps_its_journal_when_pending_bytes_do_not_match() {
    let (_repo, git) = project("recovery-corrupt-pending");
    interrupted_action_at_its_original_base(&git);
    let state = git.git_dir().join("intcad-work-items");
    let staged = std::fs::read_dir(state.join("staging")).unwrap().next().unwrap().unwrap().path();
    std::fs::write(staged.join("README.md"), b"incomplete payload\n").unwrap();

    assert!(action::recover(&git).is_err());
    assert_eq!(std::fs::read_dir(state.join("journal")).unwrap().count(), 1);
    assert_eq!(std::fs::read(staged.join("README.md")).unwrap(), b"incomplete payload\n");
}

#[test]
fn recovery_does_not_reset_an_unrelated_staged_edit() {
    let (repo, git) = project("recovery-later-index");
    interrupted_action_at_its_original_base(&git);
    repo.write("unrelated.md", b"externally staged\n");
    repo.run(&["add", "unrelated.md"]);
    let index_tree = repo.run(&["write-tree"]);

    let recovered = action::recover(&git).unwrap();

    assert!(matches!(recovered.as_slice(), [action::Recovery::Manual { .. }]));
    assert_eq!(repo.run(&["write-tree"]), index_tree);
    assert_eq!(repo.read("unrelated.md"), b"externally staged\n");
}

fn interrupted_action_at_its_original_base(git: &Git) -> String {
    use intcad_project::work_items::git::RefUpdate;

    let mut writer = action::Writer::begin(git).unwrap();
    let base = writer.base().to_string();
    let tree = git.commit_tree(&base).unwrap();
    let moved = git.commit_object(&tree, std::slice::from_ref(&base), "external tip\n").unwrap();
    git.update_ref(&RefUpdate { name: "refs/heads/main".into(), new: moved.clone(), old: base.clone() }).unwrap();
    assert!(writer.commit("pending action", &[("README.md".into(), Some(b"pending action\n".to_vec()))]).is_err());
    drop(writer);
    git.update_ref(&RefUpdate { name: "refs/heads/main".into(), new: base.clone(), old: moved }).unwrap();
    base
}

#[test]
fn editing_an_item_preserves_unknown_members_and_checks_the_seen_tip() {
    let (_repo, git) = project("edit");
    let store = open_store(&git);
    let mut draft = item_draft("ticket", "T01");
    draft.extra.insert("future".into(), json!({"kept": true}));
    let created = store.create_as(&human(), draft).unwrap();
    let id = created.item.id.clone();
    let mut item = store.load(&id).unwrap().item.unwrap();
    item.title = "T01 revised".into();
    let seen = git.resolve(&format!("refs/heads/task/{id}")).unwrap();
    let commit = store
        .edit_as(&human(), &item, Some(&seen), Some("the hole moved"))
        .unwrap();
    assert!(commit.recorded);
    let read = store.load(&id).unwrap().item.unwrap();
    assert_eq!(read.title, "T01 revised");
    assert_eq!(read.extra["future"]["kept"], json!(true));
    let error = store.edit_as(&human(), &read, Some(&seen), None).unwrap_err();
    assert!(
        matches!(error, store::StoreError::Conflict { .. }),
        "{error}"
    );
}

#[test]
fn a_comment_is_one_event_file_and_a_duplicate_action_adds_nothing() {
    let (_repo, git) = project("comment");
    let store = open_store(&git);
    let created = store.create_as(&human(), item_draft("ticket", "Comment")).unwrap();
    let id = created.item.id.clone();
    let action = format::new_id();
    let first = store
        .comment(&id, &human(), "The hole clears.", Some(&action))
        .unwrap();
    assert!(first.recorded);
    let second = store
        .comment(&id, &human(), "The hole clears.", Some(&action))
        .unwrap();
    assert!(!second.recorded);
    assert_eq!(second.commit, first.commit);
    let events = store.events(&id).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, "comment");
    assert_eq!(events[0].actor, "alice");
    store.load(&id).unwrap().item.unwrap();
    let tree = git.commit_tree(&first.commit).unwrap();
    assert_eq!(
        git.blob(&tree, &Item::path(&id)).unwrap().unwrap(),
        format::item_bytes(&created.item).unwrap()
    );
}

#[test]
fn confirming_carries_the_definition_to_the_linked_goal() {
    let (_repo, git) = project("confirm-carry");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let goal = goal_requiring(&store, "Ship the bracket", &requirement.item.id);
    let requirement_path = Item::path(&requirement.item.id);

    let confirmed = store
        .confirm_requirement(&human(), &requirement.item.id, &requirement.commit)
        .unwrap();

    assert!(confirmed.requirement.recorded);
    assert_eq!(confirmed.requirement.ref_name, requirement.branch);
    assert_eq!(
        git.parents(&confirmed.requirement.commit).unwrap(),
        vec![requirement.commit.clone()]
    );
    assert_eq!(
        message(&git, &confirmed.requirement.commit),
        format!("Work Items: confirm requirement\n\n{}", human().trailers().trim_end())
    );
    let bytes = git
        .blob(&confirmed.requirement.commit, &requirement_path)
        .unwrap()
        .unwrap();
    let spec = kinds::requirement(&bytes).unwrap();
    assert_eq!(spec.state, kinds::RequirementState::Confirmed);
    assert_eq!(spec.confirmed_by.as_deref(), Some("alice"));
    assert!(
        format::parse_item(&bytes).unwrap().extra.get("state").is_none(),
        "a confirmed requirement drops the pending state member"
    );

    assert!(confirmed.skipped.is_empty(), "{:?}", confirmed.skipped);
    assert_eq!(confirmed.carried.len(), 1);
    let carried = &confirmed.carried[0];
    assert_eq!(carried.ref_name, goal.branch);
    assert!(carried.recorded);
    assert_eq!(
        git.parents(&carried.commit).unwrap(),
        vec![goal.commit.clone()],
        "one carry commit on top of the goal's reviewed tip"
    );
    assert_eq!(
        message(&git, &carried.commit),
        format!(
            "Work Items: carry confirmed requirement {}\n\n{}",
            requirement.item.id,
            human().trailers().trim_end()
        )
    );
    assert_eq!(
        git.blob(&carried.commit, &requirement_path).unwrap().unwrap(),
        bytes,
        "the carried bytes are exactly the confirmed definition bytes"
    );
    assert_eq!(
        git.ref_target(&goal.branch).unwrap().unwrap(),
        carried.commit
    );
    assert_eq!(
        git.blob(&carried.commit, &Item::path(&goal.item.id)).unwrap().unwrap(),
        git.blob(&goal.commit, &Item::path(&goal.item.id)).unwrap().unwrap(),
        "carrying does not rewrite the goal's own definition"
    );
}

#[test]
fn an_agent_cannot_confirm() {
    let (_repo, git) = project("agent-confirm");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");

    let error = store
        .confirm_requirement(&agent(), &requirement.item.id, &requirement.commit)
        .unwrap_err();

    assert_eq!(error.to_string(), "only a person can do this");
    assert_eq!(
        git.ref_target(&requirement.branch).unwrap().unwrap(),
        requirement.commit
    );
    let bytes = git
        .blob(&requirement.commit, &Item::path(&requirement.item.id))
        .unwrap()
        .unwrap();
    assert_eq!(
        kinds::requirement(&bytes).unwrap().state,
        kinds::RequirementState::Pending
    );
}

#[test]
fn a_stale_seen_tip_is_refused() {
    let (_repo, git) = project("confirm-stale");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let seen = "0".repeat(40);

    let error = store
        .confirm_requirement(&human(), &requirement.item.id, &seen)
        .unwrap_err();

    let store::StoreError::Conflict {
        ref_name,
        expected,
        found,
    } = error
    else {
        panic!("expected a conflict, got {error}");
    };
    assert_eq!(ref_name, requirement.branch);
    assert_eq!(expected, seen);
    assert_eq!(found, requirement.commit);
    assert_eq!(
        git.ref_target(&requirement.branch).unwrap().unwrap(),
        requirement.commit,
        "a stale confirmation changes nothing"
    );
}

#[test]
fn linking_a_confirmed_requirement_carries_it_at_once() {
    let (_repo, git) = project("link-confirmed");
    let store = open_store(&git);
    let requirement = store
        .create_as(&human(), item_draft("requirement", "Must fit"))
        .unwrap();
    let requirement_bytes = git
        .blob(&requirement.commit, &Item::path(&requirement.item.id))
        .unwrap()
        .unwrap();
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();

    let link = store
        .link_requirement(&agent(), &goal.item.id, &requirement.item.id, &goal.commit)
        .unwrap();

    assert!(link.recorded);
    assert_eq!(link.ref_name, goal.branch);
    assert_eq!(
        git.parents(&link.commit).unwrap(),
        vec![goal.commit.clone()],
        "the link and the definition are one commit"
    );
    assert_eq!(
        message(&git, &link.commit),
        format!("Work Items: link requirement\n\n{}", agent().trailers().trim_end())
    );
    let goal_bytes = git
        .blob(&link.commit, &Item::path(&goal.item.id))
        .unwrap()
        .unwrap();
    assert!(
        format::parse_item(&goal_bytes)
            .unwrap()
            .links
            .iter()
            .any(|link| link.rel == "requires" && link.id == requirement.item.id)
    );
    assert_eq!(
        git.blob(&link.commit, &Item::path(&requirement.item.id)).unwrap().unwrap(),
        requirement_bytes
    );
    assert_eq!(
        git.ref_target(&requirement.branch).unwrap().unwrap(),
        requirement.commit,
        "linking does not move the requirement branch"
    );
}

#[test]
fn unlink_requirement_checks_both_tips_and_only_changes_the_selected_goal() {
    let (_repo, git) = project("unlink-requirement");
    let store = open_store(&git);
    let a = pending_requirement(&store, "Keep the bracket light");
    let b = pending_requirement(&store, "Keep the holes");
    let goal = goal_requiring(&store, "Ship the bracket", &a.item.id);
    let other = goal_requiring(&store, "Another goal", &a.item.id);
    let linked = store.link_requirement(&human(), &goal.item.id, &b.item.id, &goal.commit).unwrap();
    let remove = |actor: &Actor, goal_tip: &str, requirement_tip: &str| {
        store.unlink_requirement_pinned(actor, &goal.item.id, goal_tip, &a.item.id, requirement_tip)
    };
    assert!(remove(&agent(), &linked.commit, &a.commit).is_err());
    assert!(remove(&human(), &goal.commit, &a.commit).is_err());
    assert!(remove(&human(), &linked.commit, &b.commit).is_err());
    remove(&human(), &linked.commit, &a.commit).unwrap();
    let tip = |id: &str| git.ref_target(&WorkItems::task_ref_for(id)).unwrap().unwrap();
    let next = tip(&goal.item.id);
    assert_eq!(git.parents(&next).unwrap(), vec![linked.commit]);
    let updated = store.load_at(&goal.item.id, &next).unwrap();
    assert_eq!(updated.links.len(), 1);
    assert_eq!(updated.links[0].id, b.item.id);
    assert_eq!(tip(&other.item.id), other.commit);
    assert_eq!(tip(&a.item.id), a.commit);
}

#[test]
fn a_requirement_removed_by_a_person_stays_removed_until_a_person_adds_it_back() {
    let (_repo, git) = project("removal-stands");
    let store = open_store(&git);
    let removed = pending_requirement(&store, "Keep the bracket light");
    let other = pending_requirement(&store, "Keep the holes");
    let third = pending_requirement(&store, "Keep the corners");
    let goal = goal_requiring(&store, "Ship the bracket", &removed.item.id);
    let linked = store.link_requirement(&human(), &goal.item.id, &other.item.id, &goal.commit).unwrap();
    let goal_ref = WorkItems::task_ref_for(&goal.item.id);
    let tip = |id: &str| git.ref_target(&WorkItems::task_ref_for(id)).unwrap().unwrap();
    let removed_tip = store
        .unlink_requirement_pinned(&human(), &goal.item.id, &linked.commit, &removed.item.id, &removed.commit)
        .unwrap()
        .commit
        .commit;
    assert_eq!(tip(&goal.item.id), removed_tip);
    let bytes = git.blob(&removed_tip, &Item::path(&goal.item.id)).unwrap().unwrap();
    assert_eq!(
        kinds::goal(&bytes).unwrap().removed_requirements,
        vec![removed.item.id.clone()],
        "the goal remembers the person's removal"
    );
    let refusal = "a person removed this requirement from the goal; only a person can add it back";

    // (a) An agent's link_requirement of the removed id is refused and no ref moves.
    let error = store
        .link_requirement(&agent(), &goal.item.id, &removed.item.id, &removed_tip)
        .unwrap_err();
    assert_eq!(error.to_string(), refusal);
    assert_eq!(tip(&goal.item.id), removed_tip);
    assert_eq!(tip(&removed.item.id), removed.commit);

    // (b) An agent edit that adds the requires link is refused, and so is changing the list.
    let mut edited = store.load_at(&goal.item.id, &removed_tip).unwrap();
    edited.links.push(Link {
        rel: "requires".into(),
        id: removed.item.id.clone(),
        extra: Default::default(),
    });
    let error = store.edit_as(&agent(), &edited, Some(&removed_tip), Some("restore the link")).unwrap_err();
    assert_eq!(error.to_string(), refusal);
    assert_eq!(tip(&goal.item.id), removed_tip);
    let mut cleared = store.load_at(&goal.item.id, &removed_tip).unwrap();
    let mut spec = kinds::goal(&format::item_bytes(&cleared).unwrap()).unwrap();
    spec.removed_requirements.clear();
    kinds::set_goal(&mut cleared, &spec);
    let error = store.edit_as(&agent(), &cleared, Some(&removed_tip), Some("forget the removal")).unwrap_err();
    assert_eq!(error.to_string(), "only a person can change a goal's removed requirements");
    assert_eq!(tip(&goal.item.id), removed_tip);

    // (c) The agent can still link a requirement the person did not remove.
    let linked_third = store
        .link_requirement(&agent(), &goal.item.id, &third.item.id, &removed_tip)
        .unwrap();
    let bytes = git.blob(&linked_third.commit, &Item::path(&goal.item.id)).unwrap().unwrap();
    let spec = kinds::goal(&bytes).unwrap();
    assert_eq!(spec.removed_requirements, vec![removed.item.id.clone()]);
    assert!(format::parse_item(&bytes).unwrap().links.iter().any(|link| link.rel == "requires" && link.id == third.item.id));

    // (d) A person links it back; the removed list no longer names it and the agent is unaffected.
    let restored = store
        .link_requirement(&human(), &goal.item.id, &removed.item.id, &linked_third.commit)
        .unwrap();
    let bytes = git.blob(&restored.commit, &Item::path(&goal.item.id)).unwrap().unwrap();
    let spec = kinds::goal(&bytes).unwrap();
    assert!(spec.removed_requirements.is_empty(), "{:?}", spec.removed_requirements);
    assert!(format::parse_item(&bytes).unwrap().extra.get("removed_requirements").is_none());
    assert!(format::parse_item(&bytes).unwrap().links.iter().any(|link| link.rel == "requires" && link.id == removed.item.id));
    let mut later = store.load_at(&goal.item.id, &restored.commit).unwrap();
    later.title = "Ship it".into();
    let after = store.edit_as(&agent(), &later, Some(&restored.commit), None).unwrap();
    assert!(after.recorded);

    // (e) A goal file without the member still loads, and an old goal reads an empty list.
    let plain = store.create_as(&human(), item_draft("goal", "An older goal")).unwrap();
    let plain_bytes = git.blob(&plain.commit, &Item::path(&plain.item.id)).unwrap().unwrap();
    assert!(format::parse_item(&plain_bytes).unwrap().extra.get("removed_requirements").is_none());
    assert_eq!(kinds::goal(&plain_bytes).unwrap().removed_requirements, Vec::<String>::new());
    assert_eq!(store.load(&plain.item.id).unwrap().item.unwrap().id, plain.item.id);
    assert_eq!(git.ref_target(&goal_ref).unwrap().unwrap(), after.commit.commit);
}

#[test]
fn a_human_edit_adding_a_removed_requirement_back_clears_it() {
    let (_repo, git) = project("removal-edit-back");
    let store = open_store(&git);
    let removed = pending_requirement(&store, "Keep the bracket light");
    let goal = goal_requiring(&store, "Ship the bracket", &removed.item.id);
    let gone = store
        .unlink_requirement_pinned(&human(), &goal.item.id, &goal.commit, &removed.item.id, &removed.commit)
        .unwrap()
        .commit
        .commit;
    let mut edited = store.load_at(&goal.item.id, &gone).unwrap();
    edited.links.push(Link {
        rel: "requires".into(),
        id: removed.item.id.clone(),
        extra: Default::default(),
    });
    let restored = store
        .edit_as(&human(), &edited, Some(&gone), Some("put it back"))
        .unwrap();
    let bytes = git.blob(&restored.commit.commit, &Item::path(&goal.item.id)).unwrap().unwrap();
    let spec = kinds::goal(&bytes).unwrap();
    assert!(spec.removed_requirements.is_empty(), "{:?}", spec.removed_requirements);
    assert!(format::parse_item(&bytes).unwrap().extra.get("removed_requirements").is_none());
    let mut later = store.load_at(&goal.item.id, &restored.commit.commit).unwrap();
    later.title = "Ship it".into();
    assert!(store.edit_as(&agent(), &later, Some(&restored.commit.commit), None).unwrap().recorded);
}

#[test]
fn a_human_edit_that_changes_requirements_keeps_its_other_goal_changes() {
    let (_repo, git) = project("removal-edit-fields");
    let store = open_store(&git);
    let removed = pending_requirement(&store, "Keep the bracket light");
    let goal = goal_requiring(&store, "Ship the bracket", &removed.item.id);
    // One edit removes the requirement and names the goal's design and delivery branch.
    let mut edited = store.load_at(&goal.item.id, &goal.commit).unwrap();
    edited.links.retain(|link| !(link.rel == "requires" && link.id == removed.item.id));
    let mut spec = kinds::goal(&format::item_bytes(&edited).unwrap()).unwrap();
    spec.design_path = Some("Bracket.sc".into());
    spec.delivery_target = Some("refs/heads/main".into());
    kinds::set_goal(&mut edited, &spec);
    let saved = store
        .edit_as(&human(), &edited, Some(&goal.commit), Some("remove the requirement and name the design"))
        .unwrap()
        .commit
        .commit;
    let spec = kinds::goal(&git.blob(&saved, &Item::path(&goal.item.id)).unwrap().unwrap()).unwrap();
    assert_eq!(spec.removed_requirements, vec![removed.item.id.clone()], "the removal is remembered");
    assert_eq!(spec.design_path.as_deref(), Some("Bracket.sc"), "the same edit's design is kept");
    assert_eq!(spec.delivery_target.as_deref(), Some("refs/heads/main"), "the same edit's delivery branch is kept");

    // One edit adds it back and changes the design again: both are kept, and the record is cleared.
    let mut back = store.load_at(&goal.item.id, &saved).unwrap();
    back.links.push(Link {
        rel: "requires".into(),
        id: removed.item.id.clone(),
        extra: Default::default(),
    });
    let mut spec = kinds::goal(&format::item_bytes(&back).unwrap()).unwrap();
    spec.design_path = Some("Plate.sc".into());
    kinds::set_goal(&mut back, &spec);
    let restored = store
        .edit_as(&human(), &back, Some(&saved), Some("restore the requirement and change the design"))
        .unwrap()
        .commit
        .commit;
    let bytes = git.blob(&restored, &Item::path(&goal.item.id)).unwrap().unwrap();
    let spec = kinds::goal(&bytes).unwrap();
    assert!(spec.removed_requirements.is_empty(), "{:?}", spec.removed_requirements);
    assert_eq!(spec.design_path.as_deref(), Some("Plate.sc"), "the same edit's design is kept");
    assert_eq!(spec.delivery_target.as_deref(), Some("refs/heads/main"), "the delivery branch is untouched");
    assert!(format::parse_item(&bytes).unwrap().links.iter().any(|link| link.rel == "requires" && link.id == removed.item.id));
}

#[test]
fn an_assistant_integration_keeps_the_goals_removed_requirements() {
    let (repo, git) = project("removal-integration");
    let store = open_store(&git);
    let removed = pending_requirement(&store, "Keep the bracket light");
    let goal = goal_requiring(&store, "Ship the bracket", &removed.item.id);
    let branch = format!("work/{}/alice", goal.item.id);
    repo.run(&["switch", "-q", "-c", &branch, &goal.commit]);
    repo.write("notes.txt", b"from the assistant\n");
    repo.run(&["add", "notes.txt"]);
    repo.run(&["commit", "-q", "-m", "assistant work"]);
    repo.run(&["switch", "-q", "main"]);
    store
        .unlink_requirement_pinned(&human(), &goal.item.id, &goal.commit, &removed.item.id, &removed.commit)
        .unwrap();
    let goal_ref = WorkItems::task_ref_for(&goal.item.id);
    let source = format!("refs/heads/{branch}");
    let mut integration = integrate::Integration::start(&repo.path, &source, &goal_ref).unwrap();
    let candidate = integration
        .finish_review(Some(&goal.item.id), &agent(), "review the assistant's work\n")
        .unwrap();
    let bytes = git.blob(&candidate.commit, &Item::path(&goal.item.id)).unwrap().unwrap();
    let spec = kinds::goal(&bytes).unwrap();
    assert_eq!(spec.removed_requirements, vec![removed.item.id.clone()]);
    assert!(format::parse_item(&bytes)
        .unwrap()
        .links
        .iter()
        .all(|link| !(link.rel == "requires" && link.id == removed.item.id)));
    assert_eq!(git.blob(&candidate.commit, "notes.txt").unwrap().unwrap(), b"from the assistant\n");
}

#[test]
fn a_pending_requirement_is_linked_but_not_carried() {
    let (_repo, git) = project("link-pending");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();

    let link = store
        .link_requirement(&human(), &goal.item.id, &requirement.item.id, &goal.commit)
        .unwrap();

    assert!(link.recorded);
    assert_eq!(git.parents(&link.commit).unwrap(), vec![goal.commit.clone()]);
    let goal_bytes = git
        .blob(&link.commit, &Item::path(&goal.item.id))
        .unwrap()
        .unwrap();
    assert!(
        format::parse_item(&goal_bytes)
            .unwrap()
            .links
            .iter()
            .any(|link| link.rel == "requires" && link.id == requirement.item.id)
    );
    assert_eq!(
        git.blob(&link.commit, &Item::path(&requirement.item.id)).unwrap(),
        None,
        "a pending requirement is not carried"
    );
    let bytes = git
        .blob(&requirement.commit, &Item::path(&requirement.item.id))
        .unwrap()
        .unwrap();
    assert_eq!(
        kinds::requirement(&bytes).unwrap().state,
        kinds::RequirementState::Pending
    );
}

#[test]
fn confirming_an_already_confirmed_requirement_is_refused() {
    let (_repo, git) = project("confirm-twice");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let confirmed = store
        .confirm_requirement(&human(), &requirement.item.id, &requirement.commit)
        .unwrap();

    let error = store
        .confirm_requirement(&human(), &requirement.item.id, &confirmed.requirement.commit)
        .unwrap_err();

    assert_eq!(error.to_string(), "this requirement is already confirmed");
    assert_eq!(
        git.ref_target(&requirement.branch).unwrap().unwrap(),
        confirmed.requirement.commit
    );
}

#[test]
fn carrying_identical_bytes_records_nothing() {
    let (_repo, git) = project("carry-identical");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let goal = goal_requiring(&store, "Ship the bracket", &requirement.item.id);
    let confirmed = store
        .confirm_requirement(&human(), &requirement.item.id, &requirement.commit)
        .unwrap();
    let carried = &confirmed.carried[0];

    let again = store
        .carry_requirement(
            &human(),
            &goal.item.id,
            &requirement.item.id,
            &carried.commit,
        )
        .unwrap();

    assert!(!again.recorded);
    assert_eq!(again.commit, carried.commit);
    assert_eq!(again.tree, git.commit_tree(&carried.commit).unwrap());
}

#[test]
fn linking_the_same_requirement_twice_is_refused() {
    let (_repo, git) = project("link-twice");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();
    let first = store
        .link_requirement(&human(), &goal.item.id, &requirement.item.id, &goal.commit)
        .unwrap();

    let error = store
        .link_requirement(&human(), &goal.item.id, &requirement.item.id, &first.commit)
        .unwrap_err();

    assert_eq!(error.to_string(), "this goal already requires that requirement");
    assert_eq!(git.ref_target(&goal.branch).unwrap().unwrap(), first.commit);
}

#[test]
fn carry_requirement_refuses_a_pending_requirement() {
    let (_repo, git) = project("carry-pending");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let goal = goal_requiring(&store, "Ship the bracket", &requirement.item.id);

    let error = store
        .carry_requirement(&human(), &goal.item.id, &requirement.item.id, &goal.commit)
        .unwrap_err();

    assert_eq!(error.to_string(), "this requirement is not confirmed");
    assert_eq!(git.ref_target(&goal.branch).unwrap().unwrap(), goal.commit);
}

#[test]
fn carry_requirement_refuses_a_malformed_requirement() {
    let (_repo, git) = project("carry-malformed");
    let store = open_store(&git);
    let id = "requirement-malformed";
    let mut item = Item::new(id.into(), "requirement", "Broken".into());
    item.extra.insert("state".into(), json!(3));
    let bytes = format::item_bytes(&item).unwrap();
    let base = git.resolve("HEAD").unwrap();
    action::commit_on_ref(
        &git,
        &WorkItems::task_ref_for(id),
        Some(&base),
        &[(Item::path(id), Some(bytes))],
        "A malformed requirement\n",
        true,
    )
    .unwrap();
    let goal = goal_requiring(&store, "Ship the bracket", id);

    let error = store
        .carry_requirement(&human(), &goal.item.id, id, &goal.commit)
        .unwrap_err();

    assert!(error.to_string().contains("malformed"), "{error}");
    assert_eq!(git.ref_target(&goal.branch).unwrap().unwrap(), goal.commit);
}

#[test]
fn an_agent_carry_is_attributed_to_the_agent() {
    let (_repo, git) = project("carry-agent-trailers");
    let store = open_store(&git);
    let requirement = store
        .create_as(&human(), item_draft("requirement", "Must fit"))
        .unwrap();
    let goal = goal_requiring(&store, "Ship the bracket", &requirement.item.id);

    let carried = store
        .carry_requirement(&agent(), &goal.item.id, &requirement.item.id, &goal.commit)
        .unwrap();

    assert!(carried.recorded);
    let carried_message = message(&git, &carried.commit);
    assert_eq!(actor_of_commit(&carried_message), Some(agent()));
    assert_eq!(
        carried_message,
        format!(
            "Work Items: carry confirmed requirement {}\n\n{}",
            requirement.item.id,
            agent().trailers().trim_end()
        )
    );
}

#[test]
fn a_persons_edit_of_a_confirmed_requirement_is_the_definition_carried() {
    let (_repo, git) = project("carry-edited");
    let store = open_store(&git);
    let requirement = store
        .create_as(&human(), item_draft("requirement", "Must fit"))
        .unwrap();
    let goal = goal_requiring(&store, "Ship the bracket", &requirement.item.id);
    let goal_tip = git.ref_target(&goal.branch).unwrap().unwrap();
    let mut edited = requirement.item.clone();
    edited.title = "Must fit after all".into();
    let edit = store
        .edit_as(&human(), &edited, Some(&requirement.commit), None)
        .unwrap();
    assert!(edit.commit.recorded);
    assert!(edit.skipped.is_empty(), "{:?}", edit.skipped);
    let edited_bytes = git
        .blob(&edit.commit.commit, &Item::path(&requirement.item.id))
        .unwrap()
        .unwrap();

    let carried_tip = git.ref_target(&goal.branch).unwrap().unwrap();
    assert_ne!(carried_tip, goal_tip, "the edit carries the definition to the goal");
    assert_eq!(
        git.blob(&carried_tip, &Item::path(&requirement.item.id)).unwrap().unwrap(),
        edited_bytes,
        "the latest person-authored definition is carried, not the original confirmation"
    );
    let carried_message = message(&git, &carried_tip);
    assert!(
        carried_message.starts_with(&format!(
            "Work Items: carry confirmed requirement {}\n",
            requirement.item.id
        )),
        "{carried_message}"
    );
}

#[test]
fn an_agent_authored_latest_definition_is_refused() {
    let (_repo, git) = project("carry-agent-definition");
    let store = open_store(&git);
    let requirement = store
        .create_as(&human(), item_draft("requirement", "Must fit"))
        .unwrap();
    let goal = goal_requiring(&store, "Ship the bracket", &requirement.item.id);
    let plain_goal = store
        .create_as(&human(), item_draft("goal", "Another goal"))
        .unwrap();

    // A hostile or interrupted writer can land this directly; the store's policy prevents it
    // through the editing API.
    let mut rewritten = requirement.item.clone();
    rewritten.title = "Agent rewrite".into();
    let bytes = format::item_bytes(&rewritten).unwrap();
    let agent_message = format!(
        "Work Items: edit {}: {}\n\n{}",
        rewritten.id,
        rewritten.title,
        agent().trailers()
    );
    action::commit_on_ref(
        &git,
        &requirement.branch,
        None,
        &[(Item::path(&rewritten.id), Some(bytes))],
        &agent_message,
        false,
    )
    .unwrap();

    let refusal =
        "this requirement's latest definition was written by an agent; a person must confirm it";
    let carry_error = store
        .carry_requirement(&human(), &goal.item.id, &requirement.item.id, &goal.commit)
        .unwrap_err();
    assert_eq!(carry_error.to_string(), refusal);
    assert_eq!(git.ref_target(&goal.branch).unwrap().unwrap(), goal.commit);
    let link_error = store
        .link_requirement(
            &human(),
            &plain_goal.item.id,
            &requirement.item.id,
            &plain_goal.commit,
        )
        .unwrap_err();
    assert_eq!(link_error.to_string(), refusal);
    assert_eq!(
        git.ref_target(&plain_goal.branch).unwrap().unwrap(),
        plain_goal.commit
    );
}

#[test]
fn confirming_reports_unreadable_refs_that_mention_the_requirement() {
    let (_repo, git) = project("confirm-unreadable");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let base = git.resolve("HEAD").unwrap();
    for (id, bytes) in [
        (
            "broken-mentions",
            format!("{{ not json }}\n{}", requirement.item.id),
        ),
        ("broken-unrelated", "{ not json }".to_string()),
    ] {
        action::commit_on_ref(
            &git,
            &WorkItems::task_ref_for(id),
            Some(&base),
            &[(Item::path(id), Some(bytes.into_bytes()))],
            "A broken definition\n",
            true,
        )
        .unwrap();
    }

    let confirmed = store
        .confirm_requirement(&human(), &requirement.item.id, &requirement.commit)
        .unwrap();

    assert!(confirmed.carried.is_empty());
    assert_eq!(confirmed.skipped.len(), 1, "{:?}", confirmed.skipped);
    assert_eq!(confirmed.skipped[0].0, "broken-mentions");
    assert_eq!(confirmed.skipped[0].1, "its definition cannot be read");
}

fn option(id: &str, candidate: Option<&str>) -> kinds::Alternative {
    kinds::Alternative {
        id: id.into(),
        title: format!("Option {id}"),
        candidate: candidate.map(str::to_owned),
        review: None,
        note: format!("note for {id}"),
    }
}

#[test]
fn an_agent_opens_a_decision_with_two_alternatives() {
    let (_repo, git) = project("decision-open");
    let store = open_store(&git);
    let base = git.resolve("HEAD").unwrap();
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();

    let opened = store
        .open_decision(
            &agent(),
            "Which bracket",
            "Choose the lighter option or the stiffer one.",
            &[goal.item.id.clone(), requirement.item.id.clone()],
            vec![
                option("a1", Some(&goal.commit)),
                option("a2", Some(&requirement.commit)),
            ],
        )
        .unwrap();

    assert_eq!(opened.item.kind, "decision");
    assert_eq!(opened.item.key.as_deref(), Some("D01"));
    assert_eq!(opened.item.title, "Which bracket");
    assert_eq!(
        opened.item.description,
        "Choose the lighter option or the stiffer one."
    );
    assert_eq!(
        opened.branch,
        format!("refs/heads/task/{}", opened.item.id)
    );
    assert_eq!(
        git.parents(&opened.commit).unwrap(),
        vec![base],
        "a decision starts from the default branch"
    );
    assert_eq!(
        opened
            .item
            .links
            .iter()
            .map(|link| (link.rel.as_str(), link.id.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("resolves", goal.item.id.as_str()),
            ("resolves", requirement.item.id.as_str())
        ]
    );
    let bytes = git
        .blob(&opened.commit, &Item::path(&opened.item.id))
        .unwrap()
        .unwrap();
    let spec = kinds::decision(&bytes).unwrap();
    assert!(spec.choice.is_none());
    assert_eq!(spec.alternatives.len(), 2);
    assert_eq!(spec.alternatives[0].candidate.as_deref(), Some(goal.commit.as_str()));
    assert_eq!(
        spec.alternatives[1].candidate.as_deref(),
        Some(requirement.commit.as_str())
    );
    let text = message(&git, &opened.commit);
    assert_eq!(
        text,
        format!("Work Items: open decision\n\n{}", agent().trailers().trim_end())
    );
    assert_eq!(actor_of_commit(&text), Some(agent()));
}

#[test]
fn a_person_chooses_and_the_decision_becomes_read_only() {
    let (_repo, git) = project("decision-choose");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();
    let opened = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", Some(&goal.commit)), option("a2", None)],
        )
        .unwrap();

    let chosen = store
        .choose_decision(
            &human(),
            &opened.item.id,
            &opened.commit,
            "a1",
            "the goal only needs stiffness",
            None,
        )
        .unwrap();

    assert!(chosen.recorded);
    assert_eq!(chosen.ref_name, opened.branch);
    assert_eq!(git.parents(&chosen.commit).unwrap(), vec![opened.commit.clone()]);
    let text = message(&git, &chosen.commit);
    assert_eq!(
        text,
        format!(
            "Work Items: choose in decision\n\n{}",
            human().trailers().trim_end()
        )
    );
    assert_eq!(actor_of_commit(&text), Some(human()));
    let bytes = git
        .blob(&chosen.commit, &Item::path(&opened.item.id))
        .unwrap()
        .unwrap();
    let spec = kinds::decision(&bytes).unwrap();
    let choice = spec.choice.expect("the choice is recorded");
    assert_eq!(choice.alternative.as_deref(), Some("a1"));
    assert_eq!(choice.by, "alice");
    assert_eq!(choice.reason, "the goal only needs stiffness");
    assert_eq!(choice.waiver, None);

    let mut edited = format::parse_item(&bytes).unwrap();
    edited.title = "A later title".into();
    for actor in [human(), agent()] {
        let error = store
            .edit_as(&actor, &edited, Some(&chosen.commit), None)
            .unwrap_err();
        assert_eq!(error.to_string(), "this decision is resolved; open a new one");
    }
    let error = store
        .choose_decision(
            &human(),
            &opened.item.id,
            &chosen.commit,
            "a2",
            "choose again",
            None,
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "this decision is resolved; open a new one");
    assert_eq!(
        git.ref_target(&opened.branch).unwrap().unwrap(),
        chosen.commit,
        "a resolved decision never moves again"
    );
}

#[test]
fn an_agent_cannot_choose() {
    let (_repo, git) = project("decision-agent-choose");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let opened = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", None)],
        )
        .unwrap();

    let error = store
        .choose_decision(
            &agent(),
            &opened.item.id,
            &opened.commit,
            "a1",
            "an agent must not choose",
            None,
        )
        .unwrap_err();

    assert_eq!(error.to_string(), "only a person can do this");
    assert_eq!(git.ref_target(&opened.branch).unwrap().unwrap(), opened.commit);
    let bytes = git
        .blob(&opened.commit, &Item::path(&opened.item.id))
        .unwrap()
        .unwrap();
    assert!(kinds::decision(&bytes).unwrap().choice.is_none());
}

#[test]
fn a_person_takes_none_of_the_alternatives_and_the_decision_is_answered() {
    let (_repo, git) = project("decision-decline");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();
    let opened = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", Some(&goal.commit)), option("a2", None)],
        )
        .unwrap();

    // Only a person answers, whether or not the answer takes an alternative.
    let error = store
        .decline_decision(&agent(), &opened.item.id, &opened.commit, "an agent must not answer")
        .unwrap_err();
    assert_eq!(error.to_string(), "only a person can do this");
    assert_eq!(git.ref_target(&opened.branch).unwrap().unwrap(), opened.commit);

    let declined = store
        .decline_decision(&human(), &opened.item.id, &opened.commit, "  keep the bracket light  ")
        .unwrap();

    assert!(declined.recorded);
    assert_eq!(declined.ref_name, opened.branch);
    assert_eq!(git.parents(&declined.commit).unwrap(), vec![opened.commit.clone()]);
    let text = message(&git, &declined.commit);
    assert_eq!(
        text,
        format!("Work Items: decline decision\n\n{}", human().trailers().trim_end())
    );
    assert_eq!(actor_of_commit(&text), Some(human()));
    let bytes = git
        .blob(&declined.commit, &Item::path(&opened.item.id))
        .unwrap()
        .unwrap();
    let spec = kinds::decision(&bytes).unwrap();
    assert_eq!(spec.alternatives.len(), 2, "the alternatives stay as they were offered");
    let choice = spec.choice.expect("the answer is recorded");
    assert_eq!(choice.alternative, None);
    assert_eq!(choice.by, "alice");
    assert_eq!(choice.reason, "keep the bracket light");
    assert_eq!(choice.waiver, None);
    assert!(
        store
            .open_decisions_for(std::slice::from_ref(&requirement.item.id))
            .unwrap()
            .is_empty(),
        "an answered decision is no longer open"
    );

    // Answered is answered: nobody edits it, chooses in it or declines it again.
    let mut edited = format::parse_item(&bytes).unwrap();
    edited.title = "A later title".into();
    for actor in [human(), agent()] {
        let error = store
            .edit_as(&actor, &edited, Some(&declined.commit), None)
            .unwrap_err();
        assert_eq!(error.to_string(), "this decision is resolved; open a new one");
    }
    let error = store
        .choose_decision(&human(), &opened.item.id, &declined.commit, "a1", "after all", None)
        .unwrap_err();
    assert_eq!(error.to_string(), "this decision is resolved; open a new one");
    let error = store
        .decline_decision(&human(), &opened.item.id, &declined.commit, "")
        .unwrap_err();
    assert_eq!(error.to_string(), "this decision is resolved; open a new one");
    assert_eq!(
        git.ref_target(&opened.branch).unwrap().unwrap(),
        declined.commit,
        "an answered decision never moves again"
    );
}

#[test]
fn a_person_may_take_none_of_the_alternatives_without_a_reason() {
    let (_repo, git) = project("decision-decline-no-reason");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let opened = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", None)],
        )
        .unwrap();

    // A reason that is given is held to the same limits as a choice's reason.
    for reason in ["x".repeat(2001), "a\u{7}bell".to_owned()] {
        let error = store
            .decline_decision(&human(), &opened.item.id, &opened.commit, &reason)
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "a reason must be at most 2000 bytes and have no control characters other than newlines"
        );
    }
    assert_eq!(git.ref_target(&opened.branch).unwrap().unwrap(), opened.commit);

    let declined = store
        .decline_decision(&human(), &opened.item.id, &opened.commit, "   ")
        .unwrap();
    let bytes = git
        .blob(&declined.commit, &Item::path(&opened.item.id))
        .unwrap()
        .unwrap();
    let choice = kinds::decision(&bytes).unwrap().choice.expect("the answer is recorded");
    assert_eq!(choice.alternative, None);
    assert_eq!(choice.reason, "");

    // A choice still needs its reason.
    let other = store
        .open_decision(
            &agent(),
            "Which finish",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", None)],
        )
        .unwrap();
    let error = store
        .choose_decision(&human(), &other.item.id, &other.commit, "a1", "  ", None)
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "a reason must be non-blank, at most 2000 bytes, and have no control characters other than newlines"
    );
}

/// Choosing an alternative accepts the design its frozen review names. Two alternatives on one
/// review would do the same thing whatever their titles say, so the decision is not opened.
#[test]
fn two_alternatives_cannot_name_the_same_frozen_review() {
    let (_repo, git) = project("decision-shared-review");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let on_review = |id: &str, review: &str| kinds::Alternative {
        review: Some(review.into()),
        ..option(id, None)
    };

    let error = store
        .open_decision(
            &agent(),
            "Deliver the taller bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![
                on_review("deliver_as_is", "f16b4909-c830-46c1-ab75-276c1101557a"),
                on_review("keep_the_limit", "f16b4909-c830-46c1-ab75-276c1101557a"),
            ],
        )
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "two alternatives name the same frozen review; offer one alternative for each reviewed design"
    );
    assert!(
        store
            .open_decisions_for(std::slice::from_ref(&requirement.item.id))
            .unwrap()
            .is_empty(),
        "nothing was recorded"
    );
}

#[test]
fn a_waiver_is_recorded_for_the_chosen_candidates_tree() {
    let (_repo, git) = project("decision-waiver");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let opened = store
        .open_decision(
            &human(),
            "Accept the heavier bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", Some(&requirement.commit))],
        )
        .unwrap();
    let tree = git.commit_tree(&requirement.commit).unwrap();

    let chosen = store
        .choose_decision(
            &human(),
            &opened.item.id,
            &opened.commit,
            "a1",
            "the extra mass is acceptable",
            Some(kinds::Waiver {
                candidate_tree: tree.clone(),
                requirements: vec![requirement.item.id.clone()],
            }),
        )
        .unwrap();

    let bytes = git
        .blob(&chosen.commit, &Item::path(&opened.item.id))
        .unwrap()
        .unwrap();
    let choice = kinds::decision(&bytes).unwrap().choice.unwrap();
    assert_eq!(choice.by, "alice");
    let waiver = choice.waiver.expect("the waiver is recorded");
    assert_eq!(waiver.candidate_tree, tree);
    assert_eq!(waiver.requirements, vec![requirement.item.id]);
}

#[test]
fn a_waiver_must_name_the_chosen_candidates_tree() {
    let (_repo, git) = project("decision-waiver-tree");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let opened = store
        .open_decision(
            &human(),
            "Which bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", Some(&requirement.commit)), option("a2", None)],
        )
        .unwrap();
    let right_tree = git.commit_tree(&requirement.commit).unwrap();
    let wrong_tree = git.commit_tree(&git.resolve("HEAD").unwrap()).unwrap();
    assert_ne!(right_tree, wrong_tree);

    let error = store
        .choose_decision(
            &human(),
            &opened.item.id,
            &opened.commit,
            "a1",
            "the extra mass is acceptable",
            Some(kinds::Waiver {
                candidate_tree: wrong_tree,
                requirements: vec![requirement.item.id.clone()],
            }),
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "the waiver must name the chosen candidate's tree"
    );

    let error = store
        .choose_decision(
            &human(),
            &opened.item.id,
            &opened.commit,
            "a2",
            "no candidate",
            Some(kinds::Waiver {
                candidate_tree: right_tree,
                requirements: vec![requirement.item.id.clone()],
            }),
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "a waiver needs an alternative with a candidate"
    );
    assert_eq!(git.ref_target(&opened.branch).unwrap().unwrap(), opened.commit);
}

#[test]
fn a_waiver_cannot_name_a_requirement_the_decision_does_not_resolve() {
    let (_repo, git) = project("decision-waiver-resolves");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let unresolved = pending_requirement(&store, "Stay under the enclosure");
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();
    let opened = store
        .open_decision(
            &human(),
            "Which bracket",
            "",
            &[requirement.item.id.clone(), goal.item.id.clone()],
            vec![option("a1", Some(&requirement.commit))],
        )
        .unwrap();
    let tree = git.commit_tree(&requirement.commit).unwrap();

    for waived in [unresolved.item.id.clone(), goal.item.id.clone()] {
        let error = store
            .choose_decision(
                &human(),
                &opened.item.id,
                &opened.commit,
                "a1",
                "waive it",
                Some(kinds::Waiver {
                    candidate_tree: tree.clone(),
                    requirements: vec![waived.clone()],
                }),
            )
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "a waiver can only name a requirement this decision resolves",
            "`{waived}` must be refused"
        );
    }
    assert_eq!(git.ref_target(&opened.branch).unwrap().unwrap(), opened.commit);
}

#[test]
fn open_decisions_for_lists_only_unresolved() {
    let (_repo, git) = project("decisions-for");
    let store = open_store(&git);
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();
    let ticket = store
        .create_as(&agent(), item_draft("ticket", "Revise the bracket"))
        .unwrap();
    let requirement = pending_requirement(&store, "Keep the bracket light");

    let open_goal = store
        .open_decision(
            &agent(),
            "Goal question",
            "",
            std::slice::from_ref(&goal.item.id),
            vec![option("a1", None)],
        )
        .unwrap();
    let open_ticket = store
        .open_decision(
            &agent(),
            "Ticket question",
            "",
            std::slice::from_ref(&ticket.item.id),
            vec![option("a1", None)],
        )
        .unwrap();
    let resolved = store
        .open_decision(
            &agent(),
            "Requirement question",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", None)],
        )
        .unwrap();
    store
        .choose_decision(
            &human(),
            &resolved.item.id,
            &resolved.commit,
            "a1",
            "resolved",
            None,
        )
        .unwrap();

    let malformed_id = "ddd-malformed-decision";
    let mut malformed = Item::new(malformed_id.into(), "decision", "A malformed decision".into());
    malformed.links.push(Link {
        rel: "resolves".into(),
        id: goal.item.id.clone(),
        extra: Default::default(),
    });
    malformed.extra.insert("choice".into(), json!({}));
    let base = git.resolve("HEAD").unwrap();
    action::commit_on_ref(
        &git,
        &WorkItems::task_ref_for(malformed_id),
        Some(&base),
        &[(
            Item::path(malformed_id),
            Some(format::item_bytes(&malformed).unwrap()),
        )],
        "A malformed decision\n",
        true,
    )
    .unwrap();

    let remote_id = "ddd-remote-decision";
    let mut remote = Item::new(remote_id.into(), "decision", "A remote decision".into());
    remote.links.push(Link {
        rel: "resolves".into(),
        id: goal.item.id.clone(),
        extra: Default::default(),
    });
    action::commit_on_ref(
        &git,
        &format!("refs/remotes/origin/task/{remote_id}"),
        Some(&base),
        &[(
            Item::path(remote_id),
            Some(format::item_bytes(&remote).unwrap()),
        )],
        "A remote decision\n",
        true,
    )
    .unwrap();

    let listed = store
        .open_decisions_for(std::slice::from_ref(&goal.item.id))
        .unwrap();
    let ids: BTreeSet<String> = listed
        .iter()
        .map(|found| found.item.as_ref().unwrap().id.clone())
        .collect();
    assert_eq!(
        ids,
        BTreeSet::from([open_goal.item.id.clone(), malformed_id.to_string()])
    );
    let malformed_found = listed
        .iter()
        .find(|found| found.item.as_ref().unwrap().id == malformed_id)
        .unwrap();
    assert!(
        malformed_found
            .error
            .as_deref()
            .is_some_and(|error| error.contains("`choice`")),
        "{:?}",
        malformed_found.error
    );
    assert!(
        listed
            .iter()
            .all(|found| found.item.as_ref().unwrap().id != remote_id),
        "only local task refs are read"
    );

    let ticket_ids: Vec<String> = store
        .open_decisions_for(std::slice::from_ref(&ticket.item.id))
        .unwrap()
        .iter()
        .map(|found| found.item.as_ref().unwrap().id.clone())
        .collect();
    assert_eq!(ticket_ids, vec![open_ticket.item.id.clone()]);
    assert!(
        store
            .open_decisions_for(std::slice::from_ref(&requirement.item.id))
            .unwrap()
            .is_empty(),
        "a resolved decision is not open"
    );
    assert!(store.open_decisions_for(&[]).unwrap().is_empty());
}

#[test]
fn opening_a_decision_refuses_resolves_it_cannot_use() {
    let (_repo, git) = project("decision-resolves");
    let store = open_store(&git);
    let tasks = git.refs(&["refs/heads/task"]).unwrap();
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();
    let alternatives = vec![option("a1", None)];

    let error = store
        .open_decision(&agent(), "Which bracket", "", &[], alternatives.clone())
        .unwrap_err();
    assert_eq!(error.to_string(), "a decision must say what it resolves");

    let error = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            &["missing-work-item".into()],
            alternatives.clone(),
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "a decision can only resolve an existing Work Item"
    );

    let first = store
        .open_decision(
            &agent(),
            "First decision",
            "",
            std::slice::from_ref(&goal.item.id),
            alternatives.clone(),
        )
        .unwrap();
    let error = store
        .open_decision(
            &agent(),
            "Second decision",
            "",
            std::slice::from_ref(&first.item.id),
            alternatives.clone(),
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "a decision cannot resolve another decision"
    );

    let unknown_id = "epic-work-item";
    let unknown = Item::new(unknown_id.into(), "epic", "An unknown kind".into());
    action::commit_on_ref(
        &git,
        &WorkItems::task_ref_for(unknown_id),
        Some(&git.resolve("HEAD").unwrap()),
        &[(
            Item::path(unknown_id),
            Some(format::item_bytes(&unknown).unwrap()),
        )],
        "An unknown kind\n",
        true,
    )
    .unwrap();
    let error = store
        .open_decision(
            &agent(),
            "Third decision",
            "",
            &[unknown_id.into()],
            alternatives.clone(),
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "a decision can only resolve a goal, a ticket or a requirement"
    );

    let error = store
        .open_decision(
            &agent(),
            "Fourth decision",
            "",
            &["not a safe id!".into()],
            alternatives,
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "a decision can only resolve an existing Work Item"
    );

    let after = git.refs(&["refs/heads/task"]).unwrap();
    assert!(
        after
            .iter()
            .all(|(name, _)| name.ends_with(&goal.item.id) || name.ends_with(&first.item.id) || name.ends_with(unknown_id))
            && after.len() == tasks.len() + 3,
        "a refused open creates no decision branch"
    );
}

#[test]
fn opening_a_decision_needs_one_to_sixteen_unique_alternatives() {
    let (_repo, git) = project("decision-alternatives");
    let store = open_store(&git);
    let goal = store
        .create_as(&human(), item_draft("goal", "Ship the bracket"))
        .unwrap();
    let resolves = [goal.item.id.clone()];

    let error = store
        .open_decision(&agent(), "Which bracket", "", &resolves, vec![])
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "a decision needs at least one alternative"
    );

    let many: Vec<_> = (0..17)
        .map(|index| option(&format!("a{index}"), None))
        .collect();
    let error = store
        .open_decision(&agent(), "Which bracket", "", &resolves, many)
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "a decision offers at most 16 alternatives"
    );

    let error = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            &resolves,
            vec![option("a1", None), option("a1", Some(&goal.commit))],
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "each alternative needs its own id");

    let error = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            &resolves,
            vec![option("not a safe id!", None)],
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "an alternative id must be a safe name");
}

#[test]
fn a_candidate_must_be_a_commit_on_a_task_or_contribution_branch() {
    let (repo, git) = project("decision-candidate");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let resolves = [requirement.item.id.clone()];

    let error = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            &resolves,
            vec![option("a1", Some(&"f".repeat(40)))],
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "an alternative's candidate must be a commit on a task or contribution branch"
    );

    repo.write("later.txt", b"later work\n");
    let unrelated = repo.commit_all("later work");
    let error = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            &resolves,
            vec![option("a1", Some(&unrelated))],
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "an alternative's candidate must be a commit on a task or contribution branch"
    );

    repo.run(&[
        "branch",
        "work/t01/11111111-1111-4111-8111-111111111111",
        &unrelated,
    ]);
    let opened = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            &resolves,
            vec![option("a1", Some(&unrelated))],
        )
        .unwrap();
    let bytes = git
        .blob(&opened.commit, &Item::path(&opened.item.id))
        .unwrap()
        .unwrap();
    assert_eq!(
        kinds::decision(&bytes).unwrap().alternatives[0]
            .candidate
            .as_deref(),
        Some(unrelated.as_str())
    );
}

#[test]
fn choosing_refuses_an_unknown_alternative() {
    let (_repo, git) = project("decision-unknown-alternative");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let opened = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", None)],
        )
        .unwrap();

    let error = store
        .choose_decision(
            &human(),
            &opened.item.id,
            &opened.commit,
            "a2",
            "another option",
            None,
        )
        .unwrap_err();

    assert_eq!(error.to_string(), "that alternative is not in this decision");
    assert_eq!(git.ref_target(&opened.branch).unwrap().unwrap(), opened.commit);
}

#[test]
fn a_choice_reason_is_bounded_text_with_blank_lines() {
    let (_repo, git) = project("decision-reason");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let opened = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", None)],
        )
        .unwrap();
    let refusal =
        "a reason must be non-blank, at most 2000 bytes, and have no control characters other than newlines";

    for reason in [
        "",
        "   ",
        "  \n ",
        "one\ttwo",
        "one\rtwo",
        "one\u{0}two",
        &"a".repeat(2001),
    ] {
        let error = store
            .choose_decision(
                &human(),
                &opened.item.id,
                &opened.commit,
                "a1",
                reason,
                None,
            )
            .unwrap_err();
        assert_eq!(error.to_string(), refusal, "{reason:?} must be refused");
    }
    assert_eq!(git.ref_target(&opened.branch).unwrap().unwrap(), opened.commit);

    let chosen = store
        .choose_decision(
            &human(),
            &opened.item.id,
            &opened.commit,
            "a1",
            "first line\n\nsecond paragraph",
            None,
        )
        .unwrap();
    let bytes = git
        .blob(&chosen.commit, &Item::path(&opened.item.id))
        .unwrap()
        .unwrap();
    assert_eq!(
        kinds::decision(&bytes).unwrap().choice.unwrap().reason,
        "first line\n\nsecond paragraph"
    );
}

#[test]
fn a_waiver_needs_requirements_it_resolves_once() {
    let (_repo, git) = project("decision-waiver-list");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let opened = store
        .open_decision(
            &human(),
            "Which bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", Some(&requirement.commit))],
        )
        .unwrap();
    let tree = git.commit_tree(&requirement.commit).unwrap();
    let waiver = |requirements: Vec<String>| kinds::Waiver {
        candidate_tree: tree.clone(),
        requirements,
    };

    let error = store
        .choose_decision(
            &human(),
            &opened.item.id,
            &opened.commit,
            "a1",
            "waive",
            Some(waiver(vec![])),
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "a waiver needs at least one requirement");

    let error = store
        .choose_decision(
            &human(),
            &opened.item.id,
            &opened.commit,
            "a1",
            "waive",
            Some(waiver(vec![
                requirement.item.id.clone(),
                requirement.item.id.clone(),
            ])),
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "a waiver names each requirement once");
    assert_eq!(git.ref_target(&opened.branch).unwrap().unwrap(), opened.commit);
}

#[test]
fn choosing_outside_a_decision_is_refused() {
    let (_repo, git) = project("decision-not-a-decision");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");

    let error = store
        .choose_decision(
            &human(),
            &requirement.item.id,
            &requirement.commit,
            "a1",
            "not a decision",
            None,
        )
        .unwrap_err();

    assert_eq!(error.to_string(), "this Work Item is not a decision");
    assert_eq!(
        git.ref_target(&requirement.branch).unwrap().unwrap(),
        requirement.commit
    );
}

#[test]
fn a_stale_choice_is_refused() {
    let (_repo, git) = project("decision-stale");
    let store = open_store(&git);
    let requirement = pending_requirement(&store, "Keep the bracket light");
    let opened = store
        .open_decision(
            &agent(),
            "Which bracket",
            "",
            std::slice::from_ref(&requirement.item.id),
            vec![option("a1", None)],
        )
        .unwrap();
    let seen = "0".repeat(40);

    let error = store
        .choose_decision(&human(), &opened.item.id, &seen, "a1", "stale", None)
        .unwrap_err();

    let store::StoreError::Conflict {
        ref_name,
        expected,
        found,
    } = error
    else {
        panic!("expected a conflict, got {error}");
    };
    assert_eq!(ref_name, opened.branch);
    assert_eq!(expected, seen);
    assert_eq!(found, opened.commit);
    assert_eq!(git.ref_target(&opened.branch).unwrap().unwrap(), opened.commit);
}

#[test]
fn legacy_import_preserves_uid_links_written_in_schema_three() {
    let (repo, _) = project("import-uid-links");
    let child = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let parent = "bb9994ea-90ae-44e2-ba69-2189ecab382d";
    let goal = "cc9994ea-90ae-44e2-ba69-2189ecab382d";
    for (uid, record) in [
        (child, json!({"schemaVersion":3,"uid":child,"id":"T-2","title":"Child","parent":parent,"goal":goal,"waits":[parent]})),
        (parent, json!({"schemaVersion":3,"uid":parent,"id":"T-1","title":"Parent"})),
        (goal, json!({"schemaVersion":3,"uid":goal,"id":"G-1","title":"Goal","request":"Review"})),
    ] {
        repo.write(&format!(".intcad/tickets/{uid}.json"), &serde_json::to_vec(&record).unwrap());
    }
    repo.commit_all("schema three links");
    let preview = serde_json::to_value(migrate::preview(&repo.path).unwrap()).unwrap();
    assert_eq!(preview["schemaVersions"], json!({"3":3}));
    assert_eq!(preview["unresolved"], json!([]));
    let report = migrate::import(&repo.path, &human()).unwrap();
    assert!(report.unresolved.is_empty());
    let item = WorkItems::open(&repo.path).unwrap().load(child).unwrap().item.unwrap();
    for (rel, id) in [("parent", parent), ("parent", goal), ("requires", parent)] {
        assert!(item.links.iter().any(|link| link.rel == rel && link.id == id), "{rel} {id}");
    }
}

#[test]
fn legacy_import_maps_ids_and_reruns_without_duplicates() {
    let (repo, git) = project("import");
    let legacy = json!({
        "schemaVersion": 3, "uid": "aa9994ea-90ae-44e2-ba69-2189ecab382d", "id": "T-1",
        "title": "Revise the bracket", "text": "Move the mounting hole.",
        "requirements": ["R-1: hole clearance 2 mm"], "parent": null, "goal": "G-1",
        "waits": [], "attachments": ["drawing.pdf", "attachments/evidence.txt"], "state": "confirmed", "revision": 4
    });
    repo.write(
        ".intcad/tickets/aa9994ea-90ae-44e2-ba69-2189ecab382d.json",
        serde_json::to_string(&legacy).unwrap().as_bytes(),
    );
    let goal = json!({
        "schemaVersion": 3, "uid": "bb9994ea-90ae-44e2-ba69-2189ecab382d", "id": "G-1",
        "title": "Bracket round", "request": "Make it fit.", "checks": ["mass < 50 g"],
        "rounds": [{"number": 1, "opened": "2026-01-01", "design": ".intcad/rounds/close.sc", "picture": ".intcad/rounds/close.png"},
            {"number": 2, "opened": "2026-02-01", "picture": ".intcad/rounds/missing.png"}],
        "state": "open", "revision": 2
    });
    repo.write(
        ".intcad/tickets/bb9994ea-90ae-44e2-ba69-2189ecab382d.json",
        serde_json::to_string(&goal).unwrap().as_bytes(),
    );
    let event = json!({"at": "2026-01-02", "actor": "person", "ticket": "T-1",
        "uid": "aa9994ea-90ae-44e2-ba69-2189ecab382d", "action": "comment", "note": "Clearance checked", "revision": 2,
        "attachments": ["attachments/comment.txt"]});
    repo.write(
        ".intcad/tickets/events.jsonl",
        format!("{}\n", event).as_bytes(),
    );
    repo.write("attachments/evidence.txt", b"evidence\n");
    repo.write("attachments/comment.txt", b"comment evidence\n");
    repo.write(".intcad/rounds/close.sc", b"round design\n");
    repo.write(".intcad/rounds/close.png", b"synthetic screenshot bytes");
    repo.commit_all("legacy store");
    let report = migrate::import(&repo.path, &human()).unwrap();
    assert_eq!(report.items, 3, "goal, ticket and one requirement");
    assert_eq!(report.events, 1);
    assert_eq!(report.requirements, 1);
    assert!(report.unresolved.is_empty());
    assert_eq!(report.missing_attachments, vec![".intcad/rounds/missing.png", "drawing.pdf"]);
    let original_receipt = repo.read(&report.receipt);
    let receipt: migrate::Receipt = serde_json::from_slice(&original_receipt).unwrap();
    for path in ["attachments/evidence.txt", "attachments/comment.txt", ".intcad/rounds/close.sc", ".intcad/rounds/close.png"] {
        let evidence = receipt.source_files.iter().find(|file| file.path == path).unwrap();
        assert_eq!(evidence.blob, repo.run(&["rev-parse", &format!("HEAD:{path}")]));
    }
    repo.write("attachments/comment.txt", b"comment evidence\r\n");
    let converted = migrate::import(&repo.path, &human()).unwrap_err();
    assert!(converted.to_string().contains("differs only in line endings"), "{converted}");
    repo.write("attachments/comment.txt", b"edited evidence\n");
    let changed_evidence = repo.commit_all("change saved evidence");
    assert!(matches!(migrate::import(&repo.path, &human()), Err(migrate::ImportError::Changed(_))));
    assert_eq!(git.resolve("HEAD").unwrap(), changed_evidence);
    assert_eq!(repo.read(&report.receipt), original_receipt);
    for (reference, expected) in &report.refs {
        assert_eq!(git.ref_target(reference).unwrap().as_ref(), Some(expected));
    }
    repo.run(&["revert", "--no-edit", &changed_evidence]);
    for (name, _) in &report.refs {
        let tip = git.ref_target(name).unwrap().unwrap();
        let id = name.trim_start_matches("refs/heads/task/");
        assert!(
            git.blob(&tip, &Item::path(id)).unwrap().is_some(),
            "{name} holds its definition"
        );
    }
    let ticket_id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let item = WorkItems::open(&repo.path)
        .unwrap()
        .load(ticket_id)
        .unwrap()
        .item
        .unwrap();
    assert_eq!(item.key.as_deref(), Some("T-1"));
    assert_eq!(item.extra["legacy"]["revision"], json!(4));
    assert!(
        item.links
            .iter()
            .any(|link| link.rel == "parent" && link.id == "bb9994ea-90ae-44e2-ba69-2189ecab382d")
    );
    assert!(item.links.iter().any(|link| link.rel == "requires"));
    let events = WorkItems::open(&repo.path)
        .unwrap()
        .events(ticket_id)
        .unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].text.as_deref(), Some("Clearance checked"));
    assert!(repo.path.join(&report.receipt).is_file());
    assert_eq!(git.text(&["status", "--porcelain"]).unwrap(), "");
    let store = WorkItems::open(&repo.path).unwrap();
    let comment = store.comment(ticket_id, &Actor::human("Pat").unwrap(), "Follow-up", None).unwrap();
    let rerun = migrate::import(&repo.path, &human()).unwrap();
    assert!(rerun.rerun);
    assert_eq!(rerun.items, 3);
    assert_eq!(git.ref_target(&comment.ref_name).unwrap(), Some(comment.commit.clone()));
    assert_eq!(store.events(ticket_id).unwrap().len(), 2);

    let base = git.parents(report.receipt_commit.as_ref().unwrap()).unwrap().remove(0);
    let tree = git.commit_tree(&comment.commit).unwrap();
    let replacement = git.commit_object(&tree, &[base], "same files, different history\n").unwrap();
    repo.run(&["update-ref", &comment.ref_name, &replacement, &comment.commit]);
    assert!(matches!(migrate::import(&repo.path, &human()), Err(migrate::ImportError::Changed(_))));
    assert_eq!(git.ref_target(&comment.ref_name).unwrap(), Some(replacement.clone()));
    repo.run(&["update-ref", "-d", &comment.ref_name, &replacement]);
    assert!(matches!(migrate::import(&repo.path, &human()), Err(migrate::ImportError::Changed(_))));
    assert_eq!(git.ref_target(&comment.ref_name).unwrap(), None);
    repo.run(&["update-ref", &comment.ref_name, &comment.commit]);

    let requirement = item.links.iter().find(|link| link.rel == "requires").unwrap();
    let mut incomplete: serde_json::Value = serde_json::from_slice(&repo.read(&report.receipt)).unwrap();
    incomplete["items"].as_array_mut().unwrap().retain(|id| id.as_str() != Some(&requirement.id));
    incomplete["commits"].as_object_mut().unwrap().remove(&requirement.id);
    repo.write(&report.receipt, &serde_json::to_vec(&incomplete).unwrap());
    repo.commit_all("incomplete receipt");
    assert!(matches!(migrate::import(&repo.path, &human()), Err(migrate::ImportError::Changed(_))));

    // A changed legacy input is refused instead of silently rewritten.
    let mut changed = legacy.clone();
    changed["text"] = json!("Different");
    repo.write(
        ".intcad/tickets/aa9994ea-90ae-44e2-ba69-2189ecab382d.json",
        serde_json::to_string(&changed).unwrap().as_bytes(),
    );
    let error = migrate::import(&repo.path, &human()).unwrap_err();
    assert!(error.to_string().contains("different inputs"), "{error}");
    std::fs::remove_dir_all(repo.path.join(".intcad/tickets")).unwrap();
    assert!(matches!(migrate::import(&repo.path, &human()), Err(migrate::ImportError::Changed(_))));
}

#[test]
fn legacy_import_refuses_an_oversized_legacy_record() {
    let (repo, _) = project("import-oversize-record");
    let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let path = repo.path.join(format!(".intcad/tickets/{id}.json"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(64 * 1024 * 1024 + 1).unwrap();
    drop(file);
    let error = migrate::import(&repo.path, &human()).unwrap_err();
    assert!(error.to_string().contains("limit"), "{error}");
}

#[cfg(unix)]
#[test]
fn legacy_import_accepts_a_symlinked_project_root() {
    let (repo, _git) = project("import-symlink-root");
    let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    repo.write(&format!(".intcad/tickets/{id}.json"), json!({"uid": id, "id": "T-1", "title": "Linked root"}).to_string().as_bytes());
    repo.commit_all("legacy store");
    let owner = Temp::new("project-alias");
    let alias = owner.join("alias");
    std::os::unix::fs::symlink(&repo.path, &alias).unwrap();
    let report = migrate::import(&alias, &human()).unwrap();
    assert_eq!(report.items, 1);
}

#[test]
#[cfg(unix)]
fn initialization_refuses_an_oversized_baseline_file() {
    let repo = unborn_project("init-oversize-baseline");
    let path = repo.path.join("requirements.md");
    std::fs::remove_file(&path).unwrap();
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(64 * 1024 * 1024 + 1).unwrap();
    drop(file);
    let error = WorkItems::plan_init(&repo.path).unwrap_err();
    assert!(error.to_string().contains("limit"), "{error}");
}

#[test]
#[cfg(unix)]
fn legacy_import_refuses_a_symlinked_legacy_record_and_reads_nothing_outside() {
    let (repo, git) = project("import-symlink-record");
    let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let outside = Temp::new("legacy-outside");
    let outside_file = outside.join("record.json");
    std::fs::write(&outside_file, json!({"uid": id, "id": "T-1", "title": "Outside"}).to_string()).unwrap();
    let legacy = repo.path.join(format!(".intcad/tickets/{id}.json"));
    std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&outside_file, &legacy).unwrap();
    repo.commit_all("symlinked legacy record");
    let head = git.resolve("HEAD").unwrap();

    let error = migrate::import(&repo.path, &human()).unwrap_err();
    assert!(
        error.to_string().contains("regular") || error.to_string().contains("link") || error.to_string().contains("safe"),
        "{error}"
    );
    assert_eq!(git.resolve("HEAD").unwrap(), head);
    assert!(git.text(&["for-each-ref", "refs/heads/task"]).unwrap().is_empty());
}

#[test]
#[cfg(unix)]
fn legacy_import_refuses_a_fifo_legacy_record_without_blocking() {
    let (repo, _) = project("import-fifo-record");
    let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let legacy = repo.path.join(format!(".intcad/tickets/{id}.json"));
    std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    assert!(Command::new("mkfifo").arg(&legacy).status().unwrap().success());
    let root = repo.path.to_path_buf();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(migrate::import(&root, &human()));
    });
    let outcome = receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a FIFO legacy record must be refused without blocking");
    assert!(outcome.is_err(), "{outcome:?}");
}

#[test]
#[cfg(unix)]
fn legacy_import_reports_linked_evidence_as_unknown() {
    let (repo, _) = project("import-linked-evidence");
    let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    repo.write("original.txt", b"project file\n");
    std::os::unix::fs::symlink("original.txt", repo.path.join("alias.txt")).unwrap();
    repo.write(&format!(".intcad/tickets/{id}.json"), json!({
        "uid": id, "id": "T-1", "title": "Bracket", "attachments": ["alias.txt", "original.txt/missing.png"]
    }).to_string().as_bytes());
    repo.commit_all("legacy store with linked evidence");

    let report = migrate::import(&repo.path, &human()).unwrap();
    assert_eq!(report.items, 1);
    assert_eq!(report.missing_attachments, ["alias.txt", "original.txt/missing.png"]);
}

#[test]
fn legacy_import_does_not_adopt_a_matching_task_without_a_receipt() {
    let (repo, git) = project("import-orphan-task");
    let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    repo.write(&format!(".intcad/tickets/{id}.json"), json!({"uid": id, "id": "T-1", "title": "Bracket"}).to_string().as_bytes());
    repo.commit_all("legacy store");
    let report = migrate::import(&repo.path, &human()).unwrap();
    repo.run(&["revert", "--no-edit", report.receipt_commit.as_deref().unwrap()]);
    let base = git.resolve("HEAD").unwrap();
    let (reference, tip) = &report.refs[0];

    assert!(matches!(migrate::import(&repo.path, &human()), Err(migrate::ImportError::Collision(_))));
    assert_eq!(git.resolve("HEAD").unwrap(), base);
    assert_eq!(git.ref_target(reference).unwrap().as_ref(), Some(tip));
}

#[test]
fn legacy_import_does_not_publish_unrelated_staged_changes() {
    let (repo, git) = project("import-staged");
    let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let legacy_path = format!(".intcad/tickets/{id}.json");
    repo.write(&legacy_path, json!({"uid": id, "id": "T-1", "title": "Bracket"}).to_string().as_bytes());
    repo.commit_all("legacy store");
    repo.write("unrelated.txt", b"do not commit\n");
    repo.run(&["add", "unrelated.txt"]);
    let base = git.resolve("HEAD").unwrap();
    let index = repo.run(&["write-tree"]);

    assert!(migrate::import(&repo.path, &human()).is_err());
    assert_eq!(git.resolve("HEAD").unwrap(), base);
    assert_eq!(repo.run(&["write-tree"]), index);
    assert!(git.ref_target(&format!("refs/heads/task/{id}")).unwrap().is_none());
    assert_eq!(repo.read("unrelated.txt"), b"do not commit\n");
}

#[test]
#[cfg(unix)]
fn integration_refuses_unrepresentable_conflicts_and_cleans_the_scratch_worktree() {
    use std::os::unix::ffi::OsStrExt;
    let (repo, _) = project("integrate-non-utf8");
    let invalid = repo.path.join(std::ffi::OsStr::from_bytes(b"record-\xff.txt"));
    std::fs::write(&invalid, b"base\n").unwrap();
    repo.write("record-\u{fffd}.txt", b"separate record\n");
    repo.commit_all("add both records");
    repo.run(&["switch", "-q", "-c", "remove-record"]);
    std::fs::remove_file(&invalid).unwrap();
    repo.commit_all("remove non-UTF-8 record");
    repo.run(&["switch", "-q", "main"]);
    std::fs::write(&invalid, b"modified\n").unwrap();
    repo.commit_all("edit non-UTF-8 record");
    let worktrees = repo.run(&["worktree", "list", "--porcelain"]);

    let error = integrate::Integration::start(&repo.path, "remove-record", "main").unwrap_err();
    assert!(error.to_string().contains("UTF-8"), "{error}");
    assert_eq!(repo.run(&["worktree", "list", "--porcelain"]), worktrees);
    assert_eq!(repo.read("record-\u{fffd}.txt"), b"separate record\n");
}

#[test]
fn integration_resume_preserves_one_of_two_resolutions() {
    let (repo, git, source, target) = resumable_conflicts("resume-resolutions");
    let mut integration = integrate::Integration::start(&repo.path, "incoming", "main").unwrap();
    integration.resolve("first.txt", integrate::Choice::Incoming).unwrap();
    let scratch = integration.worktree().to_path_buf();
    let id = integration.checkpoint().unwrap();

    let mut resumed = integrate::Integration::resume(&repo.path, &id).unwrap();
    assert_eq!(resumed.worktree(), scratch);
    assert_eq!(std::fs::read(scratch.join("first.txt")).unwrap(), b"incoming\n");
    assert_eq!(resumed.conflicts().unwrap().iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["second.txt"]);
    resumed.resolve("second.txt", integrate::Choice::Current).unwrap();
    let candidate = resumed.finish(&human(), "resolved\n").unwrap();
    assert_eq!(candidate.parents, [target.clone(), source.clone()]);
    assert_eq!(git.blob(&candidate.commit, "first.txt").unwrap().unwrap(), b"incoming\n");
    assert_eq!(git.resolve("refs/heads/main").unwrap(), target);
    assert_eq!(git.resolve("refs/heads/incoming").unwrap(), source);
    drop(resumed);
    assert!(!scratch.exists());
}

#[test]
fn integration_resume_refuses_external_changes() {
    for case in ["source", "target", "index", "files", "manifest", "registration", "common-dir", "merge-head", "merge-mode", "autostash"] {
        let (repo, git, source, target) = resumable_conflicts(case);
        let mut integration = integrate::Integration::start(&repo.path, "incoming", "main").unwrap();
        integration.resolve("first.txt", integrate::Choice::Incoming).unwrap();
        let scratch = integration.worktree().to_path_buf();
        let id = integration.checkpoint().unwrap();
        let mut expected_source = source.clone();
        let mut expected_target = target.clone();
        match case {
            "source" => {
                repo.run(&["update-ref", "refs/heads/incoming", &target, &source]);
                expected_source = target.clone();
            }
            "target" => {
                repo.run(&["update-ref", "refs/heads/main", &source, &target]);
                expected_target = source.clone();
            }
            "index" => {
                let output = std::process::Command::new("git").current_dir(&scratch)
                    .args(["update-index", "--chmod=+x", "first.txt"]).output().unwrap();
                assert!(output.status.success(), "{:?}", output);
            }
            "files" => std::fs::write(scratch.join("first.txt"), b"external\n").unwrap(),
            "manifest" => std::fs::write(scratch.with_file_name(format!("{id}.json")), b"{").unwrap(),
            "registration" => std::fs::write(scratch.join(".git"), format!("gitdir: {}\n", git.git_dir().display())).unwrap(),
            "common-dir" | "merge-head" | "merge-mode" | "autostash" => {
                let pointer = std::fs::read_to_string(scratch.join(".git")).unwrap();
                let admin = scratch.join(pointer.trim().strip_prefix("gitdir: ").unwrap());
                match case {
                    "common-dir" => {
                        let (_other, other_git) = project("foreign-common-dir");
                        std::fs::write(admin.join("commondir"), format!("{}\n", other_git.git_dir().display())).unwrap();
                        assert!(integrate::Integration::resume(&repo.path, &id).is_err(), "{case}");
                        assert!(scratch.join("first.txt").is_file());
                        continue;
                    }
                    "merge-head" => std::fs::write(admin.join("MERGE_HEAD"), format!("{target}\n")).unwrap(),
                    "autostash" => std::fs::write(admin.join("MERGE_AUTOSTASH"), format!("{target}\n")).unwrap(),
                    _ => std::fs::remove_file(admin.join("MERGE_MODE")).unwrap(),
                }
            }
            _ => unreachable!(),
        }
        let before = std::fs::read(scratch.join("first.txt")).unwrap();
        assert!(integrate::Integration::resume(&repo.path, &id).is_err(), "{case}");
        assert_eq!(std::fs::read(scratch.join("first.txt")).unwrap(), before, "{case}");
        assert_eq!(git.resolve("refs/heads/main").unwrap(), expected_target);
        assert_eq!(git.resolve("refs/heads/incoming").unwrap(), expected_source);
    }
}

#[test]
fn reopened_integration_does_not_change_or_cancel_subsequently_stale_state() {
    let (repo, _, source, target) = resumable_conflicts("resume-live-stale");
    let started = integrate::Integration::start(&repo.path, "incoming", "main").unwrap();
    let scratch = started.worktree().to_path_buf();
    let id = started.checkpoint().unwrap();
    let mut active = integrate::Integration::resume(&repo.path, &id).unwrap();
    repo.run(&["update-ref", "refs/heads/incoming", &target, &source]);
    assert!(active.resolve("first.txt", integrate::Choice::Incoming).is_err());
    drop(active);
    repo.run(&["update-ref", "refs/heads/incoming", &source, &target]);
    let mut active = integrate::Integration::resume(&repo.path, &id).unwrap();
    std::fs::write(scratch.join("first.txt"), b"external edit\n").unwrap();
    assert!(active.cancel().is_err());
    drop(active);
    assert_eq!(std::fs::read(scratch.join("first.txt")).unwrap(), b"external edit\n");
}

#[test]
fn integration_checkpoint_preserves_stale_or_externally_edited_work() {
    for case in ["source", "files"] {
        let (repo, _, source, target) = resumable_conflicts(case);
        let mut integration = integrate::Integration::start(&repo.path, "incoming", "main").unwrap();
        integration.resolve("first.txt", integrate::Choice::Incoming).unwrap();
        let scratch = integration.worktree().to_path_buf();
        if case == "source" {
            repo.run(&["update-ref", "refs/heads/incoming", &target, &source]);
        } else {
            std::fs::write(scratch.join("first.txt"), b"external edit\n").unwrap();
        }
        let before = std::fs::read(scratch.join("first.txt")).unwrap();
        assert!(integration.checkpoint().is_err(), "{case}");
        assert_eq!(std::fs::read(scratch.join("first.txt")).unwrap(), before, "{case}");
    }
}

#[test]
fn integration_cancel_refuses_a_replacement_at_the_same_path() {
    let (repo, git, _, target) = resumable_conflicts("resume-replacement");
    let mut integration = integrate::Integration::start(&repo.path, "incoming", "main").unwrap();
    let scratch = integration.worktree().to_path_buf();
    let displaced = scratch.with_extension("displaced");
    repo.run(&["worktree", "move", scratch.to_str().unwrap(), displaced.to_str().unwrap()]);
    git.worktree_add(&scratch, &target).unwrap();

    assert!(integration.cancel().is_err());
    drop(integration);
    assert!(scratch.join("first.txt").is_file());
    assert!(displaced.join("first.txt").is_file());
}

#[test]
fn integration_cancel_does_not_touch_other_worktrees() {
    let (repo, git, source, target) = resumable_conflicts("resume-cancel");
    let first = integrate::Integration::start(&repo.path, "incoming", "main").unwrap();
    let first_path = first.worktree().to_path_buf();
    let first_id = first.checkpoint().unwrap();
    let second = integrate::Integration::start(&repo.path, "incoming", "main").unwrap();
    let second_path = second.worktree().to_path_buf();
    let second_id = second.checkpoint().unwrap();

    integrate::Integration::resume(&repo.path, &first_id).unwrap().cancel().unwrap();
    assert!(!first_path.exists());
    assert!(!first_path.with_file_name(format!("{first_id}.json")).exists());
    let mut remaining = integrate::Integration::resume(&repo.path, &second_id).unwrap();
    assert_eq!(remaining.worktree(), second_path);
    assert_eq!(remaining.conflicts().unwrap().len(), 2);
    remaining.cancel().unwrap();
    assert_eq!(git.resolve("refs/heads/main").unwrap(), target);
    assert_eq!(git.resolve("refs/heads/incoming").unwrap(), source);
}

fn resumable_conflicts(label: &str) -> (Repo, Git, String, String) {
    let (repo, git) = project(label);
    for path in ["first.txt", "second.txt"] { repo.write(path, b"base\n"); }
    repo.commit_all("base files");
    repo.run(&["switch", "-q", "-c", "incoming"]);
    for path in ["first.txt", "second.txt"] { repo.write(path, b"incoming\n"); }
    let source = repo.commit_all("incoming changes");
    repo.run(&["switch", "-q", "main"]);
    for path in ["first.txt", "second.txt"] { repo.write(path, b"current\n"); }
    let target = repo.commit_all("current changes");
    (repo, git, source, target)
}

#[cfg(unix)]
#[test]
fn integration_third_choice_replaces_a_hard_link_without_changing_the_other_name() {
    let (repo, _git, _source, _target) = resumable_conflicts("integration-third-hardlink");
    let mut integration = integrate::Integration::start(&repo.path, "incoming", "main").unwrap();
    let scratch = integration.worktree().to_path_buf();
    let outside = Temp::new("third-outside");
    let conflict = scratch.join("first.txt");
    let original = std::fs::read(&conflict).unwrap();
    let outside_file = outside.join("first.txt");
    std::fs::write(&outside_file, &original).unwrap();
    std::fs::remove_file(&conflict).unwrap();
    std::fs::hard_link(&outside_file, &conflict).unwrap();

    integration.resolve("first.txt", integrate::Choice::Third(b"third\n".to_vec())).unwrap();
    assert_eq!(std::fs::read(&outside_file).unwrap(), original, "the other hard link keeps the original bytes");
    assert_eq!(std::fs::read(&conflict).unwrap(), b"third\n");
}

#[cfg(unix)]
#[test]
fn integration_third_choice_refuses_a_fifo_destination_without_blocking() {
    let (repo, _git, _source, _target) = resumable_conflicts("integration-third-fifo");
    let mut integration = integrate::Integration::start(&repo.path, "incoming", "main").unwrap();
    let scratch = integration.worktree().to_path_buf();
    let conflict = scratch.join("first.txt");
    std::fs::remove_file(&conflict).unwrap();
    assert!(Command::new("mkfifo").arg(&conflict).status().unwrap().success());
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(integration.resolve("first.txt", integrate::Choice::Third(b"third\n".to_vec())));
    });
    let outcome = receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a FIFO third-choice destination must be refused without blocking");
    assert!(outcome.is_err(), "{outcome:?}");
}

#[test]
fn integration_can_choose_the_deleted_side_without_moving_either_branch() {
    let (repo, git) = project("integrate-deleted-side");
    repo.write("record.txt", b"before\n");
    repo.commit_all("add record");
    repo.run(&["switch", "-q", "-c", "remove-record"]);
    repo.run(&["rm", "record.txt"]);
    let source = repo.commit_all("remove record");
    repo.run(&["switch", "-q", "main"]);
    repo.write("record.txt", b"modified\n");
    let target = repo.commit_all("edit record");
    let mut integration = integrate::Integration::start(&repo.path, "remove-record", "main").unwrap();

    assert_eq!(integration.conflicts().unwrap()[0].path, "record.txt");
    assert!(integration.resolve("record.txt", integrate::Choice::Incoming).unwrap().is_empty());
    let candidate = integration.finish(&human(), "accept removal\n").unwrap();
    assert_eq!(candidate.parents, [target.clone(), source.clone()]);
    assert_eq!(git.blob(&candidate.commit, "record.txt").unwrap(), None);
    assert_eq!(git.resolve("refs/heads/main").unwrap(), target);
    assert_eq!(git.resolve("refs/heads/remove-record").unwrap(), source);
    assert_eq!(repo.read("record.txt"), b"modified\n");
}

#[test]
fn integration_merges_two_histories_with_an_explicit_path_choice() {
    let (repo, git) = project("integrate");
    let base = git.resolve("HEAD").unwrap();
    repo.run(&["switch", "-q", "-c", "work/alice"]);
    repo.write("record.json", b"{\"hole\": 10, \"rib\": false}\n");
    repo.run(&["add", "record.json"]);
    repo.run(&["commit", "-q", "-m", "alice"]);
    let alice = git.resolve("HEAD").unwrap();
    repo.run(&["switch", "-q", "main"]);
    repo.write("record.json", b"{\"hole\": 10, \"rib\": true}\n");
    repo.run(&["add", "record.json"]);
    repo.run(&["commit", "-q", "-m", "bob"]);
    let bob = git.resolve("HEAD").unwrap();
    repo.run(&["switch", "-q", "-c", "work/bob", &base]);
    repo.write("record.json", b"{\"hole\": 12, \"rib\": false}\n");
    repo.run(&["add", "record.json"]);
    repo.run(&["commit", "-q", "-m", "bob edits hole"]);
    let bob_edit = git.resolve("HEAD").unwrap();
    repo.run(&["switch", "-q", "main"]);
    let mut integration =
        integrate::Integration::start(&repo.path, "work/bob", "refs/heads/main").unwrap();
    assert_eq!(integration.source_tip(), bob_edit);
    assert_eq!(integration.target_tip(), bob);
    let conflicts = integration.conflicts().unwrap();
    assert_eq!(conflicts.len(), 1);
    let third = b"{\"hole\": 12, \"rib\": true, \"third\": true}\n";
    let remaining = integration
        .resolve("record.json", integrate::Choice::Third(third.to_vec()))
        .unwrap();
    assert!(remaining.is_empty());
    let candidate = integration.finish(&human(), "integrate bob\n").unwrap();
    assert_eq!(candidate.parents, vec![bob.clone(), bob_edit]);
    assert_eq!(
        candidate.base,
        git.text(&["merge-base", "refs/heads/main", &alice])
            .unwrap()
    );
    assert_eq!(
        git.blob(&candidate.commit, "record.json").unwrap().unwrap(),
        third
    );
    assert_eq!(
        git.ref_target("refs/heads/main").unwrap().unwrap(),
        bob,
        "integration does not deliver"
    );
    let _ = alice;
}

#[test]
fn delivery_refuses_a_tree_that_was_not_frozen_for_review() {
    let (repo, git) = project("delivery-never-reviewed");
    let target = git.resolve("HEAD").unwrap();
    let tree = git.tree_from(Some(&target), &[("README.md".into(), Some(b"unreviewed\n".to_vec()))]).unwrap();
    let confirm = Confirm {
        review: "no-frozen-review".into(),
        item: "aa9994ea-90ae-44e2-ba69-2189ecab382d".into(),
        source: target.clone(),
        target_ref: "refs/heads/main".into(),
        target: target.clone(),
        candidate: tree,
    };

    assert!(deliver::deliver(&repo.path, &confirm, &human(), "approved").is_err());
    assert_eq!(git.resolve("HEAD").unwrap(), target);
    assert_eq!(repo.read("README.md"), b"# Synthetic project\n");
}

#[test]
fn delivery_history_does_not_treat_an_unsupported_claim_as_a_receipt() {
    let (repo, git) = project("delivery-reported-only");
    let item = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    let path = Item::event_path(item, "external");
    repo.write(&path, format!(r#"{{"v":1,"type":"delivery","actor":"unknown","item":"{item}"}}"#).as_bytes());
    let commit = repo.commit_all("external claim");

    assert!(deliver::history(&repo.path, item, "refs/heads/main", &commit).unwrap().receipts.is_empty());
    assert!(git.blob(&commit, &path).unwrap().is_some(), "the claim is preserved as data");
}

#[test]
fn delivery_adds_a_receipt_that_can_be_removed_to_prove_the_candidate() {
    let (repo, git) = project("deliver");
    let base_notes = "hole: 10\nwall: 4\nheight: 20\nwidth: 30\nfinish: raw\n";
    repo.write("notes.txt", base_notes.as_bytes());
    repo.commit_all("project notes");
    let task = open_store(&git).create_as(&human(), item_draft("ticket", "Deliver the bracket")).unwrap();
    repo.run(&["switch", "-q", "-c", "work/alice", &task.commit]);
    repo.write("record.json", b"{\"hole\": 12}\n");
    let delivered_notes = base_notes.replace("hole: 10", "hole: 12");
    repo.write("notes.txt", delivered_notes.as_bytes());
    let other = Item::new(format::new_id(), "ticket", "Another item".into());
    repo.write(&Item::path(&other.id), &format::item_bytes(&other).unwrap());
    repo.run(&["add", "record.json", "notes.txt"]);
    repo.run(&["add", &Item::path(&other.id)]);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("notes.txt", repo.path.join("notes-link")).unwrap();
        repo.run(&["add", "notes-link"]);
    }
    repo.run(&["commit", "-q", "-m", "alice"]);
    let alice = git.resolve("HEAD").unwrap();
    repo.run(&["switch", "-q", "main"]);
    let target = git.resolve("HEAD").unwrap();
    let item = task.item.id.as_str();
    let candidate = integrate::Integration::start(&repo.path, "work/alice", "main").unwrap()
        .finish_review(Some(item), &human(), "review alice\n").unwrap();
    let tree = candidate.tree.clone();
    let confirm = Confirm {
        review: candidate.review.clone(),
        item: item.into(),
        source: alice.clone(),
        target_ref: "refs/heads/main".into(),
        target: target.clone(),
        candidate: tree.clone(),
    };
    let mut different_item = confirm.clone();
    different_item.item = other.id;
    assert!(deliver::deliver(&repo.path, &different_item, &human(), "approved").is_err());
    assert!(deliver::deliver(&repo.path, &confirm, &human(), "rejected").is_err());
    assert_eq!(git.resolve("HEAD").unwrap(), target);
    let mut substituted = confirm.clone();
    substituted.candidate = git.commit_tree(&target).unwrap();
    assert!(deliver::deliver(&repo.path, &substituted, &human(), "approved").is_err());
    assert_eq!(git.resolve("HEAD").unwrap(), target);

    let source_ref = "refs/heads/work/alice";
    repo.run(&["update-ref", source_ref, &target, &alice]);
    assert!(matches!(
        deliver::deliver(&repo.path, &confirm, &human(), "approved"),
        Err(deliver::DeliveryError::Stale { .. })
    ));
    assert_eq!(git.resolve("HEAD").unwrap(), target);
    repo.run(&["update-ref", source_ref, &alice, &target]);
    let delivery = deliver::deliver(&repo.path, &confirm, &human(), "approved").unwrap();
    assert_eq!(git.parents(&delivery.commit).unwrap(), [target.clone(), alice.clone()]);
    assert_eq!(git.resolve("HEAD").unwrap(), delivery.commit);
    assert_eq!(
        git.resolve("HEAD").unwrap(),
        delivery.commit,
        "the checked-out target moved"
    );
    assert_eq!(
        git.text(&["status", "--porcelain"]).unwrap(),
        "",
        "the target work tree is synchronized"
    );
    assert!(git.blob(&delivery.commit, &delivery.receipt).unwrap().is_some());
    let reconstructed = git
        .tree_from(Some(&delivery.tree), &[(delivery.receipt.clone(), None)])
        .unwrap();
    assert_eq!(reconstructed, tree);
    // A stale confirmation is refused.
    let stale = Confirm {
        review: candidate.review,
        item: item.into(),
        source: alice,
        target_ref: "refs/heads/main".into(),
        target: target.clone(),
        candidate: tree.clone(),
    };
    let error = deliver::deliver(&repo.path, &stale, &human(), "approved").unwrap_err();
    assert!(
        matches!(error, deliver::DeliveryError::Stale { .. }),
        "{error}"
    );
    let history = deliver::history(&repo.path, item, "refs/heads/main", &delivery.commit).unwrap();
    assert_eq!(history.receipts.len(), 1);
    assert!(history.receipts[0].present);
    assert_eq!(history.receipts[0].event.extra["actor_provenance"], "reported_unverified");
    let claimed = format!("Work-Items-Reverts: {}", delivery.commit);
    repo.run(&["commit", "--allow-empty", "-qm", &claimed]);
    let claimed_tip = git.resolve("HEAD").unwrap();
    let recorded = deliver::history(&repo.path, item, "refs/heads/main", &claimed_tip).unwrap();
    assert!(!recorded.receipts[0].undone, "a message alone cannot undo CAD content");

    repo.write("notes.txt", delivered_notes.replace("finish: raw", "finish: painted").as_bytes());
    repo.commit_all("specify finish");
    repo.run(&["revert", "--no-edit", "-m", "1", &delivery.commit]);
    assert_eq!(repo.read("notes.txt"), base_notes.replace("finish: raw", "finish: painted").into_bytes());
    let reverted = git.resolve("HEAD").unwrap();
    assert_eq!(
        git.blob(&reverted, &delivery.receipt).unwrap(),
        None,
        "undo removes the receipt"
    );
    assert_eq!(git.resolve("HEAD").unwrap(), reverted);
    let retained = deliver::history(&repo.path, item, "refs/heads/main", &reverted).unwrap();
    assert_eq!(retained.receipts.len(), 1, "reverting does not erase delivery history");
    assert_eq!(retained.receipts[0].commit, delivery.commit, "history identifies the introducing commit");
    assert!(!retained.receipts[0].present);
    assert!(retained.receipts[0].undone);
    let wrong_tree = git.tree_from(Some(&reverted), &[("notes.txt".into(), Some(b"unrelated replacement\n".to_vec()))]).unwrap();
    let fake_undo = git.commit_object(&wrong_tree, &git.parents(&reverted).unwrap(), &claimed).unwrap();
    let forged = deliver::history(&repo.path, item, "refs/heads/main", &fake_undo).unwrap();
    assert!(!forged.receipts[0].undone, "the right paths with the wrong content do not prove an undo");
    assert!(deliver::history(&repo.path, item, "refs/heads/another", &reverted).unwrap().receipts.is_empty());
    let restored = deliver::restore(
        &repo.path, &human(), "main", &delivery.commit, &[Item::path(item), delivery.receipt.clone()],
        "restore only the work record and receipt",
    ).unwrap();
    let receipt_only = deliver::history(&repo.path, item, "refs/heads/main", &restored.commit).unwrap();
    assert!(receipt_only.receipts[0].present && receipt_only.receipts[0].undone);
    let error = integrate::Integration::start(&repo.path, "work/alice", "main").unwrap()
        .finish_review(Some(item), &human(), "review an already reachable source\n").unwrap_err();
    assert_eq!(work_items::Situation::from(&error).code(), "delivery_undone", "{error}");
    assert!(error.to_string().contains("delivery was undone"), "{error}");
    assert_eq!(git.resolve("HEAD").unwrap(), restored.commit, "the refused review wrote nothing");
}

#[test]
fn initialization_creates_a_repository_and_baseline_only_after_the_plan() {
    let temp = Temp::new("init");
    let made = project::create(&temp, "Bracket", "Bracket").unwrap();
    let root = made.project.root().to_path_buf();
    let plan = WorkItems::plan_init(&root).unwrap();
    assert!(plan.create_repository);
    assert!(plan.create_baseline);
    assert!(plan.pending.is_empty());
    assert!(!root.join(".git").exists(), "the plan writes nothing");
    // The repository is made and the person's Git identity is configured before the baseline.
    let git_init = std::process::Command::new("git")
        .current_dir(&root)
        .args(["init", "-q", "-b", "main"])
        .output()
        .unwrap();
    assert!(git_init.status.success());
    for (key, value) in [
        ("user.name", "IntCAD Test"),
        ("user.email", "test@example.invalid"),
        // Before `apply_init` commits, so no detached automatic maintenance races the removal.
        ("gc.auto", "0"),
        ("maintenance.auto", "false"),
    ] {
        assert!(
            std::process::Command::new("git")
                .current_dir(&root)
                .args(["config", key, value])
                .status()
                .unwrap()
                .success()
        );
    }
    let store = WorkItems::apply_init(&WorkItems::plan_init(&root).unwrap()).unwrap();
    let git = store.git();
    assert!(git.has_head().unwrap());
    assert_eq!(git.text(&["status", "--porcelain"]).unwrap(), "");
    let created = store.create_as(&human(), item_draft("goal", "First round")).unwrap();
    assert!(git.ref_target(&created.branch).unwrap().is_some());
}

#[test]
fn initialization_commits_the_pending_project_files_on_existing_history() {
    let repo = Repo::new("init-project-files");
    repo.write("Bracket.sc", b"synthetic design\n");
    project::attach(&repo.path.join("Bracket.sc")).unwrap();
    let prior = repo.run(&["rev-parse", "HEAD"]);
    let plan = WorkItems::plan_init(&repo.path).unwrap();
    assert!(!plan.create_repository);
    assert!(plan.create_baseline, "the project files need a commit on top of HEAD");
    let preview: BTreeSet<String> = plan.baseline_files.keys().cloned().collect();
    assert!(preview.contains(".intcad/project.toml"));
    assert!(preview.contains(".intcad/ci.toml"));
    assert!(preview.contains("Bracket.sc"));
    assert!(preview.contains("requirements.md"));
    assert!(!preview.contains("README.md"), "already tracked and unchanged");

    let store = WorkItems::apply_init(&plan).unwrap();
    let git = store.git();
    let head = git.resolve("HEAD").unwrap();
    assert_eq!(git.parents(&head).unwrap(), std::slice::from_ref(&prior));
    let changed = git.text(&["diff-tree", "-r", "--name-only", &prior, &head]).unwrap();
    let changed: BTreeSet<String> = changed.lines().map(str::to_string).collect();
    assert_eq!(changed, preview, "the project-files commit changes exactly the previewed paths");
    for (path, file) in &plan.baseline_files {
        let (mode, object) = committed_entry(&repo, &head, path);
        assert_eq!(mode, file.mode, "{path}: the previewed mode is committed");
        assert_eq!(
            object,
            file_object(&repo, path),
            "{path}: the committed blob holds the previewed bytes"
        );
        assert_eq!(file.old_sha256, None, "{path}: a new file has no old digest");
    }
    assert!(git.blob(&head, "README.md").unwrap().is_some(), "earlier history is kept");
    assert!(git.blocking_status().unwrap().is_empty());
    store.create_as(&human(), item_draft("ticket", "Record after attach")).unwrap();
}

#[test]
fn initialization_refuses_unrelated_changes_on_existing_history() {
    let repo = Repo::new("init-project-files-dirty");
    repo.write("Bracket.sc", b"synthetic design\n");
    project::attach(&repo.path.join("Bracket.sc")).unwrap();
    repo.write("private-notes.txt", b"do not commit\n");
    let prior = repo.run(&["rev-parse", "HEAD"]);
    let plan = WorkItems::plan_init(&repo.path).unwrap();
    assert!(plan.create_baseline);
    assert!(plan.pending.iter().any(|entry| entry.contains("private-notes.txt")), "{:?}", plan.pending);

    let error = WorkItems::apply_init(&plan).unwrap_err();
    assert!(error.to_string().contains("private-notes.txt"), "{error}");
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), prior);
    assert_eq!(repo.read("private-notes.txt"), b"do not commit\n");
}

#[test]
fn initialization_commits_a_modified_project_file_on_existing_history() {
    let repo = Repo::new("init-project-files-modified");
    repo.write("Bracket.sc", b"synthetic design\n");
    project::attach(&repo.path.join("Bracket.sc")).unwrap();
    WorkItems::apply_init(&WorkItems::plan_init(&repo.path).unwrap()).unwrap();
    let prior = repo.run(&["rev-parse", "HEAD"]);
    let prior_git = Git::open(&repo.path).unwrap();
    let old_ci = prior_git.blob(&prior, ".intcad/ci.toml").unwrap().unwrap();
    let old_design = prior_git.blob(&prior, "Bracket.sc").unwrap().unwrap();
    let mut ci = std::fs::read_to_string(repo.path.join(".intcad/ci.toml")).unwrap();
    ci.push_str("# changed after the first baseline\n");
    std::fs::write(repo.path.join(".intcad/ci.toml"), ci).unwrap();
    repo.write("Bracket.sc", b"modified design bytes\n");
    let plan = WorkItems::plan_init(&repo.path).unwrap();
    assert!(plan.create_baseline);
    assert_eq!(
        plan.baseline_files.keys().cloned().collect::<Vec<_>>(),
        vec![".intcad/ci.toml", "Bracket.sc"]
    );
    assert_eq!(
        plan.baseline_files[".intcad/ci.toml"].old_sha256.as_deref(),
        Some(hex_digest(&old_ci).as_str()),
        "the preview shows the digest HEAD held"
    );
    assert_eq!(
        plan.baseline_files["Bracket.sc"].old_sha256.as_deref(),
        Some(hex_digest(&old_design).as_str())
    );
    let store = WorkItems::apply_init(&plan).unwrap();
    let git = store.git();
    let head = git.resolve("HEAD").unwrap();
    let changed = git.text(&["diff-tree", "-r", "--name-only", &prior, &head]).unwrap();
    assert_eq!(changed, ".intcad/ci.toml\nBracket.sc");
    for (path, file) in &plan.baseline_files {
        let (mode, object) = committed_entry(&repo, &head, path);
        assert_eq!(mode, file.mode, "{path}");
        assert_eq!(object, file_object(&repo, path), "{path}");
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn archived(directory: &Path, label: &str, bytes: &[u8]) -> PathBuf {
    directory.join(label).join(hex_digest(bytes))
}

fn committed_entry(repo: &Repo, revision: &str, path: &str) -> (String, String) {
    let text = repo.run(&["ls-tree", "-z", revision, "--", path]);
    let (metadata, _) = text.split_once('\t').expect("an ls-tree entry");
    let mut fields = metadata.split_whitespace();
    let mode = fields.next().expect("a mode").to_string();
    let _kind = fields.next().expect("an object kind");
    let object = fields.next().expect("an object id").to_string();
    (mode, object)
}

fn file_object(repo: &Repo, path: &str) -> String {
    repo.run(&["hash-object", "--", path])
}

#[test]
fn project_creation_and_attachment_refuse_an_existing_intcad_project_root_without_git() {
    let parent = Temp::new("intcad-nested");
    let outer = project::create(&parent, "Outer", "Outer").unwrap();
    let outer_root = outer.project.root().to_path_buf();
    let error = project::create(&outer_root, "Inner", "Inner").unwrap_err();
    assert!(error.to_string().contains("IntCAD project"), "{error}");
    assert!(!outer_root.join("Inner").exists());

    let designs = outer_root.join("designs");
    std::fs::create_dir_all(&designs).unwrap();
    let design = designs.join("Nested.sc");
    std::fs::write(&design, b"design\n").unwrap();
    let error = project::attach(&design).unwrap_err();
    assert!(error.to_string().contains("already inside a project"), "{error}");
    assert!(!designs.join(".intcad").exists());
    assert_eq!(std::fs::read(&design).unwrap(), b"design\n");
}

#[test]
fn create_saved_removes_the_project_when_the_save_fails() {
    let parent = Temp::new("create-saved");
    let error = project::create_saved(&parent, "Broken", "Broken", |_| Err("the design disk is full".into()))
        .unwrap_err();
    assert!(error.to_string().contains("the design disk is full"), "{error}");
    assert!(!parent.join("Broken").exists(), "a failed save must leave no partial project");
}

#[cfg(unix)]
fn running_as_root() -> bool {
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .is_some_and(|output| String::from_utf8_lossy(&output.stdout).trim() == "0")
}

#[cfg(unix)]
#[test]
fn create_saved_reports_a_cleanup_failure_instead_of_hiding_it() {
    use std::os::unix::fs::PermissionsExt;
    if running_as_root() {
        return;
    }
    let parent = Temp::new("create-saved-cleanup");
    let error = project::create_saved(&parent, "Stuck", "Stuck", |design| {
        let root = design.parent().expect("the design is inside the project");
        std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o555)).unwrap();
        Err("the save was refused".into())
    })
    .unwrap_err();
    let text = error.to_string();
    assert!(text.contains("the save was refused"), "{text}");
    assert!(text.contains("could not be removed"), "the cleanup failure is reported: {text}");
    let root = parent.join("Stuck");
    assert!(root.exists());
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn initialization_refuses_a_symlinked_or_fifo_baseline_file() {
    let repo = unborn_project("init-baseline-symlink");
    let outside = Temp::new("baseline-outside");
    let outside_file = outside.join("requirements.md");
    std::fs::write(&outside_file, b"outside requirements\n").unwrap();
    std::fs::remove_file(repo.path.join("requirements.md")).unwrap();
    std::os::unix::fs::symlink(&outside_file, repo.path.join("requirements.md")).unwrap();
    let error = WorkItems::plan_init(&repo.path).unwrap_err();
    assert!(error.to_string().contains("link") || error.to_string().contains("regular"), "{error}");
    assert_eq!(std::fs::read(&outside_file).unwrap(), b"outside requirements\n");

    let repo = unborn_project("init-baseline-fifo");
    std::fs::remove_file(repo.path.join("requirements.md")).unwrap();
    assert!(Command::new("mkfifo").arg(repo.path.join("requirements.md")).status().unwrap().success());
    let (send, receive) = std::sync::mpsc::channel();
    let path = repo.path.to_path_buf();
    std::thread::spawn(move || {
        let _ = send.send(WorkItems::plan_init(&path));
    });
    let outcome = receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a FIFO baseline file must be refused without blocking");
    assert!(outcome.is_err(), "{outcome:?}");
}

#[test]
fn initialization_does_not_commit_an_unselected_neighbour_file() {
    let repo = unborn_project("init-neighbour");
    repo.write("unrelated.txt", b"private notes\n");
    let plan = WorkItems::plan_init(&repo.path).unwrap();

    let store = WorkItems::apply_init(&plan).unwrap();

    assert!(store.git().blob("HEAD", "Bracket.sc").unwrap().is_some());
    assert_eq!(store.git().blob("HEAD", "unrelated.txt").unwrap(), None);
    assert_eq!(repo.read("unrelated.txt"), b"private notes\n");
}

#[test]
fn initialization_refuses_to_collect_files_from_nested_roots() {
    let repo = unborn_project("init-nested-selection");
    let subrepo = repo.path.join("nested-repo");
    std::fs::create_dir(&subrepo).unwrap();
    repo.run(&["init", "-q", "nested-repo"]);
    repo.write("nested-repo/model.sc", b"other repository\n");
    assert!(WorkItems::plan_init_with_paths(&repo.path, &["nested-repo/model.sc".into()]).is_err());

    // The preflight refuses creating a project inside another repository, so the nested
    // project marker is placed directly here: this test is about the selection refusing to
    // cross it.
    std::fs::create_dir_all(repo.path.join("Other/.intcad")).unwrap();
    repo.write("Other/.intcad/project.toml", b"schema_version = 1\n");
    repo.write("Other/Other.sc", b"synthetic design\n");
    assert!(WorkItems::plan_init_with_paths(&repo.path, &["Other/Other.sc".into()]).is_err());

    repo.run(&["init", "-q", "--bare", "nested.git"]);
    assert!(WorkItems::plan_init_with_paths(&repo.path, &["nested.git/config".into()]).is_err());
}

#[test]
fn initialization_preview_binds_the_unborn_target_branch() {
    let repo = unborn_project("init-unborn-target");
    let preview = WorkItems::plan_init(&repo.path).unwrap();
    repo.run(&["symbolic-ref", "HEAD", "refs/heads/another"]);

    assert!(WorkItems::apply_init(&preview).is_err());
    assert!(repo.run(&["ls-files"]).is_empty());
    assert!(!Git::open(&repo.path).unwrap().has_head().unwrap());
}

#[test]
#[cfg(unix)]
fn initialization_binds_and_preserves_the_reviewed_executable_mode() {
    use std::os::unix::fs::PermissionsExt;

    let repo = unborn_project("init-mode");
    repo.write("tool", b"selected file\n");
    let extra = ["tool".into()];
    let preview = WorkItems::plan_init_with_paths(&repo.path, &extra).unwrap();
    std::fs::set_permissions(repo.path.join("tool"), std::fs::Permissions::from_mode(0o755)).unwrap();

    assert!(WorkItems::apply_init(&preview).is_err());
    WorkItems::apply_init(&WorkItems::plan_init_with_paths(&repo.path, &extra).unwrap()).unwrap();
    assert!(repo.run(&["ls-tree", "HEAD", "--", "tool"]).starts_with("100755 blob "));
}

#[test]
fn initialization_requires_a_fresh_preview_when_a_selected_file_changes() {
    let repo = unborn_project("init-stale");
    let plan = WorkItems::plan_init(&repo.path).unwrap();
    repo.write("requirements.md", b"changed after preview\n");

    let result = WorkItems::apply_init(&plan);

    assert!(result.is_err());
    assert!(!Git::open(&repo.path).unwrap().has_head().unwrap());
    assert_eq!(repo.run(&["ls-files"]), "");
}

fn unborn_project(label: &str) -> Repo {
    let repo = Repo::new(label);
    repo.run(&["update-ref", "-d", "refs/heads/main"]);
    repo.run(&["read-tree", "--empty"]);
    repo.write("Bracket.sc", b"synthetic design\n");
    project::attach(&repo.path.join("Bracket.sc")).unwrap();
    repo
}

#[test]
fn a_project_inside_another_repository_is_refused_as_ambiguous() {
    let repo = Repo::new("nested");
    // Creation inside this repository is refused now; an older checkout can still present the
    // shape, so build the project outside and move it in before planning.
    let owner = Temp::new("nested-build");
    let building = owner.join("build");
    std::fs::create_dir(&building).unwrap();
    let made = project::create(&building, "Bracket", "Bracket").unwrap();
    let inner = repo.path.join("designs");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::rename(made.project.root(), inner.join("inner")).unwrap();
    let made_root = inner.join("inner");
    let error = WorkItems::plan_init(&made_root).unwrap_err();
    assert!(
        error.to_string().contains("inside another Git repository"),
        "{error}"
    );
}

#[test]
fn a_check_records_its_inputs_and_stales_only_when_an_input_changes() {
    let (repo, git) = project("check");
    let store = open_store(&git);
    let created = store
        .create_as(&human(), item_draft("ticket", "Check the bracket"))
        .unwrap();
    let id = created.item.id.clone();
    let inputs = work_items::Inputs {
        paths: vec![work_items::check::Pin {
            path: "bracket.sc".into(),
            blob: "b1".into(),
        }],
        requirements: vec![],
        selection: serde_json::Value::Null,
        method: "measure".into(),
        version: "1".into(),
        units: "mm".into(),
    };
    let check = work_items::Check {
        inputs: inputs.clone(),
        measured: Some(12.0),
        extents_mm: None,
        uncovered: vec!["stress is not measured".into()],
        result: work_items::CheckResult::Pass,
    };
    let action = format::new_id();
    let commit =
        work_items::check::record_report(&repo.path, &id, &Actor::human("operator").unwrap(), &check, Some(&action)).unwrap();
    assert!(commit.recorded);
    let again =
        work_items::check::record_report(&repo.path, &id, &Actor::human("operator").unwrap(), &check, Some(&action)).unwrap();
    assert!(!again.recorded);
    let events = store.events(&id).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, "check_report");
    assert_eq!(events[0].extra["check"]["result"], json!("pass"));
    // A comment does not change the check's inputs.
    store.comment(&id, &human(), "Reviewed", None).unwrap();
    assert!(work_items::check::applies(&inputs, &inputs));
    let changed = work_items::Inputs {
        paths: vec![work_items::check::Pin {
            path: "bracket.sc".into(),
            blob: "b2".into(),
        }],
        ..inputs
    };
    assert!(!work_items::check::applies(&check.inputs, &changed));
}

#[test]
fn named_branches_round_trip_over_a_standard_remote_without_forcing() {
    let (repo, git) = project("transport");
    let store = open_store(&git);
    let created = store.create_as(&human(), item_draft("ticket", "Portable")).unwrap();
    let id = created.item.id.clone();
    let transport = Temp::new("transport");
    let remote = transport.join("remote");
    let bare = std::process::Command::new("git")
        .args([
            "init",
            "--bare",
            "-q",
            "-b",
            "main",
            remote.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(bare.status.success());
    let spec = work_items::Publish {
        remote: remote.display().to_string(),
        refspecs: vec![
            format!("refs/heads/task/{id}:refs/heads/task/{id}"),
            "refs/heads/main:refs/heads/main".into(),
        ],
        dry_run: false,
    };
    let report = work_items::transport::publish(&repo.path, &human(), &spec).unwrap();
    assert!(report.rejected.is_empty(), "{:?}", report.rejected);
    let clone = transport.join("clone");
    let cloned = std::process::Command::new("git")
        .args([
            "clone",
            "-q",
            remote.to_str().unwrap(),
            clone.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(cloned.status.success());
    // The clone commits later; keep detached automatic maintenance out of its `.git` too.
    for (key, value) in [("gc.auto", "0"), ("maintenance.auto", "false")] {
        assert!(
            std::process::Command::new("git")
                .current_dir(&clone)
                .args(["config", key, value])
                .status()
                .unwrap()
                .success()
        );
    }
    let fetched = std::process::Command::new("git")
        .current_dir(&clone)
        .args(["fetch", "-q", "origin"])
        .output()
        .unwrap();
    assert!(fetched.status.success());
    let tip = std::process::Command::new("git")
        .current_dir(&clone)
        .args(["rev-parse", &format!("refs/remotes/origin/task/{id}")])
        .output()
        .unwrap();
    assert!(tip.status.success());
    let tip = String::from_utf8_lossy(&tip.stdout).trim().to_string();
    assert_eq!(tip, created.commit);
    // Another publisher moves the remote's main first; the local main is then rejected, not forced.
    for args in [
        ["config", "user.name", "Other"],
        ["config", "user.email", "other@example.invalid"],
    ] {
        assert!(
            std::process::Command::new("git")
                .current_dir(&clone)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    let other = std::process::Command::new("git")
        .current_dir(&clone)
        .args(["commit", "--allow-empty", "-q", "-m", "other publisher"])
        .output()
        .unwrap();
    assert!(other.status.success());
    let pushed = std::process::Command::new("git")
        .current_dir(&clone)
        .args(["push", "-q", "origin", "main"])
        .output()
        .unwrap();
    assert!(
        pushed.status.success(),
        "{}",
        String::from_utf8_lossy(&pushed.stderr)
    );
    let local = git.resolve("HEAD").unwrap();
    let raced = work_items::Publish {
        remote: remote.display().to_string(),
        refspecs: vec!["refs/heads/main:refs/heads/main".into()],
        dry_run: false,
    };
    let raced = work_items::transport::publish(&repo.path, &human(), &raced).unwrap();
    assert!(
        !raced.rejected.is_empty(),
        "a non-fast-forward push is rejected"
    );
    assert!(raced.local_commits_remain);
    assert_eq!(
        git.resolve("HEAD").unwrap(),
        local,
        "a rejection does not rewrite local commits"
    );
}

#[test]
fn an_action_stages_a_deletion_and_keeps_exact_paths() {
    let (repo, git) = project("delete");
    repo.write("scratch/note.txt", b"delete me\n");
    repo.commit_all("add note");
    let mut writer = action::Writer::begin(&git).unwrap();
    let result = writer.commit("remove note", &[
        ("scratch/note.txt".into(), None),
        ("scratch/kept.txt".into(), Some(b"kept\n".to_vec())),
    ]).unwrap();
    assert!(result.recorded);
    assert!(!repo.path.join("scratch/note.txt").exists());
    assert_eq!(repo.read("scratch/kept.txt"), b"kept\n");
    let changed = git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", &result.commit]).unwrap();
    assert_eq!(changed.lines().collect::<Vec<_>>(), vec!["scratch/kept.txt", "scratch/note.txt"]);
    assert_eq!(git.blob(&result.commit, "scratch/note.txt").unwrap(), None);
    assert_eq!(git.text(&["status", "--porcelain"]).unwrap(), "");
}

#[test]
fn conflicting_revert_reports_paths_and_cleans_its_scratch_worktree() {
    let (repo, git) = project("revert-conflict");
    repo.write("README.md", b"delivery\n");
    let delivered = repo.commit_all("deliver");
    repo.write("README.md", b"later edit\n");
    let tip = repo.commit_all("overlapping edit");
    let before = repo.run(&["worktree", "list", "--porcelain"]);

    let error = deliver::revert(&repo.path, &human(), "main", &delivered, None).unwrap_err();

    assert!(matches!(error, deliver::DeliveryError::Unresolved(paths) if paths == ["README.md"]));
    assert_eq!(git.resolve("HEAD").unwrap(), tip);
    assert_eq!(repo.read("README.md"), b"later edit\n");
    assert_eq!(repo.run(&["worktree", "list", "--porcelain"]), before);
}

#[test]
fn selected_path_restore_rejects_an_unknown_revision_without_changing_the_target() {
    let (repo, git) = project("restore-unknown");
    let tip = git.resolve("HEAD").unwrap();
    let before = repo.read("README.md");

    let result = deliver::restore(
        &repo.path,
        &human(),
        "main",
        "no-such-revision",
        &["README.md".into()],
        "restore a file",
    );

    assert!(result.is_err(), "an unresolved revision is not an absent file");
    assert_eq!(git.resolve("HEAD").unwrap(), tip);
    assert_eq!(repo.read("README.md"), before);
    assert_eq!(repo.run(&["status", "--porcelain"]), "");
}

#[test]
fn selected_path_restore_defers_to_the_worktree_that_owns_the_target() {
    let (repo, git) = project("restore-owned");
    let first = git.resolve("HEAD").unwrap();
    repo.write("README.md", b"updated\n");
    let target_tip = repo.commit_all("update readme");
    let checkout = repo.path.join(".git/other-checkout");
    repo.run(&["worktree", "add", "-qb", "review", checkout.to_str().unwrap()]);

    let result = deliver::restore(&repo.path, &human(), "review", &first, &["README.md".into()], "restore file");

    let error = result.unwrap_err().to_string();
    assert!(error.contains(&format!("`review` is open in {}", checkout.display())), "{error}");
    assert!(error.contains("deliver from the window that has it open"), "{error}");
    assert_eq!(git.resolve("refs/heads/review").unwrap(), target_tip);
    assert_eq!(std::fs::read(checkout.join("README.md")).unwrap(), b"updated\n");
}

#[test]
fn selected_path_restore_recognizes_the_checkout_even_when_a_tag_shares_its_name() {
    let (repo, git) = project("restore-tag");
    let first = git.resolve("HEAD").unwrap();
    repo.run(&["tag", "main", &first]);
    repo.write("README.md", b"updated\n");
    repo.commit_all("update readme");

    let restored = deliver::restore(
        &repo.path, &human(), "refs/heads/main", &first, &["README.md".into()], "restore file",
    ).unwrap();
    assert!(restored.recorded);
    assert_eq!(git.resolve("HEAD").unwrap(), restored.commit);
    assert_eq!(repo.read("README.md"), b"# Synthetic project\n");
    assert_eq!(git.resolve("refs/tags/main").unwrap(), first);
}

#[test]
fn selected_path_restore_preserves_the_source_file_mode() {
    let (repo, git) = project("restore-mode");
    repo.write("tool", b"content\n");
    let ordinary = repo.commit_all("add tool");
    repo.run(&["update-index", "--chmod=+x", "--", "tool"]);
    repo.run(&["commit", "-qm", "mark tool executable"]);
    let executable = git.resolve("HEAD").unwrap();
    repo.run(&["reset", "--hard", &ordinary]);

    let restored = deliver::restore(
        &repo.path,
        &human(),
        "main",
        &executable,
        &["tool".into()],
        "restore tool",
    )
    .unwrap();

    assert!(restored.recorded);
    let entry = repo.run(&["ls-tree", &restored.commit, "--", "tool"]);
    assert!(entry.starts_with("100755 blob "), "{entry}");
    assert_eq!(repo.read("tool"), b"content\n");
}

#[test]
fn selected_paths_restore_without_rolling_back_other_records() {
    let (repo, git) = project("restore");
    repo.write("record.json", b"{\"hole\": 10}\n");
    repo.write("other.json", b"{\"unchanged\": true}\n");
    let first = repo.commit_all("base record");
    repo.write("record.json", b"{\"hole\": 12}\n");
    repo.write("other.json", b"{\"unchanged\": false}\n");
    let second = repo.commit_all("move hole");
    repo.write("other.json", b"{\"unchanged\": false, \"later\": 1}\n");
    repo.commit_all("later record");
    let restored = deliver::restore(&repo.path, &human(), "refs/heads/main", &first, &["record.json".into()], "Work Items: restore the hole\n").unwrap();
    assert!(restored.recorded);
    assert_eq!(repo.read("record.json"), b"{\"hole\": 10}\n");
    assert_eq!(repo.read("other.json"), b"{\"unchanged\": false, \"later\": 1}\n", "the other path is untouched");
    assert_eq!(git.text(&["status", "--porcelain"]).unwrap(), "");
    let _ = second;
}

#[test]
fn unsafe_repository_configuration_refuses_mutation() {
    let (repo, git) = project("config");
    repo.run(&["config", "filter.demo.clean", "cat"]);
    let error = action::Writer::begin(&git).unwrap_err();
    assert!(matches!(error, action::ActionError::UnsafeConfiguration(_)), "{error}");
    assert!(action::safe_path(".git/config").is_err());
    assert!(action::safe_path("../outside").is_err());
    std::fs::remove_file(repo.path.join(".git/config")).ok();
}

#[test]
fn runtime_paths_are_never_committed_by_an_action() {
    let (repo, git) = project("runtime");
    let mut writer = action::Writer::begin(&git).unwrap();
    let error = writer.commit("cache", &[(".intcad/cache/temp.bin".into(), Some(b"cache".to_vec()))]).unwrap_err();
    assert!(error.to_string().contains("runtime state"), "{error}");
    assert!(!repo.path.join(".intcad/cache/temp.bin").exists(), "nothing is installed before the refusal");
}

#[cfg(feature = "test-support")]
#[test]
fn an_edit_rechecks_the_seen_tip_under_the_writer_lock() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let (_repo, git) = project("edit-seen-race");
    let store = open_store(&git);
    let created = store.create_as(&human(), item_draft("ticket", "Race")).unwrap();
    let id = created.item.id.clone();
    let reference = format!("refs/heads/task/{id}");
    let seen = git.resolve(&reference).unwrap();
    let mut stale = store.load(&id).unwrap().item.unwrap();
    stale.title = "Stale writer".into();
    let mut competing = store.load(&id).unwrap().item.unwrap();
    competing.title = "Competing writer".into();
    let competing_store = open_store(&git);
    let competing_tip: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let recorded = Rc::clone(&competing_tip);
    let base = seen.clone();
    store::set_test_before_edit_commit(Box::new(move || {
        let commit = competing_store.edit_as(&human(), &competing, Some(&base), None).unwrap().commit;
        assert!(commit.recorded);
        *recorded.borrow_mut() = Some(commit.commit);
    }));

    let error = store.edit_as(&human(), &stale, Some(&seen), None).unwrap_err();
    assert!(matches!(error, store::StoreError::Conflict { .. }), "{error}");
    let tip = competing_tip.borrow().clone().expect("the competing writer committed");
    assert_eq!(git.ref_target(&reference).unwrap(), Some(tip));
    assert_eq!(store.load(&id).unwrap().item.unwrap().title, "Competing writer");
}

/// A directory guard is only useful while it is bound. `Temp::new(..)` inherits `Path` through
/// `Deref`, so a one-line `Temp::new(..).join(..)` would remove the folder before the test uses
/// the path. Keep guards in a local (or a struct field) and check the whole test tree here.
#[test]
fn scratch_directory_guards_are_bound_before_their_paths_are_used() {
    fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
        let entries = std::fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display()));
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, files);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }

    let desktop = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&desktop.join("crates/project"), &mut files);
    rust_files(&desktop.join("apps/solidcraft/src"), &mut files);
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (index, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("//") { continue; }
            let Some(at) = line.find("Temp::new(") else { continue };
            let tail = &line[at..];
            let end = tail.find(';').unwrap_or(tail.len());
            let expression = &tail[..end];
            assert!(
                !expression.contains(".join(") && !expression.contains(".to_path_buf()"),
                "{}:{} creates a scratch directory without binding its guard: {}",
                file.display(), index + 1, line.trim()
            );
        }
    }
}
