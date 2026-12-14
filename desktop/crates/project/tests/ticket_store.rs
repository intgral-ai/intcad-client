use std::path::PathBuf;

use intcad_project::project::{self, Project, tickets};
use serde_json::json;
use solidcraft_engine::{Session, schema::ParamCheck};
use tickets::{Draft, Host, Person, State};

#[test]
fn legacy_person_mutators_refuse_anonymous_writers_before_changing_files() {
    use tickets::{Actor, Close, Edit, GoalEdit, GoalState, Limit, NewGoal, TicketError, Who};

    let scratch = Workspace::new();
    let made = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let root = made.project.root();
    let limit = Limit::default();
    let by = Who::of(Actor::Person, Some(&Person { account: "fixture".into(), name: "Fixture".into() }));
    let anonymous = Who::of(Actor::Person, None);
    let new_ticket = || Draft { title: "Original ticket".into(), ..Default::default() };
    let new_goal = || NewGoal { title: "Original goal".into(), request: "Make a bracket".into(), ..Default::default() };
    let ticket = tickets::draft(root, new_ticket(), &by, &limit).unwrap();
    let (id, revision) = (ticket.id.as_str(), ticket.revision);
    let goal = tickets::create_goal(root, new_goal(), &by).unwrap();
    let goal = goal.id.as_str();
    let source = scratch.0.join("attachment.txt");
    std::fs::write(&source, b"a file to attach").unwrap();
    let existing = tickets::events(root, None).unwrap();
    let before_tickets = tickets::list(root).unwrap();
    let before_goals = tickets::goals(root).unwrap();
    let mut failures = Vec::new();
    macro_rules! refuses {
        ($operation:ident($($arg:expr),* $(,)?)) => {
            match tickets::$operation($($arg),*) {
                Err(TicketError::Refused(message)) if message == "sign in to make changes to tickets and goals" => {}
                other => failures.push(format!("{}: {other:?}", stringify!($operation))),
            }
        };
    }
    // Creation already had an equivalent guard, with its established creation wording.
    assert!(matches!(tickets::create(root, new_ticket(), &anonymous, &limit), Err(TicketError::Refused(message)) if message == tickets::SIGN_IN));
    assert!(matches!(tickets::draft(root, new_ticket(), &anonymous, &limit), Err(TicketError::Refused(message)) if message == tickets::SIGN_IN));
    assert!(matches!(tickets::create_goal(root, new_goal(), &anonymous), Err(TicketError::Refused(message)) if message == tickets::SIGN_IN));
    refuses!(comment(root, id, &anonymous, "Do not write", &[], false));
    refuses!(edit(root, id, Some(revision), Edit { title: Some("Changed".into()), ..Default::default() }, &anonymous, None));
    refuses!(attach_file(root, id, &source, &anonymous));
    refuses!(confirm(root, id, revision, true, &anonymous));
    refuses!(decline(root, id, revision, &anonymous));
    refuses!(start(root, id, revision, &anonymous));
    refuses!(work_myself(root, id, revision, &anonymous));
    refuses!(set_state(root, id, revision, State::Blocked, Some("Waiting".into()), &anonymous, &limit));
    refuses!(agent_set_state(root, id, State::Blocked, Some("Waiting"), &anonymous, &limit));
    refuses!(done(root, id, revision, &anonymous, &limit));
    refuses!(void(root, id, Some("Not needed"), &anonymous));
    refuses!(restore(root, id, &anonymous, &limit));
    refuses!(delete(root, id, revision, &anonymous));
    refuses!(purge(root, id, revision, &anonymous));
    refuses!(finished(root, id, Some("Finished"), &[], false, &anonymous));
    refuses!(block(root, id, "Waiting", &anonymous));
    refuses!(unblock(root, id, None, &anonymous));
    refuses!(goal_state(root, goal, GoalState::Void, Some("Not needed"), &anonymous));
    refuses!(restore_goal(root, goal, &anonymous));
    refuses!(edit_goal(root, goal, GoalEdit { title: Some("Changed".into()), ..Default::default() }, None, &anonymous));
    refuses!(close_goal(root, goal, Close::default(), &anonymous));
    refuses!(new_round(root, goal, "Another round", &anonymous));
    assert_eq!(tickets::events(root, None).unwrap(), existing, "{failures:#?}");
    assert_eq!(tickets::list(root).unwrap(), before_tickets);
    assert_eq!(tickets::goals(root).unwrap(), before_goals);
    assert!(!root.join("attachments").join("attachment.txt").exists());
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn guarded_legacy_creation_does_not_write_a_lock_outside_the_project() {
    use intcad_project::command::TicketTarget;
    use solidcraft_io::vfs::PathScope;

    let scratch = Workspace::new();
    let active = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let root = active.project.root();
    let external = scratch.0.join("separate-git-dir");
    let initialized = std::process::Command::new("git").current_dir(root)
        .args(["init", "-q", "--separate-git-dir"]).arg(&external).output().unwrap();
    assert!(initialized.status.success(), "{}", String::from_utf8_lossy(&initialized.stderr));
    let mut session = Session::default();
    session.path = Some(active.design.to_string_lossy().into_owned());
    let stamp = session.document_stamp();
    let target = TicketTarget::capture(&mut session, &stamp).unwrap();
    let host = Host {
        enabled: true,
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        ..Default::default()
    };
    for allowed in [root, scratch.0.as_path()] {
        let scope = PathScope::new([allowed.to_path_buf()]);
        let error = target.create_ticket(&mut session, &host, &scope, "ticket.draft",
            &json!({"title":"Must not write"})).unwrap().unwrap_err();
        assert!(error.to_string().contains("file scope"), "{error}");
    }
    assert!(!external.join("intcad-work-items").exists());
    assert!(tickets::list(root).unwrap().is_empty());
    assert!(tickets::events(root, None).unwrap().is_empty());
}

#[test]
fn guarded_legacy_creation_can_initialize_its_own_git_lock() {
    use intcad_project::command::TicketTarget;
    use solidcraft_io::vfs::PathScope;

    let scratch = Workspace::new();
    let active = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let root = active.project.root();
    assert!(std::process::Command::new("git").current_dir(root)
        .args(["init", "-q"]).status().unwrap().success());
    let mut session = Session::default();
    session.path = Some(active.design.to_string_lossy().into_owned());
    let stamp = session.document_stamp();
    let target = TicketTarget::capture(&mut session, &stamp).unwrap();
    let host = Host {
        enabled: true,
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        ..Default::default()
    };
    let scope = PathScope::new([root.to_path_buf()]);
    let made = target.create_ticket(&mut session, &host, &scope, "ticket.draft",
        &json!({"title":"Within scope"})).unwrap().unwrap();
    assert_eq!(made["ticket"]["state"], "draft");
    assert!(root.join(".git/intcad-work-items/lock/writer.guard").is_file());
    assert_eq!(tickets::events(root, None).unwrap().len(), 1);
}

#[test]
fn guarded_quota_refuses_a_truncated_project_count_before_writing() {
    use intcad_project::command::TicketTarget;
    use solidcraft_io::vfs::PathScope;

    let scratch = Workspace::new();
    let active = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let other = project::create(&scratch.0, "Plate", "Plate").unwrap();
    let other_author = tickets::Who::of(tickets::Actor::Person, Some(&Person { account: "another-account".into(), name: "Other User".into() }));
    let saved = tickets::create(
        other.project.root(), Draft { title: "Synthetic ticket".into(), ..Default::default() }, &other_author, &tickets::Limit::default(),
    ).unwrap();
    let dir = tickets::folder(other.project.root());
    let mut record: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join(format!("{}.json", saved.uid))).unwrap()).unwrap();
    for i in 2..=tickets::MAX_TICKETS + 1 {
        let id = format!("T-{i}");
        record["id"] = json!(&id);
        record["uid"] = json!(&id);
        std::fs::write(dir.join(format!("{id}.json")), serde_json::to_vec(&record).unwrap()).unwrap();
    }
    let mut session = Session::default();
    session.path = Some(active.design.to_string_lossy().into_owned());
    let stamp = session.document_stamp();
    let target = TicketTarget::capture(&mut session, &stamp).unwrap();
    let host = Host {
        enabled: true,
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        limit: tickets::Limit { plan: tickets::Plan::Free, projects: vec![other.project.root().to_path_buf()] },
        agent: None,
    };
    let root = active.project.root();
    let scope = PathScope::new([root.to_path_buf()]);
    let err = target.create_ticket(&mut session, &host, &scope, "ticket.draft", &json!({"title":"Must not write"})).unwrap().unwrap_err();
    assert!(err.to_string().contains("could not verify the ticket quota"));
    assert!(tickets::list(root).unwrap().is_empty());
    assert!(tickets::events(root, None).unwrap().is_empty());
}

