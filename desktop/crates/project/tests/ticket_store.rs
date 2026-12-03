use std::path::PathBuf;

use intcad_project::project::{self, Project, tickets};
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
