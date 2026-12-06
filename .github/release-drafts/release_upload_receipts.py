"""Emit one synthetic-ready upload receipt; no network or artifact access.

Future protected producer wiring: after a successful current-job upload with
step ID `upload`, set RELEASE_ARTIFACT_ID and RELEASE_ARTIFACT_DIGEST from
`steps.upload.outputs.artifact-id` and `steps.upload.outputs.artifact-digest`.
Set RELEASE_ARCHIVE_NAME to the exact local transport basename including
`.zip`. The protected upload must name its artifact
`intcad-r<GITHUB_RUN_ID>-a<GITHUB_RUN_ATTEMPT>-<RELEASE_ARCHIVE_NAME>`.
Use a package-only payload and a new immutable artifact, never best-effort
upload or overwrite. The verifier checks that name in the by-ID REST
observation, so re-emitting old action outputs cannot make them current.

Run this script in that same job, using GitHub's default environment for its
repository, run ID, and actual attempt. Under a fail-fast shell, forward the
one-line stdout as a step output, then a job output via `needs`. Do not call
this emitter in a later verifier or restamp a reused result. Read the output
only from the admitted protected job and pin the collected receipts outside
the transport. The script does not authenticate the environment or uploads.
"""

import argparse
import json
import os
import re


KIND = "intcad-client-release-upload-receipt"
ARCHIVE_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,199}\.zip")
POSITIVE_DECIMAL = re.compile(r"[1-9][0-9]{0,18}")
SHA256_HEX = re.compile(r"[0-9a-f]{64}")
RECEIPT_FIELDS = {
    "schemaVersion", "kind", "archiveName", "artifactId", "repositoryId",
    "runId", "runAttempt", "sha256",
}


class ReceiptError(ValueError):
    """A required receipt field or cross-check is invalid."""


def require(condition, message):
    if not condition:
        raise ReceiptError(message)


def number_from_env(env, name):
    value = env.get(name, "")
    require(POSITIVE_DECIMAL.fullmatch(value), f"invalid {name}")
    return int(value)


def receipt_from_env(env):
    name = env.get("RELEASE_ARCHIVE_NAME", "")
    digest = env.get("RELEASE_ARTIFACT_DIGEST", "").removeprefix("sha256:")
    require(ARCHIVE_NAME.fullmatch(name), "invalid RELEASE_ARCHIVE_NAME")
    require(SHA256_HEX.fullmatch(digest), "invalid RELEASE_ARTIFACT_DIGEST")
    return {
        "schemaVersion": 1, "kind": KIND, "archiveName": name,
        "artifactId": number_from_env(env, "RELEASE_ARTIFACT_ID"),
        "repositoryId": number_from_env(env, "GITHUB_REPOSITORY_ID"),
        "runId": number_from_env(env, "GITHUB_RUN_ID"),
        "runAttempt": number_from_env(env, "GITHUB_RUN_ATTEMPT"),
        "sha256": "sha256:" + digest,
    }


def same_id(value, expected):
    return type(value) is int and value == expected


def check_receipts(receipts, downloads, archives, *, repository_id, run_id, attempt):
    """Check independently pinned producer outputs and by-ID fetch observations."""
    require(all(type(value) is int and value > 0 for value in (repository_id, run_id, attempt)),
            "invalid verifier repository/run/attempt")
    require(type(receipts) is list and len(receipts) == len(archives), "upload receipt set mismatch")
    require(type(downloads) is dict and downloads.keys() == archives.keys(), "download observation set mismatch")
    bound = {}
    ids = set()
    for row in receipts:
        require(type(row) is dict and row.keys() == RECEIPT_FIELDS
                and same_id(row["schemaVersion"], 1) and row["kind"] == KIND, "invalid upload receipt schema")
        name = row["archiveName"]
        require(type(name) is str and ARCHIVE_NAME.fullmatch(name)
                and name in archives and name not in bound, "upload receipt set mismatch")
        require(same_id(row["repositoryId"], repository_id), "upload receipt repository mismatch")
        require(same_id(row["runId"], run_id) and same_id(row["runAttempt"], attempt),
                "upload receipt run/attempt mismatch")
        require(row["sha256"] == archives[name], "upload receipt digest mismatch")
        artifact_id = row["artifactId"]
        require(type(artifact_id) is int and artifact_id > 0, "invalid upload artifact ID")
        require(artifact_id not in ids, "duplicate upload artifact ID")
        ids.add(artifact_id)
        bound[name] = artifact_id

    for name, artifact_id in bound.items():
        observation = downloads[name]
        require(type(observation) is dict and observation.keys() == {"requestedArtifactId", "metadata"}
                and type(observation["metadata"]) is dict, "invalid download observation")
        record = observation["metadata"]
        require(same_id(observation["requestedArtifactId"], artifact_id) and same_id(record.get("id"), artifact_id),
                "download artifact ID mismatch")
        require(record.get("name") == f"intcad-r{run_id}-a{attempt}-{name}",
                "download artifact name mismatch")
        require(record.get("digest") == archives[name], "download digest mismatch")
        require(record.get("expired") is False, "download artifact is expired or expiry status is missing")
        workflow = record.get("workflow_run")
        require(type(workflow) is dict and same_id(workflow.get("id"), run_id)
                and same_id(workflow.get("repository_id"), repository_id)
                and same_id(workflow.get("head_repository_id"), repository_id),
                "download run/repository mismatch")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.parse_args()
    try:
        receipt = receipt_from_env(os.environ)
    except ReceiptError as exc:
        parser.exit(1, f"Upload receipt refused: {exc}\n")
    print(json.dumps(receipt, separators=(",", ":"), sort_keys=True))


if __name__ == "__main__":
    main()