#[test]
fn guarded_ticket_quota_counts_host_projects_outside_the_requests_file_scope() {
    use intcad_project::command::TicketTarget;
    use solidcraft_io::vfs::{self, PathScope};

    let scratch = Workspace::new();
    let active = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let other = project::create(&scratch.0, "Plate", "Plate").unwrap();
    let mut session = Session::default();
    session.path = Some(active.design.to_string_lossy().into_owned());
    let stamp = session.document_stamp();
    let target = TicketTarget::capture(&mut session, &stamp).unwrap();
    let host = Host {
        enabled: true,
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        limit: tickets::Limit { plan: tickets::Plan::Free, projects: vec![other.project.root().to_path_buf()] },
        agent: None,
    };
    let draft = || Draft { title: "Synthetic ticket".into(), ..Default::default() };
    for _ in 1..tickets::FREE_TICKETS {
        tickets::create(other.project.root(), draft(), &host.assistant(), &tickets::Limit::default()).unwrap();
    }
    let scope = PathScope::new([active.project.root().to_path_buf()]);
    vfs::scoped(Some(scope.clone()), || {
        let params = json!({"title":"Draft within quota"});
        let made = target.create_ticket(&mut session, &host, &scope, "ticket.draft", &params).unwrap().unwrap();
        assert_eq!(made["ticket"]["state"], "draft");
        assert!(vfs::check(other.design.to_str().unwrap()).is_err(), "quota must not widen the caller's VFS scope");
        let error = target.create_ticket(&mut session, &host, &scope, "ticket.create", &params).unwrap().unwrap_err();
        assert!(error.to_string().contains("free plan"), "{error}");
        assert_eq!(tickets::list(active.project.root()).unwrap().len(), 1);
        assert_eq!(tickets::events(active.project.root(), None).unwrap().len(), 1);
    });
}

