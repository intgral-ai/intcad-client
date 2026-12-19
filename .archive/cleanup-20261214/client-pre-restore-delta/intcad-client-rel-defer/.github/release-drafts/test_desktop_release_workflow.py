"""Static wiring contract for the dormant Linux payload release fan-out.

The workflow is not registered. These checks only read its text and fixed job
structure; they do not run GitHub Actions, download artifacts, build, package,
publish, or authorize a release.
"""

from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile
import unittest


HERE = Path(__file__).resolve().parent
WORKFLOW = HERE / "desktop-release.yml"
REGISTERED = HERE.parent / "workflows" / "desktop-release.yml"

FORMATS = (
    "windows_msi", "macos_dmg", "linux_deb", "linux_rpm", "linux_appimage",
    "linux_tar", "linux_arch", "linux_flatpak",
)
LINUX_CONSUMERS = ("linux_deb", "linux_rpm", "linux_appimage", "linux_tar_input")
HELD_JOBS = (
    "build", "windows_x64", "macos_arm64", "linux_build_payload",
    "windows_msi", "macos_dmg", "linux_deb", "linux_rpm", "linux_appimage",
    "linux_tar_input", "linux_tar", "linux_arch", "linux_flatpak",
)


def load_jobs():
    text = WORKFLOW.read_text(encoding="utf-8")
    marker = "\njobs:\n"
    if marker not in text:
        raise AssertionError("jobs mapping is missing")
    body = text.split(marker, 1)[1]
    jobs, current = {}, None
    for line in body.splitlines():
        match = re.fullmatch(r"  ([a-z][a-z0-9_]*):", line)
        if match:
            current = match.group(1)
            jobs[current] = []
        elif current is not None:
            if line and not line.startswith(" "):
                break
            jobs[current].append(line)
    if not jobs:
        raise AssertionError("no jobs parsed")
    return {name: "\n".join(lines).rstrip() for name, lines in jobs.items()}


JOBS = load_jobs()


def field(job, name):
    lines = JOBS[job].splitlines()
    pattern = re.compile(rf"    {re.escape(name)}: ?(.*)")
    for index, line in enumerate(lines):
        match = pattern.fullmatch(line)
        if not match:
            continue
        value = match.group(1).strip()
        if value and not value.endswith((">", ">-", "|", "|-")):
            return value
        parts = []
        for follow in lines[index + 1:]:
            if not follow.strip():
                continue
            if re.fullmatch(r"    [A-Za-z_][A-Za-z0-9_]*:.*", follow):
                break
            if not follow.startswith("      "):
                break
            parts.append(follow.strip())
        prefix = value if value.startswith("&") else ""
        return " ".join([prefix, *parts]).strip()
    raise AssertionError(f"{job}.{name} is missing")


def step_command(job):
    match = re.search(r"^        run: >-\n((?:          .*\n?)+)", JOBS[job], flags=re.M)
    if not match:
        raise AssertionError(f"{job} step run is missing")
    return " ".join(line.strip() for line in match.group(1).splitlines())


def optional_needs(job):
    try:
        value = field(job, "needs")
    except AssertionError:
        return []
    if value.startswith("[") and value.endswith("]"):
        return [item.strip() for item in value[1:-1].split(",") if item.strip()]
    return [value]


def needs(job):
    if job not in JOBS:
        raise AssertionError(f"job {job} is missing")
    result = optional_needs(job)
    if not result:
        raise AssertionError(f"{job}.needs is missing")
    return result


def expression(job):
    value = field(job, "if")
    if not value.startswith("*"):
        return value
    anchor = value[1:]
    for candidate in JOBS:
        try:
            resolved = field(candidate, "if")
        except AssertionError:
            continue
        if resolved.startswith("&" + anchor):
            return resolved
    raise AssertionError(f"undefined if anchor {anchor}")


def parse_outputs(lines, index):
    result = {}
    for line in lines[index + 1:]:
        if re.fullmatch(r"    [A-Za-z_][A-Za-z0-9_]*:.*", line):
            break
        match = re.fullmatch(r"      ([a-z][a-z0-9_]*): (.*)", line)
        if match:
            result[match.group(1)] = match.group(2).strip()
    return result


