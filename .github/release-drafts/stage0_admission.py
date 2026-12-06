"""Offline Stage-0 policy only: no CLI, provider adapter, or activation output."""

from dataclasses import dataclass
import hashlib
import json
import re
from types import MappingProxyType
from typing import Mapping


FORMATS = (
    "windows_msi", "macos_dmg", "linux_deb", "linux_rpm", "linux_appimage",
    "linux_tar", "linux_arch", "linux_flatpak",
)
ROLE_KINDS = {
    "client": "client-product-acceptance",
    "platform": "platform-release-eligibility",
    "agent": "agent-product-admission",
    "notices": "notices-rights-disposition",
    **{f"{role}/{fmt}": role for fmt in FORMATS
       for role in ("tools", "predecessor", "plan")},
}
CHECKS = ("install", "launch", "upgrade", "retention", "rollback")
TARGETS = {"linux_x64", "windows_x64", "macos_arm64"}
SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
WORKFLOW_FIELDS = {
    "repositoryId", "workflowPath", "workflowRef", "workflowSha", "controllerSha256",
}
CONTEXT_FIELDS = WORKFLOW_FIELDS | {"actorId", "runId", "runAttempt"}
RECEIPT_FIELDS = {"issuer", "repositoryId", "workflowSha", "runId", "runAttempt", "artifactId"}


class Blocked(ValueError):
    """Offline policy refused the record."""


def require(condition, message):
    if not condition:
        raise Blocked(message)


def digest_bytes(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def valid_digest(value):
    return type(value) is str and SHA256.fullmatch(value) is not None


def same(left, right):
    """Compare JSON values without Python's bool/int equality."""
    if type(left) is not type(right):
        return False
    if type(left) is dict:
        return left.keys() == right.keys() and all(same(left[key], right[key]) for key in left)
    if type(left) is list:
        return len(left) == len(right) and all(same(a, b) for a, b in zip(left, right))
    return left == right


def fields(value, expected, label):
    require(type(value) is dict and value.keys() == expected, f"invalid {label} fields")


def positive_id(value):
    return type(value) is int and value > 0


def commit_sha(value):
    return type(value) is str and COMMIT.fullmatch(value) is not None


def unique(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs), "duplicate field")
    return result


def pinned_record(raw, pin, label):
    """The caller, not offered JSON, supplies a trusted offline fixture pin."""
    fields(pin, {"origin", "sha256"}, f"{label} pin")
    require(pin["origin"] == "offline-independent" and valid_digest(pin["sha256"]),
            f"invalid independent {label} pin")
    require(type(raw) is bytes and 0 < len(raw) <= 262144, f"invalid {label} bytes")
    require(digest_bytes(raw) == pin["sha256"], f"{label} digest mismatch")
    try:
        result = json.loads(raw.decode("utf-8"), object_pairs_hook=unique,
                            parse_constant=invalid_constant)
    except (ValueError, RecursionError) as exc:
        raise Blocked(f"invalid {label} JSON") from exc
    require(type(result) is dict, f"invalid {label} record")
    return result


def invalid_constant(_value):
    raise Blocked("invalid JSON number")


def fixture_pin(digest):
    """Wrap a digest already anchored by an independently pinned record."""
    return {"origin": "offline-independent", "sha256": digest}


@dataclass(frozen=True)
class Prerequisites:
    sha256: str
    source: Mapping
    workflow: Mapping
    client_payloads: Mapping
    predecessors: Mapping
    predecessor_identities: Mapping
    checks: Mapping
    notices: Mapping
    status: str = "OFFLINE_ONLY"


@dataclass(frozen=True)
class Admission:
    prerequisites: Prerequisites
    sha256: str
    context: Mapping
    approval_id: str
    status: str = "OFFLINE_ONLY"


def verify_identity(source, workflow):
    fields(source, {"ref", "revision", "tree", "lockSha256"}, "source")
    require(type(source["ref"]) is str and source["ref"].startswith(("refs/heads/", "refs/tags/"))
            and commit_sha(source["revision"]) and commit_sha(source["tree"])
            and valid_digest(source["lockSha256"]), "invalid source identity")
    fields(workflow, WORKFLOW_FIELDS, "workflow")
    require(positive_id(workflow["repositoryId"])
            and type(workflow["workflowPath"]) is str
            and re.fullmatch(r"\.github/workflows/[a-zA-Z0-9_.-]+\.ya?ml", workflow["workflowPath"])
            and type(workflow["workflowRef"]) is str and workflow["workflowRef"].startswith("refs/heads/")
            and commit_sha(workflow["workflowSha"]) and valid_digest(workflow["controllerSha256"]),
            "invalid workflow identity")


