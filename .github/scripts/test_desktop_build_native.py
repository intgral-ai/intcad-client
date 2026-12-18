from contextlib import redirect_stdout
import hashlib
import importlib
import io
import json
import os
import re
import stat
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path
from unittest.mock import patch

import desktop_build_policy as policy
from windows_pe_fixture import pe_image


STATIC_CRT_KEY = "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS"
STATIC_CRT_FLAG = "-C target-feature=+crt-static"

CACHE_LANES = {"build": "linux_x64", "windows": "windows_x64", "macos": "macos_arm64"}
CALLER_REF = "intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main"
BUILD_REF = "intgral-ai/intcad-client/.github/workflows/desktop-build.yml@refs/heads/main"
RELEASE_RETENTION = (
    f"${{{{ github.workflow_ref == '{CALLER_REF}' && 90 || 7 }}}}")
CENTRAL_90 = "${{ needs.release_admission.outputs.retention_90 }}"
CENTRAL_7 = "${{ needs.release_admission.outputs.retention_7 }}"
CENTRAL_90_OR_7 = (
    "${{ needs.release_admission.outputs.retention_90 || "
    "needs.release_admission.outputs.retention_7 || 7 }}")


def release_values(commit=None):
    """A valid release_env() result for the policy's candidate commit."""
    account, _ = policy.account_config()
    return {
        "SOLIDCRAFT_RELEASE": "1", "SOLIDCRAFT_VERSION": policy.PRODUCT_VERSION,
        "SOLIDCRAFT_GIT_REVISION_OVERRIDE": commit or policy.SOURCE_COMMIT,
        "SOLIDCRAFT_WITH_MASTRA": "0", "SOURCE_DATE_EPOCH": "1797316305", **account,
    }
WORKFLOW = Path(__file__).resolve().parents[1] / "workflows/desktop-build.yml"


def git(repo, *args):
    return subprocess.check_output(["git", "-C", str(repo), *args], text=True).strip()


def source_repository(temporary):
    repo = Path(temporary) / "source"
    repo.mkdir()
    git(repo, "init", "-q")
    git(repo, "config", "core.autocrlf", "false")
    git(repo, "config", "user.name", "Test")
    git(repo, "config", "user.email", "test@example.com")
    (repo / "desktop/src").mkdir(parents=True)
    lock = repo / "desktop/Cargo.lock"
    raw = b"version = 4\n"
    lock.write_bytes(raw)
    (repo / "desktop/src/lib.rs").write_bytes(b"pub fn value() -> u8 { 1 }\n")
    # Keep the pinned lock byte-exact while letting autocrlf convert the other
    # tracked text file in the clone used by the byte-change test.
    (repo / ".gitattributes").write_text("desktop/Cargo.lock -text\n")
    (repo / ".gitignore").write_text("*.tmp\n")
    git(repo, "add", ".")
    git(repo, "commit", "-qm", "fixture")
    return repo, raw


def pinned_source(repo):
    return patch.multiple(policy, SOURCE_COMMIT=git(repo, "rev-parse", "HEAD"),
                          SOURCE_TREE=git(repo, "rev-parse", "HEAD^{tree}"),
                          LOCK_SHA256=policy.sha256(repo / "desktop/Cargo.lock"))


def upload_receipt_script():
    lines = WORKFLOW.read_text().splitlines()
    try:
        start = lines.index("          python3 -B - <<'PY'")
    except ValueError:
        raise AssertionError("producer receipt script is missing") from None
    body = []
    for line in lines[start + 1:]:
        if line == "          PY":
            return textwrap.dedent("\n".join(body)) + "\n"
        body.append(line)
    raise AssertionError("producer receipt script is unterminated")


