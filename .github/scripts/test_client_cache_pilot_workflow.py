import json
from pathlib import Path
import re
import unittest


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows/client-cache-pilot.yml"


class ClientCachePilotWorkflowTest(unittest.TestCase):
    def test_cold_control_is_pinned_default_off_and_has_no_cloud_or_cache(self):
        self.assertTrue(WORKFLOW.is_file(), "Missing Client cache control workflow")
        text = WORKFLOW.read_text()
        top, jobs = text.split("\njobs:\n", 1)
        control = re.split(r"\n  [a-z-]+:\n", jobs.split("  cold-control:\n", 1)[1], maxsplit=1)[0]
        self.assertEqual(
            re.findall(r"^permissions:\n((?:  [^\n]+\n)+)", top, re.MULTILINE),
            ["  contents: read\n"],
        )
        self.assertNotIn("\n    permissions:", control)
        for guard in (
            "github.repository_id == '1472230509'",
            "github.event_name == 'workflow_dispatch'",
            "github.ref == 'refs/heads/main'",
            "github.ref_protected",
            "github.run_attempt == '1'",
            "vars.CLIENT_CACHE_PILOT_ENABLED == 'true'",
            "github.sha == vars.CLIENT_CACHE_PILOT_SHA",
            "github.actor_id == vars.CLIENT_CACHE_PILOT_ACTOR_ID",
            "runs-on: ubuntu-24.04",
            "ref: ${{ github.sha }}",
            "persist-credentials: false",
        ):
            self.assertIn(guard, control)
        for forbidden in ("id-token:", "actions/cache", "rust-cache", "upload-artifact", "aws "):
            self.assertNotIn(forbidden, control)
        exact_ref = 'test "$GITHUB_REF" = refs/heads/main'
        self.assertIn(exact_ref, control)
        self.assertLess(control.index(exact_ref), control.index("uses: actions/checkout@"))

    def test_cold_control_builds_and_checks_fresh_diagnostic_bytes(self):
        self.assertTrue(WORKFLOW.is_file(), "Missing Client cache control workflow")
        text = WORKFLOW.read_text()
        for line in (
            'target=$(mktemp -d "$RUNNER_TEMP/client-cache-control.XXXXXXXX")',
            "unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER",
            'cargo +1.99.1 build --release --locked --target-dir "$target"',
            '\n          "$target/release/intcad-client-diagnostic"\n',
            '"$target/release/intcad-client-diagnostic" --self-test-save-reopen',
        ):
            self.assertIn(line, text)
        receipts = re.findall(
            r'''printf 'INTCAD_CLIENT_CACHE_PILOT (.+)\\n' "\$build_seconds"''', text
        )
        self.assertEqual(len(receipts), 1)
        receipt = json.loads(receipts[0] % 42)
        self.assertEqual(receipt, {"schema": 1, "arm": "cold-control", "build_seconds": 42})
        self.assertIs(type(receipt["schema"]), int)
        self.assertIs(type(receipt["build_seconds"]), int)
        self.assertLess(text.index('test "$self_test" ='), text.index("INTCAD_CLIENT_CACHE_PILOT"))
