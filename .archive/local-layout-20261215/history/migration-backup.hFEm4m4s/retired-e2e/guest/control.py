#!/usr/bin/env python3
"""One-shot control-channel client used inside the E2E guest.

Usage: control.py PORT METHOD [JSON_PARAMS]

Reads the launch token the app wrote for PORT and prints the reply line.
"""
import json
import os
import pathlib
import socket
import sys
import time

port = int(sys.argv[1])
method = sys.argv[2]
params = json.loads(sys.argv[3]) if len(sys.argv) > 3 and sys.argv[3] else {}
control_dir = pathlib.Path(os.environ.get("SOLIDCRAFT_CONTROL_DIR", pathlib.Path.home() / ".local/share/solidcraft/control"))
token_path = control_dir / f"{port}.token"

token = None
deadline = time.time() + 30
while time.time() < deadline:
    try:
        token = token_path.read_text().strip()
        if token:
            break
    except OSError:
        pass
    time.sleep(0.2)
if not token:
    print(json.dumps({"ok": False, "error": f"no control token at {token_path}"}))
    sys.exit(2)

request = {"id": 1, "method": method, "params": params, "token": token}
sock = socket.create_connection(("127.0.0.1", port), timeout=30)
sock.sendall((json.dumps(request) + "\n").encode())
buf = b""
while b"\n" not in buf:
    chunk = sock.recv(1 << 16)
    if not chunk:
        break
    buf += chunk
sock.close()
line = buf.split(b"\n", 1)[0].decode(errors="replace")
print(line)
try:
    reply = json.loads(line)
except json.JSONDecodeError:
    sys.exit(1)
sys.exit(0 if reply.get("ok", True) else 1)
