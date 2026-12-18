"""Offline contract for release preflight, signing and publication.

Every fixture is synthetic: a fake GitHub transport in memory, private Git
repositories in a temporary directory and a small fake ``minisign`` program.
No test opens a network connection, reads a real credential, signs with a real
key or publishes a release.
"""

import base64
from contextlib import redirect_stderr, redirect_stdout
from datetime import datetime, timezone
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
import unittest
from types import SimpleNamespace
from unittest.mock import patch
from urllib.error import HTTPError
from urllib.parse import parse_qs, unquote, urlsplit
from urllib.request import ProxyHandler, Request, build_opener
from zipfile import ZIP_DEFLATED, ZipFile

import client_release_contract as contract_module
import flatpak_git
import linux_tarball_workflow as intake
import package_inputs
import real_tools
import release_stage
import release_admission

import release_publish


REPOSITORY = "intgral-ai/intcad-client"
REPOSITORY_ID = 1472230509
DIST_REPO = "intgral-ai/intcad-releases"
ACTOR_ID = "61653609"
RUN_ID = 47414539506
VERSION = "0.1.4"
CALLER_REF = (
    "intgral-ai/intcad-client/.github/workflows/"
    "desktop-release.yml@refs/heads/main")
REAL_KEY = "RWQgCNgtnFd/wqGPboYE79JNUH99+0nCFziK2klQhHlr+K5NRtzGubfs"
SAFE_NOTES = b"# Intcad 0.1.4\n\nLinux, Windows and macOS packages are here.\n"
NOTES_NAME = "release-notes-0.1.4.md"
CONTRACT_RELATIVE = ".github/release-drafts/client_release_formats.v1.json"
LOCK_RELATIVE = ".github/release-drafts/package_tools.lock.json"
POLICY_RELATIVE = ".github/scripts/desktop_build_policy.py"
APPROVALS_RELATIVE = ".github/release-drafts/platform_eligibility_approvals.json"
QUALIFICATION_RELATIVE = ".github/scripts/desktop_build_qualification.json"
VERIFY_RELATIVE = ".github/workflows/verify-release-secrets.yml"
TRUSTED_KEY_RELATIVE = "desktop/crates/ui-egui/src/update/trusted-release-key.pub"
HERE = Path(__file__).resolve().parent
NOW = datetime(2026, 12, 15, 12, 0, tzinfo=timezone.utc)
EXPIRES = "2099-01-01T00:00:00Z"
CLIENT_TOKEN = "synthetic-release-publish-client-token"
WRITE_TOKEN = "synthetic-release-publish-write-token"
INSTALLATION_TOKEN = "synthetic-release-publish-installation-token"
ARTIFACT_TOKEN = "synthetic-release-publish-artifact-token"
SECRET_KEY = "synthetic-minisign-secret-key-fixture"
SECRET_PASSWORD = "synthetic-minisign-password-fixture"


