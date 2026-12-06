"""One-shot, read-only rehearsal of the existing private cache seed."""

import argparse
import ast
import json
import os
from pathlib import Path
import re
import stat

from desktop_build_isolation import read_regular, regular_file
from desktop_build_policy import PolicyError
import desktop_build_run as build
from desktop_cache_capture_result import TracedDesktop, verify_trace_outcomes
from desktop_cache_copy_runner import QUALIFIED_SUFFIX, WORKFLOW_REF, _store_with_policy, write_private_receipt
from desktop_cache_live_trace import LINE_LIMIT, TRACE_LIMIT
from desktop_cache_outcome_diagnostics import lane_outcome_summary
from desktop_cache_pending_diagnostics import pending_trace_summary
from desktop_cache_proof_sessions import private_session_policy
from desktop_cache_qualification import SealedBuildSeed
from desktop_cache_rehearsal_processes import RehearsalProcesses
from desktop_cache_rehearsal_reasons import strict_trace_reason
from desktop_cache_release_launch import (
    COLLECTOR_COMPLETION, launch_traced_release, pinned_release_inputs, verify_collector_completion,
    verify_release_sandbox,
)
from desktop_cache_seed_guard import protect_seed
from desktop_cache_seed_volume import seed_volume
from desktop_cache_transfer import MAX_OBJECT, import_seed, require, sha256
from desktop_cache_workflow_proof import prepare_desktop_context

PREVIOUS_RUN = 47512873154
PREVIOUS_SHA = "4829ab76c1d87e42ed7053f345d0343d3edfe022"
PRODUCER_ARCHIVE = "f6a5ca9a51091b2ce9158f1b0898205d47cbff11d001f19020dd722af7157508"
SEED_SHA256 = "5fa1052530c4c3b3b221cdfe488a0233abee3310583342298e8e7f1ebb336a22"
SEED_BYTES = 5036853
BINDING = sha256(f"{PREVIOUS_SHA}\n{PRODUCER_ARCHIVE}\n".encode())
PREFIX = f"client-private/d2/sccache/int1501/{BINDING}/run-{PREVIOUS_RUN}-1/"
DECIMAL = r"[1-9][0-9]{0,19}"
WRAPPER_CALL = re.compile(rb'^\d+\s+execve\("/inputs/wrapper", (\[.*\]), 0x.*(?:= 0|<unfinished \.\.\.>)$')
WRAPPER_RESUME = re.compile(rb"^(\d+)\s+<\.\.\. execve resumed>(.*)$")
LIMIT_SIGNAL = re.compile(rb"^\d+\s+(?:--- SIGXFSZ |[+][+][+] killed by SIGXFSZ )")
RELEASE_EXIT = re.compile(r"(?:traced desktop release|sealed release seed mount check): isolated command exited (-?[0-9]{1,3})")


def authorize_rehearsal(env):
    sha, actor, run = (env.get(name, "") for name in
                       ("CACHE_COPY_DIAG_SHA", "CACHE_COPY_DIAG_ACTOR_ID", "GITHUB_RUN_ID"))
    require(re.fullmatch(r"[0-9a-f]{40}", sha) and re.fullmatch(DECIMAL, actor) and re.fullmatch(DECIMAL, run),
            "invalid rehearsal pins")
    require(env.get("CACHE_COPY_DIAG_ENABLED") == "true"
            and all(env.get(key) != "true" for key in ("CACHE_COPY_ENABLED", "CACHE_COPY_QUALIFY_ENABLED")),
            "rehearsal is disabled or other cache modes are armed")
    expected = {
        "GITHUB_REPOSITORY": "intgral-ai/intcad-client", "GITHUB_REPOSITORY_ID": "1472230509",
        "GITHUB_REF": "refs/heads/main", "GITHUB_REF_PROTECTED": "true", "GITHUB_EVENT_NAME": "workflow_dispatch",
        "GITHUB_WORKFLOW_REF": WORKFLOW_REF, "GITHUB_RUN_ATTEMPT": "1",
        "GITHUB_SHA": sha, "GITHUB_WORKFLOW_SHA": sha, "GITHUB_ACTOR_ID": actor,
    }
    require(all(env.get(key) == value for key, value in expected.items()), "unapproved rehearsal run")
    return int(run)


