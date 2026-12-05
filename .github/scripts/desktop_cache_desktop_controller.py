"""Dormant trusted coordinator for offline desktop cache qualification."""

from dataclasses import dataclass
import json
from pathlib import Path

from desktop_build_isolation import Sandbox
import desktop_build_run as build
from desktop_cache_capture_result import TracedDesktop, bind_traced_desktop
from desktop_cache_qualification import qualify_and_export
from desktop_cache_release_launch import ReleaseInputs, launch_traced_release, verify_release_sandbox
from desktop_cache_transfer import require


@dataclass(frozen=True)
class DesktopBuildContext:
    candidate: Path
    toolchain: Path
    sandbox: Sandbox
    scratch: Path
    run_facts: dict
    runner_facts: dict
    toolchain_facts: dict
    apt_packages: dict
    platform_facts: dict
    inputs: ReleaseInputs


def qualify_traced_desktop(*, make_reader, make_writer, ledger, ledger_sha256, run, prefix, cache_parent, context):
    """Use only controller-generated trace from the invocation whose outputs were checked."""
    require(cache_parent == context.scratch and context.run_facts.get("run_id") == run
            and context.run_facts.get("run_attempt") == 1, "wrong qualification context or run")
    verify_release_sandbox(context.sandbox, context.scratch)
    control = context.scratch / "qualification-control"
    control.mkdir(mode=0o700)
    trace = control / "desktop.trace"
    novel_cache = context.scratch / "cache-new"
    build.policy.verify_checkout(context.candidate)

    def offline(seed):
        captured = None

        def release(sandbox, argv, options):
            nonlocal captured
            require(captured is None, "release captured more than once")
            launch_traced_release(sandbox, argv, options, seed=seed, inputs=context.inputs,
                                  trace=trace, novel_cache=novel_cache)
            captured = TracedDesktop(trace, argv, context.inputs.hit, context.inputs.novel, novel_cache)

        tested = build.build_and_test(context.sandbox, context.candidate, context.toolchain,
                                      context.scratch, None, release_runner=release)
        require(captured is not None, "desktop build did not use the traced release")
        build.policy.verify_checkout(context.candidate)
        inventory = build.build_inventory(
            run=context.run_facts, runner=context.runner_facts, toolchain=context.toolchain_facts,
            native_dependencies=context.apt_packages, qualification=context.platform_facts, build_result=tested,
        )
        # The release-only artifact descriptor doesn't describe this path:
        # ELF and CLI evidence is retained, but no binaries are promoted.
        inventory.pop("artifact")
        raw = json.dumps(inventory, sort_keys=True, separators=(",", ":")).encode()
        return bind_traced_desktop(captured, raw, ledger, ledger_sha256, run, prefix)

    return qualify_and_export(make_reader, make_writer, ledger, ledger_sha256, run, prefix, cache_parent, offline)