def sha(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def bare_sha(raw):
    return hashlib.sha256(raw).hexdigest()


def git(repo, *args):
    return subprocess.check_output(
        ["git", "-C", str(repo), *args], text=True,
        env={"PATH": os.environ.get("PATH", "/usr/bin:/bin"),
             "HOME": str(Path(repo).parent), "LC_ALL": "C"},
    ).strip()


def init_repo(repo):
    repo.mkdir()
    git(repo, "init", "-q")
    git(repo, "config", "user.name", "Fixture")
    git(repo, "config", "user.email", "fixture@example.invalid")


def commit_all(repo, message):
    git(repo, "add", "-A")
    git(repo, "commit", "-qm", message)
    return git(repo, "rev-parse", "HEAD"), git(repo, "rev-parse", "HEAD^{tree}")


def zip_bytes(members):
    stream = io.BytesIO()
    with ZipFile(stream, "w", compression=ZIP_DEFLATED) as archive:
        for name, content in members.items():
            archive.writestr(name, content)
    return stream.getvalue()


def json_bytes(document):
    return json.dumps(
        document, sort_keys=True, separators=(",", ":"),
    ).encode("utf-8")


class TransportResponse:
    def __init__(self, status, body=b""):
        self.status = status
        self.body = body


class FakeGitHub:
    """In-memory GitHub API transport with fixed routes and scripted failures."""

    def __init__(self):
        self.requests = []
        self.redirect_requests = []
        self.asset_redirect_host = None
        self.scripted = {}
        self.repo = {
            "full_name": DIST_REPO, "visibility": "public",
            "private": False, "default_branch": "main",
        }
        self.installation_repositories = [DIST_REPO]
        self.immutable = (200, {"enabled": False, "enforced_by_owner": False})
        self.environment = {
            "name": "release-signing",
            "deployment_branch_policy": {
                "protected_branches": False,
                "custom_branch_policies": True,
            },
        }
        self.branch_policies = [{"id": 11, "name": "main", "type": "branch"}]
        self.releases = []
        self.tags = {}
        self.next_release_id = 7001
        self.next_asset_id = 8001
        self.latest_release_id = None
        self.artifacts = {}
        self.artifact_bytes = {}
        self.assets = {}
        self.assets_by_release = {}
        self.asset_mutations = {}
        self.corrupt_asset_bytes = {}
        self.deleted = []
        self.deleted_tags = []
        self.draft_creates_tag = False

    def add_published(self, release_id, tag, body=b"notes\n"):
        release = {
            "id": release_id, "tag_name": tag, "target_commitish": "main",
            "name": "Intcad " + tag.removeprefix("v"), "body": body.decode(),
            "draft": False, "prerelease": False,
        }
        self.releases.append(release)
        self.latest_release_id = release_id
        self.tags[tag] = {"type": "commit", "sha": "c" * 40}
        return release

    def script(self, method, route, *actions):
        self.scripted.setdefault((method, route), []).extend(actions)

    def request(self, method, url, headers, *, body=None, body_file=None,
                sink=None, limit=None, timeout=None):
        target = urlsplit(url)
        host = target.hostname
        route = target.path.lstrip("/")
        if target.query:
            route += "?" + target.query
        recorded = {
            "method": method, "host": host, "route": route,
            "headers": dict(headers),
            "body_file": None if body_file is None else str(body_file),
        }
        if headers.get("Content-Type") == "application/json":
            raw = (Path(body_file).read_bytes() if body_file is not None
                   else bytes(body or b""))
            if raw:
                recorded["json"] = json.loads(raw.decode("utf-8"))
        self.requests.append(recorded)
        queued = self.scripted.get((method, route))
        if queued:
            action = queued.pop(0)
            if action == "timeout":
                raise TimeoutError("synthetic timeout")
            if action == "after_create_timeout":
                self._dispatch(method, host, route, headers, body, body_file,
                               sink, limit)
                raise TimeoutError("synthetic lost response")
            if action == "after_create_503":
                self._dispatch(method, host, route, headers, body, body_file,
                               sink, limit)
                return TransportResponse(503, b"")
            return TransportResponse(action, b"")
        return self._dispatch(method, host, route, headers, body, body_file,
                              sink, limit)

    def _dispatch(self, method, host, route, headers, body, body_file, sink,
                  limit):
        if method == "GET" and route.startswith(
                "installation/repositories?per_page=100&page="):
            query = parse_qs(urlsplit(route).query)
            page = int(query.get("page", ["1"])[0])
            rows = self.installation_repositories[
                (page - 1) * 100:page * 100]
            return self._json(200, {
                "total_count": len(self.installation_repositories),
                "repositories": [{"full_name": name} for name in rows],
            })
        if method == "GET" and route == f"repos/{DIST_REPO}":
            return self._json(200, self.repo)
        if method == "GET" and route == f"repos/{DIST_REPO}/immutable-releases":
            status, document = self.immutable
            return self._json(status, document)
        if method == "GET" and route == (
                f"repos/{REPOSITORY}/environments/release-signing"):
            return self._json(200, self.environment)
        prefix = (f"repos/{REPOSITORY}/environments/release-signing/"
                  "deployment-branch-policies")
        if method == "GET" and route.startswith(prefix + "?"):
            query = parse_qs(urlsplit(route).query)
            page = int(query.get("page", ["1"])[0])
            rows = self.branch_policies if page == 1 else []
            return self._json(200, {
                "total_count": len(self.branch_policies),
                "branch_policies": rows,
            })
        prefix = f"repos/{DIST_REPO}/git/ref/tags/"
        if method == "GET" and route.startswith(prefix):
            tag = unquote(route[len(prefix):])
            if tag not in self.tags:
                return TransportResponse(404, b'{"message":"Not Found"}')
            entry = self.tags[tag]
            return self._json(200, {
                "ref": f"refs/tags/{tag}",
                "object": {"type": entry["type"], "sha": entry["sha"]},
            })
        refs_prefix = f"repos/{DIST_REPO}/git/refs/tags/"
        if method == "DELETE" and route.startswith(refs_prefix):
            tag = unquote(route[len(refs_prefix):])
            if tag not in self.tags:
                return TransportResponse(404, b'{"message":"Not Found"}')
            del self.tags[tag]
            self.deleted_tags.append(tag)
            return TransportResponse(204, b"")
        if method == "GET" and route == f"repos/{DIST_REPO}/releases/latest":
            release = self._release_by_id(self.latest_release_id)
            if release is None or release["draft"]:
                return TransportResponse(404, b'{"message":"Not Found"}')
            return self._json(200, self._release_json(release))
        if method == "GET" and route.startswith(f"repos/{DIST_REPO}/releases?"):
            query = parse_qs(urlsplit(route).query)
            page = int(query.get("page", ["1"])[0])
            # GitHub lists draft releases only to callers with push access.
            if headers.get("Authorization") is None:
                visible = [r for r in self.releases if r["draft"] is not True]
            else:
                visible = list(self.releases)
            rows = ([self._release_json(r) for r in visible]
                    if page == 1 else [])
            return self._json(200, rows)
        if method == "POST" and route == f"repos/{DIST_REPO}/releases":
            document = self._read_json(body, body_file)
            if (not isinstance(document, dict)
                    or type(document.get("draft")) is not bool):
                return self._json(422, {"message": "invalid"})
            release_id = self.next_release_id
            self.next_release_id += 1
            release = {
                "id": release_id,
                "tag_name": document.get("tag_name"),
                "target_commitish": document.get("target_commitish"),
                "name": document.get("name"),
                "body": document.get("body"),
                "draft": document.get("draft"),
                "prerelease": document.get("prerelease"),
            }
            self.releases.append(release)
            self.assets_by_release[release_id] = []
            if (release["draft"] is True and self.draft_creates_tag
                    and release["tag_name"] not in self.tags):
                self.tags[release["tag_name"]] = {
                    "type": "commit", "sha": "d" * 40}
            return self._json(201, self._release_json(release))
        release_prefix = f"repos/{DIST_REPO}/releases/"
        if method == "GET" and route.startswith(release_prefix) \
                and "/" not in route[len(release_prefix):] \
                and route != f"repos/{DIST_REPO}/releases/latest":
            release_id = int(route[len(release_prefix):])
            release = self._release_by_id(release_id)
            if release is None:
                return TransportResponse(404, b'{"message":"Not Found"}')
            return self._json(200, self._release_json(release))
        if method == "PATCH" and route.startswith(release_prefix) \
                and "/" not in route[len(release_prefix):]:
            release_id = int(route[len(release_prefix):])
            release = self._release_by_id(release_id)
            if release is None:
                return TransportResponse(404)
            document = self._read_json(body, body_file)
            release["draft"] = document.get("draft", release["draft"])
            for key in ("name", "body", "target_commitish"):
                if key in document:
                    release[key] = document[key]
            if document.get("make_latest") == "true":
                self.latest_release_id = release_id
            if release["draft"] is False:
                tag = release["tag_name"]
                self.tags[tag] = {"type": "commit", "sha": "b" * 40}
            return self._json(200, self._release_json(release))
        if method == "DELETE" and route.startswith(release_prefix) \
                and "/" not in route[len(release_prefix):]:
            release_id = int(route[len(release_prefix):])
            release = self._release_by_id(release_id)
            if release is None:
                return TransportResponse(404)
            if release["draft"] is not True:
                return self._json(422, {"message": "not a draft"})
            self.releases.remove(release)
            self.deleted.append(release_id)
            return TransportResponse(204, b"")
        if method == "GET" and route.startswith(release_prefix) \
                and route[len(release_prefix):].endswith("/assets?per_page=100&page=1"):
            release_id = int(route[len(release_prefix):].split("/", 1)[0])
            if self._release_by_id(release_id) is None:
                return TransportResponse(404)
            rows = [
                self._asset_json(self.assets[asset_id])
                for asset_id in self.assets_by_release.get(release_id, [])
            ]
            return self._json(200, rows)
        if method == "POST" and host == "uploads.github.com" \
                and route.startswith(release_prefix) \
                and "/assets?" in route:
            head, query = route.split("/assets?", 1)
            release_id = int(head[len(release_prefix):])
            if self._release_by_id(release_id) is None:
                return TransportResponse(404)
            name = unquote(parse_qs(query).get("name", [""])[0])
            data = self._read_bytes(body, body_file)
            asset_id = self.next_asset_id
            self.next_asset_id += 1
            asset = {
                "id": asset_id, "name": name, "size": len(data),
                "digest": sha(data), "state": "uploaded", "bytes": data,
            }
            self.assets[asset_id] = asset
            self.assets_by_release[release_id].append(asset_id)
            return self._json(201, self._asset_json(asset))
        asset_prefix = f"repos/{DIST_REPO}/releases/assets/"
        if method == "GET" and route.startswith(asset_prefix):
            asset_id = int(route[len(asset_prefix):])
            asset = self.assets.get(asset_id)
            if asset is None:
                return TransportResponse(404)
            if headers.get("Accept") != "application/octet-stream":
                return self._json(200, self._asset_json(asset))
            if self.asset_redirect_host:
                location = (f"https://{self.asset_redirect_host}/"
                            f"release-assets/{asset_id}")
                original = Request("https://api.github.com/" + route,
                                   headers=headers)
                redirected = release_publish._ReleaseAssetRedirect(
                ).redirect_request(
                    original, None, 302, "Found", {}, location)
                self.redirect_requests.append({
                    "host": self.asset_redirect_host,
                    "route": route,
                    "headers": dict(redirected.headers),
                })
            data = self.corrupt_asset_bytes.get(asset["name"], asset["bytes"])
            if sink is not None:
                sink.write(data)
                return TransportResponse(200, b"")
            return TransportResponse(200, data)
        client_actions = f"repos/{REPOSITORY}/actions/"
        if method == "GET" and route.startswith(
                client_actions + "runs/") and "/artifacts?" in route:
            query = parse_qs(urlsplit(route).query)
            page = int(query.get("page", ["1"])[0])
            records = list(self.artifacts.values()) if page == 1 else []
            return self._json(200, {
                "total_count": len(self.artifacts), "artifacts": records,
            })
        if method == "GET" and route.startswith(client_actions + "artifacts/"):
            tail = route[len(client_actions + "artifacts/"):]
            if tail.endswith("/zip"):
                artifact_id = int(tail[:-4])
                if artifact_id not in self.artifact_bytes:
                    return TransportResponse(404)
                data = self.artifact_bytes[artifact_id]
                if sink is not None:
                    sink.write(data)
                    return TransportResponse(200, b"")
                return TransportResponse(200, data)
            artifact_id = int(tail)
            if artifact_id not in self.artifacts:
                return TransportResponse(404)
            return self._json(200, self.artifacts[artifact_id])
        return self._json(404, {"message": "route not found"})

    def _release_by_id(self, release_id):
        for release in self.releases:
            if release["id"] == release_id:
                return release
        return None

    def _release_json(self, release):
        return {
            "id": release["id"], "tag_name": release["tag_name"],
            "target_commitish": release["target_commitish"],
            "name": release["name"], "body": release["body"],
            "draft": release["draft"], "prerelease": release["prerelease"],
            "assets": [
                self._asset_json(self.assets[asset_id])
                for asset_id in self.assets_by_release.get(release["id"], [])
            ],
        }

    def _asset_json(self, asset):
        document = {
            "id": asset["id"], "name": asset["name"],
            "size": asset["size"], "digest": asset["digest"],
            "state": asset["state"],
        }
        override = self.asset_mutations.get(asset["name"], {})
        document.update(override)
        if "digest" in override:
            document.setdefault("digest", override["digest"])
        return document

    def _read_json(self, body, body_file):
        raw = self._read_bytes(body, body_file)
        return json.loads(raw.decode("utf-8"))

    @staticmethod
    def _read_bytes(body, body_file):
        if body_file is not None:
            return Path(body_file).read_bytes()
        return bytes(body or b"")

    @staticmethod
    def _json(status, document):
        if not isinstance(document, bytes):
            document = json.dumps(
                document, sort_keys=True, separators=(",", ":"),
            ).encode("utf-8")
        return TransportResponse(status, document)


def create_fake_minisign(directory, key_id_bytes):
    program = directory / "fake-minisign.py"
    mode_file = directory / "minisign-mode.txt"
    log_file = directory / "minisign-log.json"
    mode_file.write_text("ok\n", encoding="utf-8")
    log_file.write_text("[]\n", encoding="utf-8")
    key_id = base64.b64encode(key_id_bytes).decode("ascii")
    program.write_text(
        f"#!{sys.executable}\n"
        "import base64, json, os, sys\n"
        "from pathlib import Path\n"
        f"MODE = Path({str(mode_file)!r})\n"
        f"LOG = Path({str(log_file)!r})\n"
        f"KEY_ID = base64.b64decode({key_id!r})\n"
        "args = sys.argv[1:]\n"
        "mode = MODE.read_text(encoding='utf-8').strip()\n"
        "entries = json.loads(LOG.read_text(encoding='utf-8'))\n"
        "entries.append({'args': [a for a in args if 'secret' not in a],\n"
        "                'env': sorted(os.environ)})\n"
        "LOG.write_text(json.dumps(entries), encoding='utf-8')\n"
        "stdin = sys.stdin.buffer.read() if '-S' in args else b''\n"
        "if '-S' in args:\n"
        "    if mode == 'require_stdin' and not stdin:\n"
        "        raise SystemExit(3)\n"
        "    key = args[args.index('-s') + 1]\n"
        "    message = args[args.index('-m') + 1]\n"
        "    signature = args[args.index('-x') + 1]\n"
        "    comment = args[args.index('-t') + 1]\n"
        "    if mode == 'sign_fail':\n"
        "        raise SystemExit(1)\n"
        "    key_id = KEY_ID\n"
        "    if mode == 'bad_keyid':\n"
        "        key_id = bytes([KEY_ID[0] ^ 1]) + KEY_ID[1:]\n"
        "    body = b'ED' + key_id + b'S' * 64\n"
        "    if mode == 'bad_length':\n"
        "        body = body[:-1]\n"
        "    trusted = comment if mode != 'bad_comment' else 'Intcad v9.9.9'\n"
        "    lines = [\n"
        "        'untrusted comment: signature from minisign secret key',\n"
        "        base64.b64encode(body).decode('ascii'),\n"
        "        'trusted comment: ' + trusted,\n"
        "        base64.b64encode(b'G' * 64).decode('ascii'),\n"
        "    ]\n"
        "    Path(signature).write_text('\\n'.join(lines) + '\\n', encoding='utf-8')\n"
        "    raise SystemExit(0)\n"
        "if '-V' in args:\n"
        "    if mode in ('verify_fail', 'bad_comment', 'bad_keyid', 'bad_length'):\n"
        "        raise SystemExit(1)\n"
        "    message = Path(args[args.index('-m') + 1])\n"
        "    signature = Path(args[args.index('-x') + 1])\n"
        "    if not message.is_file() or not signature.is_file():\n"
        "        raise SystemExit(2)\n"
        "    raise SystemExit(0)\n"
        "raise SystemExit(4)\n",
        encoding="utf-8",
    )
    program.chmod(0o755)
    return program, mode_file, log_file


class ReleasePublishFixture(unittest.TestCase):
    """A complete synthetic release run, control checkout and candidate."""

    public_key = REAL_KEY

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.contract_raw = (HERE / "client_release_formats.v1.json").read_bytes()
        self.contract = contract_module.load_contract(self.contract_raw)
        self.lock_raw = (HERE / "package_tools.lock.json").read_bytes()
        self.runner_temp = self.directory / "runner"
        self.runner_temp.mkdir()
        self.github_output = self.directory / "github-output"
        self.github_output.write_text("", encoding="utf-8")
        self._build_candidate()
        self._build_control()
        self._build_manifest()
        self.fake = FakeGitHub()
        self.fake.add_published(6001, "v0.1.3")
        self.fake.artifacts = {
            artifact_id: record for artifact_id, record in self.records.items()
        }
        self.fake.artifact_bytes = dict(self.artifact_zip_bytes)
        self.sleeps = []
        key = base64.b64decode(self.public_key)
        self.minisign, self.minisign_mode, self.minisign_log = (
            create_fake_minisign(self.directory, key[2:10]))
        self.minisign_mode.write_text("ok\n", encoding="utf-8")

    def _build_candidate(self):
        self.candidate = self.directory / "candidate"
        init_repo(self.candidate)
        (self.candidate / "desktop").mkdir(parents=True)
        (self.candidate / "desktop/Cargo.lock").write_bytes(b"version = 4\n")
        (self.candidate / "docs").mkdir()
        (self.candidate / "docs" / NOTES_NAME).write_bytes(SAFE_NOTES)
        key_path = self.candidate / TRUSTED_KEY_RELATIVE
        key_path.parent.mkdir(parents=True)
        key_path.write_text(self.public_key + "\n", encoding="ascii")
        self.source_revision, self.source_tree = commit_all(
            self.candidate, "fixture candidate")
        self.lock_digest = bare_sha(
            (self.candidate / "desktop/Cargo.lock").read_bytes())
        self.epoch = int(git(
            self.candidate, "show", "-s", "--format=%ct", self.source_revision))
        # A deterministic synthetic committer time is not needed; the control
        # admission fixture validates the commit's actual committer time.

    def _build_control(self):
        self.control = self.directory / "control"
        init_repo(self.control)
        qualification_raw = b'{"fixture":"qualification","runAttempt":1}\n'
        files = {
            CONTRACT_RELATIVE: self.contract_raw,
            LOCK_RELATIVE: self.lock_raw,
            QUALIFICATION_RELATIVE: qualification_raw,
            VERIFY_RELATIVE: (
                "name: Verify release signing secrets\n"
                "jobs:\n"
                "  verify:\n"
                "    env:\n"
                "      TRUSTED_RELEASE_KEY: " + self.public_key + "\n"
            ).encode("ascii"),
            POLICY_RELATIVE: (
                'SOURCE_REF = "refs/heads/fixture-release"\n'
                f'SOURCE_COMMIT = "{self.source_revision}"\n'
                f'SOURCE_TREE = "{self.source_tree}"\n'
                f'LOCK_SHA256 = "{self.lock_digest}"\n'
                f'ENGINE_REV = "{"e" * 40}"\n'
                "QUALIFICATION_RUN = 123\n"
                "QUALIFICATION_ATTEMPT = 1\n"
                "QUALIFICATION_ARTIFACT = 456\n"
                f'QUALIFICATION_SHA256 = "{bare_sha(qualification_raw)}"\n'
            ).encode("ascii"),
            APPROVALS_RELATIVE: json_bytes({
                "schemaVersion": 1,
                "kind": "intcad-client-platform-eligibility-approvals",
                "approvals": [{
                    "source": {
                        "ref": "refs/heads/fixture-release",
                        "revision": self.source_revision,
                        "tree": self.source_tree,
                        "lockSha256": "sha256:" + self.lock_digest,
                    },
                    "release": {
                        "version": VERSION,
                        "contractSha256": sha(self.contract_raw),
                    },
                    "platform": {
                        "workflowId": 1, "gateJobId": 2, "artifactId": 3,
                        "archiveSha256": sha(b"fixture archive"),
                        "record": {
                            "controlSha": "a" * 40, "runId": 4,
                            "policySha256": "b" * 64,
                            "sourceRevision": "e" * 40,
                            "sourceTree": "f" * 40,
                            "sourceLockSha256": "c" * 64,
                            "recordSha256": sha(b"fixture record"),
                        },
                    },
                }],
            }),
        }
        for relative, raw in files.items():
            path = self.control / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        self.workflow_sha, _ = commit_all(self.control, "fixture control")

    def _build_manifest(self):
        self.package_bytes = {
            row.format: f"fixture package {row.format}\n".encode("ascii")
            for row in self.contract.rows
        }
        self.package_names = {
            row.format: row.asset.replace("{version}", VERSION)
            for row in self.contract.rows
        }
        self.alias_names = dict(release_stage.CANONICAL_ALIASES)
        self.zsync_name = self.package_names["appimage"] + ".zsync"
        self.git_name = f"{flatpak_git.SOURCE_ROOT}.tar.xz"
        zip_bytes_by_id = {}
        records = {}
        artifact_meta = {}
        next_id = 8101
        for spec in release_stage.PACKAGE_LANES:
            format_name = spec["format"]
            artifact_id = next_id
            next_id += 1
            name = self.package_names[format_name]
            members = {name: self.package_bytes[format_name]}
            if spec["tar"]:
                members["tar-handoff.json"] = b"{}\n"
            archive = zip_bytes(members)
            zip_bytes_by_id[artifact_id] = archive
            artifact_meta[format_name] = {
                "name": spec["artifact"], "id": artifact_id,
                "digest": sha(archive),
            }
            records[artifact_id] = self._artifact_record(
                artifact_id, spec["artifact"], archive)
        zsync_bytes = b"fixture zsync\n"
        zsync_archive = zip_bytes({self.zsync_name: zsync_bytes})
        zsync_id = next_id
        next_id += 1
        zip_bytes_by_id[zsync_id] = zsync_archive
        zsync_meta = {
            "name": "intcad-linux-appimage-zsync", "id": zsync_id,
            "digest": sha(zsync_archive),
        }
        records[zsync_id] = self._artifact_record(
            zsync_id, "intcad-linux-appimage-zsync", zsync_archive)
        git_bytes = b"fixture git source\n"
        git_archive = zip_bytes({self.git_name: git_bytes})
        git_id = next_id
        next_id += 1
        zip_bytes_by_id[git_id] = git_archive
        git_meta = {
            "name": "intcad-git-source", "id": git_id,
            "digest": sha(git_archive),
        }
        records[git_id] = self._artifact_record(
            git_id, "intcad-git-source", git_archive)
        files = []
        for spec in release_stage.PACKAGE_LANES:
            format_name = spec["format"]
            package_name = self.package_names[format_name]
            content = self.package_bytes[format_name]
            files.append(self._manifest_entry(
                package_name, content, "package", artifact_meta[format_name],
                package_name))
        for alias, format_name in self.alias_names.items():
            package_name = self.package_names[format_name]
            content = self.package_bytes[format_name]
            files.append(self._manifest_entry(
                alias, content, "alias", artifact_meta[format_name],
                package_name))
        files.append(self._manifest_entry(
            self.zsync_name, zsync_bytes, "zsync", zsync_meta,
            self.zsync_name))
        files.append(self._manifest_entry(
            self.git_name, git_bytes, "source", git_meta, self.git_name))
        files.sort(key=lambda row: row["name"])
        self.manifest_document = {
            "schemaVersion": 1,
            "kind": "intcad-client-release-manifest",
            "run": {
                "id": RUN_ID, "attempt": 1, "workflowSha": self.workflow_sha,
            },
            "bindingSha256": self.binding_sha(),
            "version": VERSION,
            "source": {
                "revision": self.source_revision,
                "tree": self.source_tree,
                "lockSha256": "sha256:" + self.lock_digest,
            },
            "sourceDateEpoch": self.epoch,
            "files": files,
        }
        manifest_raw = json_bytes(self.manifest_document) + b"\n"
        entries = {row["name"]: row["sha256"] for row in files}
        self.sums_raw = release_stage._build_checksum_list(entries)
        self.manifest_raw = manifest_raw
        self.manifest_sha256 = sha(manifest_raw)
        manifest_archive = zip_bytes({
            "manifest.json": manifest_raw,
            "SHA256SUMS": self.sums_raw,
            "SHA256SUMS.txt": self.sums_raw,
            NOTES_NAME: SAFE_NOTES,
        })
        manifest_id = 9001
        self.manifest_artifact_id = manifest_id
        self.manifest_archive_digest = sha(manifest_archive)
        zip_bytes_by_id[manifest_id] = manifest_archive
        records[manifest_id] = self._artifact_record(
            manifest_id, "intcad-release-manifest", manifest_archive)
        self.artifact_zip_bytes = zip_bytes_by_id
        self.records = records

    def _artifact_record(self, artifact_id, name, archive):
        return {
            "id": artifact_id, "name": name, "expired": False,
            "size_in_bytes": len(archive), "digest": sha(archive),
            "expires_at": EXPIRES,
            "workflow_run": {
                "id": RUN_ID, "repository_id": REPOSITORY_ID,
                "head_repository_id": REPOSITORY_ID, "head_branch": "main",
                "head_sha": self.workflow_sha,
            },
        }

    def binding_sha(self):
        binding = self.expected_binding()
        return sha(json_bytes(binding))

    def expected_binding(self):
        return {
            "repositoryId": REPOSITORY_ID,
            "runId": RUN_ID,
            "runAttempt": 1,
            "workflowSha": self.workflow_sha,
            "version": VERSION,
            "sourceRef": "refs/heads/fixture-release",
            "sourceRevision": self.source_revision,
            "sourceTree": self.source_tree,
            "lockSha256": "sha256:" + self.lock_digest,
            "qualificationSha256": sha(b"fixture record"),
            "contractSha256": sha(self.contract_raw),
        }

    @staticmethod
    def _manifest_entry(name, content, role, artifact, member):
        return {
            "name": name, "bytes": len(content), "sha256": sha(content),
            "role": role,
            "sourceArtifact": {
                "name": artifact["name"], "artifactId": artifact["id"],
                "outerDigest": artifact["digest"], "member": member,
            },
        }

    def base_env(self):
        return {
            "GITHUB_RUN_ID": str(RUN_ID),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": self.workflow_sha,
            "GITHUB_WORKFLOW_REF": CALLER_REF,
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_REPOSITORY": REPOSITORY,
            "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_ACTOR_ID": ACTOR_ID,
            "RUNNER_TEMP": str(self.runner_temp),
            "GITHUB_OUTPUT": str(self.github_output),
            "INTCAD_RELEASE_PUBLISH_CONTROL": str(self.control),
            "INTCAD_RELEASE_PUBLISH_CANDIDATE": str(self.candidate),
            "INTCAD_RELEASE_PUBLISH_VERSION": VERSION,
            "INTCAD_RELEASE_PUBLISH_SOURCE_REVISION": self.source_revision,
            "INTCAD_RELEASE_PUBLISH_MANIFEST_ARTIFACT_ID":
                str(self.manifest_artifact_id),
            "INTCAD_RELEASE_PUBLISH_MANIFEST_ARCHIVE_SHA256":
                self.manifest_archive_digest,
            "INTCAD_RELEASE_PUBLISH_MANIFEST_SHA256": self.manifest_sha256,
        }

    def preflight_env(self):
        env = self.base_env()
        env["INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN"] = CLIENT_TOKEN
        return env

    def prepare_env(self):
        env = self.base_env()
        env["INTCAD_RELEASE_PUBLISH_ARTIFACT_TOKEN"] = ARTIFACT_TOKEN
        return env

    def sign_env(self):
        env = self.base_env()
        env["MINISIGN_SECRET_KEY"] = SECRET_KEY
        env["MINISIGN_PASSWORD"] = SECRET_PASSWORD
        return env

    def publish_env(self):
        env = self.base_env()
        env["INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN"] = CLIENT_TOKEN
        env["INTCAD_RELEASE_PUBLISH_INSTALLATION_TOKEN"] = INSTALLATION_TOKEN
        env["INTCAD_RELEASE_PUBLISH_WRITE_TOKEN"] = WRITE_TOKEN
        return env

    def cleanup_env(self):
        env = self.base_env()
        env["INTCAD_RELEASE_PUBLISH_WRITE_TOKEN"] = WRITE_TOKEN
        return env

    def work_root(self):
        return self.runner_temp / "intcad-release-publish"

    def prepare(self):
        return release_publish.prepare_from_environment(
            self.prepare_env(), transport=self.fake, sleep=self.sleeps.append)

    def sign(self):
        return release_publish.sign_from_environment(
            self.sign_env(), minisign_path=self.minisign,
            sleep=self.sleeps.append)

    def publish(self):
        return release_publish.publish_from_environment(
            self.publish_env(), transport=self.fake,
            minisign_path=self.minisign, sleep=self.sleeps.append)

    def happy_prepare_sign(self):
        self.prepare()
        self.sign()


class PreflightTests(ReleasePublishFixture):
    def preflight(self):
        return release_publish.preflight_from_environment(
            self.preflight_env(), transport=self.fake, sleep=self.sleeps.append)

    def test_positive_preflight_records_checks_and_outputs(self):
        result = self.preflight()
        self.assertEqual(result["passed"], True)
        self.assertEqual(result["version"], VERSION)
        self.assertEqual(result["latest_release_tag"], "v0.1.3")
        self.assertEqual(result["immutable_releases"], "unknown")
        self.assertTrue(result["immutable_warning"])
        output = self.github_output.read_text(encoding="utf-8")
        self.assertEqual(output, (
            "passed=true\n"
            "version=0.1.4\n"
            "latest_release_tag=v0.1.3\n"
            "immutable_releases=unknown\n"
            "release_listing_response_bytes="
            + str(result["release_listing_response_bytes"]) + "\n"
        ))
        # Distribution reads are anonymous; the Client environment check uses
        # github.token; preflight never calls the installation or immutable API.
        dist_requests = [
            request for request in self.fake.requests
            if request["route"].startswith(f"repos/{DIST_REPO}")
        ]
        self.assertTrue(dist_requests)
        self.assertTrue(all(
            request["headers"].get("Authorization") is None
            for request in dist_requests))
        client_requests = [
            request for request in self.fake.requests
            if request["route"].startswith(
                f"repos/{REPOSITORY}/environments/")
        ]
        self.assertTrue(client_requests)
        self.assertTrue(all(
            request["headers"].get("Authorization") == "Bearer " + CLIENT_TOKEN
            for request in client_requests))
        self.assertFalse(any(
            request["route"].startswith("installation/")
            or request["route"] == f"repos/{DIST_REPO}/immutable-releases"
            for request in self.fake.requests))

    def test_preflight_refuses_private_or_other_branch_repository(self):
        for label, changes in {
            "private": {"private": True},
            "visibility internal": {"visibility": "internal"},
            "default branch develop": {"default_branch": "develop"},
            "other repository": {"full_name": "intgral-ai/other"},
        }.items():
            with self.subTest(case=label):
                self.fake.repo = {
                    "full_name": DIST_REPO, "visibility": "public",
                    "private": False, "default_branch": "main",
                }
                self.fake.repo.update(changes)
                with self.assertRaises(release_publish.Refused):
                    self.preflight()

    def test_preflight_refuses_existing_published_release_or_tag(self):
        self.fake.add_published(6002, "v" + VERSION)
        with self.assertRaises(release_publish.Refused):
            self.preflight()
        self.fake.releases = [
            r for r in self.fake.releases if r["id"] != 6002
        ]
        self.fake.tags["v" + VERSION] = {"type": "commit", "sha": "d" * 40}
        with self.assertRaises(release_publish.Refused):
            self.preflight()

    def test_preflight_refuses_non_newer_version(self):
        self.fake.releases = []
        self.fake.tags = {}
        for latest in ("v0.1.4", "v0.2.0"):
            with self.subTest(latest=latest):
                self.fake.releases = []
                self.fake.tags = {}
                self.fake.add_published(6100, latest)
                with self.assertRaises(release_publish.Refused):
                    self.preflight()
        # A prerelease latest is older than the stable release.
        self.fake.releases = []
        self.fake.tags = {}
        self.fake.add_published(6101, "v0.1.4-rc.1")
        self.assertEqual(self.preflight()["passed"], True)

    def test_preflight_requires_exact_release_signing_main_branch_policy(self):
        for label, (environment, policies) in {
            "protected branches": (
                {"name": "release-signing",
                 "deployment_branch_policy": {
                     "protected_branches": True,
                     "custom_branch_policies": False}},
                [{"id": 11, "name": "main", "type": "branch"}]),
            "extra branch": (
                self.fake.environment,
                [{"id": 11, "name": "main", "type": "branch"},
                 {"id": 12, "name": "release", "type": "branch"}]),
            "tag policy": (
                self.fake.environment,
                [{"id": 11, "name": "main", "type": "tag"}]),
            "empty": (self.fake.environment, []),
        }.items():

            with self.subTest(case=label):
                self.fake.environment = environment
                self.fake.branch_policies = policies
                with self.assertRaises(release_publish.Refused):
                    self.preflight()

    def test_preflight_does_not_check_installation_or_immutable_api(self):
        self.fake.installation_repositories = [
            DIST_REPO, "intgral-ai/intcad-client"]
        result = self.preflight()
        self.assertEqual(result["passed"], True)
        self.assertEqual(result["immutable_releases"], "unknown")
        self.assertTrue(result["immutable_warning"])
        self.assertFalse(any(
            request["route"].startswith("installation/")
            or request["route"].endswith("/immutable-releases")
            for request in self.fake.requests))

    def test_preflight_checks_client_environment_with_client_token(self):
        self.fake.environment = {"name": "other"}
        with self.assertRaises(release_publish.Refused):
            self.preflight()
        environment_request = next(
            request for request in self.fake.requests
            if request["route"] == (
                f"repos/{REPOSITORY}/environments/release-signing"))
        self.assertEqual(environment_request["headers"].get("Authorization"),
                         "Bearer " + CLIENT_TOKEN)
        self.assertFalse(any(
            request["route"].startswith(
                f"repos/{DIST_REPO}/environments/")
            or request["route"].startswith(
                f"repos/{DIST_REPO}/immutable-releases")
            for request in self.fake.requests))

    def test_preflight_refuses_missing_latest_release(self):
        self.fake.releases = []
        self.fake.tags = {}
        self.fake.latest_release_id = None
        with self.assertRaises(release_publish.Refused):
            self.preflight()

    def test_preflight_retries_5xx_and_timeout_but_not_4xx(self):
        route = f"repos/{DIST_REPO}"
        self.fake.script("GET", route, 503, "timeout")
        result = self.preflight()
        self.assertEqual(result["passed"], True)
        attempts = [r for r in self.fake.requests if r["route"] == route]
        self.assertEqual(len(attempts), 3)
        self.assertEqual(len(self.sleeps), 2)
        self.assertTrue(self.sleeps[0] > 0 and self.sleeps[1] >= self.sleeps[0])
        self.sleeps.clear()
        self.fake.requests.clear()
        self.fake.script("GET", route, 403)
        with self.assertRaises(release_publish.Refused):
            self.preflight()
        attempts = [r for r in self.fake.requests if r["route"] == route]
        self.assertEqual(len(attempts), 1)
        self.assertEqual(self.sleeps, [])
        # Three retries after the initial request, then refusal.
        self.fake.requests.clear()
        self.fake.script("GET", route, 503, 503, 503, 503)
        with self.assertRaises(release_publish.Refused):
            self.preflight()
        self.assertEqual(
            len([r for r in self.fake.requests if r["route"] == route]), 4)

    def test_preflight_client_version_comparison_matches_updater_rules(self):
        self.assertTrue(release_publish.is_newer("v0.1.4", "v0.1.3"))
        self.assertFalse(release_publish.is_newer("v0.1.4", "v0.1.4"))
        self.assertFalse(release_publish.is_newer("v0.1.3", "v0.1.4"))
        self.assertFalse(release_publish.is_newer("v0.1.4-rc.1", "v0.1.3"))
        self.assertTrue(release_publish.is_newer("v0.1.4", "v0.1.4-rc.1"))
        self.assertFalse(release_publish.is_newer(
            "v0.1.4", "v0.1.4-nightly.20261215.36.1"))
        self.assertTrue(release_publish.is_newer(
            "v0.1.5", "v0.1.4-nightly.20261215.36.1"))
        self.assertFalse(release_publish.is_newer("v0.1.4", "not a version"))
        self.assertTrue(release_publish.is_newer("v0.2.0", "v0.1.4+build.9"))
        # semver 1.0.28 Version Ord compares build metadata after pre, while
        # comparable(current) clears the current build metadata.
        self.assertTrue(release_publish.is_newer("v0.1.4+build.9", "v0.1.4"))
        self.assertFalse(release_publish.is_newer("v0.1.4", "v0.1.4+build.9"))
        self.assertTrue(release_publish.is_newer("v0.1.4+0", "v0.1.4"))
        max64 = str(2 ** 64 - 1)
        over = str(2 ** 64)
        self.assertTrue(release_publish.is_newer(
            f"v{max64}.0.0", "v0.1.3"))
        self.assertFalse(release_publish.is_newer(
            f"v{max64}.0.0", f"v{max64}.0.0"))
        self.assertFalse(release_publish.is_newer(f"v{over}.0.0", "v0.1.3"))
        self.assertFalse(release_publish.is_newer(f"v0.{over}.0", "v0.1.3"))
        self.assertFalse(release_publish.is_newer(f"v0.0.{over}", "v0.1.3"))
        self.assertFalse(release_publish.is_newer("v0.1.3", f"v{over}.0.0"))
        self.assertTrue(release_publish.is_newer(
            "v0.1.4", "v0.1.4-rc." + "9" * 100))
        # semver crate Order on prerelease/build identifiers.
        parse = release_publish._parse_version
        compare = release_publish._compare_versions
        self.assertLess(compare(parse("0.1.0-alpha.2"), parse("0.1.0-alpha.10")), 0)
        self.assertLess(compare(parse("0.1.0-rc." + "9" * 100),
                                parse("0.1.0-rc." + "1" + "0" * 100)), 0)
        self.assertLess(compare(parse("0.1.0+0"), parse("0.1.0+00")), 0)
        self.assertLess(compare(parse("0.1.0+00"), parse("0.1.0+1")), 0)
        self.assertLess(compare(parse("0.1.0+1"), parse("0.1.0+01")), 0)
        self.assertLess(compare(parse("0.1.0+01"), parse("0.1.0+2")), 0)
        self.assertLess(compare(parse("0.1.0+2"), parse("0.1.0+10")), 0)
        self.assertGreater(compare(parse("0.1.0+a"), parse("0.1.0")), 0)


class PrepareTests(ReleasePublishFixture):
    def test_prepare_downloads_by_id_digest_and_rebuilds_exact_folder(self):
        env = self.prepare_env()
        state = release_publish.prepare_from_environment(
            env, transport=self.fake, sleep=self.sleeps.append)
        self.assertEqual(state["version"], VERSION)
        self.assertEqual(state["manifestSha256"], self.manifest_sha256)
        publish = self.work_root() / "publish"
        names = {path.name for path in publish.iterdir()}
        self.assertEqual(len(names), 17)
        self.assertTrue(set(self.package_names.values()) <= names)
        self.assertTrue(set(self.alias_names) <= names)
        self.assertIn(self.zsync_name, names)
        self.assertIn(self.git_name, names)
        self.assertEqual(
            (publish / "SHA256SUMS").read_bytes(), self.sums_raw)
        self.assertEqual(
            (publish / "SHA256SUMS.txt").read_bytes(), self.sums_raw)
        for row in self.manifest_document["files"]:
            path = publish / row["name"]
            self.assertEqual(sha(path.read_bytes()), row["sha256"])
            self.assertEqual(path.stat().st_size, row["bytes"])
            self.assertEqual(path.stat().st_mode & 0o077, 0)
        self.assertTrue((self.work_root() / "notes.bin").is_file())
        self.assertTrue((self.work_root() / "manifest.json").is_file())
        self.assertEqual(
            (self.work_root() / "notes.bin").read_bytes(), SAFE_NOTES)
        self.assertFalse((self.work_root() / "downloads").exists())
        self.assertNotIn("INTCAD_RELEASE_PUBLISH_ARTIFACT_TOKEN", env)

    def test_prepare_removes_tokens_before_git_and_hands_only_to_api(self):
        env = self.prepare_env()
        env["INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN"] = "outer-client"
        env["INTCAD_RELEASE_PUBLISH_INSTALLATION_TOKEN"] = "outer-install"
        env["INTCAD_RELEASE_PUBLISH_WRITE_TOKEN"] = "outer-write"
        env["MINISIGN_SECRET_KEY"] = "outer-key"
        seen = []
        original = subprocess.run

        def recording(args, *positional, **keywords):
            if isinstance(args, (list, tuple)) and args[:1] == ["git"]:
                child_env = keywords.get("env", {})
                seen.append(dict(child_env))
            return original(args, *positional, **keywords)

        with patch.object(release_publish.subprocess, "run",
                          side_effect=recording):
            release_publish.prepare_from_environment(
                env, transport=self.fake, sleep=self.sleeps.append)
        self.assertTrue(seen)
        forbidden = {
            "INTCAD_RELEASE_PUBLISH_ARTIFACT_TOKEN",
            "INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN",
            "INTCAD_RELEASE_PUBLISH_INSTALLATION_TOKEN",
            "INTCAD_RELEASE_PUBLISH_WRITE_TOKEN",
            "MINISIGN_SECRET_KEY", "MINISIGN_PASSWORD",
        }
        for child in seen:
            self.assertEqual(set(child) & forbidden, set())
            for value in child.values():
                self.assertNotIn(ARTIFACT_TOKEN, str(value))
                self.assertNotIn("outer-client", str(value))
                self.assertNotIn("outer-install", str(value))
        self.assertFalse(any(
            r["headers"].get("Authorization") == "Bearer " + ARTIFACT_TOKEN
            for r in self.fake.requests if r["method"] == "POST") )
        self.assertTrue(any(
            r["headers"].get("Authorization") == "Bearer " + ARTIFACT_TOKEN
            for r in self.fake.requests))

    def test_prepare_refuses_manifest_checksum_and_file_mismatches(self):
        cases = {}
        original = self.manifest_document

        def rebuild(document, mutate_archive=None):
            raw = json_bytes(document) + b"\n"
            entries = {row["name"]: row["sha256"] for row in document["files"]}
            sums = release_stage._build_checksum_list(entries)
            archive_members = {
                "manifest.json": raw, "SHA256SUMS": sums,
                "SHA256SUMS.txt": sums, NOTES_NAME: SAFE_NOTES,
            }
            if mutate_archive:
                mutate_archive(archive_members)
            archive = zip_bytes(archive_members)
            self.fake.artifact_bytes[self.manifest_artifact_id] = archive
            self.fake.artifacts[self.manifest_artifact_id].update(
                size_in_bytes=len(archive), digest=sha(archive))
            env = self.prepare_env()
            env["INTCAD_RELEASE_PUBLISH_MANIFEST_SHA256"] = sha(raw)
            env["INTCAD_RELEASE_PUBLISH_MANIFEST_ARCHIVE_SHA256"] = sha(archive)
            return raw, archive, env

        # Staged checksum list differs from the manifest entries.
        raw, archive, env = rebuild(
            original,
            lambda members: members.__setitem__(
                "SHA256SUMS", self.sums_raw.replace(b"0", b"1", 1)),
        )
        cases["staged list mismatch"] = env
        # Manifest file digest differs from bytes actually served.
        changed = json.loads(json.dumps(original))
        changed["files"][0]["sha256"] = sha(b"other")
        raw, archive, env = rebuild(changed)
        cases["file digest mismatch"] = env
        # Manifest binding does not match the trusted admission.
        changed = json.loads(json.dumps(original))
        changed["bindingSha256"] = sha(b"other binding")
        raw, archive, env = rebuild(changed)
        cases["binding mismatch"] = env
        # Notes member differs from the admitted candidate Git blob.
        raw, archive, env = rebuild(
            original,
            lambda members: members.__setitem__(NOTES_NAME, b"# other notes\n"),
        )
        cases["notes mismatch"] = env
        # Extra manifest archive member.
        raw, archive, env = rebuild(
            original,
            lambda members: members.__setitem__("extra.txt", b"x"),
        )
        cases["extra member"] = env
        for label, env in cases.items():
            with self.subTest(case=label):
                if self.work_root().exists():
                    shutil.rmtree(self.work_root())
                with self.assertRaises(release_publish.Refused):
                    release_publish.prepare_from_environment(
                        env, transport=self.fake, sleep=self.sleeps.append)

    def test_prepare_refuses_file_or_outer_digest_mismatch_without_retry(self):
        # Wrong bytes served for one source artifact ZIP.
        target_id = next(
            artifact_id for artifact_id, record in self.fake.artifacts.items()
            if record["name"] == "intcad-git-source")
        original = self.fake.artifact_bytes[target_id]
        self.fake.artifact_bytes[target_id] = original + b"tampered"
        with self.assertRaises(release_publish.Refused):
            self.prepare()
        route = f"repos/{REPOSITORY}/actions/artifacts/{target_id}/zip"
        self.assertEqual(
            len([r for r in self.fake.requests if r["route"] == route]), 1)
        self.assertEqual(self.sleeps, [])

    def test_prepare_refuses_wrong_run_and_source_context(self):
        for label, changes in {
            "second attempt": {"GITHUB_RUN_ATTEMPT": "2"},
            "wrong workflow": {"GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/desktop-build.yml@refs/heads/main"},
            "wrong actor": {"GITHUB_ACTOR_ID": "99"},
            "wrong source revision": {
                "INTCAD_RELEASE_PUBLISH_SOURCE_REVISION": "a" * 40},
            "wrong version": {"INTCAD_RELEASE_PUBLISH_VERSION": "0.1.5"},
            "wrong manifest id": {
                "INTCAD_RELEASE_PUBLISH_MANIFEST_ARTIFACT_ID": "0"},
        }.items():
            with self.subTest(case=label):
                if self.work_root().exists():
                    shutil.rmtree(self.work_root())
                env = self.prepare_env()
                env.update(changes)
                with self.assertRaises(release_publish.Refused):
                    release_publish.prepare_from_environment(
                        env, transport=self.fake, sleep=self.sleeps.append)


class SignatureFormatTests(unittest.TestCase):
    def setUp(self):
        self.key_bytes = base64.b64decode(REAL_KEY)
        self.key_id = self.key_bytes[2:10]
        self.valid = self.signature(self.key_id, b"ED")

    def signature(self, key_id, algorithm, comment="Intcad v0.1.4",
                  body_len=74):
        body = algorithm + key_id + b"S" * 64
        if body_len > len(body):
            body = body + b"S" * (body_len - len(body))
        body = body[:body_len]
        lines = (
            "untrusted comment: signature from minisign secret key\n"
            + base64.b64encode(body).decode("ascii") + "\n"
            + f"trusted comment: {comment}\n"
            + base64.b64encode(b"G" * 64).decode("ascii") + "\n"
        )
        return lines.encode("ascii")

    def test_accepts_exact_prehashed_signature_and_extracts_key_id(self):
        result = release_publish.validate_signature(
            self.valid, public_key=REAL_KEY, version="0.1.4")
        self.assertEqual(result["keyId"], self.key_id.hex())
        self.assertEqual(result["trustedComment"], "Intcad v0.1.4")

    def test_refuses_wrong_trusted_comment_key_id_algorithm_and_length(self):
        wrong_id = bytes([self.key_id[0] ^ 1]) + self.key_id[1:]
        cases = {
            "wrong comment": self.signature(
                self.key_id, b"ED", comment="Intcad v0.1.5"),
            "missing prefix": self.signature(
                self.key_id, b"ED", comment="0.1.4"),
            "wrong key id": self.signature(wrong_id, b"ED"),
            "legacy algorithm": self.signature(self.key_id, b"Ed"),
            "short": self.signature(self.key_id, b"ED", body_len=73),
            "long": self.signature(self.key_id, b"ED", body_len=75),
        }
        for label, signature in cases.items():
            with self.subTest(case=label):
                with self.assertRaises(release_publish.Refused):
                    release_publish.validate_signature(
                        signature, public_key=REAL_KEY, version="0.1.4")
        extra = self.valid.replace(
            b"untrusted comment:", b"untrusted comment: extra\nline")
        with self.assertRaises(release_publish.Refused):
            release_publish.validate_signature(
                extra, public_key=REAL_KEY, version="0.1.4")

    def test_refuses_malformed_lines_base64_and_public_key(self):
        malformed = (
            self.valid.replace(b"\n", b"\r\n"),
            self.valid.rsplit(b"\n", 2)[0] + b"\n",
            self.valid.replace(
                base64.b64encode(b"ED" + self.key_id + b"S" * 64),
                b"not base64!"),
        )
        for signature in malformed:
            with self.subTest(signature=signature[:40]):
                with self.assertRaises(release_publish.Refused):
                    release_publish.validate_signature(
                        signature, public_key=REAL_KEY, version="0.1.4")
        for key in ("not a key", base64.b64encode(b"Ed" + b"k" * 10).decode()):
            with self.subTest(key=key):
                with self.assertRaises(release_publish.Refused):
                    release_publish.validate_signature(
                        self.valid, public_key=key, version="0.1.4")


class SignTests(ReleasePublishFixture):
    def test_sign_uses_locked_tool_exact_comment_and_verifies(self):
        self.prepare()
        env = self.sign_env()
        result = release_publish.sign_from_environment(
            env, minisign_path=self.minisign, sleep=self.sleeps.append)
        self.assertEqual(result["trustedComment"], "Intcad v0.1.4")
        publish = self.work_root() / "publish"
        signature = (publish / "SHA256SUMS.txt.minisig").read_bytes()
        parsed = release_publish.validate_signature(
            signature, public_key=REAL_KEY, version=VERSION)
        self.assertEqual(parsed["trustedComment"], "Intcad v0.1.4")
        self.assertEqual(
            (publish / "SHA256SUMS.txt").read_bytes(), self.sums_raw)
        log = json.loads(self.minisign_log.read_text(encoding="utf-8"))
        sign_calls = [entry for entry in log if "-S" in entry["args"]]
        verify_calls = [entry for entry in log if "-V" in entry["args"]]
        self.assertEqual(len(sign_calls), 1)
        self.assertEqual(len(verify_calls), 1)
        self.assertIn("Intcad v0.1.4", sign_calls[0]["args"])
        for entry in log:
            self.assertNotIn("MINISIGN_SECRET_KEY", entry["env"])
            self.assertNotIn("MINISIGN_PASSWORD", entry["env"])
            self.assertFalse(any("TOKEN" in key for key in entry["env"]))
        self.assertNotIn("MINISIGN_SECRET_KEY", env)
        self.assertNotIn("MINISIGN_PASSWORD", env)
        self.assertFalse(any(
            path.name == "minisign.key" or path.name == "secret.key"
            for path in self.work_root().rglob("*")))

    def test_sign_refuses_wrong_comment_key_id_length_and_verify_failure(self):
        for mode in ("bad_comment", "bad_keyid", "bad_length", "verify_fail",
                     "sign_fail"):
            with self.subTest(mode=mode):
                if self.work_root().exists():
                    shutil.rmtree(self.work_root())
                self.minisign_mode.write_text(mode + "\n", encoding="utf-8")
                self.prepare()
                with self.assertRaises(release_publish.Refused):
                    self.sign()
                self.assertFalse(any(
                    path.name == "minisign.key" or path.name == "secret.key"
                    for path in self.work_root().rglob("*")))

    def test_sign_refuses_embedded_key_that_differs_from_control_constant(self):
        other_key = base64.b64encode(
            b"Ed" + b"x" * 8 + b"y" * 32).decode("ascii")
        other = self.directory / "candidate-other"
        init_repo(other)
        path = other / TRUSTED_KEY_RELATIVE
        path.parent.mkdir(parents=True)
        path.write_text(other_key + "\n", encoding="ascii")
        revision, _tree = commit_all(other, "different embedded key")
        with self.assertRaises(release_publish.Refused):
            release_publish.load_release_key(
                self.control, other, self.workflow_sha, revision)

    def test_sign_rejects_control_constant_different_from_candidate_key(self):
        other_key = base64.b64encode(
            b"Ed" + b"x" * 8 + b"y" * 32).decode("ascii")
        verify = self.control / VERIFY_RELATIVE
        verify.write_text(
            verify.read_text(encoding="ascii").replace(REAL_KEY, other_key),
            encoding="ascii")
        new_sha, _ = commit_all(self.control, "different control key")
        with self.assertRaises(release_publish.Refused):
            release_publish.load_release_key(
                self.control, self.candidate, new_sha, self.source_revision)

    def test_sign_refuses_candidate_worktree_key_different_from_its_blob(self):
        self.prepare()
        path = self.candidate / TRUSTED_KEY_RELATIVE
        key = base64.b64encode(
            b"Ed" + b"x" * 8 + b"y" * 32).decode("ascii")
        path.write_text(key + "\n", encoding="ascii")
        with self.assertRaises(release_publish.Refused):
            self.sign()

    def test_sign_fetches_locked_minisign_tool_when_not_injected(self):
        self.prepare()
        calls = []

        def fake_fetch(lock, name, work, opener, **kwargs):
            calls.append((lock, name, work))
            root = work / "minisign" / "root"
            program = root / "minisign-linux/x86_64/minisign"
            program.parent.mkdir(parents=True)
            shutil.copyfile(self.minisign, program)
            program.chmod(0o755)
            return root

        import package_tools
        with patch.object(package_tools, "fetch_tool", side_effect=fake_fetch):
            # The copied fake program does not match the locked executable
            # digest; digest verification is package_tools' pinned check, so
            # this path must refuse when the executable bytes differ.
            with self.assertRaises(release_publish.Refused):
                release_publish.sign_from_environment(
                    self.sign_env(), sleep=self.sleeps.append)
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0][1], "minisign")


