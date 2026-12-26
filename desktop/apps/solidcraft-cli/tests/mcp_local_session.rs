//! Real-process regression for an unauthenticated headless `intcad-cli mcp` session after the
//! de-billing migration: standard MCP initialize/list, permitted local design read/write, path
//! scope refusal outside `--allow-path`, and a clean EOF shutdown. Everything runs in isolated
//! temporary folders with a private HOME; no user data, credentials or network are used.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "intcad-cli-mcp-local-session-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("tmp")).unwrap();
        std::fs::create_dir_all(root.join("xdg-data")).unwrap();
        std::fs::create_dir_all(root.join("xdg-config")).unwrap();
        std::fs::create_dir_all(root.join("xdg-cache")).unwrap();
        std::fs::create_dir_all(root.join("xdg-runtime")).unwrap();
        std::fs::create_dir_all(root.join("settings")).unwrap();
        std::fs::create_dir_all(root.join("allowed")).unwrap();
        std::fs::create_dir_all(root.join("outside")).unwrap();
        Self(root)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct McpProcess {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    stdout_done: Option<std::thread::JoinHandle<()>>,
    stderr_done: Option<std::thread::JoinHandle<String>>,
    next_id: u64,
}

impl McpProcess {
    fn spawn(scratch: &Scratch) -> Self {
        let allowed = scratch.0.join("allowed");
        let mut child = Command::new(env!("CARGO_BIN_EXE_intcad-cli"))
            .arg("mcp")
            .arg("--headless")
            .arg("--allow-path")
            .arg(&allowed)
            .env("HOME", scratch.0.join("home"))
            .env("TMPDIR", scratch.0.join("tmp"))
            .env("XDG_DATA_HOME", scratch.0.join("xdg-data"))
            .env("XDG_CONFIG_HOME", scratch.0.join("xdg-config"))
            .env("XDG_CACHE_HOME", scratch.0.join("xdg-cache"))
            .env("XDG_RUNTIME_DIR", scratch.0.join("xdg-runtime"))
            .env("SOLIDCRAFT_SETTINGS_DIR", scratch.0.join("settings"))
            .env_remove("SOLIDCRAFT_CONTROL_PORT")
            .env_remove("SOLIDCRAFT_PROFILE")
            .env_remove("RUST_LOG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the real intcad-cli binary starts");
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let (tx, lines) = mpsc::channel();
        let stdout_done = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(line) => {
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        let stderr_done = std::thread::spawn(move || {
            let mut text = String::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                text.push_str(&line);
                text.push('\n');
            }
            text
        });
        Self { child, stdin: Some(stdin), lines, stdout_done: Some(stdout_done), stderr_done: Some(stderr_done), next_id: 1 }
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin is still open");
        writeln!(stdin, "{message}").expect("write one JSON-RPC line");
        stdin.flush().expect("flush JSON-RPC line");
    }

    fn next_line(&self) -> String {
        self.lines
            .recv_timeout(Duration::from_secs(60))
            .expect("the MCP process answers within 60 s")
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let line = self.next_line();
        let reply: Value = serde_json::from_str(&line).unwrap_or_else(|error| panic!("invalid JSON-RPC reply to {method}: {error}: {line}"));
        assert_eq!(reply["jsonrpc"], "2.0", "{line}");
        assert_eq!(reply["id"], id, "{line}");
        reply
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        assert!(reply.get("error").is_none(), "tools/call {name} protocol error: {reply}");
        reply["result"].clone()
    }

    fn call_ok(&mut self, name: &str, arguments: Value) -> String {
        let result = self.call_tool(name, arguments);
        assert_ne!(result["isError"], json!(true), "tool {name} failed: {result}");
        result["content"][0]["text"].as_str().expect("a tool text result").to_owned()
    }

    fn call_refused(&mut self, name: &str, arguments: Value) -> String {
        let result = self.call_tool(name, arguments);
        assert_eq!(result["isError"], json!(true), "tool {name} should be refused outside the allowed folders: {result}");
        result["content"][0]["text"].as_str().expect("a tool refusal text").to_owned()
    }

