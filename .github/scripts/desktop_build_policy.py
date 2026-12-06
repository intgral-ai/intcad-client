"""Admission and evidence policy for the one pinned private desktop build."""
from __future__ import annotations

import hashlib
import http.client
import json
import os
import re
import stat
import subprocess
import sys
from pathlib import Path

REPOSITORY = "intgral-ai/intcad-client"
REPOSITORY_ID = 1472230509
ACTOR_ID = 61653609
MAIN_REF = "refs/heads/main"
WORKFLOW_REF = f"{REPOSITORY}/.github/workflows/desktop-build.yml@{MAIN_REF}"
ADMITTED_EVENTS = ("workflow_dispatch", "workflow_call")
CALLER_WORKFLOW_REF = re.compile(
    rf"{re.escape(REPOSITORY)}/\.github/workflows/[A-Za-z0-9_.-]+\.yml@{re.escape(MAIN_REF)}"
)
SOURCE_REF = "refs/heads/int1501/desktop-test-0.1.4"
SOURCE_COMMIT = "628ad5cf3336213f5859f098e184078a6e1da869"
SOURCE_TREE = "21529dbe36c5afcd2881c4002ef4075a43da554b"
LOCK_SHA256 = "ecd9cecbb54940ec4bc4e9eaa5eced3a529a7470c38c68b75304b99bb9a61bd3"
PLATFORM = "intgral-ai/intcad-platform"
ENGINE_REV = "bf8988db47105666e33d29a5fad32d4d95d857db"
ENGINE_SOURCE = f"git+https://github.com/{PLATFORM}?rev={ENGINE_REV}#{ENGINE_REV}"
QUALIFICATION_RUN = 47258570109
QUALIFICATION_ATTEMPT = 1
QUALIFICATION_ARTIFACT = 15806466215
QUALIFICATION_SHA256 = "faa84cc929e6c6055af43af3562e24d1bf76bf9674952754c3d3481932201391"
QUALIFICATION_PATH = Path(__file__).with_name("desktop_build_qualification.json").resolve()
ARTIFACT_NAME = "intcad-desktop-build-jammy-x86_64"
BINARIES = ("intcad", "intcad-cli")
MEMBERS = (*BINARIES, "inventory.json")
PRODUCT_VERSION = "0.1.4"
INTERPRETER = "/lib64/ld-linux-x86-64.so.2"
DESKTOP_TARGET = "x86_64-unknown-linux-gnu"
DESKTOP_RELEASE_ARGV = (
    "/tools/bin/cargo", "build", "--release", "--target", DESKTOP_TARGET, "--locked", "--offline",
    "-p", "solidcraft", "-p", "solidcraft-cli", "--bin", "intcad", "--bin", "intcad-cli",
)
CLI_VOLUMES = {
    "cli-native-save-reopen": (6000,),
    "cli-native-update-reopen": (6000, 24),
    "cli-native-backup-exact-reopen": (6000,),
}


class PolicyError(ValueError):
    """A failed gate must stop the build, without partial admission."""


def require(condition, message):
    if not condition:
        raise PolicyError(message)


def require_fields(actual, expected, label):
    require(type(actual) is dict, f"{label} must be an object")
    for key, value in expected.items():
        field = actual.get(key)
        require(type(field) is type(value) and field == value, f"wrong {label} {key}")


def admit_run(env, event):
    require(env.get("GITHUB_EVENT_NAME") in ADMITTED_EVENTS, "wrong GITHUB_EVENT_NAME")
    expected = {
        "GITHUB_REF": MAIN_REF,
        "GITHUB_REF_PROTECTED": "true",
        "GITHUB_REPOSITORY": REPOSITORY,
        "GITHUB_REPOSITORY_ID": str(REPOSITORY_ID),
        "GITHUB_ACTOR_ID": str(ACTOR_ID),
        "GITHUB_RUN_ATTEMPT": "1",
    }
    for key, value in expected.items():
        require(env.get(key) == value, f"wrong {key}")
    run_id = env.get("GITHUB_RUN_ID", "")
    sha = env.get("GITHUB_WORKFLOW_SHA", "")
    require(type(run_id) is str and re.fullmatch(r"[1-9][0-9]{0,19}", run_id), "invalid run ID")
    require(type(sha) is str and re.fullmatch(r"[0-9a-f]{40}", sha) and env.get("GITHUB_SHA") == sha,
            "invalid workflow SHA")
    # A called run keeps the caller's github.* identity. job.workflow_ref names
    # the reviewed file above, so a caller ref is trusted only through that pin.
    control_ref = env.get("CONTROL_WORKFLOW_REF")
    control_sha = env.get("CONTROL_WORKFLOW_SHA")
    control_context = env.get("CONTROL_JOB_CONTEXT")
    if control_context is not None:
        require(type(control_context) is str, "invalid CONTROL_JOB_CONTEXT")
        try:
            control = json.loads(control_context)
        except json.JSONDecodeError as error:
            raise PolicyError("invalid CONTROL_JOB_CONTEXT") from error
        require(type(control) is dict, "invalid CONTROL_JOB_CONTEXT")
        control_ref = control.get("workflow_ref")
        control_sha = control.get("workflow_sha")
    if control_ref is None:
        require(env.get("GITHUB_WORKFLOW_REF") == WORKFLOW_REF, "wrong GITHUB_WORKFLOW_REF")
    else:
        require(control_ref == WORKFLOW_REF, "wrong CONTROL_WORKFLOW_REF")
        require(control_sha == sha, "wrong CONTROL_WORKFLOW_SHA")
        caller_ref = env.get("GITHUB_WORKFLOW_REF")
        require(type(caller_ref) is str and CALLER_WORKFLOW_REF.fullmatch(caller_ref) is not None,
                "wrong GITHUB_WORKFLOW_REF")
    require(type(event) is dict, "event must be an object")
    require(event.get("inputs") in (None, {}), "inputs are not allowed")
    require_fields(event.get("repository"), {
        "id": REPOSITORY_ID, "full_name": REPOSITORY, "private": True, "default_branch": "main",
    }, "event repository")
    require_fields(event.get("sender"), {"id": ACTOR_ID}, "event sender")
    return {
        "repository_id": REPOSITORY_ID, "actor_id": ACTOR_ID,
        "run_id": int(run_id), "run_attempt": 1,
        "workflow_ref": WORKFLOW_REF, "workflow_sha": sha,
    }


