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

fn receive(h: &mut Harness, message: Value) -> Result<(), String> {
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
fn page_handler_and_message_classification_stay_in_sync() {
    let source = include_str!("../../../crates/ui-egui/src/tickets.rs");
    let (before, table) = source.split_once("fn page_message_access(").expect("a single page-message classification");
    let (table, after) = table.split_once("\n}\n").expect("the classification function");
    fn messages(source: &str) -> std::collections::BTreeSet<&str> {
        source.split(['"', '\'']).filter(|text| {
            text.starts_with("ticket_") && !text.ends_with('_')
                && text.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')
        }).collect()
    }
    let mut names = messages(before);
    names.extend(messages(after));
    for subhandler in [
        include_str!("../../../crates/ui-egui/src/tickets/goal.rs"),
        include_str!("../../../crates/ui-egui/src/tickets/contribution.rs"),
        include_str!("../../../crates/ui-egui/src/tickets/snapshot.rs"),
        include_str!("../../../packages/assistant-web/src/host.ts"),
    ] {
        names.extend(messages(subhandler));
    }
    // `ticket_show` is an Assistant-page message; Tickets uses `ticket_show_parts`.
    names.remove("ticket_show");
    let classified = messages(table);
    assert_eq!(classified, names);
    let (_, writes) = table.split_once("Some(PageMessageAccess::Read),").unwrap();
    assert_eq!(messages(writes), WRITES.iter().copied().collect());
}
