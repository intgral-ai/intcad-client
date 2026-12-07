"""Verify eight current-run primary packages before separate manual promotion."""

import json
import os
from pathlib import Path
import re
import sys
import tempfile

from client_release_contract import load_contract
import linux_tarball_workflow as intake
from make_linux_tarball import _regular, _validate_binding
from native_package_workflow import Reader, download
from verify_release_bytes import Blocked, check_zip_members


JOBS = {
    "windows_msi": ("msi", "intcad-private-msi"),
    "macos_dmg": ("dmg", "intcad-private-dmg"),
    "linux_deb": ("deb", "intcad-client-linux-deb-x86_64"),
    "linux_rpm": ("rpm", "intcad-client-linux-rpm-x86_64"),
    "linux_appimage": ("appimage", "intcad-client-linux-appimage-x86_64"),
    "linux_tar": ("tar.gz", "intcad-client-linux-tarball-x86_64"),
    "linux_arch": ("arch", "intcad-private-arch"),
    "linux_flatpak": ("flatpak", "intcad-private-flatpak"),
}
REQUIRED_CHECKS = {"install", "run", "upgrade", "login", "agent", "recovery"}


def require(condition, reason):
    if not condition:
        raise Blocked(reason)


def check_formats(needs, scope, acceptance):
    """Check successful producers and independently approved product evidence."""
    require(type(needs) is dict and set(needs) == set(JOBS), "expected exactly eight format jobs")
    require(type(acceptance) is dict and set(acceptance) == {"scope", "formats"}
            and json.dumps(acceptance["scope"], sort_keys=True) == json.dumps(scope, sort_keys=True),
            "product evidence has a different release scope")
    evidence = acceptance["formats"]
    require(type(evidence) is dict and set(evidence) == {value[0] for value in JOBS.values()},
            "expected exactly eight product evidence entries")
    rows, ids = {}, set()
    for job, (format_name, _) in JOBS.items():
        record = needs[job]
        require(type(record) is dict and record.get("result") == "success", f"{job} did not succeed")
        outputs = record.get("outputs")
        require(type(outputs) is dict and outputs.get("verified") == "true" and
                outputs.get("binding_sha256") == scope["bindingSha256"], f"{job} readback or binding mismatch")
        require(job != "linux_tar" or outputs.get("smoke_verified") == "true", "missing tar smoke evidence")
        artifact, size = outputs.get("artifact_id", ""), outputs.get("package_bytes", "")
        require(all(type(value) is str and re.fullmatch(r"[1-9][0-9]{0,18}", value)
                    for value in (artifact, size)) and artifact not in ids, f"{job} invalid or duplicate artifact")
        ids.add(artifact)
        digest = outputs.get("package_sha256")
        require(intake._matches(intake.SHA, digest) and
                intake._matches(intake.SHA, outputs.get("archive_sha256")), f"{job} missing digest")
        proof = evidence[format_name]
        require(type(proof) is dict and set(proof) ==
                {"status", "checks", "packageSha256", "packageBytes", "evidenceSha256"} and
                proof["status"] == "PASS" and proof["checks"] == dict.fromkeys(REQUIRED_CHECKS, "PASS") and
                intake._matches(intake.SHA, proof["evidenceSha256"]),
                f"{job} product acceptance is missing or partial")
        require(type(proof["packageBytes"]) is int and
                (proof["packageSha256"], proof["packageBytes"]) == (digest, int(size)),
                f"{job} package does not match accepted bytes")
        rows[job] = outputs
    return rows


def check_product_records(scope, acceptance, evidence):
    """Require exact formal records, not merely digest-shaped evidence pointers."""
    formats = acceptance["formats"]
    require(set(evidence) == set(formats), "expected one product record per format")
    for format_name, raw in evidence.items():
        row = formats[format_name]
        require(intake._sha(raw) == row["evidenceSha256"], f"{format_name} product record digest mismatch")
        observed = intake._json(raw, "product evidence record")
        required = {
            "schemaVersion": 1,
            "kind": "intcad-client-package-product-evidence",
            "format": format_name,
            "scope": scope,
            **{key: row[key] for key in ("status", "checks", "packageSha256", "packageBytes")},
        }
        # Canonical bytes preserve numeric types (JSON booleans must not
        # compare equal to integer fields in a formal record).
        require(json.dumps(observed, sort_keys=True) == json.dumps(required, sort_keys=True),
                f"{format_name} product record does not match accepted bytes or lifecycle checks")


