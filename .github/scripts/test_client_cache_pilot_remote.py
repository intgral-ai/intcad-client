from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from client_cache_pilot_remote import RemotePilotError, main, run_pilot
import test_client_cache_pilot_admission as admission


def enter(case, manager):
    """TestCase.enterContext, which is Python 3.11+: the jobs run Jammy's 3.10."""
    value = manager.__enter__()
    case.addCleanup(manager.__exit__, None, None, None)
    return value


class ClientCachePilotRemoteTest(unittest.TestCase):
    def setUp(self):
        fixture = admission.ClientCachePilotAdmissionTests()
        fixture.setUp()
        self.env = fixture.env | fixture.approval
        self.env.update({
            "CLIENT_CACHE_PILOT_REMOTE_ENABLED": "true",
            "REQUEST_ARM": "reader",
            "REQUEST_LABEL": self.env["CLIENT_CACHE_PILOT_READER_REQUEST_LABEL"],
            "ADMITTED_ARM": "reader",
            "ADMITTED_SHA": self.env["GITHUB_SHA"],
            "ADMITTED_RUN_ID": self.env["GITHUB_RUN_ID"],
            "ADMITTED_RUN_NUMBER": self.env["GITHUB_RUN_NUMBER"],
        })
        self.temp = enter(self, TemporaryDirectory())
        self.env["RUNNER_TEMP"] = self.temp
        workspace = Path(self.temp, "checkout")
        workspace.mkdir()
        self.env["GITHUB_WORKSPACE"] = str(workspace)
        tools = Path(self.temp, "client-cache-tools")
        tools.mkdir()
        (tools / "sccache").touch(mode=0o700)

    def test_reads_no_cloud_session_without_matching_live_and_upstream_admission(self):
        for key, value in (
            ("CLIENT_CACHE_PILOT_REMOTE_ENABLED", "false"),
            ("ADMITTED_SHA", "0" * 40),
            ("ADMITTED_RUN_ID", "999"),
            ("ADMITTED_RUN_NUMBER", "999"),
            ("ADMITTED_ARM", "writer"),
            ("REQUEST_LABEL", "unapproved"),
            ("GITHUB_REF", "refs/heads/MAIN"),
        ):
            with self.subTest(key=key), patch("client_cache_pilot_remote.mint_session") as mint:
                with self.assertRaises(RemotePilotError):
                    run_pilot(self.env | {key: value})
                mint.assert_not_called()

    def test_passes_the_single_session_to_the_owned_execution_boundary(self):
        scoped_session = {"synthetic": "credential"}
        receipt = {"schema": 1, "arm": "reader", "status": "fallback", "build_seconds": 1}
        with (patch("client_cache_pilot_remote.mint_session", return_value=scoped_session) as mint,
              patch("client_cache_pilot_remote.execute", return_value=receipt) as execute):
            self.assertEqual(run_pilot(self.env), receipt)
        mint.assert_called_once()
        self.assertEqual(mint.call_args.kwargs, {
            "expected_run_id": self.env["ADMITTED_RUN_ID"],
            "expected_sha": self.env["ADMITTED_SHA"],
            "expected_ref": "refs/heads/main",
            "expected_actor_id": self.env["CLIENT_CACHE_PILOT_ACTOR_ID"],
        })
        execute.assert_called_once()
        options = execute.call_args.kwargs
        self.assertEqual(options["mode"], "reader")
        self.assertIs(options["session"], scoped_session)
        self.assertEqual(options["sccache"], Path(self.temp) / "client-cache-tools/sccache")
        self.assertIs(options["allow_fallback"], True)
        self.assertFalse(options["runtime"].exists())

    def test_providers_failure_only_raises_fixed_message(self):
        with patch("client_cache_pilot_remote.mint_session", side_effect=ValueError("synthetic-secret")):
            with self.assertRaisesRegex(RemotePilotError, "did not produce a verified measurement") as error:
                run_pilot(self.env)
        self.assertNotIn("synthetic-secret", str(error.exception))

    def test_fallback_receipt_is_not_a_passing_cache_measurement(self):
        receipt = {"schema": 1, "arm": "writer", "status": "fallback", "build_seconds": 21}
        stdout = StringIO()
        with (patch("client_cache_pilot_remote.run_pilot", return_value=receipt),
              redirect_stdout(stdout)):
            self.assertEqual(main(), 1)
        self.assertEqual(json.loads(stdout.getvalue().removeprefix("INTCAD_CLIENT_CACHE_PILOT ")), receipt)

    def test_unexpected_execution_failure_cleans_runtime_and_redacts_cli_output(self):
        stdout, stderr = StringIO(), StringIO()
        with (patch.dict("os.environ", self.env, clear=True),
              patch("client_cache_pilot_remote.mint_session", return_value={}),
              patch("client_cache_pilot_remote.execute", side_effect=RuntimeError("synthetic-secret")) as execute,
              redirect_stdout(stdout), redirect_stderr(stderr)):
            self.assertEqual(main(), 1)
        self.assertFalse(execute.call_args.kwargs["runtime"].exists())
        self.assertEqual(stdout.getvalue(), "")
        self.assertEqual(stderr.getvalue(), "Client remote cache pilot failed.\n")
