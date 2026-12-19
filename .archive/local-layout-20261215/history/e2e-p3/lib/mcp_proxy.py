#!/usr/bin/env python3
"""Keep a Cua MCP stdio server connected when its target VM disappears.

OpenCode starts this proxy while the VM is up. The proxy forwards MCP traffic to
the guest's `cua-driver mcp` over SSH. If the SSH/MCP child exits (for example
because the VM was stopped), the proxy stays alive, keeps the last tools list,
and answers tool calls with an explicit target-unavailable error.

The next tool call after the VM is restarted reconnects automatically: the
proxy re-reads the VM metadata for the current SSH port, starts a fresh guest
MCP child, performs the MCP handshake itself and forwards the call.

It also starts when the target is already gone: it synthesizes the MCP
handshake and serves the tool catalog cached from an earlier connection, so a
client that restarts its MCP process still gets a connected server whose tools
fail with a target-specific message.
"""
import argparse
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import threading
import time

parser = argparse.ArgumentParser()
parser.add_argument("--name", required=True, help="VM / target name used in errors")
parser.add_argument("--transport", choices=["ssh", "exec"], default="ssh")
parser.add_argument("--ssh-port", default="")
parser.add_argument("--key", default="")
parser.add_argument("--known-hosts", default="")
parser.add_argument("--meta", default="", help="VM meta.json; re-read for the SSH port")
parser.add_argument("--platform", choices=["linux", "windows"], default="linux")
parser.add_argument("--task", default="accept")
parser.add_argument("--source", default="")
parser.add_argument("--e2e", default="")
parser.add_argument("--remote-command", required=True)
parser.add_argument("--tools-cache", default="", help="JSON file with the last tools/list result")
args = parser.parse_args()

dead = True
dead_reason = "guest MCP has not started"
tools = None
child = None
ready = False
generation = 0
last_attempt = 0.0
client_protocol = "2025-06-18"
state_lock = threading.Lock()
reconnect_lock = threading.Lock()
send_lock = threading.Lock()
out_lock = threading.Lock()
internal_lock = threading.Lock()
internal_ids = {}
internal_wait = {}


def log(msg):
    print(f"intcad-e2e-mcp-proxy[{args.name}]: {msg}", file=sys.stderr, flush=True)


def write_out(text):
    with out_lock:
        sys.stdout.write(text)
        sys.stdout.flush()


def send(obj):
    write_out(json.dumps(obj, separators=(",", ":")) + "\n")


def load_tools_cache():
    global tools
    if not args.tools_cache or not os.path.isfile(args.tools_cache):
        return
    try:
        with open(args.tools_cache, "r", encoding="utf-8") as f:
            data = json.load(f)
        if isinstance(data, dict):
            data = data.get("tools")
        if isinstance(data, list):
            tools = data
            log(f"loaded {len(tools)} cached tool(s) from {args.tools_cache}")
    except (OSError, ValueError) as e:
        log(f"ignoring tools cache {args.tools_cache}: {e}")


def save_tools_cache(new_tools):
    global tools
    tools = new_tools
    if not args.tools_cache:
        return
    try:
        d = os.path.dirname(args.tools_cache)
        if d:
            os.makedirs(d, exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=d or ".", prefix=".mcp-tools-", suffix=".json")
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump({"tools": new_tools}, f, separators=(",", ":"))
        os.replace(tmp, args.tools_cache)
        log(f"cached {len(new_tools)} tool(s) to {args.tools_cache}")
    except OSError as e:
        log(f"could not save tools cache {args.tools_cache}: {e}")


def mark_dead(reason, proc=None):
    global dead, dead_reason, ready
    with state_lock:
        if proc is not None and proc is not child:
            return
        ready = False
        dead_reason = reason
        if not dead:
            dead = True
            log(f"target {args.name} is unavailable: {reason}; keeping MCP connected")


def mark_ready(proc):
    global dead, dead_reason, ready
    with state_lock:
        if proc is not child:
            return
        dead = False
        dead_reason = ""
        ready = True


def is_dead():
    with state_lock:
        return dead


def current_port():
    if args.meta and os.path.isfile(args.meta):
        try:
            with open(args.meta, "r", encoding="utf-8") as f:
                port = json.load(f).get("ssh_port", "")
            if port:
                return str(port)
        except (OSError, ValueError):
            pass
    return args.ssh_port


