import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from desktop_cache_release_launch import pinned_release_inputs
from desktop_build_policy import PolicyError, DESKTOP_RELEASE_ARGV
from desktop_cache_transfer import TransferError, sha256


class ReadonlyRehearsalTests(unittest.TestCase):
    def module(self):
        try:
            import desktop_cache_readonly_rehearsal as rehearsal
        except ModuleNotFoundError:
            self.fail("missing read-only rehearsal")
        return rehearsal

    def test_trace_summary_reports_drift_and_file_limit_without_echoing_argv(self):
        rehearsal = self.module()
        pins = pinned_release_inputs(Path("/unused"))
        with TemporaryDirectory() as root:
            path = Path(root) / "trace"
            hit = json.dumps(["/inputs/wrapper", *pins.hit.rustc_argv])
            altered = json.dumps(["/inputs/wrapper", "/tools/bin/rustc", "--crate-name=profiling",
                                  "--sensitive-value"])
            path.write_text(f'1 execve("/inputs/wrapper", {hit}, 0x1) = 0\n'
                            f'2 execve("/inputs/wrapper", {altered}, 0x1 <unfinished ...>\n'
                            '2 <... execve resumed>)            = 0\n'
                            f'5 execve("/inputs/wrapper", {hit}, 0x1 <unfinished ...>\n'
                            '5 <... execve resumed>) = -1 ENOENT (No such file or directory)\n'
                            f'6 execve("/inputs/wrapper", {hit}, 0x1 <unfinished ...>\n'
                            '3 --- SIGXFSZ {si_signo=SIGXFSZ, si_code=SI_USER} ---\n'
                            '4 write(2, "+++ killed by SIGXFSZ +++", 27) = 27\n')
            expected = rehearsal.trace_summary(path, (pins.hit, pins.novel))
            self.assertEqual(expected["lane_requests"], [
                {"exact": 1, "different": 0}, {"exact": 0, "different": 1},
            ])
            self.assertTrue(expected["file_limit_signal"])
            self.assertNotIn("sensitive", json.dumps(expected))

    def test_rehearsal_uses_only_old_seed_and_reports_safe_failure(self):
        rehearsal = self.module()
        from contextlib import nullcontext

        def import_seed(reader, ledger, digest, run, prefix, parent):
            self.assertIs(reader, marker)
            self.assertEqual(run, 47512873154)
            self.assertTrue(prefix.endswith("/run-47512873154-1/"))
            self.assertEqual(len(json.loads(ledger)["objects"]), 1)
            return parent / "seed"

        marker = object()
        with TemporaryDirectory() as root:
            scratch = Path(root)
            context = SimpleNamespace(scratch=scratch, candidate=scratch / "src", toolchain=scratch / "tools",
                                      sandbox=object(), sccache=Path("/unused"))
            with (patch.object(rehearsal, "verify_release_sandbox"),
                  patch.object(rehearsal.build.policy, "verify_checkout"),
                  patch.object(rehearsal, "seed_volume", return_value=nullcontext(scratch / "volume")),
                  patch.object(rehearsal, "import_seed", side_effect=import_seed),
                  patch.object(rehearsal, "protect_seed", return_value={}),
                  patch.object(rehearsal.build, "build_and_test", side_effect=lambda *a, release_runner:
                               release_runner(None, None, None)),
                  patch.object(rehearsal, "launch_traced_release",
                               side_effect=PolicyError("traced desktop release: isolated command exited 153"))):
                result = rehearsal.rehearse(context, lambda: marker)
        self.assertEqual(result["stage"], "release")
        self.assertEqual(result["isolated_exit"], 153)
        self.assertEqual(result["status"], "failed")
        self.assertNotIn("/tmp", json.dumps(result))

    def test_diag_cannot_run_with_either_existing_gate(self):
        rehearsal = self.module()
        sha = "a" * 40
        env = {"GITHUB_REPOSITORY": "intgral-ai/intcad-client", "GITHUB_REPOSITORY_ID": "1472230509",
               "GITHUB_REF": "refs/heads/main", "GITHUB_REF_PROTECTED": "true", "GITHUB_EVENT_NAME": "workflow_dispatch",
               "GITHUB_WORKFLOW_REF": rehearsal.WORKFLOW_REF, "GITHUB_RUN_ATTEMPT": "1", "GITHUB_RUN_ID": "45",
               "GITHUB_SHA": sha, "GITHUB_WORKFLOW_SHA": sha, "GITHUB_ACTOR_ID": "7",
               "CACHE_COPY_DIAG_ENABLED": "true", "CACHE_COPY_DIAG_SHA": sha, "CACHE_COPY_DIAG_ACTOR_ID": "7"}
        self.assertEqual(rehearsal.authorize_rehearsal(env), 45)
        for patch_env in ({"CACHE_COPY_ENABLED": "true"}, {"CACHE_COPY_QUALIFY_ENABLED": "true"},
                          {"GITHUB_RUN_ATTEMPT": "2"}, {"GITHUB_WORKFLOW_SHA": "b" * 40}):
            with self.assertRaises(TransferError):
                rehearsal.authorize_rehearsal(env | patch_env)

    def test_successful_build_still_requires_strict_trace_and_unchanged_seed(self):
        rehearsal = self.module()
        from contextlib import nullcontext

        for case in ("exact", "invalid-trace", "changed-seed"):
            with self.subTest(case=case), TemporaryDirectory() as root:
                scratch = Path(root)
                context = SimpleNamespace(scratch=scratch, candidate=scratch / "src", toolchain=scratch / "tools",
                                          sandbox=object(), sccache=Path("/unused"))
                with (patch.object(rehearsal, "verify_release_sandbox"),
                      patch.object(rehearsal.build.policy, "verify_checkout"),
                      patch.object(rehearsal, "seed_volume", return_value=nullcontext(scratch / "volume")),
                      patch.object(rehearsal, "import_seed", return_value=scratch / "volume/seed"),
                      patch.object(rehearsal, "protect_seed", return_value={}),
                      patch.object(rehearsal.build, "build_and_test", side_effect=lambda *a, release_runner:
                                   release_runner(None, DESKTOP_RELEASE_ARGV, {})),
                      patch.object(rehearsal, "launch_traced_release"),
                      patch.object(rehearsal, "SEED_BYTES", 4),
                      patch.object(rehearsal, "SEED_SHA256", sha256(b"seed")),
                      patch.object(rehearsal, "read_regular",
                                   return_value=b"oops" if case == "changed-seed" else b"seed"),
                      patch.object(rehearsal, "verify_trace_outcomes",
                                   side_effect=TransferError("missing exact trace") if case == "invalid-trace" else None)
                      as verify):
                    result = rehearsal.rehearse(context, lambda: object())
                self.assertEqual(result["status"], "diagnostic-only" if case == "exact" else "failed")
                self.assertEqual(result["strict_trace_verified"], case == "exact")
                if case != "changed-seed":
                    verify.assert_called_once()

    def test_main_mints_one_reader_even_if_all_build_checks_pass(self):
        rehearsal = self.module()
        context = object()
        client = object()
        with (patch.object(sys, "argv", ["rehearsal"]),
              patch.dict("os.environ", {"GITHUB_WORKSPACE": "/controller", "GITHUB_SHA": "a" * 40}),
              patch.object(rehearsal, "authorize_rehearsal", return_value=45),
              patch.object(rehearsal, "prepare_desktop_context", return_value=context),
              patch.object(rehearsal, "_store_with_policy", return_value=client) as mint,
              patch.object(rehearsal, "rehearse", side_effect=lambda ctx, reader:
                           {"status": "diagnostic-only", "reader": reader() is client}),
              patch("builtins.print")):
            rehearsal.main()
        mint.assert_called_once()
        _, run, phase, policy = mint.call_args.args
        self.assertEqual((run, phase), (45, "seed-read"))
        actions = {statement["Action"] for statement in json.loads(policy)["Statement"]}
        self.assertEqual(actions, {"s3:ListBucket", "s3:GetObject"})

    def test_workflow_diagnose_never_uploads_or_activates_other_jobs(self):
        path = Path(__file__).resolve().parents[1] / "workflows/cache-private-copy.yml"
        write_jobs, diag = path.read_text().split("\n  diagnose:\n", 1)
        self.assertEqual(write_jobs.count("vars.CACHE_COPY_DIAG_ENABLED != 'true'"), 2)
        self.assertNotIn("upload-artifact", diag)
        self.assertIn("vars.CACHE_COPY_ENABLED != 'true'", diag)
        self.assertIn("vars.CACHE_COPY_QUALIFY_ENABLED != 'true'", diag)
        self.assertIn("inputs.producer_receipts_zip_b64 == ''", diag)
        self.assertIn("INTCAD_CACHE_REHEARSAL_WORKFLOW", diag)
        self.assertIn("if: ${{ failure() }}", diag)
        self.assertIn("--report \"$RUNNER_TEMP/cache-diag-report.json\"", diag)
