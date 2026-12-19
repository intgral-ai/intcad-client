"""HTTPS-only dependency fetch through one socket; no sandbox host network."""
from __future__ import annotations

import ipaddress
import os
import re
import select
import socket
import socketserver
import subprocess
import sys
import threading
from contextlib import contextmanager

HOSTS = frozenset({"github.com", "index.crates.io", "static.crates.io"})
SOCKET = "/fetch.sock"


def connect_host(line):
    match = re.fullmatch(rb"CONNECT ([a-z0-9.-]+):443 HTTP/1\.[01]\r\n", line)
    host = match[1].decode("ascii") if match else None
    return host if host in HOSTS else None


def public_connection(host):
    for family, kind, protocol, _, addr in socket.getaddrinfo(host, 443, type=socket.SOCK_STREAM):
        ip = ipaddress.ip_address(addr[0])
        if not ip.is_global or ip.is_multicast:
            continue
        sock = socket.socket(family, kind, protocol)
        sock.settimeout(10)
        try:
            sock.connect(addr)
            return sock
        except OSError:
            sock.close()
    raise OSError("no available public HTTPS destination")


def relay(client, peer):
    # CONNECT negotiation and the TLS stream are forwarded without interpreting
    # Cargo/dependency data. Inactivity closes either side of the tunnel.
    client.settimeout(30)
    peer.settimeout(30)
    other = {client: peer, peer: client}
    active = list(other)
    while active:
        ready, _, _ = select.select(active, [], [], 30)
        if not ready:
            return
        for src in ready:
            data = src.recv(65536)
            if data:
                other[src].sendall(data)
            else:
                other[src].shutdown(socket.SHUT_WR)
                active.remove(src)


class Connect(socketserver.StreamRequestHandler):
    def handle(self):
        self.request.settimeout(10)
        try:
            host = connect_host(self.rfile.readline(1024))
            if not host:
                return
            remaining = 8192
            while remaining > 0:
                line = self.rfile.readline(remaining)
                if line == b"\r\n":
                    with public_connection(host) as peer:
                        self.request.sendall(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                        relay(self.request, peer)
                    return
                if not line or not line.endswith(b"\r\n"):
                    return
                remaining -= len(line)
        except OSError:
            return


class Forward(socketserver.BaseRequestHandler):
    def handle(self):
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as peer:
                peer.settimeout(10)
                peer.connect(SOCKET)
                relay(self.request, peer)
        except OSError:
            return


class TCPServer(socketserver.ThreadingTCPServer):
    daemon_threads = True


class UnixServer(socketserver.ThreadingUnixStreamServer):
    def __init__(self, *args):
        self.slots = threading.BoundedSemaphore(32)
        super().__init__(*args)

    def process_request(self, request, address):
        if self.slots.acquire(blocking=False):
            try:
                super().process_request(request, address)
                return
            except BaseException:
                self.slots.release()
                raise
        self.shutdown_request(request)

    def process_request_thread(self, request, address):
        try:
            super().process_request_thread(request, address)
        finally:
            self.slots.release()


@contextmanager
def serving(server):
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield server
    finally:
        server.shutdown()
        thread.join()


@contextmanager
def dependency_proxy(path):
    # Accessible to the separate sandbox account; mounted only during fetch.
    # A closing broker also waits for existing CONNECT handlers to finish.
    with UnixServer(str(path), Connect) as server:
        path.chmod(0o666)
        try:
            with serving(server):
                yield
        finally:
            path.unlink()


def fetch():
    with TCPServer(("127.0.0.1", 0), Forward) as server, serving(server):
        proxy = f"http://127.0.0.1:{server.server_address[1]}"
        env = os.environ | {"CARGO_HTTP_PROXY": proxy, "https_proxy": proxy, "CARGO_NET_GIT_FETCH_WITH_CLI": "true"}
        # cwd has no repository config. Only the admitted manifests/lock are
        # read, and all direct network connections are blocked by the netns.
        return subprocess.run(
            ["/tools/bin/cargo", "fetch", "--locked", "--target", "x86_64-unknown-linux-gnu",
             "--manifest-path", "/src/desktop/Cargo.toml"], env=env, check=False,
        ).returncode


if __name__ == "__main__":
    sys.exit(fetch())
