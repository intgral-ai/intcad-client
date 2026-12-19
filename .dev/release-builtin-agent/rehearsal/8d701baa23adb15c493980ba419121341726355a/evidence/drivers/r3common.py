"""Shared rehearsal values for R3 (Windows rehearsal of the static CRT and the MSI upgrade/terms fixes).

R3 needs its own rehearsal release: the source is develop 8d701baa (with #232
and #240), and read_candidate requires the exported tree to equal the
binding's sourceTree, so R1's binding (9d647860) cannot be reused. The
control-plane modules are imported unchanged from CONTROL (origin/main
288df223, with #239). Nothing here is a validator.
"""
import hashlib
import json
import os
import sys
from pathlib import Path

CONTROL = Path(os.environ.get("R3_CONTROL", "/home/hyjing/Code/intgral/.worktrees/client-204-rehearsal-w2"))
R1 = Path.home() / ".cache/opencode-r1"
R2 = Path.home() / ".cache/opencode-r2"
R3 = Path(os.environ.get("R3_ROOT", str(Path.home() / ".cache/opencode-r3")))
sys.path.insert(0, str(CONTROL / ".github/release-drafts"))
sys.path.insert(0, str(CONTROL / ".github/scripts"))

CONTROL_SHA = "288df2232939936a395aede9cedec58273bc52c8"
SOURCE_REF = "refs/heads/develop"
SOURCE_COMMIT = "8d701baa23adb15c493980ba419121341726355a"
SOURCE_TREE = "bb48efda56025ac7560b2e46a6e67f33f60ec0ed"
SOURCE_DATE_EPOCH = 1797316305  # committer time of SOURCE_COMMIT (2026-12-15T06:31:45Z)
LOCK_SHA256 = "sha256:070424355744486e9e0b0de34f245f0f97a1e024534ba64d404c6abddbf6e18e"
# REHEARSAL values: no protected run exists. The 99... prefix marks them as
# never issued by GitHub; 9900000000 2x is R3's range (R1/R2 used 0x).
REHEARSAL_RUN_ID = 990000000021
REHEARSAL_LINUX_ARTIFACT_ID = 990000000022
REHEARSAL_APPROVAL_ARTIFACT_ID = 990000000025
SOURCE = R3 / "source"  # export_candidate output
LOCK = CONTROL / ".github/release-drafts/package_tools.lock.json"


def sha(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def state_path():
    return R3 / "state"


def release_inputs(native_payloads=None, native_facts=None):
    """R3's rehearsal ReleaseInputs."""
    import package_inputs
    state = json.loads((state_path() / "release.json").read_text())
    raw_binding = (state_path() / "binding.json").read_bytes()
    binding = json.loads(raw_binding)
    facts = json.loads((state_path() / "facts.json").read_text())
    return package_inputs.ReleaseInputs(
        run_id=binding["runId"], run_attempt=1, workflow_sha=binding["workflowSha"],
        created_at=state["createdAt"], binding=binding,
        binding_sha256=sha(raw_binding), admission=state["admission"],
        linux_payload=R1 / "payload/linux-payload.zip",
        linux_facts=facts, native_payloads=native_payloads or {},
        native_facts=native_facts or {},
    )
