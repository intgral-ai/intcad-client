"""Offline exact-eight evidence readback; never authorizes a real release."""

from dataclasses import dataclass
from datetime import datetime
from types import MappingProxyType
from typing import Mapping

from stage0_admission import (
    Blocked, FORMATS, check_current_approval, fields, fixture_pin, pinned_record,
    require, same, valid_digest,
)


PACKAGE_FIELDS = {"sha256", "size", "artifactId", "producerJobId"}
PROOF_RECEIPT_FIELDS = {"kind", "artifactId", "jobId", "runId", "runAttempt"}
TIMING_FIELDS = {"ready", "start", "finish", "runId", "runAttempt", "jobId"}


@dataclass(frozen=True)
class LifecycleReadback:
    proof_digests: Mapping
    status: str = "OFFLINE_ONLY"


def timing_stamp(value):
    require(type(value) is str and "T" in value, "missing qualified timing timestamp")
    try:
        stamp = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise Blocked("invalid timing timestamp") from exc
    require(stamp.utcoffset() is not None, "timing timestamp has no timezone")
    return stamp


def verify_timing(timing, context, producer_job):
    fields(timing, TIMING_FIELDS, "timing")
    require(same(timing["jobId"], producer_job)
            and all(same(timing[key], context[key]) for key in ("runId", "runAttempt")),
            "timing receipt scope mismatch")
    ready, start, finish = (timing_stamp(timing[key]) for key in ("ready", "start", "finish"))
    require(ready <= start <= finish, "timing order mismatch")
    return ready, finish


def verify_checks(checks, plan):
    require(type(checks) is list and len(checks) == len(plan), "incomplete lifecycle checks")
    seen = set()
    for check in checks:
        fields(check, {"name", "result"}, "lifecycle check")
        name = check["name"]
        require(type(name) is str and name in plan and name not in seen,
                "unexpected or repeated lifecycle check")
        require(check["result"] == plan[name], "lifecycle outcome not admitted")
        seen.add(name)


def verify_lifecycle_index(admitted_context, verified_packages, index_bytes, trusted_index_pin,
                           resolve_proof, read_current_approval, *, scheduler_digests=None):
    """Read real fixture proof bytes through a supplied independent resolver."""
    admitted = admitted_context
    context = dict(admitted.context)
    require(same(context.get("runAttempt"), 1), "first attempt required for lifecycle")
    index = pinned_record(index_bytes, trusted_index_pin, "lifecycle index")
    fields(index, {"schemaVersion", "kind", "context", "admissionSha256", "rows"}, "lifecycle index")
    require(same(index["schemaVersion"], 1) and index["kind"] == "intcad-client-stage0-lifecycle-index"
            and index["admissionSha256"] == admitted.sha256 and same(index["context"], context),
            "invalid lifecycle index scope")
    formats = set(FORMATS)
    fields(index["rows"], formats, "lifecycle formats")
    fields(verified_packages, formats, "verified package formats")
    if scheduler_digests is not None:
        fields(scheduler_digests, formats, "scheduler lifecycle digests")
    package_ids, proof_ids, proof_digests, timing = set(), set(), {}, {}
    for fmt in FORMATS:
        package = verified_packages[fmt]
        fields(package, PACKAGE_FIELDS, f"{fmt} package")
        require(valid_digest(package["sha256"])
                and all(type(package[k]) is int and package[k] > 0
                        for k in ("size", "artifactId", "producerJobId")),
                f"{fmt} invalid verified package identity")
        require(package["artifactId"] not in package_ids, "package receipt reused")
        package_ids.add(package["artifactId"])
    tar_input = {**verified_packages["linux_tar"], "runId": context["runId"], "runAttempt": 1}
    for fmt in FORMATS:
        row = index["rows"][fmt]
        fields(row, {"sha256", "receipt"}, f"{fmt} proof descriptor")
        receipt = row["receipt"]
        fields(receipt, PROOF_RECEIPT_FIELDS, f"{fmt} proof receipt")
        require(receipt["kind"] == "independent-lifecycle-verifier"
                and all(same(receipt[k], context[k]) for k in ("runId", "runAttempt"))
                and all(type(receipt[k]) is int and receipt[k] > 0 for k in ("artifactId", "jobId"))
                and receipt["jobId"] != verified_packages[fmt]["producerJobId"]
                and receipt["artifactId"] not in proof_ids | package_ids,
                f"{fmt} invalid independent proof receipt")
        proof_ids.add(receipt["artifactId"])
        expected_sha = row["sha256"]
        try:
            raw, actual_receipt = resolve_proof(fmt, {"sha256": expected_sha, "receipt": receipt.copy()})
        except (LookupError, OSError, TypeError, ValueError) as exc:
            raise Blocked(f"{fmt} proof unavailable") from exc
        require(same(receipt, actual_receipt), f"{fmt} proof provenance mismatch")
        proof = pinned_record(raw, fixture_pin(expected_sha), f"{fmt} proof")
        if scheduler_digests is not None:
            require(scheduler_digests[fmt] == expected_sha, f"{fmt} scheduler evidence mismatch")
        fields(proof, {"schemaVersion", "kind", "format", "admissionSha256", "context", "source",
                       "package", "checks", "predecessorSha256", "packagedNoticeSha256",
                       "tarInput", "timing"}, "lifecycle proof")
        require(same(proof["schemaVersion"], 1) and proof["kind"] == "package-lifecycle"
                and proof["format"] == fmt and proof["admissionSha256"] == admitted.sha256
                and same(proof["source"], dict(admitted.prerequisites.source))
                and same(proof["context"], context)
                and same(proof["package"], verified_packages[fmt])
                and proof["packagedNoticeSha256"] == admitted.prerequisites.notices[fmt]
                and proof["predecessorSha256"] == admitted.prerequisites.predecessors[fmt],
                f"{fmt} lifecycle proof scope mismatch")
        verify_checks(proof["checks"], admitted.prerequisites.checks[fmt])
        expected_tar = tar_input if fmt in ("linux_arch", "linux_flatpak") else None
        require(same(proof["tarInput"], expected_tar), f"{fmt} invalid fan-out receipt")
        timing[fmt] = verify_timing(proof["timing"], context, verified_packages[fmt]["producerJobId"])
        proof_digests[fmt] = expected_sha
    for fmt in ("linux_arch", "linux_flatpak"):
        require(timing[fmt][0] >= timing["linux_tar"][1], f"{fmt} ready before verified tar finish")
    check_current_approval(admitted, read_current_approval)
    return LifecycleReadback(MappingProxyType(proof_digests))