class PublishTests(ReleasePublishFixture):
    def test_full_happy_path_creates_draft_uploads_reads_back_publishes_and_records(self):
        self.happy_prepare_sign()
        record = self.publish()
        self.assertEqual(record["kind"], "intcad-client-release-record")
        self.assertEqual(record["version"], VERSION)
        self.assertEqual(record["run"]["id"], RUN_ID)
        release = next(r for r in self.fake.releases if r["tag_name"] == "v0.1.4")
        self.assertIs(release["draft"], False)
        self.assertIs(release["prerelease"], False)
        self.assertEqual(release["target_commitish"], "main")
        self.assertEqual(release["name"], "Intcad 0.1.4")
        self.assertEqual(release["body"], SAFE_NOTES.decode("utf-8"))
        self.assertEqual(self.fake.latest_release_id, release["id"])
        self.assertIn("v0.1.4", self.fake.tags)
        asset_ids = self.fake.assets_by_release[release["id"]]
        self.assertEqual(len(asset_ids), 18)
        self.assertEqual(record["release"]["id"], release["id"])
        self.assertEqual(len(record["release"]["assets"]), 18)
        self.assertEqual(
            {asset["name"] for asset in record["release"]["assets"]},
            {path.name for path in (self.work_root() / "publish").iterdir()},
        )
        self.assertEqual(
            record["inputs"]["manifestArtifact"],
            {"name": "intcad-release-manifest",
             "artifactId": self.manifest_artifact_id,
             "digest": self.manifest_archive_digest})
        self.assertEqual(
            record["inputs"]["manifestSha256"], self.manifest_sha256)
        self.assertEqual(
            len(record["inputs"]["files"]), 15)
        record_path = Path(
            (self.github_output.read_text(encoding="utf-8")
             .split("record=", 1)[1].strip()))
        self.assertEqual(record_path.read_bytes(), json_bytes(record) + b"\n")
        # Draft request was written by Python as JSON, with notes as body.
        create = next(
            r for r in self.fake.requests
            if r["method"] == "POST"
            and r["route"] == f"repos/{DIST_REPO}/releases")
        self.assertTrue(create["body_file"])
        body = json.loads(Path(create["body_file"]).read_bytes())
        marked_body = release_publish.marked_draft_body(
            SAFE_NOTES.decode("utf-8"), run_id=RUN_ID,
            workflow_sha=self.workflow_sha)
        self.assertEqual(body, {
            "tag_name": "v0.1.4", "target_commitish": "main",
            "name": "Intcad 0.1.4", "body": marked_body,
            "draft": True, "prerelease": False,
        })
        patch_request = next(
            r for r in self.fake.requests if r["method"] == "PATCH")
        self.assertEqual(patch_request["json"], {
            "draft": False, "make_latest": "true",
            "body": SAFE_NOTES.decode("utf-8")})
        self.assertEqual(release["body"], SAFE_NOTES.decode("utf-8"))
        # Installation token is used only for the installation listing; the
        # Client environment uses github.token; dist writes use write token.
        installation_requests = [
            r for r in self.fake.requests
            if r["route"].startswith("installation/repositories?")]
        self.assertTrue(installation_requests)
        self.assertTrue(all(
            r["headers"].get("Authorization") == "Bearer " + INSTALLATION_TOKEN
            for r in installation_requests))
        self.assertFalse(any(
            r["headers"].get("Authorization") == "Bearer " + INSTALLATION_TOKEN
            for r in self.fake.requests
            if r not in installation_requests))
        client_requests = [
            r for r in self.fake.requests
            if r["route"].startswith(f"repos/{REPOSITORY}/environments/")]
        self.assertTrue(client_requests)
        self.assertTrue(all(
            r["headers"].get("Authorization") == "Bearer " + CLIENT_TOKEN
            for r in client_requests))
        self.assertFalse(any(
            r["headers"].get("Authorization") == "Bearer " + WRITE_TOKEN
            for r in self.fake.requests if r in client_requests))
        dist_requests = [
            r for r in self.fake.requests
            if r["route"].startswith(f"repos/{DIST_REPO}/releases")
            or r["route"] == f"repos/{DIST_REPO}"]
        self.assertTrue(dist_requests)
        self.assertTrue(all(
            r["headers"].get("Authorization") == "Bearer " + WRITE_TOKEN
            for r in dist_requests))
        # Asset byte reads ask for octet-stream; metadata listing asks for JSON.
        asset_list = [
            r for r in self.fake.requests
            if "/releases/" in r["route"] and "/assets?per_page=100&page=1" in r["route"]]
        self.assertTrue(asset_list)
        self.assertTrue(all(
            r["headers"].get("Accept") == "application/vnd.github+json"
            for r in asset_list))
        asset_bytes = [
            r for r in self.fake.requests
            if r["route"].startswith(f"repos/{DIST_REPO}/releases/assets/")]
        self.assertEqual(len(asset_bytes), 18)
        self.assertTrue(all(
            r["headers"].get("Accept") == "application/octet-stream"
            for r in asset_bytes))
        self.assertTrue(all(
            r["headers"].get("Authorization") == "Bearer " + WRITE_TOKEN
            for r in asset_bytes))
        # Signature was verified before and after upload/readback.
        log = json.loads(self.minisign_log.read_text(encoding="utf-8"))
        verify_calls = [entry for entry in log if "-V" in entry["args"]]
        self.assertEqual(len(verify_calls), 2)
        for entry in log:
            self.assertFalse(any("TOKEN" in key for key in entry["env"]))
            self.assertNotIn("MINISIGN_SECRET_KEY", entry["env"])
            self.assertNotIn("MINISIGN_PASSWORD", entry["env"])
        self.assertTrue(
            record["inputs"]["checksums"]["SHA256SUMS.txt.minisig"].startswith(
                "sha256:"))
        self.assertEqual(
            record["inputs"]["checksums"]["trustedComment"],
            "Intcad v0.1.4")
        self.assertEqual(
            record["inputs"]["checksums"]["keyId"],
            base64.b64decode(REAL_KEY)[2:10].hex())

    def test_publish_refuses_stale_draft_naming_it_without_creating_a_draft(self):
        self.happy_prepare_sign()
        draft = {
            "id": 6501, "tag_name": "v0.1.4", "target_commitish": "main",
            "name": "Intcad 0.1.4", "body": "leftover", "draft": True,
            "prerelease": False,
        }
        self.fake.releases.append(draft)
        self.fake.assets_by_release[6501] = []
        with self.assertRaises(release_publish.Refused) as caught:
            self.publish()
        message = str(caught.exception)
        self.assertIn("6501", message)
        self.assertIn("v0.1.4", message)
        self.assertFalse(any(
            r["method"] == "POST" and r["route"] == f"repos/{DIST_REPO}/releases"
            for r in self.fake.requests))
        self.assertIn(draft, self.fake.releases)

    def test_publish_refuses_existing_tag_release_or_non_newer_latest(self):
        for label, mutate in {
            "existing tag": lambda fake: fake.tags.__setitem__(
                "v0.1.4", {"type": "commit", "sha": "d" * 40}),
            "existing release": lambda fake: fake.add_published(6502, "v0.1.4"),
            "newer latest": lambda fake: fake.add_published(6503, "v0.2.0"),
        }.items():
            with self.subTest(case=label):
                if self.work_root().exists():
                    shutil.rmtree(self.work_root())
                self.fake = FakeGitHub()
                self.fake.add_published(6001, "v0.1.3")
                self.fake.artifacts = {
                    artifact_id: record
                    for artifact_id, record in self.records.items()
                }
                self.fake.artifact_bytes = dict(self.artifact_zip_bytes)
                self.happy_prepare_sign()
                mutate(self.fake)
                with self.assertRaises(release_publish.Refused):
                    self.publish()
                self.assertFalse(any(
                    r["method"] == "POST"
                    and r["route"] == f"repos/{DIST_REPO}/releases"
                    for r in self.fake.requests))

    def test_publish_refuses_extra_installation_repositories_before_draft(self):
        self.happy_prepare_sign()
        self.fake.installation_repositories = [
            DIST_REPO, "intgral-ai/intcad-client"]
        with self.assertRaises(release_publish.Refused):
            self.publish()
        self.assertFalse(any(
            r["method"] == "POST" and r["route"] == f"repos/{DIST_REPO}/releases"
            for r in self.fake.requests))

    def test_publish_refuses_asset_readback_metadata_and_byte_mismatch_and_cleans_up(self):
        for label, mutate in {
            "metadata digest": lambda fake: fake.asset_mutations.__setitem__(
                "SHA256SUMS.txt", {"digest": sha(b"wrong")}),
            "metadata size": lambda fake: fake.asset_mutations.__setitem__(
                "SHA256SUMS.txt", {"size": 1}),
            "metadata state": lambda fake: fake.asset_mutations.__setitem__(
                "SHA256SUMS.txt", {"state": "starter"}),
            "bytes": lambda fake: fake.corrupt_asset_bytes.__setitem__(
                "SHA256SUMS.txt", b"corrupted bytes"),
        }.items():
            with self.subTest(case=label):
                if self.work_root().exists():
                    shutil.rmtree(self.work_root())
                self.fake = FakeGitHub()
                self.fake.add_published(6001, "v0.1.3")
                self.fake.artifacts = {
                    artifact_id: record
                    for artifact_id, record in self.records.items()
                }
                self.fake.artifact_bytes = dict(self.artifact_zip_bytes)
                self.happy_prepare_sign()
                # Apply the mutation when the draft exists, then run publish.
                original_request = self.fake.request
                mutated = []

                def intercept(method, url, headers, **kwargs):
                    response = original_request(method, url, headers, **kwargs)
                    if method == "POST" and url.endswith("/releases") \
                            and not mutated:
                        mutate(self.fake)
                        mutated.append(True)
                    return response

                self.fake.request = intercept
                with self.assertRaises(release_publish.Refused):
                    self.publish()
                # The draft created by this job was deleted by cleanup.
                cleanup = release_publish.cleanup_from_environment(
                    self.cleanup_env(), transport=self.fake, sleep=self.sleeps.append)
                self.assertTrue(cleanup["deleted"])
                self.assertFalse(any(
                    r["draft"] is True and r["tag_name"] == "v0.1.4"
                    for r in self.fake.releases))
                if label == "bytes":
                    asset_id = next(
                        aid for aid, asset in self.fake.assets.items()
                        if asset["name"] == "SHA256SUMS.txt")
                    route = f"repos/{DIST_REPO}/releases/assets/{asset_id}"
                    self.assertEqual(
                        len([r for r in self.fake.requests
                             if r["method"] == "GET" and r["route"] == route]),
                        1)

    def test_publish_refuses_missing_latest_release_before_draft(self):
        self.happy_prepare_sign()
        self.fake.releases = []
        self.fake.tags = {}
        self.fake.latest_release_id = None
        with self.assertRaises(release_publish.Refused):
            self.publish()
        self.assertFalse(any(
            r["method"] == "POST"
            and r["route"] == f"repos/{DIST_REPO}/releases"
            for r in self.fake.requests))

    def test_publish_installation_listing_is_paginated_and_requires_exactly_one(self):
        self.happy_prepare_sign()
        extras = [f"intgral-ai/other-{index:03d}" for index in range(100)]
        self.fake.installation_repositories = extras + [DIST_REPO]
        with self.assertRaises(release_publish.Refused):
            self.publish()
        pages = [
            r for r in self.fake.requests
            if r["route"].startswith("installation/repositories?")]
        self.assertEqual([r["route"] for r in pages], [
            "installation/repositories?per_page=100&page=1",
            "installation/repositories?per_page=100&page=2",
        ])
        self.assertTrue(all(
            r["headers"].get("Authorization") == "Bearer " + INSTALLATION_TOKEN
            for r in pages))
        self.assertFalse(any(
            r["method"] == "POST" and r["route"] == f"repos/{DIST_REPO}/releases"
            for r in self.fake.requests))

    def test_publish_asset_readback_handles_asset_redirect_hosts_without_auth(self):
        for host in ("objects.githubusercontent.com",
                     "release-assets.githubusercontent.com"):
            with self.subTest(host=host):
                if self.work_root().exists():
                    shutil.rmtree(self.work_root())
                self.fake = FakeGitHub()
                self.fake.add_published(6001, "v0.1.3")
                self.fake.artifacts = {
                    artifact_id: record
                    for artifact_id, record in self.records.items()
                }
                self.fake.artifact_bytes = dict(self.artifact_zip_bytes)
                self.fake.asset_redirect_host = host
                self.happy_prepare_sign()
                self.publish()
                self.assertTrue(self.fake.redirect_requests)
                self.assertTrue(all(
                    request["host"] == host
                    and request["headers"].get("Authorization") is None
                    for request in self.fake.redirect_requests))
                initial = [
                    r for r in self.fake.requests
                    if r["route"].startswith(
                        f"repos/{DIST_REPO}/releases/assets/")
                ]
                self.assertEqual(len(initial), 18)
                self.assertTrue(all(
                    r["headers"].get("Accept") == "application/octet-stream"
                    and r["headers"].get("Authorization")
                    == "Bearer " + WRITE_TOKEN
                    for r in initial))

    def test_asset_endpoint_returns_metadata_or_bytes_by_accept(self):
        asset = {
            "id": 991, "name": "example.bin", "size": 4,
            "digest": sha(b"data"), "state": "uploaded", "bytes": b"data",
        }
        self.fake.assets[991] = asset
        route = f"repos/{DIST_REPO}/releases/assets/991"
        api = release_publish.ApiClient(
            self.fake, WRITE_TOKEN, sleep=self.sleeps.append)
        _status, metadata = api.get_json("GET", route)
        self.assertEqual(metadata["name"], "example.bin")
        self.assertEqual(metadata["digest"], sha(b"data"))
        result = api.download_hash(route, 4)
        self.assertEqual(result["size"], 4)
        self.assertEqual(result["digest"], sha(b"data"))

    def test_create_draft_timeout_after_server_creation_reconciles_unique_draft(self):
        self.happy_prepare_sign()
        route = f"repos/{DIST_REPO}/releases"
        self.fake.script("POST", route, "after_create_timeout")
        record = self.publish()
        self.assertEqual(record["version"], VERSION)
        posts = [
            r for r in self.fake.requests
            if r["method"] == "POST" and r["route"] == route
        ]
        self.assertEqual(len(posts), 1, "draft create must not be retried")
        release = next(
            r for r in self.fake.releases if r["tag_name"] == "v0.1.4")
        self.assertIs(release["draft"], False)
        self.assertEqual(release["body"], SAFE_NOTES.decode("utf-8"))
        self.assertTrue((self.work_root() / "draft.json").is_file())

    def test_create_draft_uncertain_without_unique_proven_draft_refuses_and_keeps_drafts(self):
        for label, action, extra in (
                ("no draft created", "timeout", None),
                ("duplicate matching drafts", "after_create_timeout", {
                    "id": 6502, "tag_name": "v0.1.4",
                    "target_commitish": "main", "name": "Intcad 0.1.4",
                    "body": "foreign draft", "draft": True,
                    "prerelease": False,
                }),
                ("single unproven draft", "timeout", {
                    "id": 6503, "tag_name": "v0.1.4",
                    "target_commitish": "main", "name": "Intcad 0.1.4",
                    "body": "foreign draft", "draft": True,
                    "prerelease": False,
                })):
            with self.subTest(case=label):
                if self.work_root().exists():
                    shutil.rmtree(self.work_root())
                self.fake = FakeGitHub()
                self.fake.add_published(6001, "v0.1.3")
                self.fake.artifacts = {
                    artifact_id: record
                    for artifact_id, record in self.records.items()
                }
                self.fake.artifact_bytes = dict(self.artifact_zip_bytes)
                self.fake.script("POST", f"repos/{DIST_REPO}/releases", action)
                self.happy_prepare_sign()
                original_request = self.fake.request
                inserted = []

                def intercept(method, url, headers, **kwargs):
                    if method == "POST" and url.endswith("/releases") \
                            and extra is not None and not inserted:
                        self.fake.releases.append(dict(extra))
                        self.fake.assets_by_release[extra["id"]] = []
                        inserted.append(True)
                    return original_request(method, url, headers, **kwargs)

                self.fake.request = intercept
                with self.assertRaises(release_publish.Refused) as caught:
                    self.publish()
                if extra is not None:
                    self.assertIn(str(extra["id"]), str(caught.exception))
                    self.assertIn(extra, self.fake.releases)
                self.assertFalse((self.work_root() / "draft.json").exists())
                cleanup = release_publish.cleanup_from_environment(
                    self.cleanup_env(), transport=self.fake,
                    sleep=self.sleeps.append)
                self.assertFalse(cleanup["deleted"])
                self.assertEqual(self.fake.deleted, [])
                self.assertFalse(any(
                    r["method"] == "DELETE" for r in self.fake.requests))
                if extra is not None:
                    self.assertIn(extra, self.fake.releases)

    def test_publish_retries_5xx_upload_and_get_then_succeeds(self):
        self.happy_prepare_sign()
        # The release ID is allocated on POST; fail only the first upload.
        original_request = self.fake.request
        state = {"done": False}

        def intercept(method, url, headers, **kwargs):
            if method == "POST" and "uploads.github.com" in url \
                    and not state["done"]:
                state["done"] = True
                return TransportResponse(503, b"")
            return original_request(method, url, headers, **kwargs)

        self.fake.request = intercept
        self.publish()
        self.assertEqual(len(self.sleeps), 1)
        self.assertGreaterEqual(self.sleeps[0], 0)

    def test_publish_4xx_on_create_is_not_retried(self):
        self.happy_prepare_sign()
        self.fake.script("POST", f"repos/{DIST_REPO}/releases", 422)
        with self.assertRaises(release_publish.Refused):
            self.publish()
        posts = [
            r for r in self.fake.requests
            if r["method"] == "POST" and r["route"] == f"repos/{DIST_REPO}/releases"
        ]
        self.assertEqual(len(posts), 1)
        self.assertEqual(self.sleeps, [])


