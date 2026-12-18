"""Admission and evidence policy for the one pinned private desktop build.

``release_env()`` derives the release build variables from this policy, the
admitted commit's Git object and the reviewed production account file. Both
build paths (``desktop_build_run`` and ``desktop_build_native``) merge exactly
these values into their allowlisted environments, on every protected build;
they are control data, never read from the candidate or the runner.
"""
from __future__ import annotations

import hashlib
import http.client
import ipaddress
import json
import os
import re
import stat
import subprocess
import sys
import tempfile
from pathlib import Path, PurePosixPath

_SCRIPTS = Path(__file__).resolve().parent
if str(_SCRIPTS) not in sys.path:
    sys.path.insert(0, str(_SCRIPTS))
import control_git

REPOSITORY = "intgral-ai/intcad-client"
REPOSITORY_ID = 1472230509
ACTOR_ID = 61653609
MAIN_REF = "refs/heads/main"
WORKFLOW_REF = f"{REPOSITORY}/.github/workflows/desktop-build.yml@{MAIN_REF}"
ADMITTED_EVENTS = ("workflow_dispatch", "workflow_call")
CALLER_WORKFLOW_REF = f"{REPOSITORY}/.github/workflows/desktop-release.yml@{MAIN_REF}"
REHEARSAL_CALLER_WORKFLOW_REF = f"{REPOSITORY}/.github/workflows/desktop-rehearsal.yml@{MAIN_REF}"
ALLOWED_WORKFLOW_REFS = (WORKFLOW_REF, CALLER_WORKFLOW_REF, REHEARSAL_CALLER_WORKFLOW_REF)
REHEARSAL_LANES = ("linux", "msi", "dmg")
SOURCE_REF = "refs/heads/int1501/desktop-test-0.1.4"
SOURCE_COMMIT = "acfca17121591acb2c7096188ce6679698c72783"
SOURCE_TREE = "25a3fefd1be320602141a02a2ab0597013385756"
LOCK_SHA256 = "a9e9ef08ee106f0095ed8923d48e1f21b386dd779ee715f3dd2e39462c8b5dcd"
# The Rust toolchain both build controllers install. It is part of the
# compiler cache key (desktop_build_cache.snapshot_key).
RUST_TOOLCHAIN = "1.99.1"
PLATFORM = "intgral-ai/intcad-platform"
ENGINE_REV = "e8c576e144d40e69d2875eac7c4b4da5d28adede"
ENGINE_SOURCE = f"git+https://github.com/{PLATFORM}?rev={ENGINE_REV}#{ENGINE_REV}"
QUALIFICATION_RUN = 48622176063
QUALIFICATION_ATTEMPT = 1
QUALIFICATION_ARTIFACT = 16444314125
QUALIFICATION_SHA256 = "cd54ed9b651976f84a18bb4d5d7176607f8fd38672e5ea8a36db80ea6750c769"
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
# The reviewed public production account values (owner, 2026-12-15), as the
# legacy INTCAD_PRODUCTION_ACCOUNT_CONFIG held them. A change needs a
# reviewed merge and is bound to the workflow SHA.
ACCOUNT_CONFIG_PATH = Path(__file__).resolve().parents[1] / "release-drafts" / "production_account_config.json"
ACCOUNT_KEYS = (
    "INTCAD_WORKOS_PUBLIC_CLIENT_ID", "INTCAD_AUTHKIT_VERIFICATION_ORIGIN", "INTCAD_PRODUCT_HTTPS_ORIGIN",
)
MAX_ACCOUNT_CONFIG_BYTES = 4096
MAX_COMMIT_OBJECT_BYTES = 1024 * 1024
GIT_TIMEOUT = 30
MAX_CARGO_CONFIG_BYTES = 256 * 1024
# The files Cargo reads in each `.cargo` directory it searches.
CARGO_CONFIG_NAMES = ("config.toml", "config")
# develop's build_stamps accepts SOURCE_DATE_EPOCH up to 9999-12-31T23:59:59Z.
LAST_FOUR_DIGIT_YEAR = 253_402_300_799
# Exactly the variables develop's build scripts read for a release
# (design W, section 4): crates/ui-egui/build.rs, src/build_info.rs and the
# account values of apps/solidcraft and apps/solidcraft-cli.
RELEASE_ENV_KEYS = (
    "SOLIDCRAFT_RELEASE", "SOLIDCRAFT_VERSION", "SOLIDCRAFT_GIT_REVISION_OVERRIDE",
    "SOLIDCRAFT_WITH_MASTRA", "SOURCE_DATE_EPOCH", *ACCOUNT_KEYS,
)
_CLIENT_ID = re.compile(r"client_[A-Za-z0-9]+")
_ORIGIN = re.compile(r"https://(\[[0-9a-fA-F:.]+\]|[a-zA-Z0-9.-]+)(?::([0-9]{1,5}))?")
_HOST_LABEL = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?")
_EPOCH = re.compile(r"[1-9][0-9]{0,11}")
_COMMITTER = re.compile(rb"committer [^\n]*> ([0-9]{1,12}) [+-][0-9]{4}")
# A key named `env` or `include` (bare, "quoted" or 'quoted') at the start of
# a line, after optional spaces or tabs, or after `[`, `.`, `,` or `{`, and
# followed by `]`, `.` or `=`: so [env], [[env]], [env.X], env.X =, env = {..}
# and include = .. anywhere in the text. `include` could pull an [env] table
# in from another file. It over-matches (nested keys, keys in comments after
# code, string contents) and so fails closed. It covers only that textual
# form: escapes are refused separately (_TOML_ESCAPE), a leading byte order
# mark is removed before the scan and any other one is refused, and the
# build-info record check of the shipped program is the backstop.
_CARGO_FORBIDDEN_KEY = re.compile(
    r"""(?:^|[\[.,{])[ \t]*(?:env|"env"|'env'|include|"include"|'include')[ \t]*[\].=]""", re.M)
