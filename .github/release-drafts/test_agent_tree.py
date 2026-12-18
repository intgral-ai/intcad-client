"""Offline contract for the agent tree handoff: packer, verifier, smoke records.

Every tree is built in the test from synthetic bytes and every command goes
to a fake runner. No test opens a network connection or starts Node.
"""

import contextlib
import dataclasses
import io
import json
import os
from pathlib import Path
import shutil
import stat
import struct
import subprocess
import tempfile
import unittest
import warnings
import zlib
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile, ZipInfo

import agent_tree
import package_tools as tools
import test_package_tools as fixtures


LINUX = "x86_64-unknown-linux-gnu"
WINDOWS = "x86_64-pc-windows-msvc"
MACOS = "aarch64-apple-darwin"
NODES = {LINUX: ("node-linux-x64", "node", "ubuntu-22.04"),
         WINDOWS: ("node-win-x64", "node.exe", "windows-2025"),
         MACOS: ("node-darwin-arm64", "node", "macos-15")}
RUN = {"runId": 17, "runAttempt": 1, "workflowSha": "a" * 40}
REVISION = "c" * 40
sha = fixtures.sha
DLL = fixtures.DLL
RUNTIMES = tuple(target[len("mastra-agent/"):]
                 for target in fixtures.RECEIPT["files"][0]["targets"])
RECEIPT_BYTES = json.dumps(fixtures.RECEIPT, indent=2).encode() + b"\n"


def node_bytes(target):
    return f"node for {target}".encode()


def tree_files(target):
    """path -> (bytes, mode): every rule the agent folder is allowed to use."""
    program = NODES[target][1]
    runtime = {} if target != WINDOWS else {
        **{path: (DLL, 0o644) for path in RUNTIMES},
        "node_modules/@libsql/win32-x64-msvc/index.node": (b"MZ libsql", 0o644),
        # The runtime goes beside both native modules that import it.
        "node_modules/@ast-grep/napi-win32-x64-msvc/"
        "ast-grep-napi.win32-x64-msvc.node": (b"MZ ast-grep", 0o644),
        "vc-runtime-receipt.json": (RECEIPT_BYTES, 0o644),
        "VC-RUNTIME-TERMS.txt": (b"terms", 0o644),
        "licenses/VC-RUNTIME-NOTICE.txt": (b"notice", 0o644),
    }
    return {
        **runtime,
        program: (node_bytes(target), 0o644 if program.endswith(".exe") else 0o755),
        "agent.json": (json.dumps({"target": target, "node": "v22.0.0"}).encode(), 0o644),
        "agent/main.mjs": (b"main", 0o644),
        "licenses/THIRD-PARTY-LICENSES.txt": (b"licences", 0o644),
        "licenses/NODE-LICENSE.txt": (b"node licence", 0o644),
        "node_modules/@mastra/code-sdk/package.json": (b"{}", 0o644),
        "node_modules/@agentclientprotocol/sdk/package.json": (b"{}", 0o644),
        "node_modules/pkg/empty.js": (b"", 0o644),
        "node_modules/pkg/$meta.js": (b"dollar", 0o644),
        "node_modules/.bin/tool": (b"#!/bin/sh\n", 0o755),
    }


