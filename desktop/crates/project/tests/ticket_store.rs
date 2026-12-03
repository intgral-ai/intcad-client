use std::path::PathBuf;

use intcad_project::project::{self, Project, tickets};
use serde_json::json;
use solidcraft_engine::{Session, schema::ParamCheck};
use tickets::{Draft, Host, Person, State};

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
