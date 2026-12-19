"""Shared rehearsal values for R4 (local Linux and Windows rehearsal packages).

R4 repeats R1's Linux recipe for Client develop 95ec4065 and R3's Windows
recipe for the same source, against the control plane at origin/main 288df223.
The source differs from R1's and R3's, and read_candidate requires the exported
tree to equal the binding's tree, so R4 has its own binding, used by both
lanes. The control-plane modules are imported unchanged from CONTROL. Nothing
here is a validator.
"""
import hashlib
import json
import os
import sys
from pathlib import Path

CONTROL = Path(os.environ.get("R4_CONTROL", "/home/hyjing/Code/intgral/.worktrees/client-204-r4-control"))
R4 = Path(os.environ.get("R4_ROOT", str(Path.home() / ".cache/opencode-r4")))
sys.path.insert(0, str(CONTROL / ".github/release-drafts"))
sys.path.insert(0, str(CONTROL / ".github/scripts"))

CONTROL_SHA = "288df2232939936a395aede9cedec58273bc52c8"
SOURCE_REF = "refs/heads/develop"
SOURCE_COMMIT = "95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82"
SOURCE_TREE = "5552a618f15e40dce85e92f875084864f65e2365"
SOURCE_DATE_EPOCH = 1797347099  # committer time of SOURCE_COMMIT (2026-12-15T15:04:59Z)
LOCK_SHA256 = "sha256:070424355744486e9e0b0de34f245f0f97a1e024534ba64d404c6abddbf6e18e"
# REHEARSAL values: no protected run exists. The 99... prefix marks them as
# never issued by GitHub; 9900000000 4x is R4's range (R1/R2 used 0x, R3 2x).
REHEARSAL_RUN_ID = 990000000041
REHEARSAL_ARTIFACT_ID = 990000000042  # the Linux payload artifact
REHEARSAL_ADMISSION_ARTIFACT_ID = 990000000043
REHEARSAL_APPROVAL_ARTIFACT_ID = 990000000045
SOURCE = R4 / "source"  # export_candidate output
LOCK = CONTROL / ".github/release-drafts/package_tools.lock.json"


def sha(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def state_path():
    return R4 / "state"


def load_state():
    return json.loads((state_path() / "release.json").read_text())


def release_inputs(native_payloads=None, native_facts=None, facts=None):
    """R4's rehearsal ReleaseInputs, shared by the Linux and Windows lanes."""
    import package_inputs
    state = load_state()
    raw_binding = (state_path() / "binding.json").read_bytes()
    binding = json.loads(raw_binding)
    if facts is None and (state_path() / "facts.json").exists():
        facts = json.loads((state_path() / "facts.json").read_text())
    return package_inputs.ReleaseInputs(
        run_id=binding["runId"], run_attempt=1, workflow_sha=binding["workflowSha"],
        created_at=state["createdAt"], binding=binding,
        binding_sha256=sha(raw_binding), admission=state["admission"],
        linux_payload=R4 / "payload/linux-payload.zip",
        linux_facts=facts or {}, native_payloads=native_payloads or {},
        native_facts=native_facts or {},
    )