#[test]
fn ticket_store_itself_checks_active_scope_before_read_or_write() {
    use solidcraft_io::vfs::{self, PathScope};

    let scratch = Workspace::new();
    let allowed = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let denied = project::create(&scratch.0, "Plate", "Plate").unwrap();
    let who = tickets::Who::of(tickets::Actor::Person, Some(&Person { account: "synthetic-account".into(), name: "Test User".into() }));
    vfs::scoped(Some(PathScope::new([allowed.project.root().to_path_buf()])), || {
        let root = denied.project.root();
        assert!(tickets::list(root).is_err());
        assert!(tickets::events(root, None).is_err());
        assert!(tickets::create(root, Draft { title: "No write".into(), ..Default::default() }, &who, &tickets::Limit::default()).is_err());
    });
    assert!(tickets::list(denied.project.root()).unwrap().is_empty());
    assert!(tickets::events(denied.project.root(), None).unwrap().is_empty());
}

#[test]
fn quota_read_failure_refuses_without_disclosing_another_projects_path() {
    use intcad_project::command::TicketTarget;
    use solidcraft_io::vfs::PathScope;

    let scratch = Workspace::new();
    let active = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let mut session = Session::default();
    session.path = Some(active.design.to_string_lossy().into_owned());
    let stamp = session.document_stamp();
    let target = TicketTarget::capture(&mut session, &stamp).unwrap();
    let host = Host {
        enabled: true,
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        limit: tickets::Limit { plan: tickets::Plan::Free, projects: vec![scratch.0.join("private-quota-folder")] },
        agent: None,
    };
    let scope = PathScope::new([active.project.root().to_path_buf()]);
    let error = target.create_ticket(&mut session, &host, &scope, "ticket.draft", &json!({"title":"No write"})).unwrap().unwrap_err().to_string();
    assert!(error.contains("ticket quota"), "{error}");
    assert!(!error.contains("private-quota-folder"), "{error}");
    assert!(tickets::list(active.project.root()).unwrap().is_empty());
    assert!(tickets::events(active.project.root(), None).unwrap().is_empty());
}

