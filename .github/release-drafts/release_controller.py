"""Emit a draft controller record from independently approved SHA-256 pins.

The future protected controller obtains RELEASE_BINDING_SHA256 from admitted
binding bytes, RELEASE_EXPECTED_SHA256 from independently established release
expectations, and RELEASE_DOWNLOADS_SHA256 from the independent by-ID fetch
boundary. It supplies all three before running this tool. The emitter reads
the actual GitHub job context; it does not read or hash the offered stage.

Transport the exact emitted bytes and their SHA-256 via trusted control
channels outside producer outputs and downloaded artifacts. The verifier
requires that independent root pin and its own current context. Neither the
record nor this tool authenticates the emitter or establishes eligibility.
"""

import argparse
import json
import os
import re

from release_upload_receipts import ReceiptError, number_from_env
from verify_release_bytes import Blocked, SHA256, pinned_json, require


KIND = "intcad-client-release-controller"
COMMIT = re.compile(r"[0-9a-f]{40}")
PIN_NAMES = {
    "bindingSha256": "RELEASE_BINDING_SHA256",
    "expectedSha256": "RELEASE_EXPECTED_SHA256",
    "downloadsSha256": "RELEASE_DOWNLOADS_SHA256",
}


def job_context(env, prefix):
    workflow = env.get(f"{prefix}_WORKFLOW_SHA", "")
    require(COMMIT.fullmatch(workflow), f"invalid {prefix}_WORKFLOW_SHA")
    return {
        "repositoryId": number_from_env(env, f"{prefix}_REPOSITORY_ID"),
        "runId": number_from_env(env, f"{prefix}_RUN_ID"),
        "runAttempt": number_from_env(env, f"{prefix}_RUN_ATTEMPT"),
        "workflowSha": workflow,
    }


def from_approved_pins(env):
    record = {"schemaVersion": 1, "kind": KIND, **job_context(env, "GITHUB")}
    for field, variable in PIN_NAMES.items():
        value = env.get(variable, "")
        require(SHA256.fullmatch(value), f"invalid {variable}")
        record[field] = value
    return record


def load_controller(path, digest, context):
    record = pinned_json(path, digest, "controller")
    require(type(record) is dict and record.keys() == {"schemaVersion", "kind", *context, *PIN_NAMES}
            and type(record["schemaVersion"]) is int and record["schemaVersion"] == 1
            and record["kind"] == KIND, "invalid controller record fields")
    require(all(type(record[key]) is type(value) and record[key] == value for key, value in context.items()),
            "controller context mismatch")
    for key in PIN_NAMES:
        require(type(record[key]) is str and SHA256.fullmatch(record[key]), f"invalid controller pin: {key}")
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.parse_args()
    try:
        record = from_approved_pins(os.environ)
    except (Blocked, ReceiptError) as exc:
        parser.exit(1, f"Controller record refused: {exc}\n")
    print(json.dumps(record, separators=(",", ":"), sort_keys=True))


if __name__ == "__main__":
    main()