class DesktopBuildWorkflowTest(unittest.TestCase):
    def test_every_build_step_receives_the_called_control_identity(self):
        text = WORKFLOW.read_text()
        for name in ("Build and verify the exact staged Desktop and CLI",
                     "Compile, link, and smoke both native release binaries"):
            with self.subTest(step=name):
                step = text.split(name, 1)[1].split("- name:", 1)[0]
                self.assertIn("CONTROL_JOB_CONTEXT: ${{ toJSON(job) }}", step)

    def test_three_siblings_follow_the_one_protected_admission(self):
        top, jobs = WORKFLOW.read_text().split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z][a-z0-9_-]*):\n", jobs, flags=re.M)
        lanes = dict(zip(parts[1::2], parts[2::2]))
        self.assertEqual(set(lanes), {"admit", "release_admission", *CACHE_LANES} |
                         {f"cache_{phase}_{suffix}" for suffix in CACHE_LANES.values()
                          for phase in ("restore", "save")} |
                         {"linux_build_payload", "linux_tar_policy", "linux_tar_input",
                          "linux_tar", "linux_arch", "linux_flatpak", "linux_deb", "linux_rpm",
                          "linux_appimage", "windows_msi", "macos_dmg",
                          "release_stage", "evidence_gate"} |
                         {"agent_linux", "agent_windows", "agent_macos",
                          "agent_windows_smoke", "agent_macos_smoke",
                          "inputs_linux", "inputs_windows", "inputs_macos",
                          "flatpak_runtime_check", "inputs_flatpak",
                          "payload_record", "reuse_payloads",
                          "rehearsal_evidence"})
        self.assertIn("int1501-protected-desktop-build", top)
        self.assertIn("queue: max", top)
        self.assertIn("cancel-in-progress: false", top)
        self.assertIn(
            "on:\n"
            "  workflow_dispatch:\n"
            "  workflow_call:\n"
            "    inputs:\n"
            "      reuse_run_id:\n"
            "        description: Prior protected release run ID whose "
            "verified payloads are reused\n"
            "        required: false\n"
            "        type: string\n"
            "        default: ''\n"
            "      lane:\n"
            "        description: Single rehearsal lane (linux, msi or dmg); empty for a release or direct build\n"
            "        required: false\n"
            "        type: string\n"
            "        default: ''\n"
            "    secrets:\n"
            "      PLATFORM_EVIDENCE_TOKEN:\n"
            "        description: Read-only Platform evidence credential\n"
            "        required: false\n"
            "    outputs:\n",
            top,
        )
        self.assertIn("    inputs:\n      reuse_run_id:\n", top)
        self.assertEqual(top.count("    inputs:\n"), 1)
        self.assertIn("contents: read", top)
        for guard in ("github.event_name == 'workflow_call'",
                      "github.repository_id == '1472230509'", "github.ref_protected",
                      "github.actor_id == '61653609'", "github.run_attempt == '1'"):
            self.assertIn(guard, lanes["admit"])
        self.assertIn("github.event_name == 'workflow_call'", top)
        self.assertEqual(jobs.count("scripts/desktop_build_policy.py"), 1)
        self.assertEqual(jobs.count("          GH_TOKEN: ${{ github.token }}\n"), 1)
        self.assertEqual(jobs.count("INTCAD_LINUX_BUILD_GH_TOKEN: ${{ github.token }}"), 1)
        self.assertIn("ref: ${{ github.workflow_sha }}", lanes["admit"])
        self.assertIn("source_commit: ${{ steps.admission.outputs.source_commit }}", lanes["admit"])
        self.assertIn("needs: admit\n", lanes["release_admission"])
        self.assertIn(
            "github.workflow_ref == "
            "'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main'",
            lanes["release_admission"],
        )
        self.assertIn("github.event_name == 'workflow_dispatch'", lanes["release_admission"])
        self.assertIn("permissions:\n      contents: read\n", lanes["release_admission"])
        self.assertEqual(lanes["release_admission"].count("secrets."), 1)
        self.assertNotIn("id-token", lanes["release_admission"])
        for output in ("binding_sha256", "qualification_sha256", "engine_revision",
                       "source_revision", "source_tree", "lock_sha256", "workflow_sha"):
            with self.subTest(output=output):
                self.assertIn(
                    f"{output}: ${{{{ steps.admission.outputs.{output} }}}}",
                    lanes["release_admission"],
                )
        self.assertIn("release_admission.py", lanes["release_admission"])
        self.assertIn("platform_eligibility_approvals.json", lanes["release_admission"])
        self.assertIn(
            "${{ format('{0}{1}', steps.admission.outputs.artifact_prefix, "
            "'intcad-release-admission') }}", lanes["release_admission"])
        for member in ("binding.json", "admission.json"):
            self.assertIn(f"/intcad-release-admission/{member}", lanes["release_admission"])
        self.assertIn("if-no-files-found: error", lanes["release_admission"])
        self.assertNotIn("intcad-desktop-build-jammy", lanes["release_admission"])
        for job, runner in (("build", "ubuntu-22.04"), ("windows", "windows-2025"), ("macos", "macos-15")):
            with self.subTest(job=job):
                package_gate = ", linux_tar_policy" if job != "build" else ""
                self.assertIn(f"needs: [admit, release_admission, cache_restore_{CACHE_LANES[job]}{package_gate}]\n", lanes[job])
                self.assertNotIn("if: *build_gate", lanes[job])
                self.assertNotIn("if: &build_gate", lanes[job])
                self.assertIn("if: >-", lanes[job])
                self.assertIn(f"runs-on: {runner}", lanes[job])
                self.assertNotIn("concurrency:", lanes[job])
                self.assertNotIn("PLATFORM_EVIDENCE_TOKEN", lanes[job])
        self.assertIn("needs: admit\n", lanes["release_admission"])
        self.assertIn("github.workflow_ref == "
                      "'intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main'",
                      lanes["release_admission"])
        self.assertIn("github.event_name == 'workflow_dispatch'", lanes["release_admission"])
        self.assertIn("needs: [build, release_admission]\n", lanes["linux_build_payload"])
        for token in (
            "needs.build.result == 'success'",
            "needs.release_admission.result == 'success'",
            "needs.release_admission.outputs.approved == 'true'",
            "needs.build.outputs.run_id == github.run_id",
            "needs.build.outputs.run_attempt == github.run_attempt",
            "needs.release_admission.outputs.run_id == github.run_id",
            "needs.release_admission.outputs.run_attempt == github.run_attempt",
            "needs.build.outputs.artifact_id != ''",
            "needs.build.outputs.receipt_artifact_id != ''",
            "needs.build.outputs.archive_sha256 != ''",
            "needs.build.outputs.inventory_sha256 != ''",
            "needs.build.outputs.inventory_bytes != ''",
            "needs.build.outputs.intcad_sha256 != ''",
            "needs.build.outputs.intcad_cli_sha256 != ''",
        ):
            with self.subTest(gate=token):
                self.assertIn(token, lanes["linux_build_payload"])
        for native in ("windows", "macos"):
            with self.subTest(native=native):
                self.assertNotIn(f"needs: {native}", lanes["linux_build_payload"])
        self.assertIn("actions: read", lanes["linux_build_payload"])
        self.assertIn("contents: read", lanes["linux_build_payload"])
        self.assertNotIn("PLATFORM_EVIDENCE_TOKEN", lanes["linux_build_payload"])
        self.assertNotIn("secrets.", lanes["linux_build_payload"])

    def test_workflow_call_forwards_only_the_jammy_build_outputs(self):
        top = WORKFLOW.read_text().split("\npermissions:\n", 1)[0]
        block = top.split("\n  workflow_call:\n", 1)[1]
        self.assertEqual(
            block,
            "    inputs:\n"
            "      reuse_run_id:\n"
            "        description: Prior protected release run ID whose "
            "verified payloads are reused\n"
            "        required: false\n"
            "        type: string\n"
            "        default: ''\n"
            "      lane:\n"
            "        description: Single rehearsal lane (linux, msi or dmg); empty for a release or direct build\n"
            "        required: false\n"
            "        type: string\n"
            "        default: ''\n"
            "    secrets:\n"
            "      PLATFORM_EVIDENCE_TOKEN:\n"
            "        description: Read-only Platform evidence credential\n"
            "        required: false\n"
            "    outputs:\n"
            "      artifact_id:\n"
            "        description: Jammy build evidence artifact ID\n"
            "        value: ${{ jobs.build.outputs.artifact_id }}\n"
            "      archive_sha256:\n"
            "        description: Normalized SHA-256 of the Jammy build evidence archive\n"
            "        value: ${{ jobs.build.outputs.archive_sha256 }}\n"
            "      receipt_artifact_id:\n"
            "        description: Separate authenticated upload receipt artifact ID\n"
            "        value: ${{ jobs.build.outputs.receipt_artifact_id }}\n"
            "      run_id:\n"
            "        description: Producer run ID from the Jammy build job\n"
            "        value: ${{ jobs.build.outputs.run_id }}\n"
            "      run_attempt:\n"
            "        description: Producer run attempt from the Jammy build job\n"
            "        value: ${{ jobs.build.outputs.run_attempt }}\n"
            "      release_manifest_artifact_id:\n"
            "        description: Staged release manifest artifact ID\n"
            "        value: ${{ jobs.release_stage.outputs.artifact_id }}\n"
            "      release_manifest_archive_sha256:\n"
            "        description: Normalized SHA-256 of the staged release manifest archive\n"
            "        value: ${{ jobs.release_stage.outputs.archive_sha256 }}\n"
            "      release_manifest_sha256:\n"
            "        description: SHA-256 of the staged release manifest\n"
            "        value: ${{ jobs.release_stage.outputs.manifest_sha256 }}\n"
            "      release_source_revision:\n"
            "        description: Admitted Client source commit of the release\n"
            "        value: ${{ jobs.release_admission.outputs.source_revision }}\n",
        )
        self.assertEqual(
            re.findall(r"^      ([a-z0-9_]+):$", block, flags=re.M),
            ["reuse_run_id", "lane", "artifact_id", "archive_sha256",
             "receipt_artifact_id", "run_id", "run_attempt",
             "release_manifest_artifact_id",
             "release_manifest_archive_sha256", "release_manifest_sha256",
             "release_source_revision"],
        )
        self.assertIn("    inputs:\n      reuse_run_id:\n", top)
        self.assertEqual(top.count("    inputs:\n"), 1)

    def test_private_artifact_boundaries(self):
        text = WORKFLOW.read_text()
        self.assertEqual(text.count("scripts/desktop_build_run.py"), 1)
        for member in ("intcad", "intcad-cli", "inventory.json"):
            self.assertIn(f"/intcad-desktop-evidence/{member}\n", text)
        native = text.split("\n  cache_save_linux_x64:\n", 1)[0].split("\n  windows:\n", 1)
        self.assertEqual(len(native), 2, "native release lane is missing")
        self.assertIn("GIT_CONFIG_KEY_0: core.autocrlf", native[1])
        self.assertIn("GIT_CONFIG_VALUE_0: 'false'", native[1])
        self.assertIn("ref: ${{ needs.admit.outputs.source_commit }}", native[1])
        self.assertIn("persist-credentials: false", native[1])
        self.assertIn("path: ${{ runner.temp }}/intcad-desktop-native/receipt.json", native[1])
        self.assertNotRegex(native[1], r"actions/cache|id-token:|\.msi|\.dmg|GITHUB_TOKEN")

    def test_jammy_evidence_upload_emits_one_authenticated_receipt(self):
        text = WORKFLOW.read_text()
        build = text.split("\n  build:\n", 1)[1].split("\n  windows:\n", 1)[0]
        self.assertEqual(build.count("actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02"), 3)
        self.assertEqual(build.count("id: evidence"), 1)
        self.assertIn("permissions:\n      contents: read\n", build)
        self.assertNotIn("secrets.", build)
        self.assertEqual(build.count("continue-on-error: true"), 4)

        start = build.index("      - name: Upload only the private build evidence\n")
        middle = build.index("      - name: Emit the authenticated producer upload receipt\n")
        end = build.index("      - name: Upload only the private Jammy upload receipt\n")
        self.assertLess(start, middle)
        self.assertLess(middle, end)
        evidence, receipt, upload = build[start:middle], build[middle:end], build[end:].split("\n      # Credential-free local packaging", 1)[0]
        self.assertNotIn("continue-on-error", evidence + receipt + upload)
        self.assertIn("        id: evidence\n", evidence)
        self.assertIn(
            "          name: ${{ format('{0}{1}', needs.release_admission.outputs.artifact_prefix, "
            "'intcad-desktop-build-jammy-x86_64') }}\n", evidence)
        self.assertIn(
            "          path: |\n"
            "            ${{ runner.temp }}/intcad-desktop-evidence/intcad\n"
            "            ${{ runner.temp }}/intcad-desktop-evidence/intcad-cli\n"
            "            ${{ runner.temp }}/intcad-desktop-evidence/inventory.json\n",
            evidence,
        )
        self.assertIn(
            f"          retention-days: {CENTRAL_90_OR_7}\n", evidence)
        self.assertIn("          if-no-files-found: error\n", evidence)

        self.assertIn(
            "          EVIDENCE_ARTIFACT_ID: ${{ steps.evidence.outputs.artifact-id }}\n", receipt)
        self.assertIn(
            "          EVIDENCE_ARTIFACT_DIGEST: ${{ steps.evidence.outputs.artifact-digest }}\n", receipt)
        for rejected in ("github.event", "candidate/", "inventory", "secrets.", "continue-on-error"):
            self.assertNotIn(rejected, receipt)
        self.assertNotIn("if:", receipt)

        self.assertIn(
            "          name: ${{ format('{0}{1}', needs.release_admission.outputs.artifact_prefix, "
            "'intcad-desktop-build-jammy-x86_64-upload-receipt') }}\n", upload)
        self.assertIn(
            "          path: ${{ runner.temp }}/intcad-desktop-upload-receipt/receipt.json\n", upload)
        self.assertIn(
            f"          retention-days: {CENTRAL_90_OR_7}\n", upload)
        self.assertIn("          if-no-files-found: error\n", upload)
        self.assertNotIn("if:", upload)
        self.assertNotIn("github.event", upload)

    def test_jammy_build_publishes_pinned_outputs_without_packaging(self):
        text = WORKFLOW.read_text()
        build = text.split("\n  build:\n", 1)[1].split("\n  windows:\n", 1)[0]
        header, steps = build.split("    steps:\n", 1)
        self.assertEqual(
            header.split("    outputs:\n", 1)[1],
            "      artifact_id: ${{ steps.evidence.outputs.artifact-id }}\n"
            "      archive_sha256: ${{ format('sha256:{0}', steps.evidence.outputs.artifact-digest) }}\n"
            "      receipt_artifact_id: ${{ steps.receipt_upload.outputs.artifact-id }}\n"
            "      receipt_artifact_digest: ${{ format('sha256:{0}', steps.receipt_upload.outputs.artifact-digest) }}\n"
            "      run_id: ${{ github.run_id }}\n"
            "      run_attempt: ${{ github.run_attempt }}\n"
            "      cache_handoff: ${{ steps.cache_upload.outputs.artifact-id }}\n"
            "      workflow_sha: ${{ github.workflow_sha }}\n"
            "      engine_revision: ${{ steps.build.outputs.engine_revision }}\n"
            "      source_revision: ${{ steps.build.outputs.source_revision }}\n"
            "      source_tree: ${{ steps.build.outputs.source_tree }}\n"
            "      lock_sha256: ${{ steps.build.outputs.lock_sha256 }}\n"
            "      inventory_sha256: ${{ steps.build.outputs.inventory_sha256 }}\n"
            "      inventory_bytes: ${{ steps.build.outputs.inventory_bytes }}\n"
            "      intcad_sha256: ${{ steps.build.outputs.intcad_sha256 }}\n"
            "      intcad_bytes: ${{ steps.build.outputs.intcad_bytes }}\n"
            "      intcad_cli_sha256: ${{ steps.build.outputs.intcad_cli_sha256 }}\n"
            "      intcad_cli_bytes: ${{ steps.build.outputs.intcad_cli_bytes }}\n",
        )
        self.assertIn(
            "      - name: Build and verify the exact staged Desktop and CLI\n"
            "        id: build\n",
            steps,
        )
        receipt_upload = steps.split("      - name: Upload only the private Jammy upload receipt\n", 1)[1]
        self.assertTrue(
            receipt_upload.startswith(
                "        id: receipt_upload\n"
                "        uses: actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02\n"),
            "receipt upload step must expose its own upload identity",
        )
        self.assertEqual(len(re.findall(r"^      - ", steps, flags=re.M)), 10)
        step_names = re.findall(r"^      - name: (.+)$", steps, flags=re.M)
        self.assertEqual(step_names, [
            "Check out the independently pinned candidate commit",
            "Download the verified sccache snapshot",
            "Materialize the local sccache cache",
            "Build and verify the exact staged Desktop and CLI",
            "Upload only the private build evidence",
            "Emit the authenticated producer upload receipt",
            "Upload only the private Jammy upload receipt",
            "Package the local sccache snapshot",
            "Upload the local sccache snapshot",
        ])
        for forbidden in ("cargo package", "cargo publish", "npm publish", "gh release",
                          "softprops/action-gh-release"):
            self.assertNotIn(forbidden, build)

    def retention_days(self, expression, workflow_ref):
        self.assertTrue(expression.startswith("${{")
                        and expression.endswith("}}"))
        body = expression[3:-2].strip()
        body = body.replace("github.workflow_ref", repr(workflow_ref))
        body = body.replace("&&", " and ").replace("||", " or ")
        self.assertNotIn("github.", body)
        return int(eval(body, {"__builtins__": {}}))

    def test_native_receipt_upload_is_one_anchored_step_for_both_jobs(self):
        text = WORKFLOW.read_text()
        _, jobs = text.split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z][a-z0-9_-]*):\n", jobs, flags=re.M)
        lanes = dict(zip(parts[1::2], parts[2::2]))
        windows, macos = lanes["windows"], lanes["macos"]
        self.assertIn("      - &native-receipt\n", windows)
        self.assertIn("      - *native-receipt\n", macos)
        anchored = windows.split(
            "      - &native-receipt\n", 1)[1].split("\n      - ", 1)[0]
        self.assertIn("        id: native_receipt\n", anchored)
        self.assertIn(
            f"          retention-days: {CENTRAL_90_OR_7}\n", anchored)
        self.assertEqual(text.count("id: native_receipt"), 1)
        expected = {
            "package_payload_id":
                "${{ steps.native_payload.outputs.artifact-id }}",
            "package_payload_sha256":
                "${{ format('sha256:{0}', steps.native_payload.outputs.artifact-digest) }}",
            "package_binary_pins":
                "${{ steps.build.outputs.package_binary_pins }}",
            "cache_handoff":
                "${{ steps.cache_upload.outputs.artifact-id }}",
            "receipt_artifact_id":
                "${{ steps.native_receipt.outputs.artifact-id }}",
            "receipt_artifact_digest":
                "${{ format('sha256:{0}', steps.native_receipt.outputs.artifact-digest) }}",
        }
        for name in ("windows", "macos"):
            with self.subTest(job=name):
                outputs = lanes[name].split("    outputs:\n", 1)[1].split(
                    "    env:\n", 1)[0]
                for key, value in expected.items():
                    self.assertIn(f"      {key}: {value}\n", outputs)
        self.assertNotIn("sha256:sha256:", text)

    def test_formal_release_payloads_are_retained_90_days_direct_builds_7(self):
        text = WORKFLOW.read_text()
        _, jobs = text.split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z][a-z0-9_-]*):\n", jobs, flags=re.M)
        lanes = dict(zip(parts[1::2], parts[2::2]))

        def step(job, name):
            block = lanes[job]
            start = block.index(f"      - name: {name}\n")
            end = block.find("\n      - ", start + 10)
            return block[start:] if end == -1 else block[start:end]

        formal = {
            "admission": step(
                "release_admission",
                "Upload only the private release admission"),
            "linux evidence": step(
                "build", "Upload only the private build evidence"),
            "linux receipt": step(
                "build", "Upload only the private Jammy upload receipt"),
            "native receipt": lanes["windows"].split(
                "      - &native-receipt\n", 1)[1].split(
                    "\n      - ", 1)[0],
            "native payload": lanes["windows"].split(
                "      - &native-payload-upload\n", 1)[1].split(
                    "\n      - ", 1)[0],
        }
        for label, block in formal.items():
            with self.subTest(artifact=label):
                expected = (
                    "${{ steps.admission.outputs.retention_90 }}"
                    if label == "admission" else CENTRAL_90_OR_7)
                self.assertIn(
                    f"          retention-days: {expected}\n", block)
        # Cache handoffs stay at one day; no legacy literal 7-day or 90-day
        # retention remains outside the central release_admission outputs.
        self.assertEqual(text.count("          retention-days: 1\n"), 6)
        self.assertEqual(text.count("          retention-days: 7\n"), 0)
        self.assertEqual(text.count("          retention-days: 90\n"), 0)

    def test_linux_payload_verifier_needs_only_jammy_build_and_release_admission(self):
        text = WORKFLOW.read_text()
        _, jobs = text.split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z][a-z0-9_-]*):\n", jobs, flags=re.M)
        lanes = dict(zip(parts[1::2], parts[2::2]))
        verifier = lanes["linux_build_payload"]
        needs = re.search(r"^    needs: (.+)$", verifier, flags=re.M).group(1)
        self.assertEqual(needs, "[build, release_admission]")
        self.assertIn("runs-on: ubuntu-22.04", verifier)
        for native in ("windows", "macos"):
            self.assertNotIn(f"needs: {native}", verifier)
            self.assertNotIn(f"runs-on: {native}", verifier)
        self.assertIn(
            "permissions:\n"
            "      actions: read\n"
            "      contents: read\n",
            verifier,
        )
        self.assertIn("steps:\n      - *control\n", verifier)
        self.assertIn("ref: ${{ github.workflow_sha }}", text)
        self.assertIn("persist-credentials: false", text)
        self.assertNotIn("path: candidate", verifier)
        self.assertNotIn("secrets.", verifier)
        self.assertNotIn("PLATFORM_EVIDENCE_TOKEN", verifier)
        self.assertNotIn("id-token", verifier)
        self.assertIn(
            "      - name: Provision the pinned official GitHub CLI\n"
            "        id: provision_gh\n"
            "        run: python3 -B control/.github/scripts/desktop_build_gh.py\n",
            verifier,
        )
        self.assertLess(verifier.index("id: provision_gh"), verifier.index("id: verify"))
        self.assertIn(
            "INTCAD_LINUX_BUILD_GH_PATH: ${{ steps.provision_gh.outputs.path }}",
            verifier,
        )
        self.assertNotIn("command -v gh", verifier)
        self.assertNotIn("gh_path=", verifier)
        self.assertEqual(verifier.count("INTCAD_LINUX_BUILD_GH_TOKEN"), 1)
        self.assertEqual(verifier.count("github.token"), 1)
        provision = verifier.split("      - name: Provision the pinned official GitHub CLI\n", 1)[1]
        provision = provision.split("      - name: Prepare the fixed payload pins", 1)[0]
        for forbidden in ("GH_TOKEN", "secrets.", "github.token", "PLATFORM_EVIDENCE_TOKEN"):
            self.assertNotIn(forbidden, provision)
        self.assertIn("desktop_build_gh.py", provision)
        for output, source in (
            ("verified", "steps.verify.outputs.verified"),
            ("artifact_id", "steps.verify.outputs.artifact_id"),
            ("archive_sha256", "steps.verify.outputs.archive_sha256"),
            ("archive_bytes", "steps.verify.outputs.archive_bytes"),
            ("inventory_sha256", "steps.verify.outputs.inventory_sha256"),
            ("inventory_bytes", "steps.verify.outputs.inventory_bytes"),
            ("intcad_sha256", "steps.verify.outputs.intcad_sha256"),
            ("intcad_bytes", "steps.verify.outputs.intcad_bytes"),
            ("intcad_cli_sha256", "steps.verify.outputs.intcad_cli_sha256"),
            ("intcad_cli_bytes", "steps.verify.outputs.intcad_cli_bytes"),
            ("engine_revision", "steps.verify.outputs.engine_revision"),
            ("source_revision", "steps.verify.outputs.source_revision"),
            ("source_tree", "steps.verify.outputs.source_tree"),
            ("lock_sha256", "steps.verify.outputs.lock_sha256"),
            ("run_id", "steps.verify.outputs.run_id"),
            ("run_attempt", "steps.verify.outputs.run_attempt"),
            ("binding_sha256", "needs.release_admission.outputs.binding_sha256"),
            ("qualification_sha256", "needs.release_admission.outputs.qualification_sha256"),
        ):
            with self.subTest(output=output):
                self.assertIn(f"      {output}: ${{{{ {source} }}}}", verifier)

    def test_record_checks_take_their_expectations_from_the_control_only_admission(self):
        text = WORKFLOW.read_text()
        _, jobs = text.split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z][a-z0-9_-]*):\n", jobs, flags=re.M)
        lanes = dict(zip(parts[1::2], parts[2::2]))
        admission = lanes["release_admission"]
        for output in ("version", "source_date_epoch"):
            with self.subTest(output=output):
                self.assertIn(f"      {output}: ${{{{ steps.admission.outputs.{output} }}}}\n", admission)
        verifier = lanes["linux_build_payload"]
        self.assertIn("needs.release_admission.outputs.source_date_epoch != ''", verifier)
        verify = verifier.split("        id: verify\n", 1)[1]
        for name, output in (("RELEASE_VERSION", "version"),
                             ("RELEASE_SOURCE_DATE_EPOCH", "source_date_epoch")):
            with self.subTest(env=name):
                self.assertIn(f"          {name}: ${{{{ needs.release_admission.outputs.{output} }}}}\n",
                              verify)
        for lane in ("windows_msi", "macos_dmg"):
            with self.subTest(lane=lane):
                body = lanes[lane]
                self.assertIn("      RELEASE_SOURCE_DATE_EPOCH: "
                              "${{ needs.release_admission.outputs.source_date_epoch }}\n", body)
                self.assertIn("needs.release_admission.outputs.source_date_epoch != ''", body)
        # The builders compute the values themselves; no job passes them in.
        for job in ("build", "windows", "macos"):
            with self.subTest(builder=job):
                for name in policy.RELEASE_ENV_KEYS:
                    self.assertNotIn(name, lanes[job])

    def test_linux_payload_verifier_uses_upload_ids_and_staged_measurements(self):
        text = WORKFLOW.read_text()
        _, jobs = text.split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z][a-z0-9_-]*):\n", jobs, flags=re.M)
        lanes = dict(zip(parts[1::2], parts[2::2]))
        verifier = lanes["linux_build_payload"]
        for fact in (
            "artifact_id", "receipt_artifact_id", "archive_sha256",
            "inventory_sha256", "inventory_bytes", "intcad_sha256", "intcad_bytes",
            "intcad_cli_sha256", "intcad_cli_bytes",
            "source_revision", "source_tree", "lock_sha256",
            "engine_revision", "workflow_sha", "run_id", "run_attempt",
        ):
            with self.subTest(build_fact=fact):
                self.assertIn(f"needs.build.outputs.{fact}", verifier)
        for fact in (
            "approved", "binding_sha256", "qualification_sha256",
            "engine_revision", "source_revision", "source_tree",
            "lock_sha256", "workflow_sha", "run_id", "run_attempt",
        ):
            with self.subTest(admission_fact=fact):
                self.assertIn(f"needs.release_admission.outputs.{fact}", verifier)
        self.assertIn("linux_build_payload_github.py", verifier)
        self.assertIn("prepare_from_environment", verifier)
        self.assertIn("desktop_build_gh.py", verifier)
        self.assertIn(
            "INTCAD_LINUX_BUILD_GH_PATH: ${{ steps.provision_gh.outputs.path }}",
            verifier,
        )
        self.assertIn("INTCAD_LINUX_BUILD_GH_TOKEN: ${{ github.token }}", verifier)
        self.assertIn("INTCAD_LINUX_BUILD_FACTS_OUTPUT", verifier)
        self.assertIn("steps.prepare.outputs.pins", verifier)
        self.assertIn("steps.prepare.outputs.receipt", verifier)

    def test_registered_linux_payload_path_has_no_native_dependency(self):
        text = WORKFLOW.read_text()
        _, jobs = text.split("\njobs:\n", 1)
        parts = re.split(r"^  ([a-z][a-z0-9_-]*):\n", jobs, flags=re.M)
        lanes = dict(zip(parts[1::2], parts[2::2]))

        def dependencies(job, seen=None):
            seen = set() if seen is None else seen
            match = re.search(r"^    needs: (.+)$", lanes[job], flags=re.M)
            if match is None:
                return seen
            value = match.group(1)
            names = (
                [item.strip() for item in value[1:-1].split(",")]
                if value.startswith("[") else [value]
            )
            for name in names:
                if name not in seen:
                    seen.add(name)
                    if name in lanes:
                        dependencies(name, seen)
            return seen

        for job in ("build", "linux_build_payload"):
            with self.subTest(job=job):
                self.assertTrue({"windows", "macos"}.isdisjoint(dependencies(job)))
        self.assertNotIn("needs: windows", lanes["build"])
        self.assertNotIn("needs: macos", lanes["build"])

    def test_build_measurements_are_taken_before_the_evidence_upload(self):
        text = WORKFLOW.read_text()
        build = text.split("\n  build:\n", 1)[1].split("\n  windows:\n", 1)[0]
        self.assertLess(
            build.index("id: build\n"),
            build.index("Upload only the private build evidence"),
        )
        self.assertLess(
            build.index("Upload only the private build evidence"),
            build.index("Emit the authenticated producer upload receipt"),
        )
        self.assertEqual(build.count("scripts/desktop_build_run.py"), 1)
        for fact in (
            "inventory_sha256", "inventory_bytes", "intcad_sha256", "intcad_bytes",
            "intcad_cli_sha256", "intcad_cli_bytes",
            "source_revision", "source_tree", "lock_sha256", "engine_revision",
        ):
            with self.subTest(fact=fact):
                self.assertIn(f"      {fact}: ${{{{ steps.build.outputs.{fact} }}}}", build)