def anchored_outputs(anchor):
    for job in JOBS:
        lines = JOBS[job].splitlines()
        for index, line in enumerate(lines):
            if line == f"    outputs: &{anchor}":
                return parse_outputs(lines, index)
    raise AssertionError(f"undefined outputs anchor {anchor}")


def outputs(job):
    lines = JOBS[job].splitlines()
    for index, line in enumerate(lines):
        match = re.fullmatch(r"    outputs: ?(.*)", line)
        if not match:
            continue
        value = match.group(1).strip()
        if value.startswith("*"):
            return anchored_outputs(value[1:])
        return parse_outputs(lines, index)
    return {}


class DesktopReleaseWorkflowTests(unittest.TestCase):
    def test_draft_stays_dormant_next_to_the_thin_registered_caller(self):
        self.assertTrue(WORKFLOW.is_file())
        self.assertTrue(REGISTERED.is_file(), "the thin manual caller must be registered")
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("\non:\n  workflow_call:\n", text)
        self.assertNotIn("workflow_dispatch", text)
        # The registered path is a thin same-revision caller, not this dormant
        # eight-format draft graph moved into the registered directory.
        registered = REGISTERED.read_text(encoding="utf-8")
        self.assertNotEqual(registered, text)
        self.assertIn("uses: ./.github/workflows/desktop-build.yml", registered)
        for draft_only in ("windows_msi", "macos_dmg", "linux_deb", "steps: [*hold]"):
            with self.subTest(draft_only=draft_only):
                self.assertNotIn(draft_only, registered)

    def test_exactly_one_linux_build_producer(self):
        builders = [job for job in JOBS if field(job, "name").startswith("Build Linux")]
        self.assertEqual(builders, ["build"])
        self.assertEqual(needs("build"), ["admit"])
        self.assertNotIn("linux_x64", JOBS)
        # No downstream node may start a second Linux build.
        self.assertEqual(
            [job for job in JOBS if "build" in optional_needs(job)],
            ["linux_build_payload"],
        )

    def test_four_linux_consumers_wait_only_on_payload_verification(self):
        self.assertEqual(needs("linux_build_payload"), ["build", "admit"])
        for job in LINUX_CONSUMERS:
            with self.subTest(job=job):
                self.assertEqual(needs(job), ["linux_build_payload"])

    def test_payload_verifier_gates_on_exact_scope_and_nonempty_producer_facts(self):
        gate = expression("linux_build_payload")
        for token in (
            "needs.build.result == 'success'",
            "needs.admit.result == 'success'",
            "needs.admit.outputs.approved == 'true'",
            "needs.build.outputs.run_id == github.run_id",
            "needs.build.outputs.run_attempt == github.run_attempt",
            "needs.admit.outputs.run_id == github.run_id",
            "needs.admit.outputs.run_attempt == github.run_attempt",
            "needs.build.outputs.artifact_id != ''",
            "needs.build.outputs.receipt_artifact_id != ''",
            "needs.build.outputs.archive_sha256 != ''",
            "needs.build.outputs.inventory_sha256 != ''",
            "needs.build.outputs.inventory_bytes != ''",
            "needs.build.outputs.intcad_sha256 != ''",
            "needs.build.outputs.intcad_cli_sha256 != ''",
        ):
            with self.subTest(token=token):
                self.assertIn(token, gate)

    def test_payload_verifier_exposes_only_held_verified_facts(self):
        payload = outputs("linux_build_payload")
        for key in (
            "verified", "artifact_id", "archive_sha256", "archive_bytes",
            "inventory_sha256", "inventory_bytes", "intcad_sha256", "intcad_bytes",
            "intcad_cli_sha256", "intcad_cli_bytes", "engine_revision",
            "qualification_sha256", "source_revision", "source_tree",
            "lock_sha256", "run_id", "run_attempt",
        ):
            with self.subTest(key=key):
                self.assertEqual(payload.get(key), f"${{{{ steps.held.outputs.{key} }}}}")
        self.assertEqual(
            payload.get("binding_sha256"),
            "${{ needs.admit.outputs.binding_sha256 }}",
        )

    def test_each_linux_consumer_requires_the_verified_payload_facts(self):
        for job in LINUX_CONSUMERS:
            gate = expression(job)
            for token in (
                "needs.linux_build_payload.result == 'success'",
                "needs.linux_build_payload.outputs.verified == 'true'",
                "needs.linux_build_payload.outputs.run_id == github.run_id",
                "needs.linux_build_payload.outputs.run_attempt == github.run_attempt",
                "needs.linux_build_payload.outputs.artifact_id != ''",
                "needs.linux_build_payload.outputs.archive_sha256 != ''",
                "needs.linux_build_payload.outputs.inventory_sha256 != ''",
                "needs.linux_build_payload.outputs.inventory_bytes != ''",
                "needs.linux_build_payload.outputs.intcad_sha256 != ''",
                "needs.linux_build_payload.outputs.intcad_cli_sha256 != ''",
                "needs.linux_build_payload.outputs.engine_revision != ''",
                "needs.linux_build_payload.outputs.qualification_sha256 != ''",
                "needs.linux_build_payload.outputs.source_revision != ''",
                "needs.linux_build_payload.outputs.source_tree != ''",
                "needs.linux_build_payload.outputs.lock_sha256 != ''",
            ):
                with self.subTest(job=job, token=token):
                    self.assertIn(token, gate)

    def test_one_linux_producer_is_the_held_jammy_build(self):
        producer = JOBS["build"]
        self.assertIn("runs-on: ubuntu-22.04", producer)
        self.assertIn("needs: admit", producer)
        self.assertIn("steps: [*hold]", producer)
        self.assertNotIn("uses:", producer)
        self.assertEqual(needs("build"), ["admit"])
        # The dormant graph never calls the reusable build workflow. Linux
        # package paths consume only the local verifier facts.
        self.assertNotIn("uses: ./.github/workflows/", WORKFLOW.read_text(encoding="utf-8"))
        for consumer in ("linux_build_payload",):
            for fact in ("artifact_id", "archive_sha256", "receipt_artifact_id",
                         "inventory_sha256", "inventory_bytes", "intcad_sha256",
                         "intcad_cli_sha256", "run_id", "run_attempt"):
                with self.subTest(consumer=consumer, fact=fact):
                    self.assertIn(f"needs.build.outputs.{fact}", JOBS[consumer])

    def test_linux_formats_have_no_transitive_windows_or_macos_dependency(self):
        def closure(job, seen=None):
            seen = set() if seen is None else seen
            for dependency in optional_needs(job):
                if dependency not in seen:
                    seen.add(dependency)
                    if dependency in JOBS:
                        closure(dependency, seen)
            return seen

        linux_jobs = (
            "linux_build_payload", *LINUX_CONSUMERS,
            "linux_tar", "linux_arch", "linux_flatpak",
        )
        for job in linux_jobs:
            with self.subTest(job=job):
                self.assertTrue({"windows_x64", "macos_arm64"}.isdisjoint(closure(job)))
        # Tar and its Arch/Flatpak consumers use only the verified Linux
        # payload facts and release binding. DEB is a sibling, never a
        # producer or input for the tarball fan-out.
        for job in ("linux_tar_input", "linux_tar", "linux_arch", "linux_flatpak"):
            with self.subTest(tar_consumer=job):
                self.assertNotIn("linux_deb", closure(job))
        self.assertNotIn("uses: ./.github/workflows/", WORKFLOW.read_text(encoding="utf-8"))

    def test_tar_input_consumes_verified_payload_without_claiming_a_tarball(self):
        tar_input = outputs("linux_tar_input")
        for key in (
            "verified", "artifact_id", "tarball_sha256", "binding_sha256",
            "run_id", "run_attempt",
        ):
            with self.subTest(key=key):
                self.assertEqual(tar_input.get(key), f"${{{{ steps.held.outputs.{key} }}}}")
        for value in tar_input.values():
            self.assertNotIn("linux_build_payload", value)
        self.assertIn("does not claim", JOBS["linux_tar_input"].lower())

    def test_arch_and_flatpak_still_consume_verified_tarball_input(self):
        for job in ("linux_arch", "linux_flatpak"):
            with self.subTest(job=job):
                self.assertEqual(needs(job), ["linux_tar_input"])
                gate = expression(job)
                for token in (
                    "needs.linux_tar_input.result == 'success'",
                    "needs.linux_tar_input.outputs.verified == 'true'",
                    "needs.linux_tar_input.outputs.run_id == github.run_id",
                    "needs.linux_tar_input.outputs.run_attempt == github.run_attempt",
                    "needs.linux_tar_input.outputs.artifact_id != ''",
                    "needs.linux_tar_input.outputs.tarball_sha256 != ''",
                    "needs.linux_tar_input.outputs.binding_sha256 != ''",
                ):
                    self.assertIn(token, gate)

    def test_windows_and_macos_graph_is_unchanged(self):
        self.assertEqual(needs("windows_x64"), ["admit"])
        self.assertEqual(needs("macos_arm64"), ["admit"])
        self.assertEqual(needs("windows_msi"), ["windows_x64"])
        self.assertEqual(needs("macos_dmg"), ["macos_arm64"])

    def test_all_build_package_and_verification_nodes_stay_fail_closed(self):
        self.assertIn("- &hold", JOBS["admit"])
        self.assertIn("id: held", JOBS["admit"])
        self.assertIn("exit 78", JOBS["admit"])
        for job in HELD_JOBS:
            with self.subTest(job=job):
                self.assertEqual(field(job, "steps"), "[*hold]")
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("- &hold", text)
        self.assertIn("exit 78", text)
        for command in ("dpkg-deb", "rpmbuild", "appimagetool", "makepkg", "flatpak-builder"):
            self.assertNotIn(command, text)

    def test_aggregate_still_needs_exactly_the_eight_formats(self):
        self.assertEqual(set(needs("aggregate")), {"admit", *FORMATS})
        self.assertEqual(len(needs("aggregate")), len(FORMATS) + 1)

    def test_aggregate_command_matches_the_held_control_inputs(self):
        command = step_command("aggregate")
        for option in ("--stage", "--producer", "--scheduler", "--controller",
                       "--authority", "--promotion"):
            with self.subTest(option=option):
                self.assertIn(option, command)
        for name in ("RELEASE_PRODUCER_SHA256", "RELEASE_CONTROLLER_SHA256",
                     "RELEASE_AUTHORITY_SHA256"):
            with self.subTest(pin=name):
                self.assertIn(f"{name}: ''", JOBS["aggregate"])
        self.assertNotIn("RELEASE_NEEDS:", JOBS["aggregate"])

    def test_aggregate_command_reaches_the_controlled_refusal_not_argparse(self):
        words = shlex.split(step_command("aggregate"))
        self.assertEqual(words[:2], ["python3", "-B"])
        with tempfile.TemporaryDirectory() as scratch:
            args = [word.replace("$RUNNER_TEMP", scratch) for word in words[2:]]
            result = subprocess.run(
                [sys.executable, "-B", *args],
                cwd=str(HERE.parent.parent),
                env={
                    "RUNNER_TEMP": scratch,
                    "RELEASE_PRODUCER_SHA256": "",
                    "RELEASE_CONTROLLER_SHA256": "",
                    "RELEASE_AUTHORITY_SHA256": "",
                },
                capture_output=True, text=True, timeout=5,
            )
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("Draft aggregation blocked", result.stderr)
        self.assertNotIn("unrecognized arguments", result.stderr)

    def test_no_new_permissions_secrets_or_oidc(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("\npermissions: {}\n", text)
        self.assertIn("permissions:\n      contents: read\n", JOBS["aggregate"])
        self.assertNotIn("id-token", text)
        self.assertNotIn("secrets:", text)
        self.assertNotIn("secrets.", text)
        self.assertIsNone(re.search(
            r"\b(?:contents|actions|checks|packages|pull-requests|security-events|"
            r"statuses|deployments|issues|discussions|attestations):\s*write\b",
            text,
        ))


if __name__ == "__main__":
    unittest.main(verbosity=2)