class CleanupTests(ReleasePublishFixture):
    def _make_draft_state(self, draft_id=7101, tag="v0.1.4"):
        root = self.work_root()
        root.mkdir(mode=0o700, exist_ok=True)
        intake._write_private(
            root / "draft.json",
            json_bytes({"schemaVersion": 1, "kind": "intcad-client-release-draft",
                        "id": draft_id, "tag": tag}) + b"\n")
        return draft_id, tag

    def test_cleanup_deletes_only_its_own_draft_while_still_a_draft(self):
        own = {
            "id": 7101, "tag_name": "v0.1.4", "target_commitish": "main",
            "name": "Intcad 0.1.4", "body": SAFE_NOTES.decode(),
            "draft": True, "prerelease": False,
        }
        other = {
            "id": 7102, "tag_name": "v0.2.0", "target_commitish": "main",
            "name": "Intcad 0.2.0", "body": "other",
            "draft": True, "prerelease": False,
        }
        self.fake.releases.extend([own, other])
        self.fake.assets_by_release.update({7101: [], 7102: []})
        self._make_draft_state()
        result = release_publish.cleanup_from_environment(
            self.cleanup_env(), transport=self.fake, sleep=self.sleeps.append)
        self.assertTrue(result["deleted"])
        self.assertEqual(self.fake.deleted, [7101])
        self.assertNotIn(own, self.fake.releases)
        self.assertIn(other, self.fake.releases)
        deletes = [r for r in self.fake.requests if r["method"] == "DELETE"]
        self.assertEqual(len(deletes), 1)
        self.assertEqual(deletes[0]["route"], f"repos/{DIST_REPO}/releases/7101")

    def test_cleanup_is_a_noop_without_own_draft_or_after_publication(self):
        # No state file at all.
        self.work_root().mkdir(mode=0o700)
        result = release_publish.cleanup_from_environment(
            self.cleanup_env(), transport=self.fake, sleep=self.sleeps.append)
        self.assertFalse(result["deleted"])
        self.assertEqual(self.fake.requests, [])
        # Published release: never rolled back.
        published = {
            "id": 7101, "tag_name": "v0.1.4", "target_commitish": "main",
            "name": "Intcad 0.1.4", "body": SAFE_NOTES.decode(),
            "draft": False, "prerelease": False,
        }
        self.fake.releases.append(published)
        self.fake.assets_by_release[7101] = []
        self._make_draft_state()
        result = release_publish.cleanup_from_environment(
            self.cleanup_env(), transport=self.fake, sleep=self.sleeps.append)
        self.assertFalse(result["deleted"])
        self.assertIn(published, self.fake.releases)
        self.assertFalse(any(
            r["method"] == "DELETE" for r in self.fake.requests))

    def test_cleanup_failure_leaves_draft_and_next_publish_refuses_naming_it(self):
        draft = {
            "id": 7101, "tag_name": "v0.1.4", "target_commitish": "main",
            "name": "Intcad 0.1.4", "body": SAFE_NOTES.decode(),
            "draft": True, "prerelease": False,
        }
        self.fake.releases.append(draft)
        self.fake.assets_by_release[7101] = []
        self._make_draft_state()
        self.fake.script(
            "DELETE", f"repos/{DIST_REPO}/releases/7101",
            500, 500, 500, 500)
        with self.assertRaises(release_publish.Refused):
            release_publish.cleanup_from_environment(
                self.cleanup_env(), transport=self.fake, sleep=self.sleeps.append)
        self.assertIn(draft, self.fake.releases)
        self.assertEqual(
            len([r for r in self.fake.requests if r["method"] == "DELETE"]), 4)
        shutil.rmtree(self.work_root())
        self.happy_prepare_sign()
        with self.assertRaises(release_publish.Refused) as caught:
            self.publish()
        self.assertIn("7101", str(caught.exception))
        self.assertIn("v0.1.4", str(caught.exception))