class DesktopBuildUploadReceiptTest(unittest.TestCase):
    def run_receipt(self, temporary, **overrides):
        env = {
            "RUNNER_TEMP": temporary,
            "EVIDENCE_ARTIFACT_ID": "3768310747",
            # upload-artifact@ea165f8d... emits the bare lowercase hex digest.
            "EVIDENCE_ARTIFACT_DIGEST": "a" * 64,
            "GITHUB_REPOSITORY_ID": "1472230509",
            "GITHUB_RUN_ID": "47414539506",
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_WORKFLOW_SHA": "b" * 40,
        }
        env.update(overrides)
        result = subprocess.run(
            [sys.executable, "-B", "-"], input=upload_receipt_script(), text=True,
            capture_output=True, env=env, cwd=temporary,
        )
        return result, Path(temporary) / "intcad-desktop-upload-receipt/receipt.json"

    def test_receipt_uses_authenticated_facts_and_is_private(self):
        with tempfile.TemporaryDirectory() as temporary:
            result, path = self.run_receipt(temporary)
            self.assertEqual(result.returncode, 0, result.stderr)
            receipt = json.loads(path.read_text())
            self.assertEqual(receipt, {
                "schemaVersion": 1,
                "kind": "intcad-client-linux-build-upload",
                "repositoryId": 1472230509,
                "runId": 47414539506,
                "runAttempt": 1,
                "workflowSha": "b" * 40,
                "artifactId": 3768310747,
                "archiveSha256": "sha256:" + "a" * 64,
            })
            for key in ("repositoryId", "runId", "runAttempt", "artifactId"):
                self.assertIs(type(receipt[key]), int)
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600)
            self.assertEqual(stat.S_IMODE(path.parent.stat().st_mode), 0o700)
            self.assertEqual(path.parent.name, "intcad-desktop-upload-receipt")
            self.assertFalse(path.is_relative_to(Path(temporary) / "intcad-desktop-evidence"))

    def test_receipt_refuses_missing_or_invalid_upload_facts(self):
        cases = {
            "missing artifact id": {"EVIDENCE_ARTIFACT_ID": ""},
            "missing artifact digest": {"EVIDENCE_ARTIFACT_DIGEST": ""},
            "prefixed artifact digest": {"EVIDENCE_ARTIFACT_DIGEST": "sha256:" + "a" * 64},
            "uppercase artifact digest": {"EVIDENCE_ARTIFACT_DIGEST": "A" * 64},
            "zero artifact id": {"EVIDENCE_ARTIFACT_ID": "0"},
            "padded artifact id": {"EVIDENCE_ARTIFACT_ID": "01"},
            "second attempt": {"GITHUB_RUN_ATTEMPT": "2"},
            "missing run attempt": {"GITHUB_RUN_ATTEMPT": ""},
            "zero run id": {"GITHUB_RUN_ID": "0"},
            "missing run id": {"GITHUB_RUN_ID": ""},
            "wrong repository": {"GITHUB_REPOSITORY_ID": "1"},
            "missing repository": {"GITHUB_REPOSITORY_ID": ""},
            "short workflow sha": {"GITHUB_WORKFLOW_SHA": "b" * 39},
            "missing workflow sha": {"GITHUB_WORKFLOW_SHA": ""},
            "uppercase workflow sha": {"GITHUB_WORKFLOW_SHA": "B" * 40},
            "relative runner temp": {"RUNNER_TEMP": "relative"},
            "missing runner temp": {"RUNNER_TEMP": ""},
        }
        for label, override in cases.items():
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temporary:
                result, path = self.run_receipt(temporary, **override)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Upload receipt refused:", result.stderr)
                self.assertFalse(path.exists())

    def test_receipt_refuses_to_overwrite_the_fixed_path(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "intcad-desktop-upload-receipt/receipt.json"
            path.parent.mkdir(mode=0o700)
            path.write_text("old\n")
            result, _ = self.run_receipt(temporary)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(path.read_text(), "old\n")


class DesktopBuildNativeTest(unittest.TestCase):
    def setUp(self):
        try:
            self.native = importlib.import_module("desktop_build_native")
        except ModuleNotFoundError as error:
            if error.name != "desktop_build_native":
                raise
            self.fail("trusted native build controller is missing")

    def test_source_gate_rejects_crlf_even_if_git_status_is_clean(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo = Path(temporary) / "source"
            repo.mkdir()

            def git(*args):
                return subprocess.check_output(["git", "-C", repo, *args], text=True).strip()

            git("init", "-q")
            git("config", "core.autocrlf", "false")
            (repo / "desktop").mkdir()
            lock = repo / "desktop/Cargo.lock"
            raw = b"version = 4\n"
            lock.write_bytes(raw)
            git("add", ".")
            git("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "fixture")
            with patch.multiple(policy, SOURCE_COMMIT=git("rev-parse", "HEAD"),
                                SOURCE_TREE=git("rev-parse", "HEAD^{tree}"),
                                LOCK_SHA256=hashlib.sha256(raw).hexdigest()):
                self.native.verify_source(repo, policy.SOURCE_COMMIT)
                with self.assertRaisesRegex(policy.PolicyError, "admitted"):
                    self.native.verify_source(repo, "0" * 40)
                converted = Path(temporary) / "converted"
                git("clone", "-q", "-c", "core.autocrlf=true", repo, converted)
                repo = converted
                self.assertEqual(git("status", "--porcelain"), "")
                with self.assertRaisesRegex(policy.PolicyError, "lock digest"):
                    self.native.verify_source(converted, policy.SOURCE_COMMIT)

    def test_source_gate_rejects_non_lock_byte_change_that_status_ignores(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            converted = Path(temporary) / "converted"
            with pinned_source(repo):
                self.native.verify_source(repo, policy.SOURCE_COMMIT)
                git(repo, "clone", "-q", "-c", "core.autocrlf=true", str(repo), str(converted))
                self.assertEqual(git(converted, "status", "--porcelain", "--untracked-files=no"), "")
                policy.verify_checkout(converted)
                self.assertEqual(policy.sha256(converted / "desktop/Cargo.lock"), policy.LOCK_SHA256)
                self.assertNotEqual((converted / "desktop/src/lib.rs").read_bytes(),
                                    (repo / "desktop/src/lib.rs").read_bytes())
                with self.assertRaisesRegex(policy.PolicyError, "bytes differ"):
                    self.native.verify_source(converted, policy.SOURCE_COMMIT)

    def test_source_gate_accepts_genuine_clean_tree(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            with pinned_source(repo):
                self.native.verify_source(repo, policy.SOURCE_COMMIT)

    def test_source_gate_rejects_untracked_extra_even_when_ignored(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            with pinned_source(repo):
                for name in ("desktop/extra.bin", "desktop/generated.tmp"):
                    with self.subTest(name=name):
                        extra = repo / name
                        extra.write_bytes(b"extra")
                        with self.assertRaisesRegex(policy.PolicyError, "untracked"):
                            self.native.verify_source(repo, policy.SOURCE_COMMIT)
                        extra.unlink()

    def test_source_gate_rejects_output_after_clean_prebuild(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            with pinned_source(repo):
                self.native.verify_source(repo, policy.SOURCE_COMMIT)
                build = repo / "desktop/target/release/intcad"
                build.parent.mkdir(parents=True)
                build.write_bytes(b"build output")
                with self.assertRaisesRegex(policy.PolicyError, "untracked"):
                    self.native.verify_source(repo, policy.SOURCE_COMMIT)

    def test_source_gate_rejects_a_committed_cargo_env_table(self):
        for place in ("desktop/.cargo/config.toml", ".cargo/config.toml"):
            with self.subTest(place=place), tempfile.TemporaryDirectory() as temporary:
                repo, _ = source_repository(temporary)
                config = repo / place
                config.parent.mkdir(parents=True)
                config.write_text('[env]\nSOURCE_DATE_EPOCH = { value = "315532800", force = true }\n')
                git(repo, "add", ".")
                git(repo, "commit", "-qm", "cargo env")
                with pinned_source(repo), self.assertRaisesRegex(policy.PolicyError, "Cargo config"):
                    self.native.verify_source(repo, policy.SOURCE_COMMIT)

    def test_source_gate_rejects_tracked_symlink(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, _ = source_repository(temporary)
            try:
                (repo / "desktop/link").symlink_to("Cargo.lock")
            except OSError:
                self.skipTest("symlinks are unavailable")
            git(repo, "add", ".")
            git(repo, "commit", "-qm", "symlink")
            with pinned_source(repo):
                with self.assertRaisesRegex(policy.PolicyError, "non-regular"):
                    self.native.verify_source(repo, policy.SOURCE_COMMIT)

    def test_child_environment_excludes_credentials_and_workflow_commands(self):
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {
            "GH_TOKEN": "private", "GITHUB_TOKEN": "private", "GITHUB_OUTPUT": "/output",
            "ACTIONS_RUNTIME_TOKEN": "private", "CARGO_TARGET_DIR": "/foreign",
            "RUSTC_WRAPPER": "/foreign", "GIT_CONFIG_COUNT": "1",
        }):
            env = self.native.child_environment(Path(temporary), release=release_values())
            self.assertTrue({"GH_TOKEN", "GITHUB_TOKEN", "GITHUB_OUTPUT", "GIT_CONFIG_COUNT",
                             "ACTIONS_RUNTIME_TOKEN", "CARGO_TARGET_DIR", "RUSTC_WRAPPER"}.isdisjoint(env))
            self.assertEqual(env["GIT_TERMINAL_PROMPT"], "0")
            self.assertEqual(Path(env["CARGO_HOME"]).parent, Path(temporary))

    def test_child_environment_merges_the_release_values_as_control_data(self):
        ambient = {"SOLIDCRAFT_RELEASE": "0", "SOLIDCRAFT_VERSION": "9.9.9",
                   "SOURCE_DATE_EPOCH": "315532800", "SOLIDCRAFT_WITH_MASTRA": "1",
                   "INTCAD_PRODUCT_HTTPS_ORIGIN": "https://attacker.example.test",
                   "PATH": "/runner/bin", "SYSTEMROOT": "C:\\Windows"}
        for platform in ("windows-x64", "macos-arm64"):
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as temporary:
                env = self.native.child_environment(Path(temporary), ambient, platform=platform,
                                                   release=release_values())
                self.assertEqual({key: env[key] for key in policy.RELEASE_ENV_KEYS}, release_values())
                self.assertEqual((env["PATH"], env["SYSTEMROOT"]), ("/runner/bin", "C:\\Windows"))
        with tempfile.TemporaryDirectory() as temporary:
            for label, release in (
                ("overrides PATH", release_values() | {"PATH": "/candidate"}),
                ("overrides CARGO_HOME", release_values() | {"CARGO_HOME": "/candidate"}),
                ("not a release", release_values() | {"SOLIDCRAFT_RELEASE": "0"}),
                ("another commit", release_values("0" * 40)),
                ("missing", {}),
            ):
                scratch = Path(temporary) / label.replace(" ", "-")
                scratch.mkdir()
                with self.subTest(label=label), self.assertRaises(policy.PolicyError):
                    self.native.child_environment(scratch, {}, platform="macos-arm64", release=release)

    def test_windows_environment_links_the_static_crt_for_the_target_only(self):
        inherited = {key: "-C target-feature=-crt-static" for key in (
            "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "rustflags",
            STATIC_CRT_KEY)}
        for platform, expected in (("windows-x64", {STATIC_CRT_KEY: STATIC_CRT_FLAG}),
                                   ("macos-arm64", {}), (None, {})):
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as temporary:
                env = self.native.child_environment(Path(temporary), dict(os.environ) | inherited,
                                                    platform=platform, release=release_values())
                self.assertEqual({key: value for key, value in env.items()
                                  if "RUSTFLAGS" in key.upper()}, expected)
                self.native.require_rustflags(env, platform)

    def test_rustflags_that_would_replace_the_target_flag_are_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            windows = self.native.child_environment(Path(temporary), {}, platform="windows-x64",
                                                    release=release_values())
        without = {key: value for key, value in windows.items() if key != STATIC_CRT_KEY}
        for label, env, platform in (
            ("RUSTFLAGS", windows | {"RUSTFLAGS": ""}, "windows-x64"),
            ("CARGO_ENCODED_RUSTFLAGS", windows | {"CARGO_ENCODED_RUSTFLAGS": ""}, "windows-x64"),
            ("CARGO_BUILD_RUSTFLAGS", windows | {"CARGO_BUILD_RUSTFLAGS": ""}, "windows-x64"),
            ("lowercase RUSTFLAGS", windows | {"rustflags": "-C opt-level=0"}, "windows-x64"),
            ("lowercase duplicate", windows | {STATIC_CRT_KEY.lower(): STATIC_CRT_FLAG}, "windows-x64"),
            ("missing flag", without, "windows-x64"),
            ("changed flag", windows | {STATIC_CRT_KEY: "-C target-feature=-crt-static"}, "windows-x64"),
            ("flag outside Windows", windows, "macos-arm64"),
        ):
            with self.subTest(label=label), self.assertRaisesRegex(policy.PolicyError, "rustflags"):
                self.native.require_rustflags(env, platform)

    def test_release_build_checks_the_rustflags_before_cargo_runs(self):
        with tempfile.TemporaryDirectory() as temporary:
            env = self.native.child_environment(Path(temporary), {}, platform="windows-x64",
                                                release=release_values())
        env["CARGO"] = "cargo"
        with patch.object(self.native, "run") as run:
            self.native.build_release(env, "windows-x64", "x86_64-pc-windows-msvc",
                                      Path("target"), Path("desktop"))
        run.assert_called_once_with(
            *self.native.release_command("cargo", "x86_64-pc-windows-msvc", Path("target")),
            cwd=Path("desktop"), env=env)
        with patch.object(self.native, "run") as run, \
                self.assertRaisesRegex(policy.PolicyError, "rustflags"):
            self.native.build_release(env | {"RUSTFLAGS": ""}, "windows-x64",
                                      "x86_64-pc-windows-msvc", Path("target"), Path("desktop"))
        run.assert_not_called()

    def test_windows_smoke_refuses_a_vc_runtime_import_before_running_anything(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            cases = {
                "static": (pe_image(), None),
                "dynamic": (pe_image(("KERNEL32.dll", "VCRUNTIME140.dll")), "VCRUNTIME140.dll"),
                "ucrt": (pe_image(("KERNEL32.dll", "api-ms-win-crt-heap-l1-1-0.dll")),
                         "api-ms-win-crt-heap-l1-1-0.dll"),
                "delayed": (pe_image(delay_imports=("MSVCP140.dll",)), "MSVCP140.dll"),
                "not an image": (b"MZ not an image", "intcad-cli.exe"),
            }
            for label, (raw, refusal) in cases.items():
                with self.subTest(label=label):
                    folder = root / label
                    folder.mkdir()
                    binaries = (folder / "intcad.exe", folder / "intcad-cli.exe")
                    binaries[0].write_bytes(pe_image())
                    binaries[1].write_bytes(raw)
                    calls = []

                    def run(*args, **_):
                        calls.append(args)
                        return f"{Path(args[0]).stem} {policy.PRODUCT_VERSION}\n"

                    with patch.object(self.native, "run", side_effect=run):
                        if refusal is None:
                            self.native.smoke_binaries(binaries, ".exe", root, root, {})
                            self.assertEqual([call[1] for call in calls],
                                             ["--version", "--version", "-NoProfile"])
                            continue
                        with self.assertRaisesRegex(policy.PolicyError, refusal):
                            self.native.smoke_binaries(binaries, ".exe", root, root, {})
                    self.assertEqual(calls, [])

    def test_macos_smoke_does_not_read_windows_imports(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            binaries = (root / "intcad", root / "intcad-cli")
            for binary in binaries:
                binary.write_bytes(b"\xcf\xfa\xed\xfe Mach-O fixture")
            with patch.object(self.native, "run",
                              side_effect=lambda *args, **_: f"{Path(args[0]).name} "
                                                             f"{policy.PRODUCT_VERSION}\n"):
                self.native.smoke_binaries(binaries, "", root, root, {})

    def test_native_release_invocation_and_receipt_scope(self):
        for label, target, suffix in (("windows-2025", "x86_64-pc-windows-msvc", ".exe"),
                                      ("macos-15", "aarch64-apple-darwin", "")):
            with self.subTest(label=label):
                argv = self.native.release_command(Path("cargo"), target, Path("target"))
                self.assertEqual(argv[1:], [
                    "build", "--release", "--locked", "--target", target, "--target-dir", Path("target"),
                    "-p", "solidcraft", "-p", "solidcraft-cli", "--bin", "intcad", "--bin", "intcad-cli",
                ])
                binaries = self.native.release_binaries(Path("target"), target, suffix)
                self.assertEqual(binaries, tuple(Path("target", target, "release", name + suffix)
                                                for name in ("intcad", "intcad-cli")))
                receipt = self.native.receipt({"run_attempt": 1}, {"label": label}, target,
                                              {"cargo-release-build": 12}, release_values(), "none")
                self.assertEqual(receipt["schema"], "intcad-desktop-native-smoke/1")
                self.assertEqual(receipt["scope"], "private-release-build-link-smoke")
                self.assertEqual(receipt["durations_ms"], {"cargo-release-build": 12})
                self.assertEqual(receipt["build"], {"profile": "release", "target": target, "rust": "1.99.1",
                                                    "cache": "none"})
                self.assertIn("platform-qualification", receipt["excluded"])
                self.assertIn("binary-publication", receipt["excluded"])
                self.assertEqual("windows-static-crt" in receipt["checks"], label == "windows-2025")
                self.assertEqual(receipt["release"], policy.release_evidence(release_values()))
                self.assertNotIn("package_binary_pins", receipt)

    def test_a_packaging_receipt_carries_the_known_binary_pins(self):
        pins = {
            "intcad.exe": {"sha256": "sha256:" + "a" * 64, "bytes": 10},
            "intcad-cli.exe": {"sha256": "sha256:" + "b" * 64, "bytes": 11},
        }
        receipt = self.native.receipt(
            {"run_attempt": 1}, {"label": "windows-2025"},
            "x86_64-pc-windows-msvc", {"cargo-release-build": 12},
            release_values(), "none", package_pins=pins,
        )
        self.assertEqual(receipt["package_binary_pins"], pins)


DIRECT = {"GITHUB_WORKFLOW_REF": policy.WORKFLOW_REF, "GITHUB_EVENT_NAME": "workflow_dispatch"}
RELEASE = {"GITHUB_WORKFLOW_REF": policy.CALLER_WORKFLOW_REF, "GITHUB_EVENT_NAME": "workflow_dispatch"}
CACHE_ENV = {"RUSTC_WRAPPER": "/runner/sccache", "SCCACHE_DIR": "/runner/cache",
             "SCCACHE_CACHE_SIZE": "2G", "SCCACHE_IGNORE_SERVER_IO_ERROR": "1"}


class NativeColdBuildTest(unittest.TestCase):
    """A release run's native build uses no compiler cache and records that."""

    def setUp(self):
        self.native = importlib.import_module("desktop_build_native")

    def run_main(self, environ, receipt=None, *, approved=False, packaging=False,
                 label="macos-15"):
        native = self.native
        target, suffix = (("x86_64-pc-windows-msvc", ".exe")
                          if label == "windows-2025"
                          else ("aarch64-apple-darwin", ""))
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            tool = root / "tool"
            tool.write_text("")
            output_file = root / "github-output"
            output_file.write_text("")

            def run(*args, cwd, env, capture=False):
                if args[1:3] == ("which", "--toolchain"):
                    return str(tool)
                return f"release: 1.99.1\nhost: {target}\n" if args[-1] == "-vV" else ""

            def build_release(*args, **kwargs):
                for name in policy.BINARIES:
                    path = (root / "intcad-desktop-native/target" / target /
                            "release" / (name + suffix))
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(f"binary {name}\n".encode())

            variables = {"INTCAD_ADMITTED_SOURCE": policy.SOURCE_COMMIT, "INTCAD_NATIVE_LABEL": label,
                         "RUNNER_TEMP": str(root), "GITHUB_OUTPUT": str(output_file),
                         "INTCAD_NATIVE_PACKAGE_PAYLOAD": "true" if packaging else "false"} | environ
            with patch.dict(os.environ, variables), \
                    patch.object(policy, "run_facts", return_value={"workflow_sha": "b" * 40}), \
                    patch.object(policy, "git", return_value="b" * 40), \
                    patch.object(policy, "release_env", return_value=release_values()), \
                    patch.object(native, "verify_source"), \
                    patch.object(native.desktop_cache, "approved_local_cache",
                                 return_value=(dict(CACHE_ENV), b"") if approved else None), \
                    patch.object(native, "runner_facts", return_value={"label": label}), \
                    patch.object(native.shutil, "which", return_value="/runner/rustup"), \
                    patch.object(native, "run", side_effect=run), \
                    patch.object(native, "build_release", side_effect=build_release) as self.build_release, \
                    patch.object(native, "smoke_binaries"), \
                    patch.object(native, "stop_compiler_cache"), \
                    redirect_stdout(io.StringIO()):
                native.main(receipt)
            return json.loads((root / "intcad-desktop-native/receipt.json").read_text())

    def test_a_release_build_records_that_it_used_no_compiler_cache(self):
        for environ in (RELEASE, DIRECT):
            with self.subTest(environ=environ):
                self.assertEqual(self.run_main(environ)["build"]["cache"], "none")
                self.build_release.assert_called_once()
                self.assertNotIn("RUSTC_WRAPPER", self.build_release.call_args.args[0])

    def test_a_direct_build_records_the_cache_it_used(self):
        receipt = self.run_main(DIRECT, '{"platform":"macos-arm64"}', approved=True)
        self.assertEqual(receipt["build"]["cache"], "sccache")
        self.assertEqual(self.build_release.call_args.args[0]["RUSTC_WRAPPER"], "/runner/sccache")

    def test_a_release_run_refuses_a_cache_before_any_candidate_code(self):
        for label, environ, receipt in (
            ("receipt", RELEASE, '{"platform":"macos-arm64"}'),
            ("wrapper variable", RELEASE | {"RUSTC_WRAPPER": "/runner/sccache"}, None),
        ):
            with self.subTest(case=label):
                with self.assertRaises(self.native.desktop_cache.ColdBuildRequired):
                    self.run_main(environ, receipt, approved=True)
                self.build_release.assert_not_called()

    def test_a_release_payload_is_never_built_with_a_cache(self):
        with self.assertRaisesRegex(policy.PolicyError, "release payload"):
            self.run_main(DIRECT, '{"platform":"macos-arm64"}', approved=True, packaging=True)
        self.build_release.assert_not_called()

    def test_main_writes_the_packaging_receipt_with_the_exact_binary_pins(self):
        for label, suffix in (("windows-2025", ".exe"), ("macos-15", "")):
            with self.subTest(label=label):
                receipt = self.run_main(RELEASE, packaging=True, label=label)
                expected = {
                    name + suffix: {
                        "sha256": "sha256:" + hashlib.sha256(
                            f"binary {name}\n".encode()).hexdigest(),
                        "bytes": len(f"binary {name}\n".encode()),
                    }
                    for name in policy.BINARIES
                }
                self.assertEqual(receipt["package_binary_pins"], expected)
                self.assertEqual(receipt["build"]["cache"], "none")


if __name__ == "__main__":
    unittest.main()