# TOML escapes could spell either key inside a quoted key.
_TOML_ESCAPE = re.compile(r"\\[uUx]")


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
        require(caller_ref in ALLOWED_WORKFLOW_REFS, "wrong GITHUB_WORKFLOW_REF")
    require(type(event) is dict, "event must be an object")
    caller_ref = env.get("GITHUB_WORKFLOW_REF")
    inputs = event.get("inputs")
    purpose = "direct"
    lane = None
    if caller_ref == REHEARSAL_CALLER_WORKFLOW_REF:
        purpose = "rehearsal"
        require(type(inputs) is dict and set(inputs) == {"lane"},
                "rehearsal inputs must be exactly one lane")
        lane = inputs["lane"]
        require(type(lane) is str and lane in REHEARSAL_LANES,
                "invalid rehearsal lane input")
    elif caller_ref == CALLER_WORKFLOW_REF:
        purpose = "release"
        if inputs not in (None, {}):
            require(type(inputs) is dict and set(inputs) == {"reuse_run_id"},
                    "inputs are not allowed")
            reuse_run_id = inputs["reuse_run_id"]
            require(type(reuse_run_id) is str
                    and (reuse_run_id == "" or re.fullmatch(
                        r"[1-9][0-9]{0,19}", reuse_run_id) is not None),
                    "invalid reuse_run_id input")
            if reuse_run_id != "":
                require(int(reuse_run_id) != int(run_id),
                        "reuse_run_id names the current run")
    else:
        if inputs not in (None, {}):
            require(type(inputs) is dict and set(inputs) == {"reuse_run_id"}
                    and inputs["reuse_run_id"] == "",
                    "inputs are not allowed")
    require_fields(event.get("repository"), {
        "id": REPOSITORY_ID, "full_name": REPOSITORY, "private": True, "default_branch": "main",
    }, "event repository")
    require_fields(event.get("sender"), {"id": ACTOR_ID}, "event sender")
    return {
        "repository_id": REPOSITORY_ID, "actor_id": ACTOR_ID,
        "run_id": int(run_id), "run_attempt": 1,
        "workflow_ref": WORKFLOW_REF, "workflow_sha": sha,
        "purpose": purpose, "lane": lane,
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


def _unique_object(pairs):
    value = dict(pairs)
    if len(value) != len(pairs):
        raise ValueError("duplicate key")
    return value


def _reject_constant(_):
    raise ValueError("non-JSON constant")


def _https_origin(value):
    """An https origin and nothing else: no path, query, fragment or userinfo."""
    match = _ORIGIN.fullmatch(value)
    if match is None:
        return False
    host, port = match.groups()
    if port is not None and not 1 <= int(port) <= 65535:
        return False
    if host.startswith("["):
        try:
            ipaddress.IPv6Address(host[1:-1])
        except ValueError:
            return False
        return True
    host = host.removesuffix(".")
    return len(host) <= 253 and all(_HOST_LABEL.fullmatch(label) for label in host.split("."))


def validate_account_config(values):
    """The legacy rules (intcad v0.1.3 scripts/ci/staging_account_config.py, validate_config).

    All three values are required: a client ID of the WorkOS shape and two
    https origins. Any missing, malformed or extra key fails closed.
    """
    require(type(values) is dict, "production account config must be an object")
    invalid = [key for key in ACCOUNT_KEYS if not (type(values.get(key)) is str and (
        _CLIENT_ID.fullmatch(values[key]) if key == ACCOUNT_KEYS[0] else _https_origin(values[key])))]
    require(not invalid, "missing or invalid production account values: " + ", ".join(invalid))
    require(set(values) == set(ACCOUNT_KEYS), "unexpected production account keys")
    return {key: values[key] for key in ACCOUNT_KEYS}


def parse_account_config(raw):
    require(type(raw) is bytes and 0 < len(raw) <= MAX_ACCOUNT_CONFIG_BYTES,
            "invalid production account config size")
    try:
        values = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_object,
                            parse_constant=_reject_constant)
    except (UnicodeDecodeError, ValueError, RecursionError):
        raise PolicyError("invalid production account config JSON") from None
    return validate_account_config(values)