class CliTests(ReleasePublishFixture):
    def test_invalid_command_line_uses_fixed_category(self):
        for argv in (["-h"], ["--help"], ["unknown"]):
            with self.subTest(argv=argv):
                stdout, stderr = io.StringIO(), io.StringIO()
                with redirect_stdout(stdout), redirect_stderr(stderr):
                    code = release_publish.main(argv, environ={})
                self.assertEqual(code, 1)
                self.assertEqual(stdout.getvalue(), "")
                self.assertTrue(stderr.getvalue().startswith(
                    "Release publication refused."))
                self.assertNotIn("-h", stderr.getvalue())

    def test_refusals_never_echo_tokens_or_paths(self):
        env = {"INTCAD_RELEASE_PUBLISH_CLIENT_TOKEN": "super-secret-token",
               "GITHUB_RUN_ID": "1"}
        stdout, stderr = io.StringIO(), io.StringIO()
        with redirect_stdout(stdout), redirect_stderr(stderr):
            code = release_publish.main(["preflight"], environ=env)
        self.assertEqual(code, 1)
        self.assertNotIn("super-secret-token", stderr.getvalue())
        self.assertEqual(
            stderr.getvalue(), "Release preflight refused.\n")
        env = {"MINISIGN_SECRET_KEY": "super-secret-key"}
        stdout, stderr = io.StringIO(), io.StringIO()
        with redirect_stdout(stdout), redirect_stderr(stderr):
            code = release_publish.main(["sign"], environ=env)
        self.assertEqual(code, 1)
        self.assertNotIn("super-secret-key", stderr.getvalue())
        self.assertEqual(stderr.getvalue(), "Release signing refused.\n")

    def test_preflight_success_prints_fixed_message_and_outputs(self):
        env = self.preflight_env()
        with patch.object(release_publish, "preflight_from_environment",
                          return_value={
                              "passed": True, "version": VERSION,
                              "latest_release_tag": "v0.1.3",
                              "immutable_releases": "unknown",
                              "immutable_warning": True}):
            stdout, stderr = io.StringIO(), io.StringIO()
            with redirect_stdout(stdout), redirect_stderr(stderr):
                code = release_publish.main(["preflight"], environ=env)
        self.assertEqual(code, 0)
        self.assertEqual(stderr.getvalue(), "")
        self.assertEqual(
            stdout.getvalue(),
            "::warning::immutable releases setting is unavailable.\n"
            "PASS: release preflight verified; no signing or publication.\n")


