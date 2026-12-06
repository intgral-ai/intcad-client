"""Mint an explicit temporary session for the already-admitted Client pilot.

This is not admission or proof of effective AWS permissions. The caller must
re-establish admission against raw GitHub metadata and independent approvals
in the current job and obtain cloud-owner approval before invoking the broker.
Use the result only for the cache daemon; never log or export its values.
"""

import base64
from collections.abc import Iterator, Mapping
import json
import logging
import math
import os
import re
import resource
import select
import signal
import ssl
import sys
import time
from urllib.error import HTTPError
from urllib.parse import parse_qsl, urlencode, urlsplit, urlunsplit
from urllib.request import HTTPSHandler, ProxyHandler, Request, build_opener
from xml.etree import ElementTree

from client_cache_pilot_admission import MAIN_REF, REPOSITORY, REPOSITORY_ID, WORKFLOW_REF, PilotBinding
from client_cache_pilot_policy import session_policy
from desktop_cache_copy_runner import AWS_ENDPOINTS, ROLE, SUBJECT, SYSTEM_CA, NoRedirect, _read


_AUDIENCE = "sts.amazonaws.com"
_STS_URL = f"https://{AWS_ENDPOINTS['sts']}/"
_STS_VERSION = "2011-06-15"
_STS_NS = {"sts": f"https://sts.amazonaws.com/doc/{_STS_VERSION}/"}
# Assumes the reviewed job fits within an hour and the existing role accepts
# that duration. There is no refresh, fallback session, or retry if it fails.
_DURATION_SECONDS = 3600
_OIDC_LIMIT = 32 * 1024
_STS_LIMIT = 64 * 1024
_TIMEOUT_SECONDS = 15
_DEADLINE_SECONDS = 30
_IPC_LIMIT = 16 * 1024
_DECIMAL = r"[1-9][0-9]{0,19}"
_SHA = r"[0-9a-f]{40}"
_OIDC_HOST = r"(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)*actions\.githubusercontent\.com"
_FIELDS = (
    ("AccessKeyId", "AWS_ACCESS_KEY_ID"),
    ("SecretAccessKey", "AWS_SECRET_ACCESS_KEY"),
    ("SessionToken", "AWS_SESSION_TOKEN"),
)


class SessionError(ValueError):
    """No session was returned; no upstream response is safe to disclose."""


class _DaemonCredentials(Mapping[str, str]):
    __slots__ = ("_values",)

    def __init__(self, values: dict[str, str]):
        self._values = values

    def __getitem__(self, key: str) -> str:
        return self._values[key]

    def __iter__(self) -> Iterator[str]:
        return iter(self._values)

    def __len__(self) -> int:
        return len(self._values)

    def __repr__(self) -> str:
        return "<Client cache pilot daemon credentials: redacted>"


def _matches(value, pattern):
    return type(value) is str and re.fullmatch(pattern, value, re.ASCII) is not None


def _validate_run(binding, env, run_id, sha, ref, actor_id):
    if (
        type(binding) is not PilotBinding
        or not _matches(run_id, _DECIMAL)
        or not _matches(sha, _SHA)
        or type(ref) is not str or ref != MAIN_REF
        or not _matches(actor_id, _DECIMAL)
        or type(binding.run_id) is not str or binding.run_id != run_id
        or type(binding.sha) is not str or binding.sha != sha
        or not _matches(binding.run_number, _DECIMAL)
    ):
        raise ValueError
    expected = {
        "GITHUB_REPOSITORY": REPOSITORY,
        "GITHUB_REPOSITORY_ID": REPOSITORY_ID,
        "GITHUB_WORKFLOW_REF": WORKFLOW_REF,
        "GITHUB_REF": ref,
        "GITHUB_REF_PROTECTED": "true",
        "GITHUB_EVENT_NAME": "workflow_dispatch",
        "GITHUB_RUN_ID": run_id,
        "GITHUB_RUN_NUMBER": binding.run_number,
        "GITHUB_RUN_ATTEMPT": "1",
        "GITHUB_SHA": sha,
        "GITHUB_WORKFLOW_SHA": sha,
        "GITHUB_ACTOR_ID": actor_id,
    }
    if any(type(env.get(name)) is not str or env[name] != value for name, value in expected.items()):
        raise ValueError