def _control_blob_required():
    return os.name == "nt" or sys.platform == "darwin"


def account_config(path=None, *, control=None, workflow_sha=None):
    """Return the validated production account values and the file's ``sha256:`` digest.

    On Windows/macOS (or when the verification context is given explicitly),
    the default control file must equal the trusted workflow commit's exact Git
    blob; a CRLF conversion, tampered file or missing context is refused.
    """
    if path is None:
        path = ACCOUNT_CONFIG_PATH
        verify = (control is not None or workflow_sha is not None
                  or _control_blob_required())
        if verify:
            if workflow_sha is None:
                workflow_sha = os.environ.get("GITHUB_WORKFLOW_SHA")
            if control is None:
                control = path.parents[2]
            require(control is not None and workflow_sha is not None,
                    "incomplete production account config verification context")
            require(path.parts[-3:] == (
                ".github", "release-drafts", "production_account_config.json"),
                "invalid production account config control path")
            try:
                raw = control_git.verified_control_file(
                    path, control=Path(control), workflow_sha=workflow_sha,
                    relative=".github/release-drafts/production_account_config.json",
                    limit=MAX_ACCOUNT_CONFIG_BYTES)
            except control_git.ControlFileError as error:
                raise PolicyError(str(error)) from None
            return parse_account_config(raw), "sha256:" + hashlib.sha256(raw).hexdigest()
    else:
        path = Path(path)
    try:
        info = os.lstat(path)
        require(stat.S_ISREG(info.st_mode), "production account config is not a regular file")
        flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
        descriptor = os.open(path, flags)
        with os.fdopen(descriptor, "rb") as file:
            raw = file.read(MAX_ACCOUNT_CONFIG_BYTES + 1)
    except OSError:
        raise PolicyError("cannot read the production account config") from None
    return parse_account_config(raw), "sha256:" + hashlib.sha256(raw).hexdigest()


def commit_time(raw, commit):
    """The committer time of the commit object ``raw``, whose Git ID must be ``commit``."""
    require(type(raw) is bytes and 0 < len(raw) <= MAX_COMMIT_OBJECT_BYTES, "invalid commit object")
    require(type(commit) is str and re.fullmatch(r"[0-9a-f]{40}", commit) is not None,
            "invalid commit ID")
    require(hashlib.sha1(b"commit %d\0" % len(raw) + raw).hexdigest() == commit,
            "the commit object is not the admitted commit")
    header, separator, _ = raw.partition(b"\n\n")
    require(separator == b"\n\n", "the commit object has no header end")
    lines = [line for line in header.split(b"\n") if line.startswith(b"committer ")]
    require(len(lines) == 1, "the commit object must have exactly one committer")
    match = _COMMITTER.fullmatch(lines[0])
    require(match is not None, "malformed committer in the commit object")
    seconds = int(match[1])
    require(0 < seconds <= LAST_FOUR_DIGIT_YEAR, "committer time out of range")
    return seconds


