use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::Duration;

use serde_json::{Value, json};
use solidcraft_mcp::{Auto, Backend, GuardedCallError, Headless, Remote};

const NAMED_WRITES: &[&str] = &["ticket_save", "ticket_move", "ticket_comment", "goal_close", "goal_round"];

#[test]
fn window_work_requires_human_over_mcp() {
    let mut server = solidcraft_mcp::Server::new(Box::new(Headless::default()));
    for name in ["work_item.confirm_requirement", "work_item.choose_decision", "work_item.set_delivery_target", "ticket_work_items_human_response"] {
        let reply = server.handle(json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":name,"arguments":{}}})).unwrap();
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
        assert_eq!(reply["error"]["message"], format!("unknown tool `{name}`"), "{reply}");
    }
    let mut backend = Headless::default();
    let error = backend.call("command", json!({"command":"work_item.choose_decision","params":{}})).unwrap_err();
    assert_eq!(error, "ticket writes are not available in this Client candidate (work_item.choose_decision)");
}

#[test]
fn only_named_record_reads_are_free() {
    let free_writes: Vec<_> = NAMED_WRITES.iter().copied().filter(|name| solidcraft_mcp::tool_is_free(name)).collect();
    assert!(free_writes.is_empty(), "writes treated as free helpers: {free_writes:?}");
    assert!(solidcraft_mcp::tool_is_free("ticket_list"));
    assert!(solidcraft_mcp::tool_is_free("ticket_get"));
}

#[test]
fn named_record_writes_are_refused_before_helper_or_billing_routing() {
    struct UnusedBackend;

    impl Backend for UnusedBackend {
        fn call(&mut self, method: &str, _: Value) -> Result<Value, String> {
            panic!("held named tool dispatched {method}");
        }
        fn has_ui(&self) -> bool { false }
        fn describe(&self) -> String { "unreached fixture".into() }
        fn design_path(&self) -> Option<String> {
            panic!("held named tool reached the backend before refusal");
        }
    }

    for (name, arguments) in [
        ("ticket_save", json!({"title":"Test ticket"})),
        ("ticket_move", json!({"id":"T-1","to":"confirmed"})),
        ("ticket_comment", json!({"id":"T-1","text":"Test comment"})),
        ("goal_close", json!({"id":"G-1","results":[]})),
        ("goal_round", json!({"id":"G-1","text":"Test round"})),
    ] {
        for mut server in [
            solidcraft_mcp::Server::new(Box::new(UnusedBackend)),
            solidcraft_mcp::Server::with_forwarded_authority(Box::new(UnusedBackend)),
        ] {
            let line = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}});
            let response: Value = serde_json::from_str(&server.handle_line(&line.to_string()).unwrap()).unwrap();
            let message = "This execution path does not support guarded requests.";
            assert_eq!(response["result"]["isError"], true, "{name}: {response}");
            assert_eq!(response["result"]["structuredContent"], json!({
                "error":message,
                "errorDetails":{"code":"UNSUPPORTED_CAPABILITY","message":message,"retry":"never","details":{"capability":name}}
            }), "{name}");
        }
    }
}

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
        "work_item.confirm_requirement",
        "work_item.link_requirement",
        "work_item.carry_requirement",
        "work_item.open_decision",
        "work_item.choose_decision",
        "work_item.set_delivery_target",
        "work_item.close_goal",
        "work_item.deliver_goal",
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
fn the_new_work_item_writes_are_held_through_execute_and_batch() {
    let mut backend = Remote::new("127.0.0.1:0", None);
    for id in [
        "work_item.confirm_requirement",
        "work_item.link_requirement",
        "work_item.carry_requirement",
        "work_item.open_decision",
        "work_item.choose_decision",
        "work_item.set_delivery_target",
        "work_item.close_goal",
        "work_item.deliver_goal",
    ] {
        let wrapped = format!(" {} ", id.to_ascii_uppercase());
        for (method, params) in [
            ("engine.execute", json!({"command": wrapped})),
            ("engine.execute", json!({"id": wrapped})),
            (
                "engine.batch",
                json!({"commands":[{"command": wrapped}]}),
            ),
            (
                "engine.batch",
                json!({"commands":[{"command":"execute","params":{"command": wrapped}}]}),
            ),
        ] {
            let reply = backend.call(method, params).unwrap_err();
            assert!(
                reply.contains("ticket writes are not available") && reply.contains(id),
                "{method} {id}: {reply}"
            );
        }
    }
}

#[test]
fn remote_holds_fetch_and_unknown_record_command_ids() {
    let mut backend = Remote::new("127.0.0.1:0", None);
    for (id, spelling) in [
        ("work_item.fetch", "work_item.fetch"),
        ("work_item.save", " WORK_ITEM.Save "),
        ("work_item.start_contribution", "work_item.start_contribution"),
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
fn the_work_item_reads_are_not_held() {
    let mut backend = Remote::new("127.0.0.1:0", None);
    for id in ["work_item.gate", "work_item.open_decisions"] {
        let reply = backend
            .call("engine.execute", json!({"command": id}))
            .unwrap_err();
        assert!(
            !reply.contains("ticket writes are not available"),
            "{id} must not be held: {reply}"
        );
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
fn record_reads_return_the_peers_results() {
    let calls = [
        ("command", json!({"id":"ticket.list","params":{}}), json!({"tickets":[{"id":"T-1","title":"Bracket"}],"goals":[]})),
        ("engine.execute", json!({"command":"work_item.history","params":{"item":"item"}}), json!({"receipts":[]})),
        ("engine.execute", json!({"command":"work_item.gate","params":{"goal":"G-1"}}), json!({"ready":false,"unmet":["signoff"]})),
        ("engine.execute", json!({"command":"work_item.open_decisions","params":{}}), json!({"decisions":[]})),
    ];
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut backend = Remote::connect_with_token(&listener.local_addr().unwrap().to_string(), Some("read-test-token")).unwrap();
    let peer_calls = calls.clone();
    let peer = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        for (method, params, result) in peer_calls {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(request["method"], method);
            assert_eq!(request["params"], params);
            writeln!(stream, "{}", json!({"id":request["id"],"ok":true,"result":result})).unwrap();
        }
    });
    for (method, params, expected) in calls {
        assert_eq!(backend.call(method, params).unwrap(), expected);
    }
    peer.join().unwrap();
}

#[test]
fn non_record_prefixes_keep_their_dispatch_result() {
    let mut backend = Headless::default();
    for id in ["project.archive", "tickets.archive"] {
        let reply = backend.call("command", json!({"command":id,"params":{}})).unwrap_err();
        assert_eq!(reply, format!("unknown command `{id}`"));
    }
}
