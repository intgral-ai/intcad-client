import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import desktop_build_run as build
from desktop_build_isolation import Sandbox, write_seccomp
from desktop_build_policy import DESKTOP_RELEASE_ARGV
from desktop_cache_live_trace import TraceLane
from desktop_cache_qualification import SealedBuildSeed
import desktop_cache_release_launch as launch

HIT = ("/tools/bin/rustc", "--crate-name", "solidcraft_geom", "/src/geom.rs")
NOVEL = ("/tools/bin/rustc", "--crate-name", "memchr", "/src/memchr.rs")
LANES = [
    {"crate": "solidcraft_geom", "rustc_argv": HIT, "socket": "/tmp/seed.sock",
     "cache_directory": "/cache", "daemon_log": "/evidence/seed.log"},
    {"crate": "memchr", "rustc_argv": NOVEL, "socket": "/tmp/novel.sock",
     "cache_directory": "/cache-new", "daemon_log": "/evidence/novel.log"},
]


class ReleaseWorkerTests(unittest.TestCase):
    def worker(self):
        try:
            import desktop_cache_release_worker as worker
        except ModuleNotFoundError as error:
            self.fail(f"trusted release worker is missing: {error.name}")
        return worker

    def test_worker_routes_exactly_two_pinned_invocations(self):
        worker = self.worker()
        hit, hit_env = worker.compiler_command(HIT, LANES, {"PATH": "/tools/bin"})
        novel, novel_env = worker.compiler_command(NOVEL, LANES, {"PATH": "/tools/bin"})
        self.assertEqual(hit, ("/inputs/sccache", *HIT))
        self.assertEqual(novel, ("/inputs/sccache", *NOVEL))
        self.assertEqual(hit_env["SCCACHE_SERVER_UDS"], "/tmp/seed.sock")
        self.assertEqual(novel_env["SCCACHE_SERVER_UDS"], "/tmp/novel.sock")
        other = ("/tools/bin/rustc", "--crate-name", "ordinary", "/src/ordinary.rs")
        self.assertEqual(worker.compiler_command(other, LANES, {"PATH": "/tools/bin"}),
                         (other, {"PATH": "/tools/bin"}))
        with self.assertRaises(RuntimeError):
            worker.compiler_command((*HIT, "--cfg", "different"), LANES, {})
        with self.assertRaises(RuntimeError):
            worker.compiler_command(("/tools/bin/rustc", "@/tmp/opaque"), LANES, {})

    def test_cargo_failure_still_stops_both_daemons(self):
        worker = self.worker()
        events = []

        def command(argv, *, env, check, **kwargs):
            events.append((tuple(argv), env.get("SCCACHE_SERVER_UDS")))
            if tuple(argv) == DESKTOP_RELEASE_ARGV:
                self.assertTrue(env["RUSTC_WRAPPER"].startswith("/inputs/"))
                raise subprocess.CalledProcessError(23, argv)
            return subprocess.CompletedProcess(argv, 0)

        with self.assertRaises(subprocess.CalledProcessError) as error:
            worker.supervise(DESKTOP_RELEASE_ARGV, LANES, {"CARGO_NET_OFFLINE": "true"}, run=command)
        self.assertEqual(error.exception.returncode, 23)
        self.assertEqual(events, [
            (("/inputs/sccache", "--start-server"), "/tmp/seed.sock"),
            (("/inputs/sccache", "--start-server"), "/tmp/novel.sock"),
            (DESKTOP_RELEASE_ARGV, None),
            (("/inputs/sccache", "--stop-server"), "/tmp/novel.sock"),
            (("/inputs/sccache", "--stop-server"), "/tmp/seed.sock"),
        ])

    def test_successful_stop_does_not_admit_a_remaining_child(self):
        worker = self.worker()
        with (patch.object(worker.os, "waitpid", return_value=(0, 0)),
              patch("time.monotonic", side_effect=(0, 11)),
              self.assertRaisesRegex(RuntimeError, "did not exit")):
            worker.supervise(DESKTOP_RELEASE_ARGV, LANES, {"CARGO_NET_OFFLINE": "true"},
                             run=lambda argv, **_: subprocess.CompletedProcess(argv, 0))

    def test_traced_release_mounts_only_approved_inputs(self):
        try:
            from desktop_cache_release_launch import release_mounts
        except ModuleNotFoundError as error:
            self.fail(f"release launcher is missing: {error.name}")
        with TemporaryDirectory() as directory:
            root = Path(directory)
            seed = root / "seed"
            key = "ab" + "0" * 62
            leaf = seed / "a" / "b" / key
            leaf.parent.mkdir(parents=True)
            leaf.write_bytes(b"sealed fixture")
            mounts = ((seed, "/cache"), (seed / "a", "/cache/a"), (leaf.parent, "/cache/a/b"),
                      (leaf, f"/cache/a/b/{key}"))
            offline = {
                "cwd": "/src/desktop", "readonly": {root / "src": "/src", root / "tools": "/tools"},
                "writable": {root / "cargo": "/cargo", root / "target": "/target"},
                "env": build.CARGO_ENV | {"CARGO_NET_OFFLINE": "true"},
            }
            merged = release_mounts(offline, SealedBuildSeed(seed, mounts), key)
            self.assertEqual(tuple(merged["writable"].items())[-4:], mounts)
            for unsafe in (
                offline | {"readonly": offline["readonly"] | {root / "sock": "/fetch.sock"}},
                offline | {"env": offline["env"] | {"AWS_SESSION_TOKEN": "must not cross"}},
            ):
                with self.assertRaises(ValueError):
                    release_mounts(unsafe, SealedBuildSeed(seed, mounts), key)
            with self.assertRaises(ValueError):
                release_mounts(offline, SealedBuildSeed(seed, mounts[::-1]), key)
            leaf.unlink()
            with self.assertRaises(ValueError):
                release_mounts(offline, SealedBuildSeed(seed, mounts), key)

    def test_final_sandbox_command_and_failed_probe(self):
        for guard_passes in (True, False):
            with self.subTest(guard_passes=guard_passes), TemporaryDirectory() as directory:
                root = Path(directory)
                key = "ab" + "0" * 62
                novel = "bc" + "1" * 62
                seed = root / "seed"
                leaf = seed / "a" / "b" / key
                leaf.parent.mkdir(parents=True)
                leaf.write_bytes(b"sealed fixture")
                mounts = ((seed, "/cache"), (seed / "a", "/cache/a"), (leaf.parent, "/cache/a/b"),
                          (leaf, f"/cache/a/b/{key}"))
                safe = root / "control"
                safe.mkdir(mode=0o700)
                trace = safe / "trace"
                filter_path = root / "sandbox.bpf"
                write_seccomp(filter_path)
                sandbox = Sandbox("/usr/bin/bwrap", filter_path, launcher=launch.HOST_LAUNCHER)
                offline = {
                    "cwd": "/src/desktop", "env": build.CARGO_ENV | {"CARGO_NET_OFFLINE": "true"},
                    "readonly": {root / "src": "/src", root / "tools": "/tools"},
                    "writable": {root / "cargo": "/cargo", root / "target": "/target"},
                }
                inputs = launch.ReleaseInputs(
                    root / "stock",
                    TraceLane("solidcraft_geom", key, HIT, "/tmp/seed.sock", "/evidence/seed", "/cache", "cache hit"),
                    TraceLane("memchr", novel, NOVEL, "/tmp/novel.sock", "/evidence/novel", "/cache-new",
                              "cache miss", NOVEL),
                )
                commands = []

                def run(argv, **kwargs):
                    argv = tuple(map(str, argv))
                    commands.append(argv)
                    if "/inputs/seed-probe.py" in argv and "--supervise" not in argv:
                        report = {"seed": "unchanged", "positive_controls": 3,
                                  "negative_controls": 5 if guard_passes else 4}
                        kwargs["stdout"].write(json.dumps(report).encode())
                    if "--supervise" in argv:
                        trace.write_text("synthetic trace\n")
                    return subprocess.CompletedProcess(argv, 0, stdout="--decode-pids=pidns")

                def invoke():
                    launch.launch_traced_release(sandbox, DESKTOP_RELEASE_ARGV, offline,
                                                  seed=SealedBuildSeed(seed, mounts), inputs=inputs,
                                                  trace=trace, novel_cache=root / "novel")

                with patch.object(launch, "_stock"), patch.object(launch.subprocess, "run", side_effect=run):
                    if guard_passes:
                        invoke()
                    else:
                        with self.assertRaisesRegex(ValueError, "effective seed mounts"):
                            invoke()
                        self.assertFalse(trace.exists())
                        self.assertFalse(any("--supervise" in cmd for cmd in commands))
                        continue
                final, = [cmd for cmd in commands if "--supervise" in cmd]
                self.assertIn("--unshare-all", final)
                self.assertIn("--clearenv", final)
                self.assertIn("--seccomp", final)
                self.assertIn("--fsize=536870912:536870912", final)
                self.assertNotIn("/fetch.sock", final)
                self.assertEqual(final[-len(DESKTOP_RELEASE_ARGV) - 2:], ("/inputs/wrapper", "--supervise", *DESKTOP_RELEASE_ARGV))
                bound = [(final[i + 1], final[i + 2]) for i, arg in enumerate(final) if arg == "--bind"]
                self.assertEqual(bound[2:6], [(str(source), dest) for source, dest in mounts])
                self.assertEqual(bound[6:], [(str(root / "novel"), "/cache-new"),
                                             (str(root / "release-daemon-logs"), "/evidence")])
                all_sources = [final[i + 1] for i, arg in enumerate(final) if arg in ("--bind", "--ro-bind")]
                self.assertNotIn(str(safe), all_sources)
                self.assertNotIn(str(trace), all_sources)