def _git_environment(home):
    """The hardened Git environment of ``package_inputs``: no runner configuration."""
    return dict(os.environ) | {
        "GIT_NO_REPLACE_OBJECTS": "1",
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": os.devnull,
        "GIT_ATTR_NOSYSTEM": "1",
        "HOME": str(home),
        "XDG_CONFIG_HOME": str(home),
    }


def read_commit(candidate, commit):
    """The raw commit object from the candidate checkout's object store.

    Git runs with no system, global or XDG configuration, no replacement
    objects, an empty home and a 30-second timeout. ``commit_time`` checks the
    returned bytes against the commit ID in any case.
    """
    with tempfile.TemporaryDirectory(prefix="intcad-git-home-") as home:
        try:
            result = subprocess.run(
                ["git", "--no-replace-objects", "-C", str(candidate), "-c", "core.fsmonitor=false",
                 "cat-file", "commit", commit],
                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL,
                env=_git_environment(home), timeout=GIT_TIMEOUT,
            )
        except (OSError, subprocess.SubprocessError):
            raise PolicyError("cannot read the admitted commit object") from None
    require(result.returncode == 0, "cannot read the admitted commit object")
    return result.stdout


def source_date_epoch(candidate, commit=None):
    """``SOURCE_DATE_EPOCH``: the committer time of the admitted commit, from its Git object."""
    commit = SOURCE_COMMIT if commit is None else commit
    return commit_time(read_commit(candidate, commit), commit)


def validate_release_env(env, *, commit=None, version=None):
    """Require exactly the release values of ``commit``; return its ``SOURCE_DATE_EPOCH``."""
    commit = SOURCE_COMMIT if commit is None else commit
    version = PRODUCT_VERSION if version is None else version
    require(type(env) is dict and sorted(env) == sorted(RELEASE_ENV_KEYS)
            and all(type(value) is str for value in env.values()),
            "the release environment must hold exactly the release variables")
    require(env["SOLIDCRAFT_RELEASE"] == "1" and env["SOLIDCRAFT_WITH_MASTRA"] == "0",
            "the release environment is not a release build")
    require(env["SOLIDCRAFT_VERSION"] == version, "the release environment names another version")
    require(env["SOLIDCRAFT_GIT_REVISION_OVERRIDE"] == commit,
            "the release environment names another commit")
    epoch = env["SOURCE_DATE_EPOCH"]
    require(_EPOCH.fullmatch(epoch) is not None and int(epoch) <= LAST_FOUR_DIGIT_YEAR,
            "the release environment has an invalid SOURCE_DATE_EPOCH")
    account, _ = account_config()
    require({key: env[key] for key in ACCOUNT_KEYS} == account,
            "the release environment names other account values")
    return int(epoch)


def release_env(candidate):
    """The release build variables, computed once per build job from control data only.

    ``SOURCE_DATE_EPOCH`` is the committer time of ``SOURCE_COMMIT``, read from
    its Git object in the candidate checkout and checked against the commit ID,
    so no candidate file or runner variable can choose it.
    """
    commit = SOURCE_COMMIT
    epoch = commit_time(read_commit(candidate, commit), commit)
    account, _ = account_config()
    env = {
        "SOLIDCRAFT_RELEASE": "1",
        "SOLIDCRAFT_VERSION": PRODUCT_VERSION,
        "SOLIDCRAFT_GIT_REVISION_OVERRIDE": commit,
        # The legacy Mastra workflow runtime stays out of every package.
        "SOLIDCRAFT_WITH_MASTRA": "0",
        "SOURCE_DATE_EPOCH": str(epoch),
        **account,
    }
    validate_release_env(env, commit=commit)
    return env


def merge_disjoint(base, extra, label):
    """``base`` plus ``extra``; neither may override the other."""
    require(type(base) is dict and type(extra) is dict, "invalid build environment")
    # Windows variable names ignore case.
    overlap = {key.upper() for key in base} & {key.upper() for key in extra}
    require(not overlap, f"{label} may not override the build environment: " + ", ".join(sorted(overlap)))
    return base | extra


def merge_release_env(base, release):
    """``base`` plus the release values; neither may override the other."""
    merged = merge_disjoint(base, release, "release values")
    validate_release_env(release)
    return merged