#[test]
fn guarded_creation_does_not_schedule_a_later_unscoped_view_write() {
    use intcad_project::command::TicketTarget;
    use solidcraft_io::vfs::PathScope;

    let scratch = Workspace::new();
    let made = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let mut session = Session::default();
    session.path = Some(made.design.to_string_lossy().into_owned());
    let stamp = session.document_stamp();
    let pin = TicketTarget::capture(&mut session, &stamp).unwrap();
    let host = Host {
        enabled: true,
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        ..Default::default()
    };
    let root = made.project.root();
    let scope = PathScope::new([root.to_path_buf()]);
    for command in ["ticket.create", "ticket.draft"] {
        let result = pin.create_ticket(&mut session, &host, &scope, command, &json!({"title":"Synthetic ticket","view":true}));
        assert!(result.is_err(), "{command} did not refuse before dispatch");
        assert!(tickets::list(root).unwrap().is_empty());
        assert!(tickets::events(root, None).unwrap().is_empty());
    }
}

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("intcad-ticket-store-{}-{unique}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn confirmed_ticket_and_event_survive_reopen_in_the_owning_project_only() {
    let scratch = Workspace::new();
    let first = project::create(&scratch.0, "Bracket", "Bracket").unwrap().project;
    let second = project::create(&scratch.0, "Plate", "Plate").unwrap().project;
    let host = Host {
        enabled: true,
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        ..Default::default()
    };
    let created = tickets::create(first.root(), Draft { title: "Check bracket".into(), ..Default::default() }, &host.assistant(), &host.limit)
        .unwrap();

    let reopened = Project::open(first.root()).unwrap();
    let other = Project::open(second.root()).unwrap();
    let stored = tickets::list(reopened.root()).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].id, created.id);
    assert_eq!(stored[0].state, State::Confirmed);
    assert_eq!(tickets::events(reopened.root(), Some(&created.id)).unwrap().len(), 1);
    assert!(tickets::list(other.root()).unwrap().is_empty());
    assert!(tickets::events(other.root(), None).unwrap().is_empty());
}

#[test]
fn private_dispatch_refuses_disabled_and_strict_invalid_writes_then_persists_draft_and_confirmation() {
    let scratch = Workspace::new();
    let mut session = Session::default();
    session.param_check = ParamCheck::Strict;
    let mut host = Host {
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        ..Default::default()
    };
    let added = intcad_project::command::execute(
        &mut session, &host, "project.create", &json!({"name":"Bracket","folder":scratch.0}),
    ).unwrap().unwrap();
    let root = PathBuf::from(added["project"].as_str().unwrap());
    let params = json!({"title":"Verify bracket"});
    let err = intcad_project::command::execute(&mut session, &host, "ticket.create", &params).unwrap().unwrap_err();
    assert!(err.to_string().contains("switched off"));
    assert!(tickets::list(&root).unwrap().is_empty());
    host.enabled = true;
    let err = intcad_project::command::execute(
        &mut session, &host, "ticket.create", &json!({"title":"Verify bracket","typo":true}),
    ).unwrap().unwrap_err();
    assert!(err.to_string().contains("typo"));
    assert!(tickets::list(&root).unwrap().is_empty());
    let draft = intcad_project::command::execute(&mut session, &host, " TICKET.DRAFT ", &params).unwrap().unwrap();
    assert_eq!(draft["ticket"]["state"], "draft");
    let created = intcad_project::command::execute(&mut session, &host, "ticket.create", &params).unwrap().unwrap();
    assert_eq!(created["ticket"]["state"], "confirmed");
    let list = intcad_project::command::execute(&mut session, &host, "ticket.list", &json!({})).unwrap().unwrap();
    assert_eq!(list["tickets"].as_array().unwrap().len(), 2);
    assert!(intcad_project::command::execute(&mut session, &host, "solid.box", &json!({})).is_none());
    assert!(solidcraft_engine::find_command("ticket.create").is_none());
}