def _oidc_request(env):
    endpoint = env.get("ACTIONS_ID_TOKEN_REQUEST_URL")
    bearer = env.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN")
    if (
        not _matches(endpoint, r"[\x21-\x7e]{1,8192}")
        or not endpoint.startswith("https://")
        or any(char in endpoint for char in "#\\;")
        or re.search(r"%(?![0-9a-fA-F]{2})", endpoint)
        or not _matches(bearer, r"[\x21-\x7e]{1,32768}")
    ):
        raise ValueError
    parts = urlsplit(endpoint)
    if len(parts.netloc) > 253 or not _matches(parts.netloc, _OIDC_HOST) or not parts.path.startswith("/"):
        raise ValueError
    query = parse_qsl(parts.query, keep_blank_values=True, strict_parsing=True, errors="strict")
    if any(not name or name.lower() == "audience" for name, _ in query):
        raise ValueError
    separator = "&" if parts.query else ""
    url = urlunsplit(parts._replace(query=f"{parts.query}{separator}audience={_AUDIENCE}"))
    request = Request(url, headers={"Accept": "application/json"}, method="GET")
    request.add_unredirected_header("Authorization", f"Bearer {bearer}")
    return request


def _fetch(opener, request, limit):
    try:
        with opener.open(request, timeout=_TIMEOUT_SECONDS) as response:
            if response.code != 200:
                raise ValueError
            return _read(response, limit)
    except HTTPError as error:
        error.close()
        raise


def _json(raw):
    def unique(pairs):
        fields = dict(pairs)
        if len(fields) != len(pairs):
            raise ValueError
        return fields

    def reject_constant(_value):
        raise ValueError

    value = json.loads(raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=reject_constant)
    if not isinstance(value, dict):
        raise ValueError
    return value


def _oidc_token(opener, request, run_id, sha, ref, actor_id):
    token = _json(_fetch(opener, request, _OIDC_LIMIT)).get("value")
    if not _matches(token, r"[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+"):
        raise ValueError
    segments = []
    for segment in token.split("."):
        raw = base64.urlsafe_b64decode(segment + "=" * (-len(segment) % 4))
        if base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=") != segment:
            raise ValueError
        segments.append(raw)
    claims = _json(segments[1])
    expected = {
        "iss": "https://token.actions.githubusercontent.com",
        "aud": _AUDIENCE,
        "sub": SUBJECT,
        "repository_id": REPOSITORY_ID,
        "ref": ref,
        "workflow_ref": WORKFLOW_REF,
        "workflow_sha": sha,
        "sha": sha,
        "run_id": run_id,
        "run_attempt": "1",
        "actor_id": actor_id,
        "event_name": "workflow_dispatch",
    }
    if (
        "environment" in claims or any(claims.get(name) != value for name, value in expected.items())
        or claims.get("job_workflow_ref", WORKFLOW_REF) != WORKFLOW_REF
        or claims.get("job_workflow_sha", sha) != sha
    ):
        raise ValueError
    return token  # Local claim binding only; STS verifies the signature.


def _sts_session(opener, token, run_id, mode, policy):
    from botocore.loaders import Loader
    from botocore.model import ServiceModel
    from botocore.serialize import create_serializer

    # Use only the pinned SDK's bundled Query model/serializer. A full SDK
    # client can discover ambient providers and log request/response bodies.
    loader = Loader([Loader.BUILTIN_DATA_PATH], include_default_search_paths=False, include_default_extras=False)
    model = ServiceModel(loader.load_service_model("sts", "service-2", _STS_VERSION))
    operation = model.operation_model("AssumeRoleWithWebIdentity")
    wire = create_serializer("query").serialize_to_request({
        "RoleArn": ROLE,
        "RoleSessionName": f"int1452-{run_id}-{mode}",
        "WebIdentityToken": token,
        "DurationSeconds": _DURATION_SECONDS,
        "Policy": policy,
    }, operation)
    request = Request(
        _STS_URL, method="POST", data=urlencode(wire["body"]).encode("ascii"),
        headers={"Content-Type": "application/x-www-form-urlencoded; charset=utf-8"},
    )
    xml = _fetch(opener, request, _STS_LIMIT).decode("utf-8")
    if "<!DOCTYPE" in xml or "<!ENTITY" in xml:
        raise ValueError
    root = ElementTree.fromstring(xml)
    if root.tag != f"{{{_STS_NS['sts']}}}AssumeRoleWithWebIdentityResponse":
        raise ValueError
    credentials, = root.findall("sts:AssumeRoleWithWebIdentityResult/sts:Credentials", _STS_NS)
    values = {}
    for field, variable in _FIELDS:
        element, = credentials.findall(f"sts:{field}", _STS_NS)
        if len(element) or not _matches(element.text, r"[\x21-\x7e]+"):
            raise ValueError
        values[variable] = element.text
    return values


def _exchange(request, policy, mode, run_id, sha, ref, actor_id):
    """Unchecked transport entry, used only inside the supervised worker."""
    # Unlike create_default_context(), this does not honor SSLKEYLOGFILE.
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.load_verify_locations(cafile=SYSTEM_CA)
    opener = build_opener(ProxyHandler({}), NoRedirect(), HTTPSHandler(context=context))
    token = _oidc_token(opener, request, run_id, sha, ref, actor_id)
    return _sts_session(opener, token, run_id, mode, policy)