def _cargo_config_text(path):
    label = f"Cargo config {path}"
    try:
        info = os.lstat(path)
    except FileNotFoundError:
        return None
    except OSError:
        raise PolicyError(f"{label} is unreadable") from None
    require(stat.S_ISREG(info.st_mode), f"{label} is not a regular file")
    require(info.st_size <= MAX_CARGO_CONFIG_BYTES, f"{label} exceeds its size bound")
    try:
        descriptor = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0))
        with os.fdopen(descriptor, "rb") as file:
            raw = file.read(MAX_CARGO_CONFIG_BYTES + 1)
    except OSError:
        raise PolicyError(f"{label} is unreadable") from None
    require(len(raw) <= MAX_CARGO_CONFIG_BYTES, f"{label} exceeds its size bound")
    try:
        # Cargo accepts a leading byte order mark; drop it so a key on the
        # first line is scanned at the start of the line.
        text = raw.decode("utf-8-sig")
    except UnicodeDecodeError:
        raise PolicyError(f"{label} is not UTF-8") from None
    require("\ufeff" not in text, f"{label} has a byte order mark after its start")
    return text


def require_no_cargo_env(root, build_dir):
    """Refuse a candidate whose Cargo configuration could set the build's environment.

    Cargo reads ``.cargo/config.toml`` and ``.cargo/config`` in the directory
    it runs in and in every parent. Of those, ``build_dir`` up to the checkout
    ``root`` are candidate data; an ``[env]`` table there could set or force
    the release variables. Python 3.10 has no TOML reader, so the scan is
    textual and fails closed (see ``_CARGO_FORBIDDEN_KEY``). This is defence in
    depth: the build-info record check of the shipped program is the backstop.
    """
    root = Path(root)
    relative = PurePosixPath(build_dir)
    require(not relative.is_absolute() and ".." not in relative.parts, "invalid Cargo build directory")
    for directory in (root.joinpath(*part.parts) for part in (relative, *relative.parents)):
        cargo = directory / ".cargo"
        try:
            info = os.lstat(cargo)
        except FileNotFoundError:
            continue
        except OSError:
            raise PolicyError(f"Cargo config directory {cargo} is unreadable") from None
        require(stat.S_ISDIR(info.st_mode), f"Cargo config directory {cargo} is not a directory")
        for name in CARGO_CONFIG_NAMES:
            text = _cargo_config_text(cargo / name)
            if text is None:
                continue
            code = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
            require(_TOML_ESCAPE.search(code) is None,
                    f"Cargo config {cargo / name} uses a TOML escape; it may not name an [env] table")
            require(_CARGO_FORBIDDEN_KEY.search(code) is None,
                    f"Cargo config {cargo / name} sets an [env] table or an include; "
                    "the release environment is control data")


def _environment_sha256(env):
    canonical = json.dumps(env, sort_keys=True, separators=(",", ":")).encode()
    return "sha256:" + hashlib.sha256(canonical).hexdigest()


def release_evidence(env, *, commit=None):
    """The build evidence of the release values and of the account file they came from."""
    validate_release_env(env, commit=commit)
    return {"environment": dict(env), "environmentSha256": _environment_sha256(env),
            "accountConfigSha256": account_config()[1]}


def validate_release_evidence(evidence, *, commit):
    """Require recorded release evidence to be ``release_evidence`` of ``commit``'s values."""
    require(type(evidence) is dict
            and set(evidence) == {"environment", "environmentSha256", "accountConfigSha256"},
            "invalid release evidence")
    epoch = validate_release_env(evidence["environment"], commit=commit)
    require(evidence["environmentSha256"] == _environment_sha256(evidence["environment"]),
            "the release evidence digest differs from its values")
    require(evidence["accountConfigSha256"] == account_config()[1],
            "the release evidence names another account file")
    return epoch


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
    require(type(QUALIFICATION_ATTEMPT) is int and QUALIFICATION_ATTEMPT > 0,
            "qualification attempt pin must be a positive integer")
    require(hashlib.sha256(record).hexdigest() == QUALIFICATION_SHA256, "qualification digest differs")
    try:
        document = json.loads(
            record.decode("utf-8"), object_pairs_hook=_unique_object,
            parse_constant=_reject_constant,
        )
    except (UnicodeDecodeError, ValueError, RecursionError):
        raise PolicyError("invalid qualification record JSON") from None
    require(type(document) is dict, "invalid qualification record JSON")
    attempt = document.get("runAttempt")
    require(type(attempt) is int and attempt == QUALIFICATION_ATTEMPT,
            "qualification record attempt differs from the pinned attempt")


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
