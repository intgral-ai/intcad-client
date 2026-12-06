"""Bridge an already admitted GitHub cache arm to the scoped runner."""

from collections.abc import Mapping
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

from client_cache_pilot_admission import MAIN_REF, admit_run
from client_cache_pilot_execute import PilotExecutionError, execute
from client_cache_pilot_session import mint_session


class RemotePilotError(ValueError):
    """Public remote-arm refusal. Do not expose environment or provider data."""


def run_pilot(env: Mapping[str, str]) -> dict[str, str | int]:
    """Re-establish exact admission before ever asking for a cloud session.

    The reviewed workflow must check out the approved source and install the
    pinned wrapper. The remote switch is set only after cloud-owner validation;
    this bridge does not independently establish AWS permissions or lifecycle.
    """
    if env.get("CLIENT_CACHE_PILOT_REMOTE_ENABLED") != "true":
        raise RemotePilotError("Client remote cache pilot is disabled.")
    try:
        approval = {key: value for key, value in env.items() if key.startswith("CLIENT_CACHE_PILOT_")}
        binding = admit_run(env, env.get("REQUEST_ARM", ""), approval,
                            requested_label=env.get("REQUEST_LABEL"))
        expected = {
            "ADMITTED_ARM": binding.mode,
            "ADMITTED_SHA": binding.sha,
            "ADMITTED_RUN_ID": binding.run_id,
            "ADMITTED_RUN_NUMBER": binding.run_number,
        }
        if any(env.get(key) != value for key, value in expected.items()):
            raise RemotePilotError("Client cache pilot admission output does not match the run.")
        workspace = Path(env["GITHUB_WORKSPACE"])
        runner_temp = Path(env["RUNNER_TEMP"])
        sccache = runner_temp / "client-cache-tools/sccache"
        if not (workspace.is_absolute() and workspace.is_dir() and runner_temp.is_absolute()
                and sccache.resolve(strict=True) == sccache and sccache.is_file()
                and os.access(sccache, os.X_OK)):
            raise RemotePilotError("Client cache pilot runner prerequisites are unavailable.")
        with TemporaryDirectory(prefix="icp-", dir=runner_temp) as directory:
            session = mint_session(
                binding, env, expected_run_id=env["ADMITTED_RUN_ID"], expected_sha=env["ADMITTED_SHA"],
                expected_ref=MAIN_REF, expected_actor_id=approval["CLIENT_CACHE_PILOT_ACTOR_ID"],
            )
            return execute(
                workspace=workspace, sccache=sccache, runtime=Path(directory), base=env,
                mode=binding.mode, session=session, allow_fallback=True,
            )
    except RemotePilotError:
        raise
    except (PilotExecutionError, OSError, ValueError, KeyError):
        raise RemotePilotError("Client remote cache pilot did not produce a verified measurement.") from None


def main() -> int:
    try:
        receipt = run_pilot(os.environ)
    except RemotePilotError as error:
        print(str(error), file=sys.stderr)
        return 1
    except Exception:
        print("Client remote cache pilot failed.", file=sys.stderr)
        return 1
    print("INTCAD_CLIENT_CACHE_PILOT " + json.dumps(receipt, separators=(",", ":"), sort_keys=True))
    return 0 if receipt["status"] == "qualified" else 1


if __name__ == "__main__":
    raise SystemExit(main())
