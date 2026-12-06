import json
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from textwrap import dedent


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows/client-cache-pilot.yml"


class ClientCachePilotWorkflowTest(unittest.TestCase):
    def test_remote_dispatch_cannot_displace_pending_cold_control(self):
        top = WORKFLOW.read_text().split("\njobs:\n", 1)[0]
        self.assertIn(
            "group: ${{ inputs.arm == 'cold-control' && 'client-cache-pilot' || 'client-cache-pilot-remote' }}",
            top,
        )
        self.assertIn("cancel-in-progress: false", top)

    def test_remote_admission_is_credential_free_and_keeps_approval_separate(self):
        text = WORKFLOW.read_text()
        self.assertIn("\n  admit-cache:\n", text)
        gate = text.split("\n  admit-cache:\n", 1)[1].split("\n  remote-cache:\n", 1)[0]
        for expected in (
            "inputs.arm == 'reader' || inputs.arm == 'writer'",
            'test "$GITHUB_REF" = refs/heads/main',
            "ref: ${{ github.sha }}",
            "persist-credentials: false",
            "CLIENT_CACHE_PILOT_READER_RUN_NUMBER: ${{ vars.CLIENT_CACHE_PILOT_READER_RUN_NUMBER }}",
            "CLIENT_CACHE_PILOT_WRITER_RUN_NUMBER: ${{ vars.CLIENT_CACHE_PILOT_WRITER_RUN_NUMBER }}",
            "REQUEST_LABEL: ${{ inputs.request_label }}",
            'requested_label=os.environ["REQUEST_LABEL"]',
            "from client_cache_pilot_admission import AdmissionError, admit_run",
            "INTCAD_CLIENT_CACHE_PILOT_ADMISSION",
        ):
            self.assertIn(expected, gate)
        self.assertLess(gate.index('test "$GITHUB_REF"'), gate.index("uses: actions/checkout@"))
        self.assertNotIn("id-token:", gate)
        self.assertNotIn("aws sts", gate)

    def test_only_admitted_remote_cloud_job_has_oidc(self):
        text = WORKFLOW.read_text()
        self.assertIn("\n  remote-cache:\n", text)
        no_oidc, remote = text.split("\n  remote-cache:\n", 1)
        self.assertNotIn("id-token:", no_oidc)
        self.assertEqual(text.count("id-token: write"), 1)
        for expected in (
            "needs: admit-cache",
            "needs.admit-cache.result == 'success'",
            "github.run_attempt == '1'",
            "needs.admit-cache.outputs.remote_enabled == 'true'",
            "needs.admit-cache.outputs.arm == inputs.arm",
            "needs.admit-cache.outputs.sha == github.sha",
            "needs.admit-cache.outputs.run_id == github.run_id",
            "needs.admit-cache.outputs.run_number == github.run_number",
            "ref: ${{ github.sha }}",
            "persist-credentials: false",
            "uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262",
            "45f1447fbe231e3037bde351ef70677dd212216c8d62ae7ca409fecc4d6acc89",
        ):
            self.assertIn(expected, remote)
        self.assertNotIn("actions/cache", remote)
        self.assertNotIn("upload-artifact", remote)
        self.assertNotIn("environment:", remote)

    def test_remote_installs_and_checks_sdk_in_the_cli_venv(self):
        remote = WORKFLOW.read_text().split("\n  remote-cache:\n", 1)[1]
        steps = re.split(r"\n      - name: ", remote)
        installers = [step for step in steps if "cache-copy-requirements.txt" in step]
        self.assertEqual(len(installers), 1, "remote SDK installer is missing")
        install = installers[0]
        measure = next(step for step in steps if "Run one scoped cache measurement" in step)
        self.assertLess(steps.index(install), steps.index(measure))
        with TemporaryDirectory() as root:
            temporary = Path(root)
            cli = temporary / ".github/scripts/client_cache_pilot_remote.py"
            cli.parent.mkdir(parents=True)
            cli.with_name("sibling.py").write_text("value = 'local sibling'\n")
            cli.write_text(dedent("""\
                import os
                import sys
                import botocore
                from sibling import value

                print(sys.executable, botocore.__version__, value,
                      bool(os.environ.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN")), sep="|")
                """))
            # Replace only the external package install; execute the actual
            # workflow with a real venv, Python imports and Bash environment.
            pip_stub = temporary / "pip.py"
            pip_stub.write_text(dedent("""\
                import json
                import os
                from pathlib import Path
                import sys

                print(json.dumps([sys.executable, sys.argv[1:], sorted(os.environ)]))
                Path(__file__).with_name("botocore.py").write_text("__version__ = '1.43.79'\\n")
                """))
            bootstrap = temporary / "python3"
            bootstrap.write_text(f"#!{sys.executable} -I\n" + dedent(f"""\
                from pathlib import Path
                import shutil
                import subprocess
                import sys

                flags, target = sys.argv[1:-1], Path(sys.argv[-1])
                assert flags == ["-Im", "venv"], flags
                subprocess.run([sys.executable, *flags, "--without-pip", target], check=True)
                site = subprocess.check_output(
                    [target / "bin/python", "-Ic", 'import sysconfig; print(sysconfig.get_path("purelib"))'],
                    text=True,
                ).strip()
                shutil.copyfile({str(pip_stub)!r}, Path(site) / "pip.py")
                """))
            bootstrap.chmod(0o700)
            foreign_modules = temporary / "foreign"
            foreign_modules.mkdir()
            (foreign_modules / "botocore.py").write_text("raise RuntimeError('foreign SDK loaded')\n")
            env = {
                "PATH": f"{temporary}:{os.environ['PATH']}",
                "RUNNER_TEMP": root,
                "AWS_ACCESS_KEY_ID": "not-for-pip",
                "AWS_SECRET_ACCESS_KEY": "not-for-pip",
                "AWS_SESSION_TOKEN": "not-for-pip",
                "ACTIONS_ID_TOKEN_REQUEST_URL": "not-for-pip",
                "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "not-for-pip",
                "PIP_EXTRA_INDEX_URL": "not-for-pip",
                "PYTHONPATH": str(foreign_modules),
            }

            def run(step):
                script = dedent(step.split("        run: |\n", 1)[1])
                return subprocess.run(["bash", "-e", "-o", "pipefail", "-c", script],
                                      cwd=temporary, env=env, capture_output=True, text=True)

            installed = run(install)
            self.assertEqual(installed.returncode, 0, installed.stderr)
            interpreter, args, env_keys = json.loads(installed.stdout)
            self.assertTrue(Path(interpreter).is_relative_to(temporary))
            self.assertIn("--isolated", args[:args.index("install")])
            self.assertIn("--require-hashes", args)
            self.assertIn("--only-binary=:all:", args)
            self.assertEqual(args[args.index("-r") + 1], ".github/scripts/cache-copy-requirements.txt")
            self.assertTrue(set(env_keys) <= {"HOME", "LC_CTYPE", "PATH", "PIP_CONFIG_FILE"}, env_keys)

            measured = run(measure)
            self.assertEqual(measured.returncode, 0, measured.stderr)
            self.assertEqual(measured.stdout, f"{interpreter}|1.43.79|local sibling|True\n")

            botocore = next(temporary.glob("*/lib/python*/site-packages/botocore.py"))
            for contents in ("__version__ = '9.9.99'\n", None):
                with self.subTest(sdk=contents):
                    if contents is None:
                        botocore.unlink()
                    else:
                        botocore.write_text(contents)
                    denied = run(measure)
                    self.assertNotEqual(denied.returncode, 0)
                    self.assertEqual(denied.stdout, "", "CLI ran without a verified SDK")

    def test_remote_step_emits_binding_only_for_exact_approval(self):
        after_step_id = WORKFLOW.read_text().split("        id: admission\n", 1)[1]
        admission = re.split(r"\n(?:      - |  [a-z-]+:\n)", after_step_id, maxsplit=1)[0]
        script = dedent(admission.split("        run: |\n", 1)[1])
        sha, label = "a" * 40, "b" * 32
        env = {
            "PATH": os.environ["PATH"],
            "GITHUB_REPOSITORY": "intgral-ai/intcad-client",
            "GITHUB_REPOSITORY_ID": "1472230509",
            "GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/client-cache-pilot.yml@refs/heads/main",
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": sha,
            "GITHUB_WORKFLOW_SHA": sha,
            "GITHUB_ACTOR_ID": "11",
            "GITHUB_RUN_ID": "20",
            "GITHUB_RUN_NUMBER": "30",
            "CLIENT_CACHE_PILOT_ENABLED": "true",
            "CLIENT_CACHE_PILOT_REMOTE_ENABLED": "true",
            "CLIENT_CACHE_PILOT_SHA": sha,
            "CLIENT_CACHE_PILOT_ACTOR_ID": "11",
            "CLIENT_CACHE_PILOT_READER_ENABLED": "true",
            "CLIENT_CACHE_PILOT_READER_RUN_NUMBER": "30",
            "CLIENT_CACHE_PILOT_READER_REQUEST_LABEL": label,
            "REQUEST_ARM": "reader",
            "REQUEST_LABEL": label,
        }
        with TemporaryDirectory() as root:
            output = Path(root, "output")
            env["GITHUB_OUTPUT"] = str(output)
            for changes in (
                {"GITHUB_RUN_NUMBER": "31"},
                {"GITHUB_RUN_ATTEMPT": "2"},
                {"REQUEST_LABEL": "raw-unapproved-label"},
                {"REQUEST_ARM": "writer"},
            ):
                with self.subTest(changes=changes):
                    denied = subprocess.run(["bash", "-e", "-c", script],
                                            cwd=WORKFLOW.parents[2], env=env | changes,
                                            capture_output=True, text=True)
                    self.assertEqual(denied.returncode, 1)
                    self.assertEqual(denied.stdout, "")
                    self.assertNotIn("raw-unapproved-label", denied.stderr)
                    self.assertFalse(output.exists())
            admitted = subprocess.run(["bash", "-e", "-c", script],
                                      cwd=WORKFLOW.parents[2], env=env,
                                      capture_output=True, text=True, check=True)
            self.assertEqual(admitted.stdout,
                             'INTCAD_CLIENT_CACHE_PILOT_ADMISSION {"schema":1,"status":"admitted"}\n')
            expected_binding = f"arm=reader\nsha={sha}\nrun_id=20\nrun_number=30\n"
            self.assertEqual(output.read_text(), expected_binding + "remote_enabled=true\n")
            for value in ("false", "TRUE", ""):
                with self.subTest(remote_enable=value):
                    output.unlink()
                    subprocess.run(
                        ["bash", "-e", "-c", script], cwd=WORKFLOW.parents[2],
                        env=env | {"CLIENT_CACHE_PILOT_REMOTE_ENABLED": value},
                        capture_output=True, text=True, check=True,
                    )
                    self.assertEqual(output.read_text(), expected_binding + "remote_enabled=false\n")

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

    def test_cold_control_validates_exact_metadata_before_checkout(self):
        control = WORKFLOW.read_text().split("\n  cold-control:\n", 1)[1].split("\n  admit-cache:\n", 1)[0]
        first_step = control.split("\n      - name: ", 2)[1]
        self.assertNotIn("uses:", first_step)
        self.assertNotIn("if:", first_step)
        self.assertNotIn("token", first_step.lower())
        self.assertIn("REQUEST_ARM: ${{ inputs.arm }}", first_step)
        for key in ("CLIENT_CACHE_PILOT_ENABLED", "CLIENT_CACHE_PILOT_SHA", "CLIENT_CACHE_PILOT_ACTOR_ID"):
            self.assertIn(key + ": ${{ vars." + key + " }}", first_step)
        script = dedent(first_step.split("        run: ", 1)[1].removeprefix("|\n"))
        env = {
            "PATH": os.environ["PATH"],
            "GITHUB_REPOSITORY": "intgral-ai/intcad-client",
            "GITHUB_REPOSITORY_ID": "1472230509",
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true",
            "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/client-cache-pilot.yml@refs/heads/main",
            "GITHUB_SHA": "a" * 40,
            "GITHUB_WORKFLOW_SHA": "a" * 40,
            "GITHUB_ACTOR_ID": "11",
            "CLIENT_CACHE_PILOT_ENABLED": "true",
            "CLIENT_CACHE_PILOT_SHA": "a" * 40,
            "CLIENT_CACHE_PILOT_ACTOR_ID": "11",
            "REQUEST_ARM": "cold-control",
        }
        # No checkout is needed to evaluate these raw values.
        with TemporaryDirectory() as root:
            admitted = subprocess.run(["bash", "-e", "-c", script], cwd=root, env=env,
                                      capture_output=True, text=True)
            self.assertEqual(admitted.returncode, 0, admitted.stderr)
            for changes in (
                {"CLIENT_CACHE_PILOT_ENABLED": "TRUE"},
                {"CLIENT_CACHE_PILOT_SHA": "A" * 40},
                {key: "A" * 40 for key in ("CLIENT_CACHE_PILOT_SHA", "GITHUB_SHA", "GITHUB_WORKFLOW_SHA")},
                {"GITHUB_SHA": "A" * 40},
                {"GITHUB_WORKFLOW_SHA": "b" * 40},
                {"GITHUB_WORKFLOW_SHA": "A" * 40},
                {"GITHUB_WORKFLOW_REF": env["GITHUB_WORKFLOW_REF"].replace("main", "MAIN")},
                {"GITHUB_REPOSITORY": "Intgral-ai/intcad-client"},
                {"GITHUB_REPOSITORY_ID": "01472230509"},
                {"GITHUB_REF": "refs/heads/Main"},
                {"GITHUB_REF_PROTECTED": "TRUE"},
                {"GITHUB_EVENT_NAME": "push"},
                {"GITHUB_RUN_ATTEMPT": "2"},
                {"GITHUB_ACTOR_ID": "12"},
                {"REQUEST_ARM": "COLD-CONTROL"},
            ):
                with self.subTest(changes=changes):
                    denied = subprocess.run(["bash", "-e", "-c", script], cwd=root,
                                            env=env | changes, capture_output=True, text=True)
                    self.assertNotEqual(denied.returncode, 0)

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