def _locked_minisign():
    candidate = os.environ.get("INTCAD_LOCKED_MINISIGN") or shutil.which("minisign")
    if not candidate:
        return None, "locked minisign 0.12 executable is unavailable"
    try:
        done = subprocess.run(
            [candidate, "-v"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            timeout=10, check=False)
    except (OSError, subprocess.SubprocessError) as error:
        return None, f"locked minisign executable cannot run: {type(error).__name__}"
    output = done.stdout.decode("utf-8", "replace").strip()
    if done.returncode != 0 or "minisign 0.12" not in output:
        return None, "available minisign is not the locked 0.12 build"
    return candidate, None


class ToolRetryTests(unittest.TestCase):
    class FakeOpener:
        def __init__(self, actions):
            self.actions = list(actions)
            self.calls = 0

        def open(self, request, timeout=20):
            self.calls += 1
            action = self.actions.pop(0) if self.actions else 200
            if action == "timeout":
                raise TimeoutError("synthetic timeout")
            if action >= 400:
                raise HTTPError(
                    "https://github.com/minisign.tgz", action, "error", {},
                    io.BytesIO(b""))
            return release_publish._MemoryResponse(200, b"pinned tool bytes")

    def test_tool_fetch_retries_timeouts_and_5xx_but_not_4xx(self):
        sleeps = []
        opener = release_publish._RetryingToolOpener(sleep=sleeps.append)
        opener.opener = self.FakeOpener([503, "timeout", 200])
        with opener.open(None) as response:
            self.assertEqual(response.read(), b"pinned tool bytes")
        self.assertEqual(opener.opener.calls, 3)
        self.assertEqual(len(sleeps), 2)
        sleeps.clear()
        opener.opener = self.FakeOpener([403])
        with self.assertRaises(HTTPError):
            opener.open(None)
        self.assertEqual(opener.opener.calls, 1)
        self.assertEqual(sleeps, [])
        opener.opener = self.FakeOpener([500, 500, 500, 500])
        with self.assertRaises(HTTPError):
            opener.open(None)
        self.assertEqual(opener.opener.calls, 4)
        self.assertEqual(len(sleeps), 3)


class RedirectPolicyTests(unittest.TestCase):
    def request(self):
        return Request(
            "https://api.github.com/repos/intgral-ai/intcad-client/"
            "actions/artifacts/1/zip",
            headers={"Authorization": "Bearer synthetic-token",
                     "Accept": "application/octet-stream"})

    def test_artifact_redirect_uses_client_artifact_policy_and_strips_auth(self):
        handler = release_publish._ArtifactRedirect()
        for target in (
                "https://pipelines.actions.githubusercontent.com/artifact",
                "https://productionresultssa12.blob.core.windows.net/artifact"):
            with self.subTest(target=target):
                redirected = handler.redirect_request(
                    self.request(), None, 302, "Found", {}, target)
                self.assertNotIn("Authorization", redirected.headers)
        for target in (
                "https://objects.githubusercontent.com/artifact",
                "https://productionresultssa9999.blob.core.windows.net/artifact",
                "https://pipelines.actions.githubusercontent.com.evil.test/x",
                "http://pipelines.actions.githubusercontent.com/artifact"):
            with self.subTest(refused=target):
                with self.assertRaises(release_publish.Refused):
                    handler.redirect_request(
                        self.request(), None, 302, "Found", {}, target)

    def test_release_asset_redirect_allows_only_release_hosts_and_strips_auth(self):
        handler = release_publish._ReleaseAssetRedirect()
        for target in (
                "https://objects.githubusercontent.com/asset",
                "https://release-assets.githubusercontent.com/asset",
                "https://github-releases.githubusercontent.com/asset"):
            with self.subTest(target=target):
                redirected = handler.redirect_request(
                    self.request(), None, 302, "Found", {}, target)
                self.assertNotIn("Authorization", redirected.headers)
                self.assertEqual(
                    redirected.headers.get("Accept"), "application/octet-stream")
        for target in (
                "https://pipelines.actions.githubusercontent.com/asset",
                "https://objects.githubusercontent.com.evil.test/asset",
                "https://evil.example/asset"):
            with self.subTest(refused=target):
                with self.assertRaises(release_publish.Refused):
                    handler.redirect_request(
                        self.request(), None, 302, "Found", {}, target)

    def test_transport_selects_redirect_policy_by_download_kind(self):
        artifact = release_publish._redirect_handler_for_url(
            "https://api.github.com/repos/intgral-ai/intcad-client/"
            "actions/artifacts/1/zip")
        asset = release_publish._redirect_handler_for_url(
            "https://api.github.com/repos/intgral-ai/intcad-releases/"
            "releases/assets/1")
        other = release_publish._redirect_handler_for_url(
            "https://api.github.com/repos/intgral-ai/intcad-releases/releases")
        self.assertIsInstance(artifact, release_publish._ArtifactRedirect)
        self.assertIsInstance(asset, release_publish._ReleaseAssetRedirect)
        self.assertIsInstance(other, release_publish._RefuseRedirect)


class LocalRedirectServerTests(unittest.TestCase):
    def run_redirect(self, handler):
        records = []

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                records.append((self.path, {
                    key.lower(): value for key, value in self.headers.items()}))
                if self.path == "/redirect":
                    self.send_response(302)
                    self.send_header(
                        "Location", f"http://127.0.0.1:{server.server_port}/target")
                    self.end_headers()
                    return
                payload = b"redirected payload"
                self.send_response(200)
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)

            def log_message(self, *_args):
                return

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        opener = build_opener(ProxyHandler({}), handler)
        request = Request(
            f"http://127.0.0.1:{server.server_port}/redirect",
            headers={"Authorization": "Bearer synthetic-token",
                     "Accept": "application/octet-stream"})
        with opener.open(request, timeout=5) as response:
            self.assertEqual(response.read(), b"redirected payload")
        self.assertEqual(records[0][0], "/redirect")
        self.assertEqual(records[0][1].get("authorization"),
                         "Bearer synthetic-token")
        self.assertEqual(records[1][0], "/target")
        self.assertNotIn("authorization", records[1][1])
        self.assertEqual(records[1][1].get("accept"),
                         "application/octet-stream")

    def test_real_urllib_artifact_redirect_does_not_forward_authorization(self):
        self.run_redirect(release_publish._ArtifactRedirect(
            allowed_hosts={"127.0.0.1"}, https_only=False))

    def test_real_urllib_release_asset_redirect_does_not_forward_auth(self):
        self.run_redirect(release_publish._ReleaseAssetRedirect(
            allowed_hosts={"127.0.0.1"}, https_only=False))