def verify_role(proof, role, source, client_payloads):
    family = role.split("/", 1)[0]
    extra = {
        "client": {"targetOutcomes"},
        "platform": {"scope", "fullWorkspaceSuite"},
        "agent": {"agentSourceSha256", "targets"},
        "notices": {"rightsDisposition", "noticeInputsSha256", "packagedNoticeSha256"},
        "tools": {"recipeSha256", "toolsSha256", "environmentSha256"},
        "predecessor": {"packageSha256", "version", "packageIdentity"},
        "plan": {"checks"},
    }
    fields(proof, {"schemaVersion", "kind", "status"} | extra[family]
           | ({"source"} if family != "predecessor" else set()), f"{role} proof")
    require(same(proof["schemaVersion"], 1) and proof["kind"] == ROLE_KINDS[role]
            and proof["status"] == "PASS", f"{role} disposition rejected")
    if family != "predecessor":
        require(same(proof["source"], source), f"{role} source mismatch")
    if family == "client":
        fields(proof["targetOutcomes"], TARGETS, "product acceptance targets")
        for target, outcome in proof["targetOutcomes"].items():
            fields(outcome, {"status", "testedPayloadSha256"}, f"{target} acceptance")
            require(outcome["status"] == "PASS"
                    and outcome["testedPayloadSha256"] == client_payloads[target],
                    f"{target} product acceptance does not match the selected payload")
    elif family == "platform":
        require(proof["scope"] == "release-eligibility" and proof["fullWorkspaceSuite"] == "excluded",
                "the selected Platform scope was substituted")
    elif family == "agent":
        targets = proof["targets"]
        require(valid_digest(proof["agentSourceSha256"]) and type(targets) is dict
                and bool(targets) and targets.keys() <= TARGETS, "invalid Agent targets")
        for target in targets.values():
            fields(target, {"dependenciesSha256", "payloadSha256", "productAcceptance",
                            "distributionAuthority"}, "Agent target")
            require(all(valid_digest(target[k]) for k in ("dependenciesSha256", "payloadSha256"))
                    and target["productAcceptance"] == "PASS"
                    and target["distributionAuthority"] == "APPROVED", "Agent not admitted")
    elif family == "notices":
        fields(proof["packagedNoticeSha256"], set(FORMATS), "packaged notices")
        require(proof["rightsDisposition"] == "APPROVED" and valid_digest(proof["noticeInputsSha256"])
                and all(valid_digest(digest) for digest in proof["packagedNoticeSha256"].values()),
                "notices or rights not admitted")
    elif family == "tools":
        require(all(valid_digest(proof[k]) for k in extra[family]), "producer inputs not pinned")
    elif family == "predecessor":
        require(proof["version"] == "0.1.3" and valid_digest(proof["packageSha256"])
                and type(proof["packageIdentity"]) is str and bool(proof["packageIdentity"].strip()),
                "predecessor identity not pinned")


