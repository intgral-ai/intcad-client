use serde_json::json;
use solidcraft_mcp::{Auto, Backend, GuardedCallError, Headless, Remote};

#[test]
fn auto_refuses_held_ticket_writes_before_discovering_a_peer() {
    let mut backend = Auto::new(Headless::default(), Box::new(|| panic!("a held write must not look for a peer")), None);
    let reply = backend.call("command", json!({"id":" TICKET.CREATE ","params":{"title":"Synthetic"}})).unwrap_err();
    assert!(reply.contains("ticket writes are not available"), "{reply}");
}

#[test]
fn remote_refuses_nested_ticket_writes_instead_of_replaying_a_batch() {
    let mut backend = Remote::new("127.0.0.1:0", None);
    for id in [
        "ticket.create",
        "ticket.draft",
        "ticket.edit",
        "ticket.update",
        "goal.create",
        "goal.update",
        "work_item.create",
        "work_item.comment",
        "work_item.commit",
        "work_item.edit",
        "work_item.check",
        "work_item.measure_volume",
        "work_item.init",
        "work_item.migrate",
        "work_item.integrate",
        "work_item.integrate_cancel",
        "work_item.integrate_publish",
        "work_item.deliver",
        "work_item.publish",
        "work_item.revert",
        "work_item.restore",
        "work_item.recover",
    ] {
        let wrapped = format!(" {} ", id.to_ascii_uppercase());
        for (method, params) in [
            ("command", json!({"id":wrapped})),
            ("engine.batch", json!({"commands":[{"command":"execute","params":{"id":wrapped}}]})),
            ("engine.script", json!([{"id":wrapped}])),
        ] {
            let reply = backend.call(method, params).unwrap_err();
            assert!(reply.contains("ticket writes are not available") && reply.contains(id), "{reply}");
            assert!(!reply.contains("engine.batch unavailable"), "{reply}");
        }
    }
}

#[test]
fn guarded_remote_refuses_ticket_writes_without_a_peer() {
    let mut backend = Remote::new("127.0.0.1:0", None);
    let result = backend.call_guarded(
        "engine.execute",
        json!({"command":"ticket.draft","expectedDocument":{"documentId":"synthetic","revision":"0"}}),
    );
    let Err(GuardedCallError::Rejected { error_details, .. }) = result else { panic!("expected local refusal") };
    assert_eq!(error_details["code"], "UNSUPPORTED_CAPABILITY");
    assert_eq!(error_details["details"]["capability"], "ticket.draft");
    assert_eq!(error_details["retry"], "never");
}

#[test]
fn engine_execute_work_item_commit_is_still_refused() {
    let mut backend = Remote::new("127.0.0.1:0", None);
    let reply = backend
        .call("engine.execute", json!({"command":"work_item.commit","params":{}}))
        .unwrap_err();
    assert!(reply.contains("ticket writes are not available") && reply.contains("work_item.commit"), "{reply}");
}

#[test]
fn remote_holds_fetch_and_unknown_record_command_ids() {
    let mut backend = Remote::new("127.0.0.1:0", None);
    for (id, spelling) in [
        ("work_item.fetch", "work_item.fetch"),
        ("ticket.archive", " TICKET.Archive "),
        ("goal.archive", "goal.archive"),
        ("work_item.new_write", " Work_Item.New_Write "),
    ] {
        let step = json!({"command": spelling, "params": {}});
        for (method, params) in [
            ("engine.execute", step.clone()),
            ("command", json!({"id": spelling, "params": {}})),
            ("engine.batch", json!({"commands": [step.clone()]})),
            ("engine.script", json!([step.clone()])),
        ] {
            let reply = backend.call(method, params).unwrap_err();
            assert!(reply.contains("ticket writes are not available") && reply.contains(id), "{method} {spelling}: {reply}");
        }
    }
}

#[test]
fn bare_script_wrappers_are_held() {
    let mut backend = Remote::new("127.0.0.1:0", None);
    let step = json!({"command": "ticket.update", "params": {"id":"T1","action":"comment","text":"x"}});
    let script = json!({"commands": [step.clone()]});
    for (method, params) in [
        ("command", json!({"id":"script","params":script.clone()})),
        ("engine.execute", json!({"command":"script","params":script.clone()})),
        ("engine.batch", json!({"commands":[{"command":"script","params":script.clone()}]})),
        ("engine.script", json!({"commands":[{"command":"script","params":script.clone()}]})),
        ("engine.batch", json!({"commands":[{"command":"execute","params":{"command":"script","params":script.clone()}}]})),
    ] {
        let reply = backend.call(method, params).unwrap_err();
        assert!(reply.contains("ticket writes are not available") && reply.contains("ticket.update"), "{method}: {reply}");
    }
}

#[test]
fn reads_and_non_record_prefixes_are_not_held() {
    let mut backend = Headless::default();
    for (method, params) in [
        ("command", json!({"id":"ticket.list","params":{}})),
        ("engine.execute", json!({"command":"work_item.history","params":{"item":"item"}})),
        ("engine.execute", json!({"command":"work_item.gate","params":{"goal":"G-1"}})),
        ("engine.execute", json!({"command":"work_item.open_decisions","params":{}})),
        ("command", json!({"id":"project.archive","params":{}})),
        ("command", json!({"id":"tickets.archive","params":{}})),
    ] {
        let reply = backend.call(method, params.clone()).unwrap_err();
        assert!(!reply.contains("ticket writes are not available"), "{method} {params}: {reply}");
    }
}