def build_command(port):
    if args.transport == "exec":
        return shlex.split(args.remote_command)
    remote = [
        "ssh", "-T", "-p", str(port), "-i", args.key,
        "-o", "IdentitiesOnly=yes", "-o", "BatchMode=yes",
        "-o", "ConnectTimeout=8", "-o", "StrictHostKeyChecking=accept-new",
        "-o", f"UserKnownHostsFile={args.known_hosts}", "-o", "LogLevel=ERROR",
        "intcad@127.0.0.1", args.remote_command,
    ]
    return remote


def forward_stderr(proc):
    if not proc.stderr:
        return
    for line in proc.stderr:
        sys.stderr.write(line)
        sys.stderr.flush()


def read_guest(proc):
    """Forward guest stdout lines, answer internal handshakes and cache tools."""
    if not proc.stdout:
        return
    try:
        for line in proc.stdout:
            if not line:
                break
            stripped = line.strip()
            if not stripped:
                continue
            try:
                obj = json.loads(stripped)
            except ValueError:
                obj = None
            if isinstance(obj, dict):
                rid = obj.get("id")
                waiter = None
                with internal_lock:
                    if rid is not None and rid in internal_ids:
                        waiter = internal_wait.pop(internal_ids.pop(rid), None)
                if waiter is not None:
                    waiter[1]["response"] = obj
                    waiter[0].set()
                    continue
                result = obj.get("result")
                if isinstance(result, dict) and isinstance(result.get("tools"), list):
                    save_tools_cache(result["tools"])
            write_out(line if line.endswith("\n") else line + "\n")
    except (OSError, ValueError) as e:
        mark_dead(f"guest MCP read failed: {e}", proc)
        return
    finally:
        try:
            proc.wait(timeout=2)
        except (subprocess.TimeoutExpired, OSError):
            pass
        mark_dead(f"guest MCP exited with {proc.poll()}", proc)


def watchdog(proc):
    while True:
        with state_lock:
            if proc is not child:
                return
        time.sleep(1.0)
        if proc.poll() is not None:
            mark_dead(f"guest MCP exited with {proc.returncode}", proc)
            return


def internal_request(proc, obj, timeout=8.0):
    rid = obj["id"]
    event = threading.Event()
    box = {"response": None}
    with internal_lock:
        internal_ids[rid] = rid
        internal_wait[rid] = (event, box)
    try:
        with send_lock:
            if not proc.stdin:
                return None
            proc.stdin.write(json.dumps(obj, separators=(",", ":")) + "\n")
            proc.stdin.flush()
        if not event.wait(timeout):
            return None
        return box["response"]
    except (BrokenPipeError, OSError):
        return None
    finally:
        with internal_lock:
            internal_ids.pop(rid, None)
            internal_wait.pop(rid, None)


def handshake(proc):
    rid = f"intcad-proxy-{args.name}-{time.time_ns()}"
    reply = internal_request(proc, {
        "jsonrpc": "2.0", "id": rid, "method": "initialize",
        "params": {
            "protocolVersion": client_protocol,
            "capabilities": {},
            "clientInfo": {"name": "intcad-e2e-mcp-proxy", "version": "1"},
        },
    })
    if not reply or "result" not in reply:
        return False
    try:
        with send_lock:
            if not proc.stdin:
                return False
            proc.stdin.write(json.dumps({
                "jsonrpc": "2.0", "method": "notifications/initialized",
                "params": {},
            }, separators=(",", ":")) + "\n")
            proc.stdin.flush()
    except (BrokenPipeError, OSError):
        return False
    # Refresh the cached catalog on every successful connection.
    tools_reply = internal_request(proc, {
        "jsonrpc": "2.0", "id": rid + "-tools", "method": "tools/list", "params": {},
    })
    if tools_reply and isinstance(tools_reply.get("result"), dict):
        catalog = tools_reply["result"].get("tools")
        if isinstance(catalog, list):
            save_tools_cache(catalog)
    return True


def stop_child():
    global child
    proc = child
    child = None
    if not proc:
        return
    for action in (proc.terminate, proc.kill):
        try:
            if proc.poll() is None:
                action()
                proc.wait(timeout=2)
        except (OSError, subprocess.TimeoutExpired):
            pass