def _worker(read_fd, write_fd, exchange, args):
    status = 1
    try:
        os.close(read_fd)
        # Neither a transport error, inherited logging handler, nor noisy
        # dependency may send secrets through the runner's standard streams.
        with open(os.devnull, "w") as sink:
            os.dup2(sink.fileno(), 1)
            os.dup2(sink.fileno(), 2)
            sys.stdout = sys.stderr = sink
            logging.disable(sys.maxsize)
            resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
            values = exchange(*args)
            payload = json.dumps(values, separators=(",", ":")).encode("ascii")
            if not 0 < len(payload) <= _IPC_LIMIT:
                raise ValueError
            pending = memoryview(payload)
            while pending:
                pending = pending[os.write(write_fd, pending):]
            status = 0
    except BaseException:
        # A failed child sends no diagnostics, even on interpreter exit.
        pass
    finally:
        os._exit(status)


def _wait_readable(poller, deadline):
    remaining = deadline - time.monotonic()
    if remaining <= 0 or not poller.poll(math.ceil(remaining * 1000)) or time.monotonic() >= deadline:
        raise TimeoutError


def _supervise(deadline, exchange, *args):
    if (
        sys.platform != "linux"
        or len(os.listdir("/proc/self/task")) != 1
        or signal.getsignal(signal.SIGCHLD) != signal.SIG_DFL
        or time.monotonic() >= deadline
    ):
        raise ValueError
    # Ensure pipe descriptors cannot alias the child's redirected streams.
    for fd in (0, 1, 2):
        os.fstat(fd)
    read_fd, write_fd = os.pipe()
    pid = None
    try:
        pid = os.fork()
        if pid == 0:
            _worker(read_fd, write_fd, exchange, args)
        os.close(write_fd)
        write_fd = None

        os.set_blocking(read_fd, False)
        pipe = select.poll()
        pipe.register(read_fd, select.POLLIN)
        payload = bytearray()
        while True:
            _wait_readable(pipe, deadline)
            chunk = os.read(read_fd, min(4096, _IPC_LIMIT + 1 - len(payload)))
            if not chunk:
                break
            payload.extend(chunk)
            if len(payload) > _IPC_LIMIT:
                raise ValueError

        # Pipe EOF alone need not mean that the child has finished exiting.
        pid_fd = os.pidfd_open(pid)
        try:
            worker = select.poll()
            worker.register(pid_fd, select.POLLIN)
            _wait_readable(worker, deadline)
        finally:
            os.close(pid_fd)
        _, status = os.waitpid(pid, 0)
        pid = None
        if status != 0 or time.monotonic() >= deadline:
            raise ValueError
        return _json(payload)
    finally:
        os.close(read_fd)
        if write_fd is not None:
            os.close(write_fd)
        if pid is not None:
            # We are the sole reaper; the unreaped child's PID cannot be
            # recycled. SIGKILL handles a blocked DNS/TLS/read in the child.
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            finally:
                os.waitpid(pid, 0)


def mint_session(
    binding: PilotBinding,
    env: Mapping[str, str],
    *,
    expected_run_id: str,
    expected_sha: str,
    expected_ref: str,
    expected_actor_id: str,
) -> Mapping[str, str]:
    """Return one daemon session through bounded private IPC.

    Call from a trusted, single-threaded Linux process with /proc and pidfds,
    open standard descriptors and default SIGCHLD handling. The caller must
    stay alive and be the only reaper; the worker is a direct child with no
    descendants. After the shared deadline no result is accepted, and cleanup
    waits for the killed child to exit (the kernel must be able to reap it).
    """
    deadline = time.monotonic() + _DEADLINE_SECONDS
    try:
        _validate_run(binding, env, expected_run_id, expected_sha, expected_ref, expected_actor_id)
        policy = json.dumps(session_policy(binding.mode), separators=(",", ":"))
        request = _oidc_request(env)
        values = _supervise(
            deadline, _exchange, request, policy, binding.mode,
            expected_run_id, expected_sha, expected_ref, expected_actor_id,
        )
        if (
            values.keys() != {variable for _, variable in _FIELDS}
            or any(not _matches(value, r"[\x21-\x7e]+") for value in values.values())
            or time.monotonic() >= deadline
        ):
            raise ValueError
        return _DaemonCredentials(values)
    except Exception:
        # Raw transport/parse errors can contain tokens or credentials. Raise
        # outside the handler so no upstream exception is attached.
        pass
    raise SessionError("Client cache pilot session unavailable.") from None