def verify_prerequisites(record_bytes, trusted_prerequisite_pin, resolve_evidence, approval_policy):
    record = pinned_record(record_bytes, trusted_prerequisite_pin, "prerequisites")
    fields(record, {"schemaVersion", "kind", "purpose", "version", "source", "workflow",
                   "contractSha256", "clientPayloads", "evidence"}, "prerequisites")
    require(same(record["schemaVersion"], 1) and record["kind"] == "intcad-client-stage0-prerequisites"
            and record["purpose"] == "private-first-attempt-baseline" and record["version"] == "0.1.4",
            "unsupported prerequisite record")
    fields(approval_policy, {"source", "workflow", "contractSha256", "clientPayloads"},
           "offline approval policy")
    for key in approval_policy:
        require(same(record[key], approval_policy[key]), f"prerequisites {key} mismatch")
    verify_identity(record["source"], record["workflow"])
    require(valid_digest(record["contractSha256"]), "invalid format contract pin")
    client_payloads = record["clientPayloads"]
    fields(client_payloads, TARGETS, "selected Client payload targets")
    require(all(valid_digest(pin) for pin in client_payloads.values()), "invalid selected Client payload pin")
    fields(record["evidence"], ROLE_KINDS.keys(), "evidence roles")
    predecessors, predecessor_identities, checks, notices = {}, {}, {}, {}
    for role in ROLE_KINDS:
        descriptor = record["evidence"][role]
        fields(descriptor, {"sha256", "receipt"}, f"{role} descriptor")
        expected_receipt = descriptor["receipt"]
        fields(expected_receipt, RECEIPT_FIELDS, f"{role} receipt")
        expected_digest = descriptor["sha256"]
        require(commit_sha(expected_receipt["workflowSha"])
                and type(expected_receipt["issuer"]) is str and bool(expected_receipt["issuer"].strip())
                and all(positive_id(expected_receipt[k])
                        for k in ("repositoryId", "runId", "runAttempt", "artifactId")),
                f"{role} invalid provenance identity")
        try:
            raw, receipt = resolve_evidence(role, {"sha256": expected_digest, "receipt": expected_receipt.copy()})
        except (LookupError, OSError, TypeError, ValueError) as exc:
            raise Blocked(f"{role} evidence unavailable") from exc
        require(same(receipt, expected_receipt), f"{role} evidence provenance mismatch")
        proof = pinned_record(raw, fixture_pin(expected_digest), role)
        verify_role(proof, role, record["source"], client_payloads)
        if role.startswith("predecessor/"):
            fmt = role.split("/")[1]
            predecessors[fmt] = proof["packageSha256"]
            predecessor_identities[fmt] = proof["packageIdentity"]
        if role == "notices":
            notices = proof["packagedNoticeSha256"]
        if role.startswith("plan/"):
            steps = proof.get("checks")
            fields(steps, set(CHECKS), f"{role} steps")
            vetted = {}
            for name, step in steps.items():
                if step == "PASS":
                    vetted[name] = step
                else:
                    fields(step, {"outcome", "reason"}, f"{role} {name} exception")
                    require(step["outcome"] == "NOT_APPLICABLE" and type(step["reason"]) is str
                            and bool(step["reason"].strip()), f"{role} unjustified exception")
                    vetted[name] = MappingProxyType(step.copy())
            require(any(step == "PASS" for step in vetted.values()), f"{role} all checks waived")
            checks[role.split("/")[1]] = MappingProxyType(vetted)
    return Prerequisites(
        digest_bytes(record_bytes), MappingProxyType(record["source"]),
        MappingProxyType(record["workflow"]), MappingProxyType(client_payloads), MappingProxyType(predecessors),
        MappingProxyType(predecessor_identities), MappingProxyType(checks), MappingProxyType(notices),
    )


def check_current_approval(admitted, read_current_approval):
    try:
        decision = read_current_approval(admitted.approval_id, admitted.context["runId"])
    except (LookupError, OSError, TypeError, ValueError) as exc:
        raise Blocked("independent decision unavailable") from exc
    require(same(decision, {
        "status": "CURRENT", "approvalId": admitted.approval_id,
        "runId": admitted.context["runId"], "admissionSha256": admitted.sha256,
        "prerequisitesSha256": admitted.prerequisites.sha256,
    }), "current independent decision missing or changed")


def bind_first_attempt(prerequisites, admission_bytes, trusted_admission_pin, provider_context,
                       read_current_approval):
    record = pinned_record(admission_bytes, trusted_admission_pin, "run admission")
    fields(record, {"schemaVersion", "kind", "approvalId", "prerequisitesSha256", "context"}, "run admission")
    require(same(record["schemaVersion"], 1) and record["kind"] == "intcad-client-stage0-run-admission",
            "unsupported run admission record")
    require(type(record["approvalId"]) is str and 0 < len(record["approvalId"]) <= 128,
            "invalid approval ID")
    require(record["prerequisitesSha256"] == prerequisites.sha256, "different prerequisites")
    fields(provider_context, CONTEXT_FIELDS, "independent provider context")
    require(same(record["context"], provider_context), "provider context mismatch")
    for key in ("repositoryId", "runId", "actorId"):
        require(type(provider_context[key]) is int and provider_context[key] > 0, f"invalid {key}")
    require(same(provider_context["runAttempt"], 1), "first attempt required")
    for key in WORKFLOW_FIELDS:
        require(same(provider_context[key], prerequisites.workflow[key]), "workflow identity mismatch")
    admitted = Admission(prerequisites, digest_bytes(admission_bytes),
                         MappingProxyType(provider_context.copy()), record["approvalId"])
    check_current_approval(admitted, read_current_approval)
    return admitted
