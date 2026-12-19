from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import desktop_cache_trace_probe as probe
from desktop_cache_live_trace import LINE_LIMIT
from desktop_cache_store_snapshot import MAX_ESCAPED_WRITE_LINE, MAX_TRACED_OBJECT
from desktop_cache_transfer import TransferError


class CapabilityProbeTests(unittest.TestCase):
    def test_pid_translation_must_exist(self):
        self.assertEqual(probe.pid_option("  --decode-pids=pidns\n"), "--decode-pids=pidns")
        self.assertEqual(probe.pid_option("  --pidns-translation\n"), "--pidns-translation")
        with self.assertRaises(TransferError):
            probe.pid_option("strace without PID mapping")

    def test_child_host_pids_must_match_distinct_socket_lanes(self):
        trace = [
            "101 clone(child_stack=NULL) = 2 /* 102 in strace's PID NS */\n",
            "101 clone(child_stack=NULL) = 3 /* 103 in strace's PID NS */\n",
            '102 connect(3, {sa_family=AF_UNIX, sun_path="/tmp/cache-hit.sock"}, 22) = 0\n',
            '103 connect(3, {sa_family=AF_UNIX, sun_path="/tmp/cache-new.sock"}, 22) = 0\n',
            "102 +++ exited with 0 +++\n",
            "103 +++ exited with 0 +++\n",
        ]
        probe.verify_pid_sockets(trace, (2, 3))
        unfinished = trace[2].replace(") = 0", " <unfinished ...>")
        probe.verify_pid_sockets(trace[:2] + [unfinished, trace[3], "102 <... connect resumed>) = 0\n"]
                                 + trace[4:], (2, 3))
        for invalid in (trace[1:], trace + [trace[2].replace("102", "103", 1)],
                        trace[:2] + [trace[3], trace[2].replace("102", "103", 1)] + trace[4:]):
            with self.subTest(invalid=invalid), self.assertRaises(TransferError):
                probe.verify_pid_sockets(invalid, (2, 3))

        for invalid in (trace[:-1], trace[:-1] + ["103 +++ exited with 1 +++\n"],
                        trace[:-1] + ["103 +++ killed by SIGKILL +++\n"],
                        trace[:3] + [trace[-1], trace[3], trace[-2]]):
            with self.subTest(invalid=invalid), self.assertRaises(TransferError):
                probe.verify_pid_sockets(invalid, (2, 3))

    def test_probe_job_is_separately_gated_without_oidc(self):
        workflow = Path(probe.__file__).resolve().parents[1] / "workflows/cache-private-copy.yml"
        qualify, copy = workflow.read_text().split("\n  qualify:\n", 1)[1].split("\n  copy:\n", 1)
        self.assertIn("vars.CACHE_COPY_QUALIFY_ENABLED == 'true'", qualify)
        self.assertIn("vars.CACHE_COPY_ENABLED != 'true'", qualify)
        self.assertNotIn("id-token:", qualify)
        self.assertNotIn("upload-artifact@", qualify)
        self.assertIn("vars.CACHE_COPY_QUALIFY_ENABLED != 'true'", copy)
        self.assertIn("inputs.producer_receipts_zip_b64 != ''", copy)

    def test_store_tracer_and_parser_share_the_bounded_payload_budget(self):
        with TemporaryDirectory() as directory:
            trace = Path(directory) / "desktop.trace"
            argv = probe.tracer_launcher("/usr/bin/strace", "--decode-pids=pidns", trace, record_store=True)
        self.assertEqual(argv[argv.index("-s") + 1], str(MAX_TRACED_OBJECT))
        self.assertIn("renameat", argv[argv.index("-e") + 1].split(","))
        self.assertIn("close", argv[argv.index("-e") + 1].split(","))
        self.assertGreaterEqual(LINE_LIMIT, MAX_ESCAPED_WRITE_LINE)