def ensure_child(force=False):
    """Start or restart the guest MCP child. Returns True when it is ready."""
    global child, dead, dead_reason, ready, generation, last_attempt
    with reconnect_lock:
        now = time.time()
        if child is not None and child.poll() is None and ready and not dead:
            return True
        if not force and now - last_attempt < 2.0:
            return False
        last_attempt = now
        stop_child()
        port = current_port()
        if args.transport == "ssh" and not port:
            mark_dead("no VM metadata or SSH port")
            return False
        generation += 1
        cmd = build_command(port)
        try:
            proc = subprocess.Popen(
                cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=subprocess.PIPE, text=True, bufsize=1,
                encoding="utf-8", errors="replace",
            )
        except OSError as e:
            mark_dead(f"could not start guest MCP: {e}")
            return False
        child = proc
        ready = False
        dead = False
        dead_reason = ""
        threading.Thread(target=forward_stderr, args=(proc,), daemon=True).start()
        threading.Thread(target=read_guest, args=(proc,), daemon=True).start()
        threading.Thread(target=watchdog, args=(proc,), daemon=True).start()
        if handshake(proc):
            mark_ready(proc)
            return True
        mark_dead("guest MCP did not complete the MCP handshake", proc)
        return False


def recovery_command():
    e2e = args.e2e or str(Path(__file__).resolve().parent.parent / "bin" / "intcad-e2e")
    source = args.source or "/path/to/IntCAD-worktree"
    base = (f"{shlex.quote(e2e)} --source {shlex.quote(source)} "
            f"--platform {args.platform} --task {shlex.quote(args.task)}")
    return f"cd {shlex.quote(source)} && {base} up && {base} run"


def target_message():
    where = f" on ssh 127.0.0.1:{current_port()}" if current_port() else ""
    return (f"target unavailable: VM {args.name} is not reachable{where}. "
            f"{dead_reason}. Recover with:\n  {recovery_command()}\n"
            "The proxy reconnects on the next tool call after the VM is back. "
            "It never falls back to the host or another task's VM.")


def answer_without_target(req):
    method = req.get("method")
    rid = req.get("id")
    if method == "initialize" and rid is not None:
        params = req.get("params") or {}
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": params.get("protocolVersion", "2025-06-18"),
            "capabilities": {"tools": {"listChanged": False}},
            "serverInfo": {"name": f"intcad-e2e-{args.name}", "version": "proxy"},
        }})
        return
    if rid is None:
        return  # notifications need no response
    if method == "tools/list":
        send({"jsonrpc": "2.0", "id": rid, "result": {"tools": tools or []}})
    elif method == "tools/call":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "content": [{"type": "text", "text": target_message()}],
            "isError": True,
        }})
    elif method in ("resources/list", "resources/templates/list", "prompts/list"):
        key = {"resources/list": "resources",
               "resources/templates/list": "resourceTemplates",
               "prompts/list": "prompts"}[method]
        send({"jsonrpc": "2.0", "id": rid, "result": {key: []}})
    elif method == "ping":
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    else:
        send({"jsonrpc": "2.0", "id": rid, "result": {}})


def forward(req, line):
    method = req.get("method")
    if method == "initialize":
        global client_protocol
        params = req.get("params") or {}
        if params.get("protocolVersion"):
            client_protocol = params["protocolVersion"]
        answer_without_target(req)
        return
    if method == "tools/call":
        if not ensure_child():
            answer_without_target(req)
            return
    elif is_dead() or child is None or child.poll() is not None:
        answer_without_target(req)
        return
    try:
        with send_lock:
            if not child.stdin:
                raise BrokenPipeError("guest stdin closed")
            child.stdin.write(line + "\n")
            child.stdin.flush()
    except (BrokenPipeError, OSError) as e:
        mark_dead(f"guest MCP write failed: {e}", child)
        answer_without_target(req)


def main_loop():
    for raw in sys.stdin:
        line = raw.rstrip("\n")
        if not line.strip():
            continue
        try:
            req = json.loads(line)
        except ValueError:
            write_out(line + "\n")
            continue
        if not isinstance(req, dict):
            continue
        forward(req, line)


load_tools_cache()
ensure_child(force=True)
try:
    main_loop()
finally:
    stop_child()
    sys.exit(0)