#[test]
fn private_dispatch_honors_host_refusal_before_writing() {
    let scratch = Workspace::new();
    let mut session = Session::default();
    session.set_command_check(Some(std::sync::Arc::new(|id, _, _| {
        if id == "project.create" { Err("host refused project creation".into()) } else { Ok(()) }
    })));
    let err = intcad_project::command::execute(
        &mut session, &Host::default(), " PROJECT.CREATE ", &json!({"name":"Bracket","folder":scratch.0}),
    ).unwrap().unwrap_err();
    assert!(matches!(err, solidcraft_engine::EngineError::Refused { .. }));
    assert!(!scratch.0.join("Bracket").exists());
}

#[test]
fn private_dispatch_normalizes_null_before_the_host_check() {
    let mut session = Session::default();
    session.set_command_check(Some(std::sync::Arc::new(|_, params, _| {
        assert!(params.as_object().is_some_and(serde_json::Map::is_empty));
        Err("host received an empty object".into())
    })));
    let err = intcad_project::command::execute(&mut session, &Host::default(), "project.inspect", &json!(null)).unwrap().unwrap_err();
    assert!(err.to_string().contains("host received an empty object"));
}

#[test]
fn strict_parameter_check_refuses_an_extra_key_that_off_mode_accepts() {
    let scratch = Workspace::new();
    let mut session = Session::default();
    let host = Host::default();
    let params = json!({"name":"Bracket","folder":scratch.0,"typo":true});
    session.param_check = ParamCheck::Strict;
    let err = intcad_project::command::execute(&mut session, &host, "project.create", &params).unwrap().unwrap_err();
    assert!(err.to_string().contains("typo"));
    assert!(!scratch.0.join("Bracket").exists());
    session.param_check = ParamCheck::Off;
    intcad_project::command::execute(&mut session, &host, "project.create", &params).unwrap().unwrap();
    assert!(scratch.0.join("Bracket/.intcad/project.toml").is_file());
}

#[test]
fn admitted_ticket_target_refuses_replacement_project_with_unchanged_document_stamp() {
    use intcad_project::command::{TicketTarget, TicketTargetError};

    let scratch = Workspace::new();
    let made = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let replacement = project::create(&scratch.0, "Plate", "Plate").unwrap();
    let mut session = Session::default();
    session.path = Some(made.design.to_string_lossy().into_owned());
    let expected = session.document_stamp();
    let target = TicketTarget::capture(&mut session, &expected).unwrap();
    target.check(&mut session).unwrap();

    std::fs::rename(made.project.folder(), scratch.0.join("saved-metadata")).unwrap();
    std::fs::rename(replacement.project.folder(), made.project.folder()).unwrap();
    assert_eq!(session.document_stamp(), expected);
    assert!(matches!(target.check(&mut session), Err(TicketTargetError::ProjectChanged)));
    assert!(tickets::list(made.project.root()).unwrap().is_empty());
    assert!(tickets::events(made.project.root(), None).unwrap().is_empty());
}

#[test]
fn admitted_ticket_target_refuses_changed_document_in_the_same_project() {
    use intcad_project::command::{TicketTarget, TicketTargetError};

    let scratch = Workspace::new();
    let made = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let mut session = Session::default();
    session.path = Some(made.design.to_string_lossy().into_owned());
    let expected = session.document_stamp();
    let target = TicketTarget::capture(&mut session, &expected).unwrap();
    session.execute("solid.box", &json!({"width":10,"length":10,"height":10})).unwrap();
    assert_ne!(session.document_stamp(), expected);
    assert!(matches!(target.check(&mut session), Err(TicketTargetError::DocumentChanged)));
    assert!(tickets::list(made.project.root()).unwrap().is_empty());
    assert!(tickets::events(made.project.root(), None).unwrap().is_empty());
}