class Case(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        patcher = patch.object(tools, "MIN_AGENT_FILES", 1)
        patcher.start()
        self.addCleanup(patcher.stop)
        rows = []
        for target, (name, program, runner) in NODES.items():
            raw = fixtures.tar_bytes([(program, "file", node_bytes(target), 0o755)])
            rows.append(fixtures.entry(name, raw, "tar.xz", runner=runner, executable={
                "path": program, "sha256": sha(node_bytes(target))}))
        rows.append(fixtures.runtime_row()[0])
        path = self.root / "lock.json"
        path.write_bytes(fixtures.lock_bytes(rows))
        self.lock = tools.load_tool_lock(path)
        # The admitted source: the smoke script and the runtime receipt.
        self.source = self.root / "source"
        scripts = self.source / "desktop/packages/mastra-runtime/scripts"
        scripts.mkdir(parents=True)
        (scripts / "agent-smoke.mjs").write_text("// smoke\n")
        windows = self.source / "desktop/packaging/windows"
        windows.mkdir(parents=True)
        (windows / "vc-runtime-files.json").write_bytes(RECEIPT_BYTES)
        (windows / "VC-RUNTIME-NOTICE.txt").write_bytes(b"notice")
        (windows / "VC-RUNTIME-TERMS.txt").write_bytes(b"terms")

    def control_tool_lock(self):
        if not hasattr(self, "_control_tool_lock"):
            control = self.root / "control"
            path = control / ".github/release-drafts/package_tools.lock.json"
            path.parent.mkdir(parents=True)
            path.write_bytes((self.root / "lock.json").read_bytes())

            def git(*args):
                subprocess.run(["git", "-C", str(control), *args], check=True,
                               capture_output=True, text=True)

            git("init", "-q")
            git("config", "user.name", "Test")
            git("config", "user.email", "test@example.com")
            git("add", "-A")
            git("commit", "-qm", "fixture")
            self._control_tool_lock = (control, path, subprocess.check_output(
                ["git", "-C", str(control), "rev-parse", "HEAD"],
                text=True).strip())
        return self._control_tool_lock

    def agent(self, target=LINUX, name="built", files=None, smoke=None):
        root = self.root / name / "mastra-agent"
        for path, (raw, mode) in (files or tree_files(target)).items():
            file = root / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(raw)
            file.chmod(mode)
        inventory = tools._inventory(root)
        raw = (root / "agent.json").read_bytes()
        log = self.root / name / "check.log"
        log.write_bytes(b"check\n")
        return tools.AgentBuild(
            target=target, root=root, agent_json=json.loads(raw),
            agent_json_sha256=sha(raw), inventory=inventory, file_count=len(inventory),
            check={"status": "PASS", "log": log, "logSha256": sha(b"check\n"),
                   "report": {"status": "ok", "problemCount": 0, "target": target,
                              "files": len(inventory)}},
            smoke=smoke or {"status": "NOT_RUN", "reason": "the target is not this host",
                            "log": None, "logSha256": None},
            host_image=fixtures.JAMMY)

    def pack(self, agent=None, name="handoff", **more):
        agent = agent or self.agent()
        options = {"tools": self.lock, "source": self.source,
                   "source_revision": REVISION, "run": RUN, **more}
        return agent, agent_tree.pack_tree(agent, self.root / name, **options)

    def load(self, handoff, name="loaded", target=LINUX, **change):
        options = {"tree_sha256": handoff.tree_sha256,
                   "record_sha256": handoff.record_sha256, "target": target,
                   "tools": self.lock, "source": self.source, **change}
        archive = options.pop("archive", handoff.archive)
        record = options.pop("record", handoff.record)
        return agent_tree.load_tree(archive, record, self.root / name, **options)

    def rewrite(self, handoff, name, *, members=None, record=None):
        """A hostile handoff: other ZIP members and/or another record.

        ``members`` is a list of (ZipInfo, bytes); ``record`` changes the
        decoded record before it is written. The record's archive pin is
        updated, so only the rule under test refuses.
        """
        folder = self.root / name
        folder.mkdir()
        archive, target = folder / agent_tree.ARCHIVE_NAME, folder / agent_tree.RECORD_NAME
        if members is None:
            archive.write_bytes(handoff.archive.read_bytes())
        else:
            with ZipFile(archive, "x") as output:
                for info, raw in members:
                    output.writestr(info, raw)
        document = json.loads(handoff.record.read_bytes())
        raw = archive.read_bytes()
        document["archive"] = {"name": agent_tree.ARCHIVE_NAME, "sha256": sha(raw),
                               "bytes": len(raw)}
        if record is not None:
            record(document)
        target.write_bytes(json.dumps(document, sort_keys=True).encode() + b"\n")
        return dataclasses.replace(
            handoff, archive=archive, record=target, tree_sha256=sha(raw),
            record_sha256=sha(target.read_bytes()))

    def members(self, handoff):
        with ZipFile(handoff.archive) as archive:
            return [(info, archive.read(info)) for info in archive.infolist()]


def member(name, raw=b"x", mode=0o644, kind=stat.S_IFREG):
    info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
    info.create_system = 3
    info.external_attr = (kind | mode) << 16
    info.compress_type = ZIP_DEFLATED
    return info, raw


class PackTests(Case):
    def test_round_trip_keeps_every_file_mode_and_outcome(self):
        agent, handoff = self.pack()
        self.assertEqual(handoff.file_count, len(agent.inventory))
        self.assertEqual(handoff.total_bytes, sum(row["size"] for row in agent.inventory))
        self.assertEqual(handoff.tree_sha256, sha(handoff.archive.read_bytes()))
        self.assertEqual(handoff.record_sha256, sha(handoff.record.read_bytes()))
        self.assertEqual({path.name for path in handoff.archive.parent.iterdir()},
                         {agent_tree.ARCHIVE_NAME, agent_tree.RECORD_NAME})
        loaded = self.load(handoff)
        self.assertEqual(loaded.inventory, agent.inventory)
        self.assertEqual(tools._inventory(loaded.root), agent.inventory)
        self.assertEqual(loaded.root, self.root / "loaded" / "mastra-agent")
        self.assertEqual((loaded.target, loaded.agent_json, loaded.agent_json_sha256,
                          loaded.file_count, loaded.host_image),
                         (agent.target, agent.agent_json, agent.agent_json_sha256,
                          agent.file_count, agent.host_image))
        self.assertEqual(stat.S_IMODE((loaded.root / "node").stat().st_mode), 0o755)
        self.assertEqual(stat.S_IMODE((loaded.root / "agent.json").stat().st_mode), 0o644)
        self.assertEqual((loaded.root / "node_modules/pkg/empty.js").read_bytes(), b"")
        self.assertEqual(loaded.check["status"], "PASS")
        self.assertEqual(loaded.check["report"], agent.check["report"])
        self.assertEqual(loaded.check["logSha256"], agent.check["logSha256"])
        self.assertEqual((loaded.smoke["status"], loaded.smoke["reason"]),
                         ("NOT_RUN", "the target is not this host"))

    def test_record_is_self_attested_and_holds_no_local_path(self):
        agent, handoff = self.pack()
        raw = handoff.record.read_bytes()
        record = json.loads(raw)
        self.assertEqual(record["kind"], "intcad-client-agent-tree")
        self.assertIs(record["selfAttested"], True)
        self.assertEqual(record["target"], LINUX)
        self.assertEqual(record["run"], RUN)
        self.assertEqual(record["sourceRevision"], REVISION)
        self.assertEqual(record["toolLockSha256"], self.lock.sha256)
        self.assertEqual(record["fileCount"], len(agent.inventory))
        self.assertEqual(record["files"]["node"],
                         {"sha256": sha(node_bytes(LINUX)), "size": len(node_bytes(LINUX)),
                          "mode": "0755"})
        self.assertEqual(record["hostImage"]["runner"], "ubuntu-22.04")
        self.assertNotIn(str(self.root).encode(), raw)

    def test_archive_bytes_depend_only_on_the_tree(self):
        agent, first = self.pack()
        os.utime(agent.root / "agent.json", (1, 1))
        _, second = self.pack(agent, "again")
        self.assertEqual(first.tree_sha256, second.tree_sha256)
        self.assertEqual(first.record_sha256, second.record_sha256)
        with ZipFile(first.archive) as archive:
            infos = archive.infolist()
        self.assertEqual([info.filename for info in infos],
                         sorted(row["path"] for row in agent.inventory))
        for info in infos:
            self.assertEqual(stat.S_IFMT(info.external_attr >> 16), stat.S_IFREG)
            self.assertEqual(info.date_time, (1980, 1, 1, 0, 0, 0))

    def test_pack_refuses_a_tree_that_is_not_its_build(self):
        agent = self.agent()
        (agent.root / "agent/main.mjs").write_bytes(b"changed")
        with self.assertRaisesRegex(tools.Refused, "differs from its build"):
            self.pack(agent)
        (agent.root / "agent/main.mjs").write_bytes(b"main")
        os.symlink("main.mjs", agent.root / "agent/link.mjs")
        with self.assertRaisesRegex(tools.Refused, "differs from its build|link"):
            self.pack(agent, "link")

    def test_pack_refuses_a_failed_check_a_failed_smoke_and_a_used_folder(self):
        agent = self.agent()
        with self.assertRaisesRegex(tools.Refused, "check"):
            self.pack(dataclasses.replace(agent, check={"status": "FAIL"}))
        with self.assertRaisesRegex(tools.Refused, "smoke"):
            self.pack(dataclasses.replace(agent, smoke={"status": "FAIL"}), "smoke")
        (self.root / "used").mkdir()
        (self.root / "used" / "left").write_bytes(b"x")
        with self.assertRaises(tools.Refused):
            self.pack(agent, "used")

    def test_pack_refuses_a_node_that_is_not_the_lock_pin(self):
        files = tree_files(LINUX)
        files["node"] = (b"another node", 0o755)
        with self.assertRaisesRegex(tools.Refused, "Node program differs"):
            self.pack(self.agent(files=files))


class LoadTests(Case):
    def setUp(self):
        super().setUp()
        self.built, self.handoff = self.pack()

    def refused(self, message, handoff=None, **change):
        name = f"case-{len(list(self.root.iterdir()))}"
        with self.assertRaisesRegex(tools.Refused, message):
            self.load(handoff or self.handoff, name, **change)
        # Nothing of a refused tree is left to be used.
        self.assertFalse((self.root / name / "mastra-agent").exists())

    def test_refuses_other_digests_target_and_lock(self):
        self.refused("archive digest", tree_sha256=sha(b"other"))
        self.refused("record digest", record_sha256=sha(b"other"))
        self.refused("target", target=MACOS)
        self.refused("target", target="riscv64-unknown-linux-gnu")
        self.refused("digest", tree_sha256="sha256:XYZ")

    def test_refuses_an_archive_changed_after_the_record(self):
        folder = self.root / "tampered"
        folder.mkdir()
        raw = bytearray(self.handoff.archive.read_bytes())
        raw[len(raw) // 2] ^= 1
        (folder / "a.zip").write_bytes(bytes(raw))
        self.refused("archive digest", archive=folder / "a.zip")
        self.refused("archive digest", archive=folder / "a.zip",
                     tree_sha256=sha(bytes(raw)))

    def test_refuses_links_and_special_members(self):
        base = self.members(self.handoff)
        for label, kind in (("symlink", stat.S_IFLNK), ("directory", stat.S_IFDIR),
                            ("device", stat.S_IFCHR), ("fifo", stat.S_IFIFO),
                            ("no type", 0)):
            with self.subTest(label):
                members = [(member(info.filename, raw, 0o644, kind)
                            if info.filename == "agent/main.mjs" else (info, raw))
                           for info, raw in base]
                self.refused("regular file",
                             self.rewrite(self.handoff, f"kind-{label.replace(' ', '-')}",
                                          members=members))

    def test_refuses_a_link_target_smuggled_as_a_listed_file(self):
        # A symlink member whose "content" is its target, listed in the record
        # as an ordinary file of that size and digest.
        target = b"../../../../etc/passwd"

        def record(document):
            document["files"]["agent/main.mjs"] = {
                "sha256": sha(target), "size": len(target), "mode": "0644"}
            document["totalBytes"] += len(target) - len(b"main")

        members = [(member(info.filename, target, 0o777, stat.S_IFLNK)
                    if info.filename == "agent/main.mjs" else (info, raw))
                   for info, raw in self.members(self.handoff)]
        self.refused("regular file",
                     self.rewrite(self.handoff, "smuggled", members=members, record=record))

    def test_refuses_members_the_record_does_not_list_exactly(self):
        base = self.members(self.handoff)
        cases = {
            "extra": base + [member("extra.txt")],
            "traversal": base + [member("../escape.txt")],
            "absolute": base + [member("/etc/passwd")],
            "missing": base[:-1],
            "duplicate": base + [base[0]],
            "directory entry": base + [member("agent/", b"", 0o755, stat.S_IFDIR)],
        }
        for label, members in cases.items():
            with self.subTest(label), warnings.catch_warnings():
                warnings.simplefilter("ignore", UserWarning)  # zipfile: duplicate name
                self.refused("member set",
                             self.rewrite(self.handoff, "set-" + label.replace(" ", "-"),
                                          members=members))

    def test_refuses_member_bytes_size_or_mode_that_differ_from_the_record(self):
        base = self.members(self.handoff)

        def swap(name, raw=None, mode=None):
            return [((member(info.filename, data if raw is None else raw,
                             (info.external_attr >> 16) & 0o7777 if mode is None else mode))
                     if info.filename == name else (info, data)) for info, data in base]

        self.refused("size", self.rewrite(self.handoff, "longer",
                                          members=swap("agent/main.mjs", b"mainx")))
        self.refused("digest", self.rewrite(self.handoff, "other",
                                            members=swap("agent/main.mjs", b"niam")))
        self.refused("mode", self.rewrite(self.handoff, "mode",
                                          members=swap("agent/main.mjs", mode=0o755)))
        self.refused("mode", self.rewrite(self.handoff, "setuid",
                                          members=swap("node", mode=0o4755)))

    def test_refuses_a_zip_bomb_before_writing_it(self):
        # 64 MiB of zeros deflate to a few KiB; the record says four bytes.
        bomb = [(member(info.filename, bytes(64 * 1024 * 1024))
                 if info.filename == "agent/main.mjs" else (info, raw))
                for info, raw in self.members(self.handoff)]
        hostile = self.rewrite(self.handoff, "bomb", members=bomb)
        self.assertLess(hostile.archive.stat().st_size, 1024 * 1024)
        self.refused("size", hostile)

    def test_refuses_a_member_whose_stored_size_lies(self):
        # The central directory says four bytes; the deflate stream holds more.
        raw = bytearray(self.rewrite(
            self.handoff, "lie-source",
            members=[(member(info.filename, b"main" + bytes(1 << 20))
                      if info.filename == "agent/main.mjs" else (info, data))
                     for info, data in self.members(self.handoff)]).archive.read_bytes())
        at = raw.rfind(b"PK\x01\x02")
        while at != -1:
            length = struct.unpack_from("<H", raw, at + 28)[0]
            if raw[at + 46:at + 46 + length] == b"agent/main.mjs":
                struct.pack_into("<I", raw, at + 24, 4)
                break
            at = raw.rfind(b"PK\x01\x02", 0, at)
        self.assertNotEqual(at, -1)
        folder = self.root / "lie"
        folder.mkdir()
        (folder / "a.zip").write_bytes(bytes(raw))
        document = json.loads(self.handoff.record.read_bytes())
        document["archive"] = {"name": agent_tree.ARCHIVE_NAME, "sha256": sha(bytes(raw)),
                               "bytes": len(raw)}
        (folder / "r.json").write_bytes(json.dumps(document).encode())
        self.refused("local header", archive=folder / "a.zip",
                     record=folder / "r.json", tree_sha256=sha(bytes(raw)),
                     record_sha256=sha((folder / "r.json").read_bytes()))

    def test_refuses_an_encrypted_or_oddly_compressed_member(self):
        base = self.members(self.handoff)
        raw = bytearray(self.handoff.archive.read_bytes())
        at = raw.find(b"PK\x01\x02")
        struct.pack_into("<H", raw, at + 8, struct.unpack_from("<H", raw, at + 8)[0] | 1)
        folder = self.root / "encrypted"
        folder.mkdir()
        (folder / "a.zip").write_bytes(bytes(raw))
        document = json.loads(self.handoff.record.read_bytes())
        document["archive"] = {"name": agent_tree.ARCHIVE_NAME, "sha256": sha(bytes(raw)),
                               "bytes": len(raw)}
        (folder / "r.json").write_bytes(json.dumps(document).encode())
        self.refused("regular file|cannot be read", archive=folder / "a.zip",
                     record=folder / "r.json", tree_sha256=sha(bytes(raw)),
                     record_sha256=sha((folder / "r.json").read_bytes()))
        import zipfile
        odd = []
        for info, data in base:
            if info.filename == "agent/main.mjs":
                info, data = member(info.filename, data)
                info.compress_type = zipfile.ZIP_BZIP2
            odd.append((info, data))
        self.refused("regular file", self.rewrite(self.handoff, "bzip2", members=odd))

    def test_refuses_records_outside_the_agent_rules(self):
        def change(path, **fact):
            def apply(document):
                document["files"][path] = {**document["files"].get(path, {
                    "sha256": sha(b"x"), "size": 1, "mode": "0644"}), **fact}
            return apply

        def drop(path):
            return lambda document: document["files"].pop(path)

        cases = {
            "unsafe path": (change("../escape"), "unsafe"),
            "absolute path": (change("/etc/passwd"), "unsafe"),
            "backslash": (change("agent\\evil.js"), "unsafe"),
            "reserved name": (change("agent/NUL.txt"), "unsafe"),
            "trailing dot": (change("agent/name."), "unsafe"),
            "case collision": (change("AGENT/main.mjs"), "collides"),
            "writable mode": (change("agent/main.mjs", mode="0666"), "mode"),
            "numeric mode": (change("agent/main.mjs", mode=0o644), "invalid|mode"),
            "empty executable": (change("node_modules/pkg/empty.js", mode="0755"), "empty"),
            "empty with a digest": (change("node_modules/pkg/empty.js", sha256=sha(b"x")),
                                    "empty"),
            "negative size": (change("agent/main.mjs", size=-1), "invalid"),
            "boolean size": (change("agent/main.mjs", size=True), "invalid"),
            "extra fact": (change("agent/main.mjs", link="x"), "invalid"),
            "missing required": (drop("licenses/NODE-LICENSE.txt"), "required"),
            "node not executable": (change("node", mode="0644"), "executable|mode"),
        }
        for label, (apply, message) in cases.items():
            with self.subTest(label):
                self.refused(message, self.rewrite(
                    self.handoff, "rule-" + label.replace(" ", "-"), record=apply))

    def test_refuses_counts_and_sizes_outside_the_caps(self):
        def set_key(key, value):
            return lambda document: document.__setitem__(key, value)

        self.refused("count", self.rewrite(self.handoff, "count",
                                           record=set_key("fileCount", 3)))
        self.refused("size", self.rewrite(self.handoff, "total",
                                          record=set_key("totalBytes", 1)))
        with patch.object(tools, "MIN_AGENT_FILES", 5_000):
            self.refused("file count")
        with patch.object(tools, "MAX_AGENT_FILES", 3):
            self.refused("file count")
        with patch.object(tools, "MAX_AGENT_BYTES", 8):
            self.refused("exceeds")
        with patch.object(tools, "MAX_AGENT_FILE_BYTES", 8):
            self.refused("mode|size|exceeds")
        with patch.object(agent_tree, "MAX_ARCHIVE_BYTES", 64):
            self.refused("size")
        with patch.object(agent_tree, "MAX_RECORD_BYTES", 64):
            self.refused("record")

    def test_refuses_a_record_outside_its_schema(self):
        def apply(change):
            return lambda document: change(document)

        cases = {
            "kind": lambda d: d.__setitem__("kind", "other"),
            "schema": lambda d: d.__setitem__("schemaVersion", 2),
            "not attested": lambda d: d.__setitem__("selfAttested", False),
            "unknown key": lambda d: d.__setitem__("extra", 1),
            "missing key": lambda d: d.pop("check"),
            "archive name": lambda d: d["archive"].__setitem__("name", "../x.zip"),
            "check failed": lambda d: d["check"].__setitem__("status", "FAIL"),
            "smoke failed": lambda d: d["smoke"].__setitem__("status", "FAIL"),
            "files list": lambda d: d.__setitem__("files", []),
            "run": lambda d: d.__setitem__("run", {"runId": "17"}),
        }
        for label, change in cases.items():
            with self.subTest(label):
                self.refused("record|check|smoke", self.rewrite(
                    self.handoff, "schema-" + label.replace(" ", "-"), record=apply(change)))
        folder = self.root / "notjson"
        folder.mkdir()
        (folder / "r.json").write_bytes(b'{"kind": 1, "kind": 2}')
        self.refused("record", record=folder / "r.json",
                     record_sha256=sha(b'{"kind": 1, "kind": 2}'))

    def test_refuses_a_node_or_manifest_that_is_not_the_admitted_one(self):
        files = tree_files(LINUX)
        files["agent.json"] = (json.dumps({"target": MACOS}).encode(), 0o644)
        agent = self.agent(name="mac-manifest", files=files)
        agent = dataclasses.replace(agent, agent_json={"target": LINUX})
        _, handoff = self.pack(agent, "mac-handoff")
        self.refused("agent.json", handoff)

        def node(document):
            document["files"]["node"] = {"sha256": sha(b"another node"),
                                         "size": len(b"another node"), "mode": "0755"}

        members = [(member("node", b"another node", 0o755) if info.filename == "node"
                    else (info, raw)) for info, raw in self.members(self.handoff)]
        self.refused("Node program differs",
                     self.rewrite(self.handoff, "node", members=members, record=node))

    def test_refuses_a_work_folder_that_is_a_link_or_in_use(self):
        (self.root / "real").mkdir()
        os.symlink(self.root / "real", self.root / "linked")
        with self.assertRaises(tools.Refused):
            self.load(self.handoff, "linked")
        (self.root / "real" / "left").write_bytes(b"x")
        with self.assertRaises(tools.Refused):
            self.load(self.handoff, "real")

    def test_host_image_pattern_accepts_the_vs2026_image_id_and_rejects_odd_ones(self):
        good = {"runner": "windows-2025", "imageOS": "win25-vs2026",
                "imageVersion": "20261213.340.1", "architecture": "X64"}
        self.assertEqual(
            agent_tree._host_image(good),
            tools.HostImage("windows-2025", "win25-vs2026",
                            "20261213.340.1", "X64"))
        for value in ("Win25-vs2026", "win25--vs2026", "-win25", "win25-",
                      "win25_vs2026", "a" * 33):
            with self.subTest(value=value), self.assertRaises(tools.Refused):
                agent_tree._host_image({**good, "imageOS": value})

    def test_windows_tree_round_trips_with_its_recorded_modes(self):
        agent, handoff = self.pack(self.agent(WINDOWS, "win"), "win-handoff")
        loaded = self.load(handoff, "win-loaded", target=WINDOWS)
        self.assertEqual(loaded.inventory, agent.inventory)
        self.assertTrue((loaded.root / "node.exe").is_file())
        # On POSIX the unpacked modes are the record's: a tree left at other
        # modes is refused by the native lanes' own tree check. (On Windows a
        # file has no such mode and that check skips it; the record's stand.)
        with patch.object(agent_tree, "_apply_mode", lambda path, mode: path.chmod(0o600)):
            self.refused("differs from its record", handoff, target=WINDOWS)


class ArtifactTests(Case):
    def artifact(self, handoff, members=None, name="artifact.zip"):
        path = self.root / name
        with ZipFile(path, "x", ZIP_STORED) as archive:
            for member_name, raw in (members if members is not None else [
                    (agent_tree.RECORD_NAME, handoff.record.read_bytes()),
                    (agent_tree.ARCHIVE_NAME, handoff.archive.read_bytes())]):
                archive.writestr(member_name, raw)
        return path

    def test_reads_exactly_the_two_members_of_the_artifact(self):
        _, handoff = self.pack()
        archive, record = agent_tree.read_handoff(self.artifact(handoff), self.root / "in")
        self.assertEqual(archive.read_bytes(), handoff.archive.read_bytes())
        self.assertEqual(record.read_bytes(), handoff.record.read_bytes())
        loaded = agent_tree.load_tree(
            archive, record, self.root / "tree", tree_sha256=handoff.tree_sha256,
            record_sha256=handoff.record_sha256, target=LINUX, tools=self.lock,
            source=self.source)
        self.assertEqual(tools._inventory(loaded.root), loaded.inventory)

    def test_refuses_any_other_member_set(self):
        _, handoff = self.pack()
        pair = [(agent_tree.RECORD_NAME, b"{}"), (agent_tree.ARCHIVE_NAME, b"PK")]
        for index, members in enumerate((pair[:1], pair + [("extra", b"x")],
                                         [("../" + agent_tree.RECORD_NAME, b"{}"), pair[1]],
                                         [(agent_tree.RECORD_NAME, b""), pair[1]])):
            with self.subTest(index), self.assertRaises(tools.Refused):
                agent_tree.read_handoff(
                    self.artifact(handoff, members, f"bad-{index}.zip"),
                    self.root / f"in-{index}")


class SmokeTests(Case):
    def setUp(self):
        super().setUp()
        self.calls, self.code = [], 0
        self.summary = {"summary": "all passed", "cases": 28}

    def runner(self, argv, *, env, cwd, log, timeout):
        self.calls.append(([str(part) for part in argv], dict(env), Path(cwd)))
        (Path(argv[2]) / "left-by-the-smoke.txt").write_bytes(b"x")
        log.write_bytes(json.dumps(self.summary).encode() + b"\n")
        return self.code

    def smoke(self, agent, name="smoke", host=MACOS):
        return agent_tree.posix_smoke(agent, self.source, self.root / name,
                                      runner=self.runner, host=host)

    def loaded(self, target=MACOS):
        _, handoff = self.pack(self.agent(target, "b-" + target), "h-" + target)
        return handoff, self.load(handoff, "l-" + target, target=target)

    def test_smoke_runs_the_trees_own_node_on_a_disposable_copy(self):
        handoff, agent = self.loaded()
        ambient = {"GITHUB_TOKEN": "t", "NODE_OPTIONS": "--inspect", "HOME": "/ambient"}
        with patch.dict(os.environ, ambient):
            smoked = self.smoke(agent)
        (argv, env, cwd), = self.calls
        copy = self.root / "smoke" / "smoke" / "mastra-agent"
        self.assertEqual(argv, [str(copy / "node"), str(
            self.source / "desktop/packages/mastra-runtime/scripts/agent-smoke.mjs"), str(copy)])
        self.assertEqual(set(env), {"PATH", "HOME", "TMPDIR", "LANG"})
        self.assertEqual(env["PATH"], tools.SYSTEM_PATH)
        self.assertTrue(env["HOME"].startswith(str(self.root / "smoke")))
        self.assertEqual(smoked.smoke["status"], "PASS")
        self.assertEqual(smoked.smoke["summary"]["cases"], 28)
        self.assertEqual(smoked.smoke["logSha256"], sha(smoked.smoke["log"].read_bytes()))
        # The verified tree is untouched: the smoke wrote into its copy.
        self.assertEqual(tools._inventory(agent.root), agent.inventory)

    def test_smoke_refuses_another_host_a_failure_and_a_changed_tree(self):
        handoff, agent = self.loaded()
        with self.assertRaisesRegex(tools.Refused, "host"):
            self.smoke(agent, "linux", host=LINUX)
        with self.assertRaisesRegex(tools.Refused, "host"):
            self.smoke(dataclasses.replace(agent, target=WINDOWS), "windows", host=MACOS)
        self.code = 1
        with self.assertRaisesRegex(tools.Refused, "smoke failed"):
            self.smoke(agent, "failed")
        self.code, self.summary = 0, {"summary": "failed: a case", "cases": 28}
        with self.assertRaisesRegex(tools.Refused, "smoke failed"):
            self.smoke(agent, "case")
        self.summary = {"summary": "all passed", "cases": 28}
        (agent.root / "agent/main.mjs").write_bytes(b"changed")
        with self.assertRaisesRegex(tools.Refused, "differs from its build"):
            self.smoke(agent, "changed")

    def test_smoke_record_is_self_attested_and_bound_to_the_tree(self):
        handoff, agent = self.loaded()
        smoked = self.smoke(agent)
        raw = agent_tree.smoke_record(smoked, tree_sha256=handoff.tree_sha256,
                                      record_sha256=handoff.record_sha256, run=RUN)
        record = json.loads(raw)
        self.assertEqual(record["kind"], "intcad-client-agent-smoke")
        self.assertIs(record["selfAttested"], True)
        self.assertEqual((record["target"], record["treeSha256"], record["recordSha256"],
                          record["run"]),
                         (MACOS, handoff.tree_sha256, handoff.record_sha256, RUN))
        self.assertEqual(record["smoke"]["status"], "PASS")
        self.assertNotIn(str(self.root).encode(), raw)
        accepted = agent_tree.accept_smoke(agent, raw, tree_sha256=handoff.tree_sha256,
                                           record_sha256=handoff.record_sha256)
        self.assertEqual(accepted.smoke["status"], "PASS")
        self.assertEqual(accepted.smoke["summary"]["cases"], 28)
        self.assertIs(accepted.smoke["selfAttested"], True)
        self.assertEqual(accepted.inventory, agent.inventory)

    def test_accept_refuses_a_record_for_another_tree_or_a_failure(self):
        handoff, agent = self.loaded()
        raw = agent_tree.smoke_record(self.smoke(agent), tree_sha256=handoff.tree_sha256,
                                      record_sha256=handoff.record_sha256, run=RUN)

        def accept(data=raw, agent=agent, **change):
            options = {"tree_sha256": handoff.tree_sha256,
                       "record_sha256": handoff.record_sha256, **change}
            return agent_tree.accept_smoke(agent, data, **options)

        def changed(apply):
            document = json.loads(raw)
            apply(document)
            return json.dumps(document).encode()

        with self.assertRaisesRegex(tools.Refused, "another tree"):
            accept(tree_sha256=sha(b"other"))
        with self.assertRaisesRegex(tools.Refused, "another tree"):
            accept(record_sha256=sha(b"other"))
        with self.assertRaisesRegex(tools.Refused, "another tree"):
            accept(agent=dataclasses.replace(agent, target=LINUX))
        for label, apply in {
                "failed": lambda d: d["smoke"].__setitem__("status", "FAIL"),
                "not run": lambda d: d["smoke"].__setitem__("status", "NOT_RUN"),
                "not attested": lambda d: d.__setitem__("selfAttested", False),
                "kind": lambda d: d.__setitem__("kind", "intcad-client-agent-tree"),
                "unknown": lambda d: d.__setitem__("extra", 1)}.items():
            with self.subTest(label), self.assertRaises(tools.Refused):
                accept(changed(apply))
        with self.assertRaises(tools.Refused):
            accept(b"not json")

    def test_windows_record_needs_the_runtime_probe_result(self):
        _, handoff = self.pack(self.agent(WINDOWS, "bw"), "hw")
        agent = self.load(handoff, "lw", target=WINDOWS)
        log = self.root / "smoke.log"
        log.write_bytes(b"s")
        runtime = {"status": "PASS", "loaded": ["node_modules/a/VCRUNTIME140.dll"],
                   "sha256": sha(DLL), "log": log, "logSha256": sha(b"s")}
        passed = {"status": "PASS", "summary": {"summary": "all passed", "cases": 28},
                  "log": log, "logSha256": sha(b"s")}
        with self.assertRaisesRegex(tools.Refused, "VCRUNTIME140"):
            agent_tree.smoke_record(dataclasses.replace(agent, smoke=passed),
                                    tree_sha256=handoff.tree_sha256,
                                    record_sha256=handoff.record_sha256, run=RUN)
        smoked = dataclasses.replace(agent, smoke={**passed, "vcRuntime": runtime})
        raw = agent_tree.smoke_record(smoked, tree_sha256=handoff.tree_sha256,
                                      record_sha256=handoff.record_sha256, run=RUN)
        accepted = agent_tree.accept_smoke(agent, raw, tree_sha256=handoff.tree_sha256,
                                           record_sha256=handoff.record_sha256)
        self.assertEqual(accepted.smoke["vcRuntime"]["status"], "PASS")
        self.assertEqual(accepted.smoke["vcRuntime"]["loaded"],
                         ["node_modules/a/VCRUNTIME140.dll"])
        document = json.loads(raw)
        document["smoke"].pop("vcRuntime")
        with self.assertRaisesRegex(tools.Refused, "VCRUNTIME140"):
            agent_tree.accept_smoke(agent, json.dumps(document).encode(),
                                    tree_sha256=handoff.tree_sha256,
                                    record_sha256=handoff.record_sha256)


def deflate(raw):
    packer = zlib.compressobj(zlib.Z_DEFAULT_COMPRESSION, zlib.DEFLATED, -15)
    return packer.compress(raw) + packer.flush()


def raw_zip(members, *, prefix=b"", trailing=b"", comment=b"", count=None,
            tail=None, between=b""):
    """Write a ZIP byte by byte, as the packer does unless a member says otherwise.

    A member is a dict: ``name``, ``data``, ``mode`` and optional overrides:
    ``stream`` (the stored bytes), ``local`` and ``central`` (header fields by
    name), ``gap`` (bytes before its local header), ``descriptor`` (bytes
    after its data). ``between`` goes between the last member and the central
    directory; ``tail`` replaces the end record.
    """
    body, central = bytearray(prefix), bytearray()
    for item in members:
        name = item["name"].encode()
        stream = item.get("stream", deflate(item["data"]))
        fields = {"version": 20, "flags": 0, "method": 8, "time": 0, "date": 33,
                  "crc": zlib.crc32(item["data"]), "csize": len(stream),
                  "usize": len(item["data"]), "name": name, "extra": b""}
        body += item.get("gap", b"")
        offset = len(body)
        local = {**fields, **item.get("local", {})}
        body += struct.pack("<4s5H3L2H", b"PK\x03\x04", local["version"], local["flags"],
                            local["method"], local["time"], local["date"], local["crc"],
                            local["csize"], local["usize"], len(local["name"]),
                            len(local["extra"])) + local["name"] + local["extra"]
        body += stream + item.get("descriptor", b"")
        entry = {**fields, "made": 788, "comment": b"", "disk": 0, "internal": 0,
                 "external": (stat.S_IFREG | item["mode"]) << 16, "offset": offset,
                 **item.get("central", {})}
        central += struct.pack(
            "<4s6H3L5H2L", b"PK\x01\x02", entry["made"], entry["version"], entry["flags"],
            entry["method"], entry["time"], entry["date"], entry["crc"], entry["csize"],
            entry["usize"], len(entry["name"]), len(entry["extra"]), len(entry["comment"]),
            entry["disk"], entry["internal"], entry["external"], entry["offset"]) \
            + entry["name"] + entry["extra"] + entry["comment"]
    body += between
    count = len(members) if count is None else count
    end = struct.pack("<4s4H2LH", b"PK\x05\x06", 0, 0, count, count, len(central),
                      len(body), len(comment)) + comment
    return bytes(body) + bytes(central) + (end if tail is None else tail(
        len(members), len(central), len(body))) + trailing


class StrictArchiveTests(Case):
    """The archive must be, byte for byte, the kind of ZIP the packer writes."""

    def setUp(self):
        super().setUp()
        self.built, self.handoff = self.pack()
        self.plain = [{"name": row["path"], "mode": int(row["mode"], 8),
                       "data": (self.built.root / row["path"]).read_bytes()}
                      for row in self.built.inventory]

    def members(self, name="agent/main.mjs", **change):
        return [{**item, **change} if item["name"] == name else dict(item)
                for item in self.plain]

    def hostile(self, raw, record=None):
        folder = self.root / f"hostile-{len(list(self.root.iterdir()))}"
        folder.mkdir()
        (folder / "a.zip").write_bytes(raw)
        document = json.loads(self.handoff.record.read_bytes())
        document["archive"] = {"name": agent_tree.ARCHIVE_NAME, "sha256": sha(raw),
                               "bytes": len(raw)}
        if record is not None:
            record(document)
        (folder / "r.json").write_bytes(json.dumps(document).encode())
        return dataclasses.replace(
            self.handoff, archive=folder / "a.zip", record=folder / "r.json",
            tree_sha256=sha(raw), record_sha256=sha((folder / "r.json").read_bytes()))

    def refused(self, message, raw, record=None):
        name = f"case-{len(list(self.root.iterdir()))}"
        with self.assertRaisesRegex(tools.Refused, message):
            self.load(self.hostile(raw, record), name)
        self.assertFalse((self.root / name / "mastra-agent").exists())

    def test_the_test_writer_writes_what_the_packer_writes(self):
        # The control: every hostile case below differs from this in one way.
        raw = raw_zip(self.plain)
        self.assertEqual(raw, self.handoff.archive.read_bytes())
        loaded = self.load(self.hostile(raw), "control")
        self.assertEqual(loaded.inventory, self.built.inventory)

    def test_refuses_bytes_before_between_or_after_the_members(self):
        raw = raw_zip(self.plain)
        self.refused("end record", raw + b"trailing")
        self.refused("end record", raw_zip(self.plain, comment=b"note"))
        self.refused("contiguous", raw_zip(self.plain, prefix=b"#!/bin/sh\n"))
        self.refused("contiguous", raw_zip(self.members(gap=b"hidden")))
        self.refused("contiguous", raw_zip(self.plain, between=b"hidden"))
        # Prefixed data with the offsets left as the packer wrote them: zipfile
        # would find the members by adjusting for the prefix.
        self.refused("end record|central directory", b"prefix" + raw)

    def test_refuses_zip64_and_split_archives(self):
        def zip64(count, size, offset):
            record = struct.pack("<4sQ2H2L4Q", b"PK\x06\x06", 44, 45, 45, 0, 0, count,
                                 count, size, offset)
            locator = struct.pack("<4sLQL", b"PK\x06\x07", 0, offset + size, 1)
            return record + locator + struct.pack(
                "<4s4H2LH", b"PK\x05\x06", 0, 0, 0xFFFF, 0xFFFF, 0xFFFFFFFF, 0xFFFFFFFF, 0)

        self.refused("end record|central directory", raw_zip(self.plain, tail=zip64))
        self.refused("end record", raw_zip(self.plain, tail=lambda count, size, offset:
                                           struct.pack("<4s4H2LH", b"PK\x05\x06", 1, 1, count,
                                                       count, size, offset, 0)))
        extra = struct.pack("<2H2Q", 1, 16, 4, 6)
        self.refused("central header", raw_zip(self.members(central={"extra": extra})))
        self.refused("local header|contiguous",
                     raw_zip(self.members(local={"extra": extra})))
        self.refused("central header", raw_zip(self.members(central={"disk": 1})))

    def test_refuses_a_central_directory_outside_its_bounds(self):
        self.refused("central directory", raw_zip(self.plain, count=len(self.plain) - 1))
        self.refused("central directory", raw_zip(self.plain, count=len(self.plain) + 1))
        with patch.object(tools, "MAX_AGENT_FILES", len(self.plain) - 1):
            with self.assertRaisesRegex(tools.Refused, "file count"):
                self.load(self.hostile(raw_zip(self.plain)), "count")
        with patch.object(agent_tree, "MAX_CENTRAL_BYTES", 64):
            self.refused("central directory", raw_zip(self.plain))
        self.refused("central header",
                     raw_zip(self.members(central={"comment": b"x" * 9})))
        self.refused("order", raw_zip(list(reversed(self.plain))))

    def test_refuses_a_local_header_that_differs_from_the_central_one(self):
        data = b"main"
        for label, local in {
                "size": {"usize": 5}, "compressed size": {"csize": 1},
                "crc": {"crc": zlib.crc32(b"other")}, "method": {"method": 0},
                "flags": {"flags": 0x800}, "version": {"version": 45},
                "time": {"time": 1}, "date": {"date": 34},
                "name": {"name": b"agent/MAIN.mjs"},
                "longer name": {"name": b"agent/main.mjs.x"}}.items():
            with self.subTest(label):
                self.refused("local header|contiguous",
                             raw_zip(self.members(local=local)))
        self.assertEqual(self.members()[1]["data"], data)

    def test_refuses_descriptors_encryption_and_other_methods(self):
        descriptor = struct.pack("<4s3L", b"PK\x07\x08", zlib.crc32(b"main"),
                                 len(deflate(b"main")), 4)
        for label, change in {
                "data descriptor": {"local": {"flags": 8, "crc": 0, "csize": 0, "usize": 0},
                                    "central": {"flags": 8}, "descriptor": descriptor},
                "descriptor flag only": {"local": {"flags": 8}, "central": {"flags": 8}},
                "encrypted": {"local": {"flags": 1}, "central": {"flags": 1}},
                "strong encryption": {"local": {"flags": 0x41}, "central": {"flags": 0x41}},
                "masked headers": {"local": {"flags": 0x2000}, "central": {"flags": 0x2000}},
                "utf-8 flag": {"local": {"flags": 0x800}, "central": {"flags": 0x800}},
                "stored": {"stream": b"main", "local": {"method": 0},
                           "central": {"method": 0}},
                "bzip2": {"local": {"method": 12}, "central": {"method": 12}},
                "another date": {"local": {"date": 34}, "central": {"date": 34}},
                "made on another system": {"central": {"made": 20}},
                "internal attributes": {"central": {"internal": 1}},
                "dos attributes": {"central": {"external": ((stat.S_IFREG | 0o644) << 16) | 1}},
        }.items():
            with self.subTest(label):
                self.refused("regular file|central header", raw_zip(self.members(**change)))

    def test_refuses_a_stream_that_is_not_exactly_its_declared_sizes(self):
        bomb = deflate(b"main" + bytes(4 * 1024 * 1024))
        cases = {
            # Declared four bytes in both headers; the stream inflates to 4 MiB.
            "longer than declared": {"stream": bomb},
            # A complete stream, then bytes the decompressor never reads.
            "unused input": {"stream": deflate(b"main") + b"hidden"},
            # A second complete stream after the first.
            "two streams": {"stream": deflate(b"main") + deflate(b"more")},
            "truncated": {"stream": deflate(b"main")[:-1]},
            "shorter than declared": {"stream": deflate(b"mai")},
            "not deflate": {"stream": b"\xff\xff\xff\xff"},
            "wrong checksum": {"local": {"crc": 1}, "central": {"crc": 1}},
        }
        for label, change in cases.items():
            with self.subTest(label):
                self.refused("stream|size|digest|cannot be read|checksum",
                             raw_zip(self.members(**change)))
        # The bomb is refused before it is written out in full.
        name = f"case-{len(list(self.root.iterdir()))}"
        written = []
        real = agent_tree._inflate

        def spy(stream, entry, fact, output=None):
            try:
                return real(stream, entry, fact, output)
            finally:
                if output is not None and entry["name"] == "agent/main.mjs":
                    written.append(output.tell())

        with patch.object(agent_tree, "_inflate", spy), self.assertRaises(tools.Refused):
            self.load(self.hostile(raw_zip(self.members(stream=bomb))), name)
        self.assertTrue(written and written[0] <= 2 * agent_tree.BLOCK, written)

    def test_pack_reads_its_own_archive_back_strictly(self):
        import package_assemble
        real = package_assemble._zip

        def loose(path, members):
            real(path, members)
            with open(path, "ab") as output:
                output.write(b"trailing")

        with patch.object(package_assemble, "_zip", loose), \
                self.assertRaisesRegex(tools.Refused, "end record"):
            self.pack(self.built, "loose")


class RuntimePinTests(Case):
    """A Windows tree must carry the lock's VCRUNTIME140.dll, exactly where placed."""

    def hostile(self, change, name):
        files = tree_files(WINDOWS)
        change(files)
        return self.agent(WINDOWS, name, files=files)

    def cases(self):
        other = fixtures.pe_bytes(payload=b"another runtime")
        return {
            "another DLL at a placement": (
                lambda files: files.__setitem__(RUNTIMES[0], (other, 0o644)), "differs"),
            "a truncated DLL": (
                lambda files: files.__setitem__(RUNTIMES[1], (DLL[:-1], 0o644)), "differs"),
            "a missing placement": (lambda files: files.pop(RUNTIMES[1]), "missing"),
            "an extra copy beside node.exe": (
                lambda files: files.__setitem__("VCRUNTIME140.dll", (DLL, 0o644)), "outside"),
            "an extra copy by another case": (
                lambda files: files.__setitem__("node_modules/evil/vcruntime140.DLL",
                                                (other, 0o644)), "outside"),
            "another receipt": (
                lambda files: files.__setitem__("vc-runtime-receipt.json", (b"{}", 0o644)),
                "receipt"),
        }

    def test_pack_refuses_a_tree_without_exactly_the_pinned_runtime(self):
        for index, (label, (change, message)) in enumerate(self.cases().items()):
            with self.subTest(label), self.assertRaisesRegex(
                    tools.Refused, "Visual C\\+\\+ runtime.*" + message):
                self.pack(self.hostile(change, f"b{index}"), f"h{index}")

    def test_load_refuses_a_hostile_builders_tree(self):
        # The builder is candidate-controlled: it can pack whatever it likes
        # with a record that matches. Only the lock and the source decide.
        for index, (label, (change, message)) in enumerate(self.cases().items()):
            agent = self.hostile(change, f"b{index}")
            with patch.object(agent_tree, "_require_runtime_files", lambda *a, **k: None):
                _, handoff = self.pack(agent, f"h{index}")
            with self.subTest(label), self.assertRaisesRegex(
                    tools.Refused, "Visual C\\+\\+ runtime.*" + message):
                self.load(handoff, f"l{index}", target=WINDOWS)
            self.assertFalse((self.root / f"l{index}" / "mastra-agent").exists())

    def test_a_windows_tree_needs_the_admitted_source(self):
        agent = self.agent(WINDOWS, "b")
        with self.assertRaisesRegex(tools.Refused, "source"):
            self.pack(agent, "h", source=None)
        _, handoff = self.pack(agent, "h2")
        with self.assertRaisesRegex(tools.Refused, "source"):
            self.load(handoff, "l", target=WINDOWS, source=None)
        self.assertEqual(self.load(handoff, "l2", target=WINDOWS).inventory, agent.inventory)
        # Other targets need none, and may not carry the runtime at all.
        _, linux = self.pack(self.agent(LINUX, "bl"), "hl", source=None)
        self.assertEqual(self.load(linux, "ll", source=None).target, LINUX)

    def test_the_lock_decides_not_the_candidates_receipt(self):
        # A source whose receipt names other bytes than the lock is refused.
        other = fixtures.pe_bytes(payload=b"another runtime")
        receipt = json.loads(RECEIPT_BYTES)
        receipt["files"][0]["sha256"] = sha(other)[len("sha256:"):]
        (self.source / "desktop/packaging/windows/vc-runtime-files.json").write_bytes(
            json.dumps(receipt).encode())
        files = tree_files(WINDOWS)
        for path in RUNTIMES:
            files[path] = (other, 0o644)
        files["vc-runtime-receipt.json"] = (json.dumps(receipt).encode(), 0o644)
        with self.assertRaisesRegex(tools.Refused, "different VCRUNTIME140.dll bytes"):
            self.pack(self.agent(WINDOWS, "b", files=files), "h")


class FetchTests(Case):
    """A smoke job takes the artifact by ID and digest before it reads a member."""

    CONTEXT = {"run_id": 17, "attempt": 1, "workflow_sha": "a" * 40}

    def artifact(self, handoff, extra=()):
        buffer = io.BytesIO()
        with ZipFile(buffer, "w", ZIP_STORED) as outer:
            outer.writestr(agent_tree.RECORD_NAME, handoff.record.read_bytes())
            outer.writestr(agent_tree.ARCHIVE_NAME, handoff.archive.read_bytes())
            for name, raw in extra:
                outer.writestr(name, raw)
        return buffer.getvalue()

    def reader(self, raw, **change):
        case = self
        record = {"id": 5, "name": "intcad-agent-tree-linux-x64", "expired": False,
                  "size_in_bytes": len(raw), "digest": sha(raw),
                  "workflow_run": {"id": 17, "repository_id": 1472230509,
                                   "head_repository_id": 1472230509, "head_branch": "main",
                                   "head_sha": "a" * 40}, **change}

        class Reader:
            routes = []

            def fetch(self, path, limit):
                self.routes.append(path)
                return json.dumps(record).encode()

            def download(self, path, limit, sink):
                self.routes.append(path)
                case.assertLessEqual(limit, agent_tree.MAX_ARTIFACT_BYTES)
                sink.write(raw)

        return Reader()

    def fetch(self, reader, digest, name="in", artifact_id=5, platform="linux-x64"):
        return agent_tree.fetch_handoff(reader, artifact_id, digest, platform,
                                        self.root / name, self.CONTEXT)

    def test_fetches_by_id_and_digest_then_takes_the_two_files(self):
        _, handoff = self.pack()
        raw = self.artifact(handoff)
        reader = self.reader(raw)
        archive, record = self.fetch(reader, sha(raw))
        self.assertEqual(reader.routes, [
            "repos/intgral-ai/intcad-client/actions/artifacts/5",
            "repos/intgral-ai/intcad-client/actions/artifacts/5/zip"])
        self.assertEqual((archive.read_bytes(), record.read_bytes()),
                         (handoff.archive.read_bytes(), handoff.record.read_bytes()))
        self.assertEqual({path.name for path in archive.parent.iterdir()},
                         {agent_tree.ARCHIVE_NAME, agent_tree.RECORD_NAME})

    def refused(self, message, reader, digest, name, **more):
        with self.assertRaisesRegex(tools.Refused, message):
            self.fetch(reader, digest, name, **more)
        # Nothing of a refused artifact is left where the smoke looks.
        self.assertFalse((self.root / name / agent_tree.ARCHIVE_NAME).exists())
        self.assertFalse((self.root / name / agent_tree.RECORD_NAME).exists())

    def test_refuses_an_artifact_that_is_not_the_uploaded_one(self):
        _, handoff = self.pack()
        raw = self.artifact(handoff)
        # The bytes served differ from the upload's digest: refused before any
        # member is read.
        other = self.artifact(handoff, [("run-me.sh", b"#!/bin/sh\n")])
        with patch.object(agent_tree, "read_handoff") as read:
            self.refused("digest", self.reader(other, digest=sha(raw)), sha(raw), "served")
            self.refused("digest", self.reader(raw), sha(other), "pinned")
            self.refused("name", self.reader(raw, name="intcad-agent-tree-windows-x64"),
                         sha(raw), "named")
            self.refused("run", self.reader(raw, workflow_run={
                "id": 18, "repository_id": 1472230509, "head_repository_id": 1472230509,
                "head_branch": "main", "head_sha": "a" * 40}), sha(raw), "run")
            self.refused("expired", self.reader(raw, expired=True), sha(raw), "expired")
            with patch.object(agent_tree, "MAX_ARTIFACT_BYTES", 64):
                self.refused("size", self.reader(raw), sha(raw), "big")
            read.assert_not_called()
        for bad in ("sha256:XYZ", "", None):
            with self.assertRaises(tools.Refused):
                self.fetch(self.reader(raw), bad, "malformed")
        for bad in (0, -1, "5", True):
            with self.assertRaises(tools.Refused):
                self.fetch(self.reader(raw), sha(raw), "id", artifact_id=bad)

    def test_refuses_an_outer_member_beyond_the_two_files(self):
        # The digest is the uploader's own: a hostile build job can upload a
        # third file with a matching digest. It must not reach the runner's disk.
        _, handoff = self.pack()
        for index, extra in enumerate(([("run-me.sh", b"#!/bin/sh\n")],
                                       [("../escape", b"x")],
                                       [("nested/" + agent_tree.ARCHIVE_NAME, b"x")])):
            raw = self.artifact(handoff, extra)
            with self.subTest(extra[0][0]):
                self.refused("member set", self.reader(raw), sha(raw), f"extra-{index}")
                self.assertFalse((self.root / f"extra-{index}").exists()
                                 and any((self.root / f"extra-{index}").rglob("*.sh")))


class LogTests(Case):
    """Nothing a candidate wrote may reach the runner as a workflow command."""

    HOSTILE = ("::set-output name=tree_sha256::sha256:" + "0" * 64,
               "::add-mask::sha256", "::error file=a.py::forged", "##[error]forged",
               "::stop-commands::guess", "::guess::")

    def environment(self):
        output = self.root / "output"
        output.write_bytes(b"")
        temp = self.root / "runner-temp"
        shutil.rmtree(temp, ignore_errors=True)
        temp.mkdir()
        (self.root / "candidate").mkdir(exist_ok=True)
        _, lock_path, workflow_sha = self.control_tool_lock()
        return {"RUNNER_TEMP": str(temp), "GITHUB_OUTPUT": str(output),
                "GITHUB_RUN_ID": "17", "GITHUB_RUN_ATTEMPT": "1",
                "GITHUB_WORKFLOW_SHA": workflow_sha,
                "GITHUB_WORKSPACE": str(self.root),
                "INTCAD_AGENT_SOURCE_COMMIT": REVISION,
                "INTCAD_AGENT_TOOL_LOCK": str(lock_path)}

    def run_main(self, build, argv=("build", "--platform", "linux-x64")):
        environ = self.environment()
        out, err = io.StringIO(), io.StringIO()
        with patch.object(agent_tree.package_tools, "build_agent", build), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = agent_tree.main(list(argv), environ)
        return code, out.getvalue(), err.getvalue()

    def guarded(self, text):
        """Require one stop-commands region around everything; return its token."""
        lines = text.splitlines()
        self.assertRegex(lines[0], r"^::stop-commands::[0-9a-f]{64}$")
        token = lines[0][len("::stop-commands::"):]
        self.assertEqual(lines[-1], f"::{token}::")
        self.assertNotIn(f"::{token}::", lines[1:-1])
        self.assertTrue(text.endswith("\n"))
        return token

    def test_a_failed_build_replays_candidate_output_only_inside_stop_commands(self):
        def build(target, source, lock, work, **more):
            logs = work / target / "logs"
            logs.mkdir(parents=True)
            (logs / "build.log").write_text("npm said:\n" + "\n".join(self.HOSTILE) + "\n")
            raise tools.Refused("agent build failed\n::error::from the message")

        code, out, err = self.run_main(build)
        self.assertEqual((code, err), (1, ""))
        token = self.guarded(out)
        for line in self.HOSTILE:
            self.assertIn(line, out.splitlines()[1:-1])
        self.assertIn("::error::from the message", out)
        # Each run has its own token, made after the candidate's last command.
        self.assertNotEqual(token, self.guarded(self.run_main(build)[1]))

    def test_a_passing_build_and_a_crash_are_guarded_too(self):
        hostile = "all passed\n::add-mask::x"

        def build(target, source, lock, work, **more):
            log = self.root / "smoke.log"
            log.write_bytes(b"s")
            return self.agent(LINUX, "ok", smoke={
                "status": "PASS", "log": log, "logSha256": sha(b"s"),
                "summary": {"summary": "all passed", "cases": 28, "system": hostile}})

        code, out, err = self.run_main(build)
        self.assertEqual((code, err), (0, ""))
        self.guarded(out)
        self.assertNotIn("\n::add-mask::x", out)   # JSON keeps it on its line, escaped

        def crash(target, source, lock, work, **more):
            raise RuntimeError("unexpected\n::set-output name=a::b")

        code, out, err = self.run_main(crash)
        self.assertEqual((code, err), (1, ""))
        self.guarded(out)
        self.assertIn("::set-output name=a::b", out.splitlines()[1:-1])


class BinaryReadTests(Case):
    def test_file_digest_opens_in_binary_mode(self):
        # Windows' C runtime opens a descriptor in text mode unless O_BINARY
        # is given: line ends would be translated and Ctrl-Z would end the file.
        seen = []
        real = os.open

        def spy(path, flags, *more, **options):
            seen.append(flags)
            return real(path, flags & ~0x8000, *more, **options)

        path = self.root / "file"
        raw = b"a\r\nb\x1ac"
        path.write_bytes(raw)
        with patch.object(tools.os, "O_BINARY", 0x8000, create=True), \
                patch.object(tools.os, "open", spy):
            self.assertEqual(tools._file_digest(path, 64), (len(raw), sha(raw)))
        self.assertTrue(seen and all(flags & 0x8000 for flags in seen))


class CommandTests(Case):
    """The job entry points, with the build and the smoke replaced by stand-ins."""

    def environment(self, **more):
        output = self.root / f"output-{len(list(self.root.iterdir()))}"
        output.write_bytes(b"")
        temp = self.root / "runner-temp"
        temp.mkdir(exist_ok=True)
        _, lock_path, workflow_sha = self.control_tool_lock()
        return {"RUNNER_TEMP": str(temp), "GITHUB_OUTPUT": str(output),
                "GITHUB_RUN_ID": "17", "GITHUB_RUN_ATTEMPT": "1",
                "GITHUB_WORKFLOW_SHA": workflow_sha,
                "GITHUB_WORKSPACE": str(self.root),
                "INTCAD_AGENT_SOURCE_COMMIT": REVISION,
                "INTCAD_AGENT_TOOL_LOCK": str(lock_path),
                "ImageOS": "macos15", "ImageVersion": "20261201.0001",
                "RUNNER_ARCH": "ARM64", **more}, output

    def main(self, argv, environ):
        with contextlib.redirect_stdout(io.StringIO()), \
                contextlib.redirect_stderr(io.StringIO()):
            return agent_tree.main(argv, environ)

    def outputs(self, path):
        return dict(line.split("=", 1) for line in path.read_text().splitlines())

    def test_build_packs_the_built_tree_and_writes_its_pins(self):
        (self.root / "candidate").mkdir()
        environ, output = self.environment()
        seen = {}

        def build(target, source, lock, work, **more):
            seen.update(target=target, source=source, work=work)
            return self.agent(MACOS, "cmd")

        with patch.object(agent_tree.package_tools, "build_agent", build):
            self.assertEqual(self.main(["build", "--platform", "macos-arm64"], environ), 0)
        self.assertEqual((seen["target"], seen["source"]), (MACOS, self.root / "candidate"))
        values = self.outputs(output)
        folder = self.root / "runner-temp" / "intcad-agent-tree"
        self.assertEqual(values["tree_sha256"],
                         sha((folder / agent_tree.ARCHIVE_NAME).read_bytes()))
        self.assertEqual(values["record_sha256"],
                         sha((folder / agent_tree.RECORD_NAME).read_bytes()))
        self.assertEqual(values["target"], MACOS)
        self.assertEqual(set(values), {"tree_sha256", "record_sha256", "target",
                                       "file_count", "total_bytes", "tree_bytes"})
        self.assertEqual(
            json.loads((folder / agent_tree.RECORD_NAME).read_bytes())["run"],
            {**RUN, "workflowSha": self.control_tool_lock()[2]})

    def test_crlf_tool_lock_worktree_is_refused_before_build(self):
        (self.root / "candidate").mkdir()
        _, lock_path, _ = self.control_tool_lock()
        original = lock_path.read_bytes()
        converted = original.replace(b", ", b",\r\n")
        self.assertNotEqual(original, converted)
        lock_path.write_bytes(converted)
        called = []
        environ, output = self.environment()
        try:
            with patch.object(agent_tree.package_tools, "build_agent",
                              side_effect=lambda *a, **k: called.append(1)):
                self.assertEqual(
                    self.main(["build", "--platform", "macos-arm64"], environ), 1)
        finally:
            lock_path.write_bytes(original)
        self.assertEqual(called, [])
        self.assertEqual(output.read_bytes(), b"")
        # The restored LF worktree passes the same check.
        with patch.object(agent_tree.package_tools, "build_agent",
                          lambda *a, **k: self.agent(MACOS, "lf")):
            self.assertEqual(
                self.main(["build", "--platform", "macos-arm64"], environ), 0)
        self.assertIn("tree_sha256=", output.read_text(encoding="utf-8"))

    def test_linux_build_must_have_smoked(self):
        (self.root / "candidate").mkdir()
        environ, output = self.environment()
        with patch.object(agent_tree.package_tools, "build_agent",
                          lambda *a, **k: self.agent(LINUX, "cmd")):
            self.assertEqual(self.main(["build", "--platform", "linux-x64"], environ), 1)
        self.assertEqual(output.read_bytes(), b"")

    def test_fetch_removes_token_before_git_and_hands_it_only_to_reader(self):
        (self.root / "candidate").mkdir(exist_ok=True)
        token = "virtual-agent-artifact-token"
        seen_tokens = []
        git_envs = []
        real_run = subprocess.run

        class Reader:
            def __init__(self, value):
                seen_tokens.append(value)

        def fake_fetch(reader, artifact_id, digest, platform, work, context):
            self.assertEqual(artifact_id, 5)
            self.assertEqual(platform, self.platform)
            return Path(agent_tree.ARCHIVE_NAME), Path(agent_tree.RECORD_NAME)

        def spy(argv, *args, **kwargs):
            if isinstance(argv, (list, tuple)) and argv and argv[0] == "git":
                git_envs.append(dict(kwargs.get("env") or {}))
            return real_run(argv, *args, **kwargs)

        for platform in ("windows-x64", "macos-arm64"):
            with self.subTest(platform=platform):
                self.platform = platform
                seen_tokens.clear()
                git_envs.clear()
                environ, _ = self.environment(
                    INTCAD_AGENT_ARTIFACT_ID="5",
                    INTCAD_AGENT_ARTIFACT_SHA256=sha(b"artifact"),
                    INTCAD_AGENT_ARTIFACT_TOKEN=token,
                    GITHUB_REPOSITORY="intgral-ai/intcad-client",
                    GITHUB_REPOSITORY_ID="1472230509")
                with patch.object(agent_tree.native_workflow, "Reader", Reader), \
                        patch.object(agent_tree, "fetch_handoff",
                                     side_effect=fake_fetch), \
                        patch.object(subprocess, "run", side_effect=spy), \
                        patch.dict(os.environ,
                                   {"INTCAD_AGENT_ARTIFACT_TOKEN": token}):
                    self.assertEqual(
                        self.main(["fetch", "--platform", platform], environ), 0)
                    self.assertNotIn("INTCAD_AGENT_ARTIFACT_TOKEN", os.environ)
                self.assertNotIn("INTCAD_AGENT_ARTIFACT_TOKEN", environ)
                self.assertEqual(seen_tokens, [token])
                self.assertTrue(git_envs)
                for git_env in git_envs:
                    self.assertNotIn("INTCAD_AGENT_ARTIFACT_TOKEN", git_env)
                    self.assertNotIn(token, git_env.values())

    def test_smoke_verifies_the_digests_before_anything_runs(self):
        (self.root / "candidate").mkdir()
        _, handoff = self.pack(self.agent(MACOS, "cmd"), "runner-temp/intcad-agent-handoff")
        ran = []

        def smoke(agent, source, work, **more):
            ran.append(agent.root)
            log = self.root / "s.log"
            log.write_bytes(b"s")
            return dataclasses.replace(agent, smoke={
                "status": "PASS", "summary": {"summary": "all passed", "cases": 28},
                "log": log, "logSha256": sha(b"s")})

        pins = {"INTCAD_AGENT_TREE_SHA256": handoff.tree_sha256,
                "INTCAD_AGENT_RECORD_SHA256": handoff.record_sha256}
        with patch.object(agent_tree, "posix_smoke", smoke):
            environ, output = self.environment(
                **{**pins, "INTCAD_AGENT_TREE_SHA256": sha(b"other")})
            self.assertEqual(self.main(["smoke", "--platform", "macos-arm64"], environ), 1)
            self.assertEqual((ran, output.read_bytes()), ([], b""))
            environ, output = self.environment(**pins)
            self.assertEqual(self.main(["smoke", "--platform", "macos-arm64"], environ), 0)
        self.assertEqual(len(ran), 1)
        values = self.outputs(output)
        record = self.root / "runner-temp" / "intcad-agent-smoke" / agent_tree.SMOKE_RECORD_NAME
        self.assertEqual(values, {"smoke_sha256": sha(record.read_bytes()), "status": "PASS",
                                  "tree_sha256": handoff.tree_sha256})
        document = json.loads(record.read_bytes())
        self.assertEqual((document["treeSha256"], document["selfAttested"]),
                         (handoff.tree_sha256, True))
        self.assertEqual(document["hostImage"]["runner"], "macos-15")
        # A runner that is not the image the tree's Node is pinned for is refused.
        environ, output = self.environment(**pins, ImageOS="ubuntu22", RUNNER_ARCH="X64")
        self.assertEqual(self.main(["smoke", "--platform", "macos-arm64"], environ), 1)
        self.assertEqual(output.read_bytes(), b"")


if __name__ == "__main__":
    unittest.main()