def trace_summary(trace, lanes):
    processes = RehearsalProcesses(lanes)
    summary = {"trace_bytes": 0, "file_limit_signal": False, "trace_limit_reached": False,
               "trace_incomplete": False, "collector": "missing",
               "lane_requests": [{"exact": 0, "different": 0} for _ in lanes], **processes.summary()}
    try:
        info = trace.lstat()
    except FileNotFoundError:
        summary["trace_incomplete"] = True
        return summary
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "invalid rehearsal trace file")
    summary["trace_bytes"] = min(info.st_size, TRACE_LIMIT)
    summary["trace_limit_reached"] = info.st_size >= TRACE_LIMIT
    completion = trace.with_name(COLLECTOR_COMPLETION)
    if completion.exists() or completion.is_symlink():
        summary["collector"] = "invalid"
        try:
            if info.st_size < TRACE_LIMIT and stat.S_IMODE(info.st_mode) == 0o600:
                verify_collector_completion(trace, info.st_size)
                summary["collector"] = "complete"
        except (OSError, ValueError):
            pass
    if info.st_size == 0 or info.st_size >= TRACE_LIMIT:
        summary["trace_incomplete"] = True
        return summary
    pending = {}
    with regular_file(trace.parent, trace.name, TRACE_LIMIT) as stream:
        for line in iter(lambda: stream.readline(LINE_LIMIT + 1), b""):
            if len(line) > LINE_LIMIT or not line.endswith(b"\n"):
                summary["trace_incomplete"] = True
                if summary["collector"] == "complete":
                    summary["collector"] = "invalid"
                processes = None
                break
            if LIMIT_SIGNAL.match(line):
                summary["file_limit_signal"] = True
            if processes is not None:
                try:
                    processes.observe(line)
                except ValueError:
                    processes = None
                    summary["trace_incomplete"] = True
            text = line.rstrip(b"\n")
            if resumed := WRAPPER_RESUME.fullmatch(text):
                args = pending.pop(resumed[1], None)
                if args is None or not re.search(rb"\)\s*=\s*0$", resumed[2]):
                    continue
            else:
                match = WRAPPER_CALL.fullmatch(text)
                if not match:
                    continue
                args = match[1]
                if text.endswith(b"<unfinished ...>"):
                    pid = text.split(None, 1)[0]
                    if len(pending) >= 64 or pid in pending:
                        summary["trace_incomplete"] = True
                        break
                    pending[pid] = args
                    continue
            try:
                argv = tuple(ast.literal_eval(args.decode("utf-8"))[1:])
            except (ValueError, SyntaxError, UnicodeError, TypeError):
                continue
            if not all(isinstance(flag, str) for flag in argv):
                continue
            crates = {value for flag, value in zip(argv, argv[1:]) if flag == "--crate-name"}
            crates.update(flag.partition("=")[2] for flag in argv if flag.startswith("--crate-name="))
            for lane, observed in zip(lanes, summary["lane_requests"]):
                if lane.crate in crates:
                    label = "exact" if argv == lane.rustc_argv else "different"
                    observed[label] += 1
    if pending:
        summary["trace_incomplete"] = True
    if processes is not None:
        summary.update(processes.summary())
    return summary