def admit_source_ref(payload):
    require_fields(payload, {"ref": SOURCE_REF}, "source ref")
    require_fields(payload.get("object"), {"type": "commit", "sha": SOURCE_COMMIT}, "ref object")
    return SOURCE_COMMIT


def require_source(commit, tree, lock_sha256):
    require(commit == SOURCE_COMMIT, "wrong candidate commit")
    require(tree == SOURCE_TREE, "wrong candidate tree")
    require(lock_sha256 == LOCK_SHA256, "wrong candidate lock digest")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def git(directory, *args):
    return subprocess.check_output(
        ["git", "-C", directory, "-c", "core.fsmonitor=false", *args], text=True,
    ).strip()


def verify_checkout(candidate):
    require(not git(candidate, "status", "--porcelain", "--untracked-files=no"), "dirty candidate checkout")
    require_source(
        git(candidate, "rev-parse", "HEAD"), git(candidate, "rev-parse", "HEAD^{tree}"),
        sha256(candidate / "desktop/Cargo.lock"),
    )


def resolved_engine(metadata):
    require(type(metadata) is dict, "cargo metadata must be an object")
    packages = metadata.get("packages")
    resolve = metadata.get("resolve")
    require(type(packages) is list and all(type(p) is dict for p in packages), "invalid cargo packages")
    require(type(resolve) is dict, "missing cargo resolve graph")
    engines = [p for p in packages if p.get("name") == "solidcraft-engine"]
    require(len(engines) == 1, "expected exactly one Engine package")
    engine = engines[0]
    require(engine.get("source") == ENGINE_SOURCE, "wrong resolved Engine source")
    engine_id = engine.get("id")
    require(type(engine_id) is str and engine_id, "missing Engine package ID")
    nodes = resolve.get("nodes")
    require(type(nodes) is list and all(type(n) is dict for n in nodes), "invalid resolve nodes")
    require(sum(n.get("id") == engine_id for n in nodes) == 1, "Engine not uniquely resolved")
    return ENGINE_SOURCE


def require_qualification(record):
    require(hashlib.sha256(record).hexdigest() == QUALIFICATION_SHA256, "qualification digest differs")


def require_qualification_artifact(artifact):
    require_fields(artifact, {
        "id": QUALIFICATION_ARTIFACT, "name": f"qualification-record-{QUALIFICATION_SHA256}", "expired": False,
    }, "qualification artifact")
    require_fields(artifact.get("workflow_run"), {
        "id": QUALIFICATION_RUN, "repository_id": 1472230006, "head_sha": ENGINE_REV,
    }, "qualification artifact run")


def require_artifact(directory, members=MEMBERS):
    require(directory.is_dir() and not directory.is_symlink(), "invalid upload directory")
    require({p.name for p in directory.iterdir()} == set(members), "unexpected upload member names")
    for name in members:
        info = (directory / name).lstat()
        require(stat.S_ISREG(info.st_mode) and info.st_size > 0, f"invalid upload member {name}")


def measured_volumes(result, expected):
    require_fields(result, {"body_count": len(expected)}, "native measurement")
    bodies = result.get("bodies")
    require(type(bodies) is list and len(bodies) == len(expected), "wrong measured body list")
    values = []
    for body, volume in zip(bodies, expected):
        require_fields(body, {"closed": True}, "native body")
        measured = body.get("volume_mm3")
        require(type(measured) in (float, int) and abs(measured - volume) < 1e-6, "wrong body volume")
        values.append(measured)
    return values


def api_get(path, *, token=None):
    # Only the fixed GitHub API host; never follow redirects with the checkout token.
    headers = {
        "Accept": "application/vnd.github+json", "User-Agent": "intcad-desktop-build",
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    connection = http.client.HTTPSConnection("api.github.com", timeout=30)
    try:
        connection.request("GET", path, headers=headers)
        with connection.getresponse() as response:
            require(response.status == 200, f"GitHub API returned HTTP {response.status}")
            body = response.read(1024 * 1024 + 1)
            require(len(body) <= 1024 * 1024, "oversized GitHub API response")
            return json.loads(body)
    finally:
        connection.close()


def run_facts():
    return admit_run(os.environ, json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_bytes()))


def preflight():
    run = run_facts()
    control = Path(__file__).resolve().parents[2]
    require(git(control, "rev-parse", "HEAD") == run["workflow_sha"], "wrong control checkout")
    require_qualification(QUALIFICATION_PATH.read_bytes())
    token = os.environ.get("GH_TOKEN")
    require(token, "missing private ref read credential")
    short_ref = SOURCE_REF.removeprefix("refs/")
    commit = admit_source_ref(api_get(f"/repos/{REPOSITORY}/git/ref/{short_ref}", token=token))
    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
        print(f"source_commit={commit}", file=output)


if __name__ == "__main__":
    try:
        preflight()
    except (ValueError, OSError, KeyError, http.client.HTTPException, subprocess.CalledProcessError) as error:
        sys.exit(f"Desktop build admission failed: {error}")