def aggregate(env):
    intake._load_policy(env, require_enabled=True)
    context = intake._current_context(env)
    needs = intake._json(env["RELEASE_NEEDS"].encode(), "release scheduler results")
    admission, policy = needs.pop("release_admission"), needs.pop("linux_tar_policy")
    require(admission["result"] == "success" and admission["outputs"]["approved"] == "true"
            and policy["result"] == "success" and policy["outputs"]["enabled"] == "true",
            "release and packaging must be approved")
    expected = admission["outputs"]
    digest = expected["binding_sha256"]
    reader = Reader(env["AGGREGATE_ARTIFACT_TOKEN"])
    with tempfile.TemporaryDirectory(dir=Path(env["RUNNER_TEMP"])) as temporary:
        root = Path(temporary)
        proof_archive = root / "admission.zip"
        download(reader, int(expected["artifact_id"]), intake.ADMISSION_ARTIFACT_NAME,
                 "sha256:" + expected["artifact_digest"], proof_archive, same_run=context)
        admission_bytes = intake._read_zip_entries(proof_archive, {
            "binding.json": 16 * 1024, "admission.json": 64 * 1024,
        })["binding.json"]
        require(intake._sha(admission_bytes) == digest, "admission binding digest mismatch")
        binding = intake._json(admission_bytes, "admission binding")
        _validate_binding(binding)
        require((binding["runId"], binding["runAttempt"], binding["workflowSha"], binding["sourceRevision"]) ==
                (context["run_id"], context["attempt"], context["workflow_sha"], expected["source_revision"]),
                "admission is for a different release scope")
        scope = {key: binding[key] for key in ("runId", "runAttempt", "workflowSha", "sourceRevision", "version")}
        scope["bindingSha256"] = digest
        # This secret is provisioned by the owner from reviewed product
        # evidence, not generated by a format job or a partial smoke check.
        approval_pin = intake._json(env["AGGREGATE_ACCEPTANCE_PIN"].encode(), "acceptance pin")
        require(type(approval_pin) is dict and set(approval_pin) ==
                {"artifactId", "archiveSha256", "acceptanceSha256"} and
                intake._positive(approval_pin["artifactId"]) and
                all(intake._matches(intake.SHA, approval_pin[key])
                    for key in ("archiveSha256", "acceptanceSha256")), "missing independent acceptance pin")
        approval = root / "acceptance.zip"
        download(reader, approval_pin["artifactId"], "intcad-product-acceptance",
                 approval_pin["archiveSha256"], approval)
        record_names = {format_name: f"evidence/{format_name}.json" for format_name, _ in JOBS.values()}
        entries = intake._read_zip_entries(approval, {"acceptance.json": 64 * 1024} |
                                          dict.fromkeys(record_names.values(), 64 * 1024))
        raw = entries["acceptance.json"]
        require(intake._sha(raw) == approval_pin["acceptanceSha256"], "product acceptance digest mismatch")
        acceptance = intake._json(raw, "product acceptance")
        rows = check_formats(needs, scope, acceptance)
        check_product_records(scope, acceptance, {kind: entries[name] for kind, name in record_names.items()})
        contract = load_contract(Path(__file__).with_name("client_release_formats.v1.json").read_bytes())
        require(contract.sha256 == binding["contractSha256"], "format contract changed")
        by_format = {row.format: row.asset.format(version=binding["version"]) for row in contract.rows}
        for job, outputs in rows.items():
            format_name, artifact_name = JOBS[job]
            path = root / f"{job}.zip"
            download(reader, int(outputs["artifact_id"]), artifact_name, outputs["archive_sha256"],
                     path, same_run=context)
            expected_members = {by_format[format_name]: (outputs["package_sha256"],
                                                         int(outputs["package_bytes"]))}
            if format_name == "tar.gz":
                expected_members["tar-handoff.json"] = (outputs["handoff_sha256"], int(outputs["handoff_bytes"]))
            with _regular(path) as stream:
                check_zip_members(stream, expected_members)
            path.unlink()


if __name__ == "__main__":
    try:
        aggregate(os.environ)
    except Exception:
        print("Eight-package readiness refused: verify each format and independent product evidence.",
              file=sys.stderr)
        sys.exit(1)
    print("PASS: eight accepted primary packages read back; no publication authorization.")
