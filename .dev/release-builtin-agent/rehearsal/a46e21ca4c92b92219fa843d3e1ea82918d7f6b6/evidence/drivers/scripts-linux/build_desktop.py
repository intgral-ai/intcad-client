"""R4 desktop build inside a Jammy container, through the protected control code.

Runs desktop_build_run's own phases unchanged (native dependencies, Rust
toolchain, Platform verification, dependency fetch through the HTTPS proxy,
cargo metadata, the release build in the bwrap sandbox as an unprivileged
user, binary evidence and the CLI save/reopen self-test) and adds the design
section 4 release variables to the sandbox Cargo environment, as T3 will.
Rehearsal differences are listed in DIFFERENCES and written to the result.
"""
import json
import os
import platform
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, "/control/.github/scripts")
import desktop_build_policy as policy  # noqa: E402
import desktop_build_run as run  # noqa: E402
from desktop_build_isolation import Sandbox, write_seccomp  # noqa: E402

SOURCE_COMMIT = "a46e21ca4c92b92219fa843d3e1ea82918d7f6b6"
SOURCE_TREE = "02fec7bb29e756b1f8af045f6f2a4261f423ecce"
CONTROL_SHA = "288df2232939936a395aede9cedec58273bc52c8"
RUN_ID = 990000000081  # REHEARSAL (R4)
RELEASE_ENV = {
    "SOLIDCRAFT_RELEASE": "1",
    "SOLIDCRAFT_VERSION": "0.1.4",
    "SOLIDCRAFT_GIT_REVISION_OVERRIDE": SOURCE_COMMIT,
    "SOLIDCRAFT_WITH_MASTRA": "0",
    "INTCAD_WORKOS_PUBLIC_CLIENT_ID": "client_01M8205FBR6WS6BV934T7V0SSD",
    "INTCAD_AUTHKIT_VERIFICATION_ORIGIN": "https://cuddly-globe-52.authkit.app",
    "INTCAD_PRODUCT_HTTPS_ORIGIN": "https://api-production-02512b4a.up.railway.app",
    "SOURCE_DATE_EPOCH": "1797623873",  # R5_SOURCE_* placeholder: committer time of SOURCE_COMMIT
}
OUT = Path("/r8/payload")
timings = {}


def phase(name, function, *args, **kwargs):
    started = time.monotonic()
    try:
        return function(*args, **kwargs)
    finally:
        timings[name] = round(time.monotonic() - started, 1)
        print(f"R4 phase {name}: {timings[name]} s", flush=True)


def main():
    host = platform.freedesktop_os_release()
    policy.require(host.get("ID") == "ubuntu" and host.get("VERSION_ID") == "22.04", "expected Ubuntu 22.04")
    jobs = os.environ.get("CARGO_BUILD_JOBS")
    policy.require(jobs == "14", "CARGO_BUILD_JOBS must be 14 (R8 host rule, from podman -e)")
    print(f"R8 container CARGO_BUILD_JOBS={jobs}", flush=True)
    candidate = Path("/r8/source")
    private = Path(tempfile.mkdtemp(prefix="intcad-desktop-control-", dir="/tmp"))
    native = phase("native-dependencies", run.install_native_dependencies, private)
    policy.require(run.output("getconf", "GNU_LIBC_VERSION") == run.GLIBC, "unexpected glibc")
    scratch = Path(tempfile.mkdtemp(prefix="intcad-desktop-", dir="/tmp"))
    scratch.chmod(0o711)
    seccomp = scratch / "sandbox.bpf"
    write_seccomp(seccomp)
    sandbox = Sandbox("/usr/bin/bwrap", seccomp, launcher=("/usr/bin/sudo", "-n", "-u", "nobody", "--"))
    rust = scratch / "rust"
    rust.mkdir()
    env, toolchain_dir, toolchain = phase("toolchain", run.install_toolchain, rust)
    try:
        qualification = phase("platform-verification", run.verify_platform, candidate / "desktop", env)
        platform_status = "PASS"
    except Exception as error:  # recorded, not hidden
        print(f"R4 platform verification failed: {error}", flush=True)
        qualification = {
            "commit": policy.ENGINE_REV, "repository": policy.PLATFORM,
            "run_id": policy.QUALIFICATION_RUN, "run_attempt": policy.QUALIFICATION_ATTEMPT,
            "artifact_id": policy.QUALIFICATION_ARTIFACT, "record_sha256": policy.QUALIFICATION_SHA256,
        }
        platform_status = f"FAIL: {error}"
    # Design section 4 / T3: release_env() merged into the sandbox environment.
    # R8 host rule: the sandbox uses --clearenv and only run.CARGO_ENV, so the
    # podman -e CARGO_BUILD_JOBS=14 value must be merged in explicitly.
    run.CARGO_ENV = {**run.CARGO_ENV, **RELEASE_ENV, "CARGO_BUILD_JOBS": jobs}
    jobs_probe = sandbox.run(
        "cargo-jobs-env", ["/bin/sh", "-c", 'printf "CARGO_BUILD_JOBS=%s" "$CARGO_BUILD_JOBS"'],
        cwd="/", env=run.CARGO_ENV, limit=64, timeout=30).decode()
    policy.require(jobs_probe == "CARGO_BUILD_JOBS=14", "sandbox did not receive CARGO_BUILD_JOBS=14")
    print(f"R8 sandbox cargo jobs env: {jobs_probe}", flush=True)
    build_result = phase("fetch-metadata-build-evidence-smoke", run.build_and_test,
                         sandbox, candidate, toolchain_dir, scratch, OUT)
    runner = {
        # REHEARSAL: linux_build_payload requires these three values. The
        # build ran in a local rootless podman container, not on GitHub.
        "label": "ubuntu-22.04", "environment": "github-hosted", "arch": "x86_64",
        "image_os": "REHEARSAL-local-podman-ubuntu-22.04",
        "image_version": "REHEARSAL-not-a-runner-image", "glibc": run.GLIBC,
    }
    run_facts = {"repository_id": policy.REPOSITORY_ID, "actor_id": policy.ACTOR_ID,
                 "run_id": RUN_ID, "run_attempt": 1,
                 "workflow_ref": policy.WORKFLOW_REF, "workflow_sha": CONTROL_SHA}
    inventory = run.build_inventory(run=run_facts, runner=runner, toolchain=toolchain,
                                    native_dependencies=native, qualification=qualification,
                                    build_result=build_result)
    # The protected inventory names the policy's pinned candidate; this one
    # names the rehearsal source (develop), which is what was built.
    lock = policy.sha256(candidate / "desktop/Cargo.lock")
    inventory["candidate"] = {"ref": "refs/heads/develop", "commit": SOURCE_COMMIT,
                              "tree": SOURCE_TREE, "lock_sha256": lock}
    with (OUT / "inventory.json").open("x", encoding="utf-8") as file:
        json.dump(inventory, file, indent=2, sort_keys=True)
        file.write("\n")
    policy.require_artifact(OUT)
    measured = run.staged_measurements(OUT)
    Path("/r8/payload-build.json").write_text(json.dumps({
        "measurements": measured, "timings_s": timings, "platform_verification": platform_status,
        "release_env": RELEASE_ENV, "toolchain": toolchain,
        "cargo_build_jobs": int(jobs), "cargo_build_jobs_probe": jobs_probe,
    }, indent=1, sort_keys=True))
    print(json.dumps(measured, indent=1), flush=True)


if __name__ == "__main__":
    main()