class RealMinisignTests(unittest.TestCase):
    def test_real_minisign_sign_and_verify_with_temporary_key(self):
        program, reason = _locked_minisign()
        if program is None:
            real_tools.missing(reason)
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            public = root / "test.pub"
            secret = root / "test.key"
            sums = root / "SHA256SUMS.txt"
            signature = root / "SHA256SUMS.txt.minisig"
            environment = {
                "PATH": "/usr/bin:/bin", "LC_ALL": "C",
                "HOME": str(root), "TMPDIR": str(root),
            }
            generated = subprocess.run(
                [program, "-G", "-W", "-p", str(public), "-s", str(secret)],
                input=b"", stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                env=environment, timeout=30, check=False)
            self.assertEqual(generated.returncode, 0,
                             "temporary minisign key generation failed")
            public_key = public.read_text(encoding="ascii").strip().splitlines()[-1]
            secret_key = secret.read_text(encoding="utf-8").rstrip("\n")
            sums.write_bytes(b"0" * 64 + b"  example.bin\n")
            release_publish._sign_sums(
                sums, signature, "0.1.4", secret_key, None,
                Path(program), root)
            info = release_publish.validate_signature(
                signature.read_bytes(), public_key=public_key, version="0.1.4")
            self.assertEqual(
                info["trustedComment"], "Intcad v0.1.4")
            release_publish._verify_signature_files(
                Path(program), sums, signature,
                public_key=public_key, version="0.1.4", root=root)


if __name__ == "__main__":
    unittest.main()
