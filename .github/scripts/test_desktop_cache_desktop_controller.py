from contextlib import nullcontext
import json
from pathlib import Path
from unittest import TestCase
from unittest.mock import patch

import desktop_build_run as build
from desktop_build_isolation import Sandbox, write_seccomp
import desktop_cache_qualification as gate
from desktop_cache_live_trace import TraceLane
from desktop_cache_release_launch import ReleaseInputs, pinned_release_inputs
from desktop_cache_transfer import TransferError, sha256
import test_desktop_cache_live_trace as trace_fixtures
import test_desktop_cache_qualification as fixtures
from test_desktop_cache_transfer import DATA, KEY, PRIVATE, SUFFIX


class DesktopControllerTests(TestCase):
    def run_case(self, case):
        try:
            import desktop_cache_desktop_controller as controller
        except ModuleNotFoundError as error:
            self.fail(f"full desktop controller is missing: {error.name}")
        copy = fixtures.QualificationTests()
        copy.setUp()
        self.addCleanup(copy.doCleanups)
        events = []
        scratch = copy.parent / "scratch"
        scratch.mkdir()
        cache_parent = scratch / "volume" / "seeds"
        cache_parent.mkdir(parents=True)
        candidate = copy.parent / "candidate"
        candidate.mkdir()
        trace = trace_fixtures.LiveTraceTests()
        trace.setUp()
        lines, novel_argv = trace_fixtures.interleaved_store(trace.lines, fixtures.NEW_KEY, fixtures.NEW)
        rows = trace_fixtures.launcher_rows(lines, novel_argv, daemon_failure=case)
        raw = ("".join(rows).replace(trace_fixtures.KEY, KEY).replace("/cache-other", "/cache-new")
               .replace("/cache/3/2/", f"/cache/{KEY[0]}/{KEY[1]}/")
               .replace(json.dumps(trace_fixtures.CARGO), json.dumps(build.policy.DESKTOP_RELEASE_ARGV)))
        inputs = ReleaseInputs(
            Path("/inputs/sccache"),
            TraceLane("solidcraft_geom", KEY, tuple(trace_fixtures.RUSTC), "/tmp/cache.sock",
                      "/evidence/daemon.log", "/cache", "cache hit"),
            TraceLane("other", fixtures.NEW_KEY, tuple(novel_argv) + (("--cfg", "different") if case == "recipe" else ()),
                      "/tmp/other.sock", "/evidence/other.log", "/cache-new", "cache miss", tuple(novel_argv)),
        )

        seccomp = scratch / "sandbox.bpf"
        write_seccomp(seccomp)
        if case == "filter":
            seccomp.chmod(0o644)
            seccomp.write_bytes(b"wrong filter")
            seccomp.chmod(0o444)
        system = (("/run/host.sock", "/run/host.sock"),) if case == "system" else None
        sandbox = Sandbox("/usr/bin/bwrap", seccomp, launcher=("/usr/bin/sudo", "-n", "-u", "nobody", "--"),
                          system=system)

        def sandbox_run(_self, phase, argv, **kwargs):
            if phase not in ("dependency fetch", "cargo metadata"):
                raise AssertionError(f"unexpected untraced sandbox phase: {phase}")
            events.append(phase)
            return b"{}"

        def launch(sandbox, argv, offline, *, seed, inputs, trace, novel_cache):
            self.assertEqual(argv, build.policy.DESKTOP_RELEASE_ARGV)
            self.assertEqual(offline["env"]["CARGO_NET_OFFLINE"], "true")
            self.assertNotIn("/fetch.sock", offline["readonly"].values())
            self.assertFalse(trace.exists())
            self.assertEqual((seed.cache / KEY[0] / KEY[1] / KEY).read_bytes(), DATA)
            events.append("cargo")
            if case == "launch":
                raise TransferError("launcher failed")
            if case == "overflow":
                with trace.open("wb") as stream:
                    stream.truncate(512 * 1024 * 1024 + 1)
            else:
                trace.write_text(raw[:-1] if case == "trace" else raw)
            release = scratch / "target" / build.TARGET / "release"
            release.mkdir(parents=True)
            for name in build.policy.BINARIES:
                (release / name).write_bytes(b"test binary")
            file = novel_cache / "b" / "c" / fixtures.NEW_KEY
            file.parent.mkdir(parents=True)
            file.write_bytes(b"changed" if case == "cache" else fixtures.NEW)

        def elf(_sandbox, _tested, name):
            events.append(f"elf:{name}")
            if case == "elf":
                raise TransferError("ELF failed")
            return {key: value for key, value in copy.build["binaries"][name].items() if key not in ("sha256", "bytes")}

        def cli(*_args):
            events.append("cli")
            if case == "cli":
                raise TransferError("CLI failed")
            return copy.build["tests"]

        def writer(*args):
            events.append("writer")
            return copy.writer(*args)

        run_facts = {"run_id": 43 if case == "run" else 42, "run_attempt": 1}
        context = controller.DesktopBuildContext(candidate, copy.parent / "tools", sandbox, scratch,
                                                 run_facts, {}, {}, {}, {}, inputs.sccache)
        if case == "stale":
            (scratch / "qualification-control").mkdir()
        with (patch.object(controller, "launch_traced_release", side_effect=launch),
              patch.object(controller, "pinned_release_inputs",
                           side_effect=pinned_release_inputs if case == "seed-key" else lambda _: inputs),
              patch.object(Sandbox, "run", autospec=True, side_effect=sandbox_run),
              patch.object(gate, "protect_seed", side_effect=lambda cache, _: {cache: "/cache"}),
              patch.object(build, "dependency_proxy", return_value=nullcontext()),
              patch.object(build.policy, "verify_checkout"),
              patch.object(build.policy, "resolved_engine", return_value="fixed-engine"),
              patch.object(build, "binary_evidence", side_effect=elf),
              patch.object(build, "test_native_save", side_effect=cli)):
            def run():
                return controller.qualify_traced_desktop(
                    make_reader=copy.reader, make_writer=writer, ledger=copy.ledger, ledger_sha256=sha256(copy.ledger),
                    run=42, prefix=PRIVATE, cache_parent=scratch if case == "wrong-volume" else cache_parent,
                    context=context,
                )

            if case:
                with self.assertRaises((ValueError, FileExistsError)) as failure:
                    run()
                self.assertEqual(copy.writers, [])
                self.assertFalse(any(op == "put" for op, _ in copy.store.calls))
                if case in ("system", "filter", "seed-key", "wrong-volume"):
                    self.assertEqual((events, copy.readers), ([], []))
                if case == "overflow":
                    self.assertEqual(events[-3:], ["elf:intcad", "elf:intcad-cli", "cli"])
                    self.assertEqual(str(failure.exception), "invalid producer member desktop.trace")
            else:
                result = run()
                self.assertEqual(result["hit"]["suffix"], SUFFIX)
                self.assertEqual(events, ["dependency fetch", "cargo metadata", "cargo",
                                          "elf:intcad", "elf:intcad-cli", "cli", "writer"])
                self.assertEqual(copy.writers, [(PRIVATE, (SUFFIX,), (fixtures.NEW_SUFFIX,))])
                put, = [request for op, request in copy.store.calls if op == "put"]
                self.assertEqual((put["Key"], put["Body"], put["IfNoneMatch"]),
                                 (PRIVATE + fixtures.NEW_SUFFIX, fixtures.NEW, "*"))
            self.assertEqual(copy.store.objects[PRIVATE + SUFFIX], DATA)
            self.assertFalse((scratch / "qualification-control" / "publish").exists())

    def test_controller_binds_one_run_and_writes_only_novel_key(self):
        self.run_case(None)

    def test_controller_never_requests_writer_on_failure(self):
        for case in ("launch", "trace", "cache", "run", "elf", "cli", "stale", "killed", "no-exit",
                     "system", "filter", "recipe", "overflow", "seed-key", "wrong-volume"):
            with self.subTest(case=case):
                self.run_case(case)
