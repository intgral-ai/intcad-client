"""Check exact-eight scheduler status outputs for the dormant release draft.

Inputs come from GitHub's `needs` and current run context (or local fixtures).
This does not verify actual artifact bytes, proof contents, or release authority.
"""

import json
import os
import re
import sys


FORMATS = (
    "windows_msi", "macos_dmg", "linux_deb", "linux_rpm", "linux_appimage",
    "linux_tar", "linux_arch", "linux_flatpak",
)
SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
ID = re.compile(r"[1-9][0-9]*")


class Blocked(ValueError):
    """A fixed, safe diagnostic for an unqualified draft dependency."""


def require(condition, message):
    if not condition:
        raise Blocked(message)


def unique_object(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate field")
    return result


def matching_digest(value):
    return type(value) is str and SHA256.fullmatch(value) is not None


def successful_outputs(needs, job):
    data = needs[job]
    require(type(data) is dict and data.get("result") == "success", f"{job} did not finish successfully")
    outputs = data.get("outputs")
    require(type(outputs) is dict, f"{job} outputs missing")
    return outputs


def same_scope(outputs, run, attempt, job):
    require(outputs.get("run_id") == run, f"{job} run_id mismatch")
    require(outputs.get("run_attempt") == attempt, f"{job} run_attempt mismatch")


def check(raw, run, attempt):
    require(ID.fullmatch(run) and ID.fullmatch(attempt), "invalid current run identity")
    try:
        needs = json.loads(raw, object_pairs_hook=unique_object)
    except (ValueError, RecursionError):
        raise Blocked("invalid scheduler metadata") from None
    require(type(needs) is dict and set(needs) == {"admit", *FORMATS}, "incomplete or unexpected dependency set")

    admission = successful_outputs(needs, "admit")
    require(admission.get("approved") == "true", "admit: release binding is not approved")
    same_scope(admission, run, attempt, "admit")
    binding = admission.get("binding_sha256")
    require(matching_digest(binding), "admit binding SHA-256 is missing or invalid")

    for job in FORMATS:
        outputs = successful_outputs(needs, job)
        require(outputs.get("qualified") == "true", f"{job} is not qualified")
        same_scope(outputs, run, attempt, job)
        require(outputs.get("binding_sha256") == binding, f"{job} binding_sha256 mismatch")
        require(matching_digest(outputs.get("evidence_sha256")), f"{job} evidence SHA-256 is missing or invalid")
    return needs


def main():
    try:
        check(os.getenv("RELEASE_NEEDS", ""), os.getenv("RELEASE_RUN_ID", ""), os.getenv("RELEASE_RUN_ATTEMPT", ""))
    except Blocked as error:
        print(f"Draft aggregation blocked: {error}", file=sys.stderr)
        return 1
    print(f"PASS: draft status gate only ({len(FORMATS)}/8); no release authorization.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
