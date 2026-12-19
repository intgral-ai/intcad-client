import json
from pathlib import Path
from dataclasses import replace
import hashlib
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import desktop_build_run as build
from desktop_build_isolation import Sandbox, write_seccomp
from desktop_build_policy import DESKTOP_RELEASE_ARGV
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

    def test_seed_worker_owns_timestamp_updates_but_controller_retains_group_read(self):
        calls = []
        suffix = "/3/2/" + "a" * 64
        mounts = tuple((Path(f"/cache{part}"), f"/cache{part}") for part in ("", "/3", "/3/2", suffix))
        seed = SealedBuildSeed(Path("/cache"), mounts)
        with (patch.object(launch.os, "getegid", return_value=4242),
              patch.object(launch.subprocess, "run", side_effect=lambda argv, **kwargs: calls.append((argv, kwargs)))):
            launch._allow_worker(seed)
        self.assertEqual([argv for argv, _ in calls], [
            ["/usr/bin/setfacl", "-m", "u:65534:rwx", "--", "/cache", "/cache/3", "/cache/3/2"],
            ["/usr/bin/setfacl", "-b", "--", "/cache" + suffix],
            ["/usr/bin/sudo", "-n", "/usr/bin/chown", "65534:4242", "/cache" + suffix],
            ["/usr/bin/sudo", "-n", "/usr/bin/chmod", "640", "/cache" + suffix],
        ])
        for _, kwargs in calls:
            self.assertIs(kwargs["check"], True)
            self.assertEqual(kwargs["timeout"], 10)
            self.assertEqual(kwargs["env"], launch.HOST_ENV)
            self.assertIs(kwargs["capture_output"], True)
        with patch.object(launch.subprocess, "run", side_effect=subprocess.CalledProcessError(1, "chown")):
            with self.assertRaises(subprocess.CalledProcessError):
                launch._allow_worker(seed)

    def test_novel_object_is_returned_to_controller_without_following_links(self):
        key = "d" * 64
        with TemporaryDirectory() as directory:
            cache = Path(directory)
            target = cache / key[0] / key[1] / key
            target.parent.mkdir(parents=True)
            target.write_bytes(b"novel")
            target.chmod(0o600)
            calls = []
            with patch.object(launch.subprocess, "run", side_effect=lambda argv, **kw: calls.append(argv)):
                launch._hand_back_novel(cache, key)
            owner = f"{launch.os.getuid()}:{launch.os.getegid()}"
            self.assertEqual(calls, [
                ["/usr/bin/sudo", "-n", "/usr/bin/chown", owner, "--", str(cache / key[0])],
                ["/usr/bin/sudo", "-n", "/usr/bin/chmod", "700", "--", str(cache / key[0])],
                ["/usr/bin/sudo", "-n", "/usr/bin/chown", owner, "--", str(target.parent)],
                ["/usr/bin/sudo", "-n", "/usr/bin/chmod", "700", "--", str(target.parent)],
                ["/usr/bin/sudo", "-n", "/usr/bin/chown", owner, "--", str(target)],
                ["/usr/bin/sudo", "-n", "/usr/bin/chmod", "600", "--", str(target)],
            ])
            target.unlink()
            cache.joinpath(key[0], key[1]).rmdir()
            cache.joinpath(key[0]).rmdir()
            (cache / key[0]).symlink_to("/tmp")
            with patch.object(launch.subprocess, "run") as run:
                launch._hand_back_novel(cache, key)
            run.assert_not_called()

    def test_controller_seed_readback_is_checked_and_fails_closed(self):
        with TemporaryDirectory() as directory:
            cache = Path(directory)
            leaf = "a/b/" + "c" * 64
            path = cache / leaf
            path.parent.mkdir(parents=True)
            path.write_bytes(b"verified seed")
            self.assertEqual(launch._verified_seed_digest(cache, leaf), hashlib.sha256(b"verified seed").hexdigest())
            path.chmod(0o000)
            with self.assertRaises(ValueError):
                launch._verified_seed_digest(cache, leaf)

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

    def test_supervisor_pins_idle_policy_to_both_local_lanes(self):
        worker = self.worker()
        events = []
        env = {"CARGO_NET_OFFLINE": "true", "SCCACHE_IDLE_TIMEOUT": "1"}

        def command(argv, *, env, **_):
            events.append((argv[1], env.get("SCCACHE_SERVER_UDS"), env.get("SCCACHE_IDLE_TIMEOUT")))
            return subprocess.CompletedProcess(argv, 0)

        with patch.object(worker.os, "waitpid", side_effect=ChildProcessError):
            worker.supervise(DESKTOP_RELEASE_ARGV, LANES, env, run=command)
        self.assertEqual(events, [
            ("--start-server", "/tmp/seed.sock", "0"),
            ("--start-server", "/tmp/novel.sock", "0"),
            (DESKTOP_RELEASE_ARGV[1], None, None),
            ("--stop-server", "/tmp/novel.sock", "0"),
            ("--stop-server", "/tmp/seed.sock", "0"),
        ])
        unrelated = ("/tools/bin/rustc", "--crate-name", "ordinary", "/src/ordinary.rs")
        self.assertNotIn("SCCACHE_IDLE_TIMEOUT", worker.compiler_command(unrelated, LANES, env)[1])

    def test_release_inputs_match_independently_observed_keys_and_exact_argv(self):
        self.assertTrue(hasattr(launch, "pinned_release_inputs"), "missing trusted offline recipe pins")
        inputs = launch.pinned_release_inputs(Path("/unused/stock"))
        digest = lambda argv: hashlib.sha256(json.dumps(argv, separators=(",", ":")).encode()).hexdigest()
        self.assertEqual(inputs.hit.key, "32dad12969aa44dd19be21d397d58b4c37d0db0cb93a9b5bfcac5e90ce0691b1")
        self.assertEqual(inputs.novel.key, "42c7ea95b043777659864e919b89d95f8506e00a71bd8072ed627fda59762f8d")
        self.assertEqual(digest(inputs.hit.rustc_argv), "6dc41b2190a652b852de65eb6af45858a52391acc5282a53295ac29bc9fa1b70")
        self.assertEqual(digest(inputs.novel.rustc_argv), "57c724b5507d24eaa0357293fd7ddf266664300b91a93ec0a225667ee34dc9e4")
        self.assertEqual(digest(inputs.novel.codegen_argv), "83d50abe2b5aa0daf16ca0ca524388a8eabad4f9795e70cb73463ef8e03e9e82")
        with patch.object(build.policy, "SOURCE_COMMIT", "f" * 40), self.assertRaisesRegex(ValueError, "candidate"):
            launch.pinned_release_inputs(Path("/unused/stock"))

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
        for case in ("success", "guard", "recipe", "disk", "other-trace-root", "no-collector"):
            with self.subTest(case=case), TemporaryDirectory() as directory:
                root = Path(directory)
                inputs = launch.pinned_release_inputs(root / "stock")
                key = inputs.hit.key
                seed = root / "volume" / "seeds" / "seed"
                leaf = seed / key[0] / key[1] / key
                leaf.parent.mkdir(parents=True)
                leaf.write_bytes(b"sealed fixture")
                mounts = ((seed, "/cache"), (seed / key[0], f"/cache/{key[0]}"),
                          (leaf.parent, f"/cache/{key[0]}/{key[1]}"), (leaf, f"/cache/{key[0]}/{key[1]}/{key}"))
                safe = root / "control" if case != "other-trace-root" else root.parent / ("other-" + root.name)
                if case == "other-trace-root":
                    self.addCleanup(safe.rmdir)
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
                if case == "recipe":
                    inputs = replace(inputs, novel=replace(inputs.novel, codegen_argv=NOVEL))
                commands = []

                def run(argv, **kwargs):
                    argv = tuple(map(str, argv))
                    commands.append(argv)
                    if "/inputs/seed-probe.py" in argv and "--supervise" not in argv:
                        report = {"seed": "unchanged", "positive_controls": 3,
                                  "negative_controls": 5 if case == "guard" else 6}
                        kwargs["stdout"].write(json.dumps(report).encode())
                    if "--supervise" in argv:
                        trace.write_text("synthetic trace\n")
                        if case != "no-collector":
                            trace.with_name("collector-complete.json").write_text(json.dumps({
                                "observed_bytes": 300, "retained_bytes": trace.stat().st_size,
                            }))
                    return subprocess.CompletedProcess(argv, 0, stdout="--decode-pids=pidns")

                def invoke():
                    launch.launch_traced_release(sandbox, DESKTOP_RELEASE_ARGV, offline,
                                                  seed=SealedBuildSeed(seed, mounts), inputs=inputs,
                                                  trace=trace, novel_cache=root / "novel")

                free = 5 * 1024**3 if case == "disk" else 6 * 1024**3
                with (patch.object(launch, "_stock"), patch.object(launch.subprocess, "run", side_effect=run),
                      patch("shutil.disk_usage", return_value=(10 * 1024**3, 10 * 1024**3 - free, free))):
                    if case == "success":
                        invoke()
                    else:
                        reason = {"guard": "effective seed mounts", "recipe": "pinned",
                                  "disk": "disk headroom", "other-trace-root": "qualification paths",
                                  "no-collector": "collector-complete"}[case]
                        with self.assertRaisesRegex(ValueError, reason):
                            invoke()
                        if case != "no-collector":
                            self.assertFalse(trace.exists())
                            self.assertFalse(any("--supervise" in cmd for cmd in commands))
                        continue
                final, = [cmd for cmd in commands if "--supervise" in cmd]
                self.assertIn("--unshare-all", final)
                self.assertIn("--clearenv", final)
                self.assertIn("--seccomp", final)
                self.assertIn("--fsize=2147483648:2147483648", final)
                output = final[final.index("-o") + 1]
                self.assertTrue(output.startswith("|/usr/bin/python3 -IB "))
                self.assertIn(str(trace), output)
                self.assertNotIn("/fetch.sock", final)
                self.assertEqual(final[-len(DESKTOP_RELEASE_ARGV) - 2:], ("/inputs/wrapper", "--supervise", *DESKTOP_RELEASE_ARGV))
                bound = [(final[i + 1], final[i + 2]) for i, arg in enumerate(final) if arg == "--bind"]
                self.assertEqual(bound[2:6], [(str(source), dest) for source, dest in mounts])
                self.assertEqual(bound[6:], [(str(root / "novel"), "/cache-new"),
                                             (str(root / "release-daemon-logs"), "/evidence")])
                all_sources = [final[i + 1] for i, arg in enumerate(final) if arg in ("--bind", "--ro-bind")]
                self.assertNotIn(str(safe), all_sources)
                self.assertNotIn(str(trace), all_sources)