#[test]
fn policy_resolves_private_and_engine_ids_without_accepting_unknown_spellings() {
    use intcad_project::command::resolve_id;

    assert_eq!(resolve_id(" PROJECT.CRITICAL_SET "), Some("project.critical_set"));
    assert_eq!(resolve_id(" Ticket.Draft "), Some("ticket.draft"));
    assert_eq!(resolve_id(" SOLID.BOX "), Some("solid.box"));
    assert_eq!(resolve_id("ticket.unknown"), None);
}

#[test]
fn guarded_creation_requires_scope_before_writing_ticket_or_event() {
    use intcad_project::command::TicketTarget;
    use solidcraft_io::vfs::PathScope;

    let scratch = Workspace::new();
    let made = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let mut session = Session::default();
    session.path = Some(made.design.to_string_lossy().into_owned());
    let stamp = session.document_stamp();
    let target = TicketTarget::capture(&mut session, &stamp).unwrap();
    let host = Host {
        enabled: true,
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        ..Default::default()
    };
    let params = json!({"title":"Inspect bracket"});
    let root = made.project.root();
    let design_only = PathScope::default().with_design(session.path.as_deref());
    assert!(target.create_ticket(&mut session, &host, &design_only, "ticket.create", &params).is_err());
    assert!(tickets::list(root).unwrap().is_empty());
    assert!(tickets::events(root, None).unwrap().is_empty());
    let allowed = PathScope::new([root.to_path_buf()]);
    let created = target.create_ticket(&mut session, &host, &allowed, " TICKET.CREATE ", &params).unwrap().unwrap();
    assert_eq!(created["ticket"]["state"], "confirmed");
    assert_eq!(tickets::list(root).unwrap().len(), 1);
    assert_eq!(tickets::events(root, None).unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn guarded_creation_does_not_partially_write_when_event_log_leaves_project() {
    use intcad_project::command::TicketTarget;
    use solidcraft_io::vfs::PathScope;

    let scratch = Workspace::new();
    let made = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let root = made.project.root();
    let dir = tickets::folder(root);
    std::fs::create_dir_all(&dir).unwrap();
    let outside = scratch.0.join("unrelated.txt");
    std::fs::write(&outside, b"untouched").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join(tickets::EVENTS)).unwrap();
    let mut session = Session::default();
    session.path = Some(made.design.to_string_lossy().into_owned());
    let stamp = session.document_stamp();
    let target = TicketTarget::capture(&mut session, &stamp).unwrap();
    let host = Host {
        enabled: true,
        account: Some(Person { account: "synthetic-account".into(), name: "Test User".into() }),
        ..Default::default()
    };
    // The external scope permits the parent; ticket storage must still stay in its own project.
    let scope = PathScope::new([scratch.0.clone()]);
    assert!(target.create_ticket(&mut session, &host, &scope, "ticket.create", &json!({"title":"No write"})).is_err());
    assert!(tickets::list(root).unwrap().is_empty());
    assert_eq!(std::fs::read(&outside).unwrap(), b"untouched");
}

#[test]
fn admitted_ticket_target_accepts_a_relative_design_in_the_working_directory() {
    use intcad_project::command::TicketTarget;

    const CHILD: &str = "INTCAD_TICKET_TARGET_RELATIVE_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let mut session = Session::default();
        session.path = Some("Bracket.sc".into());
        let expected = session.document_stamp();
        TicketTarget::capture(&mut session, &expected).unwrap().check(&mut session).unwrap();
        return;
    }

    let scratch = Workspace::new();
    let made = project::create(&scratch.0, "Bracket", "Bracket").unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "admitted_ticket_target_accepts_a_relative_design_in_the_working_directory"])
        .current_dir(made.project.root())
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stdout));
}