    fn shutdown(mut self) -> String {
        drop(self.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            match self.child.try_wait().expect("poll the MCP process") {
                Some(status) => break status,
                None if Instant::now() >= deadline => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    panic!("the MCP process did not exit after stdin closed");
                }
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        if let Some(thread) = self.stdout_done.take() {
            let _ = thread.join();
        }
        let stderr = self.stderr_done.take().map(|thread| thread.join().unwrap_or_default()).unwrap_or_default();
        assert!(status.success(), "the MCP process exited with {status}; stderr:\n{stderr}");
        stderr
    }
}

impl Drop for McpProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn unauthenticated_headless_mcp_initializes_reads_writes_allowed_design_and_closes_cleanly() {
    let scratch = Scratch::new();
    let allowed = scratch.0.join("allowed");
    let outside = scratch.0.join("outside");
    let mut cli = McpProcess::spawn(&scratch);

    let initialize = cli.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "intcad-cli-local-regression", "version": "0.0.1"}
        }),
    );
    assert!(initialize.get("error").is_none(), "initialize failed: {initialize}");
    let init = &initialize["result"];
    assert_eq!(init["protocolVersion"], "2025-06-18", "{init}");
    assert_eq!(init["serverInfo"]["name"], "intcad", "{init}");
    assert!(init["capabilities"]["tools"].is_object(), "{init}");
    assert!(init["capabilities"]["resources"].is_object(), "{init}");
    // A notification has no response: the next request must still line up with its own id.
    cli.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let list = cli.request("tools/list", json!({}));
    assert!(list.get("error").is_none(), "tools/list failed: {list}");
    let names: BTreeSet<&str> = list["result"]["tools"]
        .as_array()
        .expect("tools/list returns an array")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    for expected in ["list_commands", "execute", "inspect_design", "measure", "open", "save", "new_design"] {
        assert!(names.contains(expected), "tools/list lacks {expected}: {names:?}");
    }
    assert!(!names.is_empty());

    // Permitted in-memory operation and local design write inside --allow-path.
    let created = cli.call_ok(
        "execute",
        json!({"command": "solid.box", "params": {"length": 10, "width": 20, "height": 30, "body_name": "Box"}}),
    );
    assert!(created.contains("Box") || created.contains("solid.box"), "box creation reply: {created}");
    let design = allowed.join("cube.sc");
    cli.call_ok("save", json!({"path": design.to_string_lossy()}));
    let saved = std::fs::read(&design).expect("the allowed design file was written");
    assert!(!saved.is_empty(), "the saved design is empty");

    // Permitted local read: discard the in-memory design, reopen the allowed file and measure it.
    cli.call_ok("new_design", json!({}));
    cli.call_ok("open", json!({"path": design.to_string_lossy()}));
    let measured = cli.call_ok("measure", json!({}));
    assert!(measured.contains("6000"), "the reopened 10x20x30 box measures 6000 mm3: {measured}");

    // File scope rules still hold: both writing and reading outside --allow-path are refused.
    let escape = outside.join("escape.sc");
    let refused_write = cli.call_refused("save", json!({"path": escape.to_string_lossy()}));
    assert!(
        refused_write.contains("outside the folders this agent may use"),
        "write refusal must name the folder rule: {refused_write}"
    );
    assert!(!escape.exists(), "a refused save must not create {escape:?}");
    let outside_design = outside.join("secret.sc");
    std::fs::copy(&design, &outside_design).expect("seed an outside design for the read guard");
    let refused_read = cli.call_refused("open", json!({"path": outside_design.to_string_lossy()}));
    assert!(
        refused_read.contains("outside the folders this agent may use"),
        "read refusal must name the folder rule: {refused_read}"
    );

    // Closing stdin ends the stdio session normally, with exit status 0.
    let stderr = cli.shutdown();
    assert!(
        stderr.contains("files limited to") && stderr.contains(allowed.to_string_lossy().as_ref()),
        "startup should announce the path scope for {allowed:?}: {stderr}"
    );
}