def _stage_progress(path):
    """Publish only a fixed stage name, never a path, argv, or exception."""
    def mark(value):
        if path is not None:
            try:
                data = json.dumps({"schema": 1, "stage": value}, sort_keys=True).encode()
                temp = path.with_name(path.name + ".tmp")
                with os.fdopen(os.open(temp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "wb") as stream:
                    stream.write(data)
                os.replace(temp, path)
            except OSError:
                pass
        summary = os.environ.get("GITHUB_STEP_SUMMARY")
        if summary:
            try:
                with open(summary, "a", encoding="utf-8") as stream:
                    stream.write(f"Cache rehearsal stage: {value}\n")
            except OSError:
                pass
    return mark


def rehearse(context, reader, stage_report=None):
    """Read and independently seal the old seed; never accept a writer factory."""
    result = {"schema": 1, "status": "failed", "stage": "setup", "isolated_exit": None,
              "strict_trace_verified": False}
    mark = _stage_progress(stage_report)
    mark("setup")
    trace = context.scratch / "rehearsal-control" / "desktop.trace"
    lanes = ()
    try:
        pins = pinned_release_inputs(context.sccache)
        lanes = (pins.hit, pins.novel)
        verify_release_sandbox(context.sandbox, context.scratch)
        build.policy.verify_checkout(context.candidate)
        trace.parent.mkdir(mode=0o700)
        ledger = json.dumps({"schema": 1, "client_run": PREVIOUS_RUN, "private_prefix": PREFIX,
                             "objects": [{"suffix": QUALIFIED_SUFFIX, "bytes": SEED_BYTES,
                                          "sha256": SEED_SHA256}]}, sort_keys=True).encode()
        result["stage"] = "seed-volume"; mark("seed-volume")
        with seed_volume(context.scratch) as parent:
            result["stage"] = "seed-read"; mark("seed-read")
            cache = import_seed(reader(), ledger, sha256(ledger), PREVIOUS_RUN, PREFIX, parent)
            result["stage"] = "seed-seal"; mark("seed-seal")
            mounts = protect_seed(cache, {pins.hit.key: SEED_SHA256})
            captured = None
            novel_cache = context.scratch / "cache-new"

            def release(sandbox, argv, offline):
                nonlocal captured
                result["stage"] = "release"; mark("release")
                launch_traced_release(sandbox, argv, offline, seed=SealedBuildSeed(cache, tuple(mounts.items())),
                                      inputs=pins, trace=trace, novel_cache=novel_cache)
                captured = TracedDesktop(trace, argv, pins.hit, pins.novel, novel_cache)
                result["stage"] = "native-checks"; mark("native-checks")

            result["stage"] = "cargo-preparation"; mark("cargo-preparation")
            build.build_and_test(context.sandbox, context.candidate, context.toolchain,
                                 context.scratch, None, release_runner=release)
            result["stage"] = "seed-readback"; mark("seed-readback")
            key = pins.hit.key
            content = read_regular(cache, f"{key[0]}/{key[1]}/{key}", limit=MAX_OBJECT)
            require(len(content) == SEED_BYTES and sha256(content) == SEED_SHA256, "sealed seed changed")
            result["stage"] = "strict-trace"; mark("strict-trace")
            try:
                verify_trace_outcomes(captured)
            except Exception as error:
                # Record the verifier refusal before seed-volume cleanup can raise.
                result["strict_trace_reason"] = strict_trace_reason(error)
                raise
            result["stage"] = "seed-volume-cleanup"; mark("seed-volume-cleanup")
        result["strict_trace_verified"] = True
        result["stage"] = "offline-build-completed"; mark("offline-build-completed")
        result["status"] = "diagnostic-only"
    except Exception as error:
        if isinstance(error, PolicyError) and (match := RELEASE_EXIT.fullmatch(str(error))):
            result["isolated_exit"] = int(match[1])
    if result.get("strict_trace_reason") == "unfinished-syscall":
        try:
            result["strict_trace_pending"] = pending_trace_summary(trace, lanes)
        except Exception:
            result["strict_trace_pending"] = None
    elif result.get("strict_trace_reason") == "daemon-outcome-mismatch":
        try:
            result["strict_trace_lanes"] = lane_outcome_summary(trace, lanes)
        except Exception:
            result["strict_trace_lanes"] = None
    try:
        result.update(trace_summary(trace, lanes))
    except Exception:
        result["trace_incomplete"] = True
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check-admission", action="store_true")
    parser.add_argument("--report", type=Path)
    parser.add_argument("--stage-report", type=Path)
    args = parser.parse_args()
    mark = _stage_progress(args.stage_report)
    stage = "admission"
    mark(stage)
    try:
        run = authorize_rehearsal(os.environ)
        if args.check_admission:
            return
        stage = "trusted-preparation"
        mark(stage)
        context = prepare_desktop_context(Path(os.environ["GITHUB_WORKSPACE"]) / "candidate", {
            "run_id": run, "run_attempt": 1, "workflow_ref": WORKFLOW_REF, "workflow_sha": os.environ["GITHUB_SHA"],
        })
        policy = private_session_policy(PREFIX, (QUALIFIED_SUFFIX,), (), PREVIOUS_RUN)
        result = rehearse(context, lambda: _store_with_policy(os.environ, run, "seed-read", policy),
                          stage_report=args.stage_report)
    except Exception:
        result = {"schema": 1, "status": "failed", "stage": stage}
    if args.report is not None:
        write_private_receipt(args.report, result)
    else:
        print("INTCAD_CACHE_REHEARSAL " + json.dumps(result, sort_keys=True), flush=True)
    if result["status"] == "failed":
        raise SystemExit(1)


if __name__ == "__main__":
    main()
