"""Trusted GitHub transport for the one pinned Linux desktop build payload.

This is the only production caller of
``linux_build_payload.verify_linux_build_payload`` in this draft. It reads
everything from the environment, uses only fixed Client Actions by-ID routes
through an approved GitHub CLI, and prints only the small verified payload
facts as JSON.

Inputs (environment only; no arguments, headers, paths or tokens in argv):

``INTCAD_LINUX_BUILD_PINS``
    Absolute path to the caller-approved pins JSON. The document has exactly
    ``artifact_id``, ``run_id``, ``run_attempt``, ``workflow_sha``,
    ``engine_revision``, ``source_revision``, ``source_tree``,
    ``lock_sha256``, ``archive_sha256``, ``inventory_sha256``,
    ``inventory_bytes`` and ``binaries`` (a list of ``name``, ``sha256`` and
    ``bytes``). ``run_id``
    must be the current ``GITHUB_RUN_ID``, ``run_attempt`` must be the current
    first attempt, and ``workflow_sha`` must be the current
    ``GITHUB_WORKFLOW_SHA``. The archive length is not a pin; it comes only
    from the authenticated by-ID metadata bounded by ``MAX_PAYLOAD_BYTES`` and
    bound to the pinned digest.
``INTCAD_LINUX_BUILD_PRODUCER_RECEIPT``
    Absolute path to the eight-field producer receipt JSON emitted by the
    protected Client build job.
``INTCAD_LINUX_BUILD_RECEIPT_ARTIFACT_ID``
    Independently approved decimal ID of the separate receipt artifact.
``INTCAD_LINUX_BUILD_GH_PATH``
    Absolute path to the approved compatible GitHub CLI executable.
``INTCAD_LINUX_BUILD_GH_TOKEN``
    Explicit read-only Client Actions token. It is passed only in the child
    environment and is never written to stdout, stderr or an argument list.
``GITHUB_RUN_ID``, ``GITHUB_RUN_ATTEMPT``, ``GITHUB_WORKFLOW_SHA``,
``GITHUB_REPOSITORY``, ``GITHUB_REPOSITORY_ID``
    The current protected job context. The repository must be the fixed
    Client repository and the attempt must be the first attempt.
``RELEASE_VERSION``, ``RELEASE_SOURCE_DATE_EPOCH``
    The release admission's ``version`` and ``source_date_epoch`` outputs: the
    binding's version, which must be the policy's product version, and the
    admitted commit's committer time as decimal seconds. With the pinned
    candidate commit and the reviewed production account file they are the
    build-info record the shipped ``intcad`` must carry
    (``linux_build_payload.verify_linux_build_info``).

``prepare_from_environment(environ)``
    Release-only wiring used by the trusted verifier job. It reads the exact
    values from the successful Jammy upload steps and the protected release
    admission, refuses anything but the same first attempt and matching
    source, Engine and workflow context, then writes the private pins and
    producer receipt documents. The receipt is reconstructed from those job
    outputs and is checked again against the uploaded receipt artifact; the
    uploaded receipt alone is never the caller's provenance.

``INTCAD_LINUX_BUILD_FACTS_OUTPUT``
    Optional GitHub output path. After a successful verification the transport
    appends only fixed, small payload facts as ``key=value`` lines; it never
    writes archive bytes or raw provider data.

Fixed routes are the Client by-ID artifact metadata endpoint, the Client
artifact ZIP endpoint and the same endpoints for the separately pinned receipt
artifact. An explicitly opted-in reader may also read the exact same-repository
run artifact listing route (``runs/<run>/artifacts?per_page=100&page=1..5``)
and use the shared package-input upload bound for the artifact ZIP. No job,
log, release or other repository route is accepted.

The payload ZIP is streamed into an unnamed file in a private mode-0700
temporary directory using the bounded size from the authenticated by-ID
metadata, then read into ``bytes`` only after that size and the pinned digest
match. The current protected producer's observed archive is 141,958,579 bytes,
so the 256 MiB transport bound stays well above the actual payload while
avoiding a 1 GiB in-memory allocation. The
existing verifier wraps the returned bytes in ``BytesIO``; peak live memory is
therefore roughly twice the bounded archive plus small ZIP buffers. The
``inventory.json`` member is read directly from the ZIP without extraction and
is bounded by the existing 256 KiB inventory limit. The receipt ZIP is bounded
at 1 MiB and must contain exactly one regular root ``receipt.json`` whose bytes
equal the caller-supplied eight-field receipt.
"""

from hashlib import sha256
import json
import os
from pathlib import Path
import re
import selectors
import stat
import subprocess
import sys
import tempfile
import time
from zipfile import BadZipFile, ZipFile
import zlib

import linux_build_payload as payload
import release_rehearsal as rehearsal
from linux_build_payload import build_info_record
from verify_release_bytes import Blocked, check_zip_members


REPOSITORY = payload.REPOSITORY
REPOSITORY_ID = payload.REPOSITORY_ID
ARTIFACT_NAME = payload.ARTIFACT_NAME
RECEIPT_ARTIFACT_NAME = f"{ARTIFACT_NAME}-upload-receipt"
RECEIPT_MEMBER = "receipt.json"

MAX_METADATA_BYTES = 1024 * 1024
MAX_PINS_BYTES = 256 * 1024
MAX_RECEIPT_BYTES = 64 * 1024
MAX_RECEIPT_ZIP_BYTES = 1024 * 1024
# The verifier still allows a 1 GiB archive, but this transport must not read
# one into memory. The protected producer's observed archive is 141,958,579
# bytes; 256 MiB leaves growth room while keeping the double-buffer peak below
# about 512 MiB on the 7 GiB ubuntu-22.04 runner.
MAX_PAYLOAD_BYTES = 256 * 1024 * 1024

PINS_FIELDS = {
    "artifact_id", "run_id", "run_attempt", "workflow_sha", "engine_revision",
    "source_revision", "source_tree", "lock_sha256", "archive_sha256",
    "inventory_sha256", "inventory_bytes", "binaries",
}
BINARY_FIELDS = {"name", "sha256", "bytes"}

_PREFIX = f"repos/{REPOSITORY}/actions/"
_ID = r"[1-9][0-9]{0,19}"
_METADATA_ROUTE = re.compile(re.escape(_PREFIX) + rf"artifacts/{_ID}")
_ZIP_ROUTE = re.compile(re.escape(_PREFIX) + rf"artifacts/{_ID}/zip")
_RUN_ARTIFACTS_ROUTE = re.compile(
    re.escape(_PREFIX) + rf"runs/({_ID})/artifacts\?per_page=100&page=[1-5]")
MAX_RUN_ARTIFACTS_BYTES = 4 * 1024 * 1024
_TIMEOUT_SECONDS = 300
_REAP_SECONDS = 5
_TEMP_ROOT = "/tmp"
REFUSED_MESSAGE = "Linux build payload refused."
FAILED_MESSAGE = "Linux build payload failed: unexpected control error."
_FAILURE = REFUSED_MESSAGE
_PREPARE_FAILURE = "Linux build payload preparation failed."
_FIXED_REASON = re.compile(r"[A-Za-z0-9][A-Za-z0-9 ,.:;()/_-]{0,240}")


def _refusal_message(error):
    reason = str(error)
    if (_FIXED_REASON.fullmatch(reason) is not None
            and "://" not in reason and "@" not in reason):
        return f"{REFUSED_MESSAGE} {reason}"
    return REFUSED_MESSAGE


def _require(condition):
    if not condition:
        raise RuntimeError(_FAILURE)


def _matches(pattern, value):
    return type(value) is str and pattern.fullmatch(value) is not None


def _positive_int(value):
    return type(value) is int and 0 < value < 10**20


def _metadata_path(artifact_id):
    _require(_positive_int(artifact_id))
    return f"{_PREFIX}artifacts/{artifact_id}"


def _zip_path(artifact_id):
    _require(_positive_int(artifact_id))
    return f"{_PREFIX}artifacts/{artifact_id}/zip"


def _validate_zip_limit(allow_run_artifacts, max_zip_bytes):
    _require(type(allow_run_artifacts) is bool
             and _positive_int(max_zip_bytes))
    if allow_run_artifacts:
        import package_inputs_workflow as inputs_workflow
        _require(max_zip_bytes in {
            inputs_workflow.upload_limit(lane)
            for lane in inputs_workflow.PINS_LANES
        })
    else:
        _require(max_zip_bytes <= MAX_PAYLOAD_BYTES)


def _check_route(path, limit, *, allow_run_artifacts=False,
                 max_zip_bytes=None, allowed_run_ids=()):
    _require(type(path) is str and type(limit) is int)
    if max_zip_bytes is None:
        max_zip_bytes = MAX_PAYLOAD_BYTES
    _validate_zip_limit(allow_run_artifacts, max_zip_bytes)
    if _METADATA_ROUTE.fullmatch(path) is not None:
        _require(limit == MAX_METADATA_BYTES)
        return
    if allow_run_artifacts:
        match = _RUN_ARTIFACTS_ROUTE.fullmatch(path)
        if match is not None:
            # Run-scoped artifact listings are default closed and may name
            # only an exact configured run (current or exact reuse source).
            _require(limit == MAX_RUN_ARTIFACTS_BYTES
                     and int(match.group(1)) in allowed_run_ids)
            return
    _require(_ZIP_ROUTE.fullmatch(path) is not None)
    # The payload ZIP uses the authenticated metadata length; the receipt ZIP
    # uses its own fixed bound. Callers may only lower this bound.
    _require(0 < limit <= max_zip_bytes)


def _read_regular(path, limit):
    _require(type(path) is str and os.path.isabs(path))
    _require(type(limit) is int and limit > 0)
    try:
        descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except OSError:
        raise RuntimeError(_FAILURE) from None
    try:
        info = os.fstat(descriptor)
        _require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1)
        _require(0 < info.st_size <= limit)
        with os.fdopen(descriptor, "rb", closefd=False) as stream:
            raw = stream.read(limit + 1)
    finally:
        os.close(descriptor)
    _require(0 < len(raw) <= limit and len(raw) == info.st_size)
    return raw


def _unique(pairs):
    result = dict(pairs)
    _require(len(result) == len(pairs))
    return result


def _constant(_):
    raise RuntimeError(_FAILURE)


def _parse_json(raw):
    try:
        return json.loads(
            raw.decode("utf-8"), object_pairs_hook=_unique, parse_constant=_constant,
        )
    except (UnicodeDecodeError, ValueError, RecursionError):
        raise RuntimeError(_FAILURE) from None


def _pins_from_document(document):
    _require(type(document) is dict and set(document) == PINS_FIELDS)
    _require(all(_positive_int(document[key])
                 for key in ("artifact_id", "run_id", "inventory_bytes")))
    _require(type(document["run_attempt"]) is int
             and document["run_attempt"] == 1)
    _require(document["inventory_bytes"] <= payload.MAX_INVENTORY_BYTES)
    _require(_matches(payload.COMMIT, document["workflow_sha"]))
    _require(_matches(payload.COMMIT, document["engine_revision"]))
    _require(document["engine_revision"] == payload.ENGINE_REVISION)
    _require(_matches(payload.COMMIT, document["source_revision"]))
    _require(_matches(payload.COMMIT, document["source_tree"]))
    _require(_matches(payload.SHA256, document["lock_sha256"]))
    _require(_matches(payload.SHA256, document["archive_sha256"]))
    _require(_matches(payload.SHA256, document["inventory_sha256"]))
    rows = document["binaries"]
    _require(type(rows) is list and len(rows) == len(payload.BINARIES))
    binaries = []
    seen = set()
    for row in rows:
        _require(type(row) is dict and set(row) == BINARY_FIELDS)
        _require(type(row["name"]) is str and row["name"] in payload.BINARIES
                 and row["name"] not in seen)
        _require(_matches(payload.SHA256, row["sha256"]))
        _require(_positive_int(row["bytes"])
                 and row["bytes"] <= payload.MAX_ARCHIVE_BYTES)
        seen.add(row["name"])
        binaries.append(payload.LinuxBinaryPin(
            name=row["name"], sha256=row["sha256"], bytes=row["bytes"],
        ))
    _require(seen == set(payload.BINARIES))
    return payload.LinuxBuildPayloadPins(
        artifact_id=document["artifact_id"],
        run_id=document["run_id"],
        run_attempt=document["run_attempt"],
        workflow_sha=document["workflow_sha"],
        engine_revision=document["engine_revision"],
        source_revision=document["source_revision"],
        source_tree=document["source_tree"],
        lock_sha256=document["lock_sha256"],
        archive_sha256=document["archive_sha256"],
        inventory_sha256=document["inventory_sha256"],
        inventory_bytes=document["inventory_bytes"],
        binaries=tuple(binaries),
    )


def _load_pins(environ):
    raw = _read_regular(environ.get("INTCAD_LINUX_BUILD_PINS"), MAX_PINS_BYTES)
    return _pins_from_document(_parse_json(raw))


def _load_receipt(environ):
    raw = _read_regular(
        environ.get("INTCAD_LINUX_BUILD_PRODUCER_RECEIPT"), MAX_RECEIPT_BYTES,
    )
    return raw, _parse_json(raw)


def _validate_receipt(receipt, pins):
    _require(type(receipt) is dict and set(receipt) == payload.RECEIPT_FIELDS)
    _require(type(receipt["schemaVersion"]) is int
             and receipt["schemaVersion"] == 1)
    _require(type(receipt["kind"]) is str
             and receipt["kind"] == payload.PRODUCER_KIND)
    _require(all(_positive_int(receipt[key])
                 for key in ("repositoryId", "runId", "runAttempt", "artifactId")))
    _require(receipt["repositoryId"] == REPOSITORY_ID)
    _require(receipt["runId"] == pins.run_id
             and receipt["runAttempt"] == pins.run_attempt)
    _require(receipt["runAttempt"] == 1)
    _require(type(receipt["workflowSha"]) is str
             and receipt["workflowSha"] == pins.workflow_sha)
    _require(receipt["artifactId"] == pins.artifact_id)
    _require(type(receipt["archiveSha256"]) is str
             and receipt["archiveSha256"] == pins.archive_sha256)


def _environment_number(environ, name):
    value = environ.get(name)
    _require(type(value) is str
             and re.fullmatch(r"[1-9][0-9]{0,19}", value) is not None)
    return int(value)


def _validate_current_context(environ, pins):
    run_id = _environment_number(environ, "GITHUB_RUN_ID")
    attempt = _environment_number(environ, "GITHUB_RUN_ATTEMPT")
    repository_id = _environment_number(environ, "GITHUB_REPOSITORY_ID")
    workflow_sha = environ.get("GITHUB_WORKFLOW_SHA")
    _require(attempt == 1)
    _require(_matches(payload.COMMIT, workflow_sha))
    _require(environ.get("GITHUB_REPOSITORY") == REPOSITORY)
    _require(repository_id == REPOSITORY_ID)
    _require(pins.run_id == run_id)
    _require(pins.run_attempt == attempt)
    _require(pins.workflow_sha == workflow_sha)


def _receipt_artifact_id(environ):
    value = environ.get("INTCAD_LINUX_BUILD_RECEIPT_ARTIFACT_ID")
    _require(type(value) is str
             and re.fullmatch(r"[1-9][0-9]{0,19}", value) is not None)
    return int(value)


def _validate_artifact_record(record, *, artifact_id, name, size, digest, pins):
    _require(type(record) is dict)
    _require(type(record.get("id")) is int and record["id"] == artifact_id)
    _require(type(record.get("name")) is str and record["name"] == name)
    _require(record.get("expired") is False)
    if size is not None:
        _require(type(record.get("size_in_bytes")) is int
                 and 0 < record["size_in_bytes"] <= MAX_PAYLOAD_BYTES
                 and record["size_in_bytes"] == size)
    if digest is not None:
        _require(type(record.get("digest")) is str
                 and record["digest"] == digest)
    run = record.get("workflow_run")
    _require(type(run) is dict)
    _require(type(run.get("id")) is int and run["id"] == pins.run_id)
    _require(type(run.get("repository_id")) is int
             and run["repository_id"] == REPOSITORY_ID)
    _require(type(run.get("head_repository_id")) is int
             and run["head_repository_id"] == REPOSITORY_ID)
    _require(type(run.get("head_branch")) is str
             and run["head_branch"] == "main")
    _require(type(run.get("head_sha")) is str
             and run["head_sha"] == pins.workflow_sha)


def _fetch_metadata(reader, artifact_id):
    raw = reader.fetch(_metadata_path(artifact_id), MAX_METADATA_BYTES)
    document = _parse_json(raw)
    _require(type(document) is dict)
    return document


def _sha256_stream(stream):
    digest = sha256()
    for block in iter(lambda: stream.read(1024 * 1024), b""):
        digest.update(block)
    return "sha256:" + digest.hexdigest()


def _read_inventory(stream):
    try:
        with ZipFile(stream) as archive:
            entries = [entry for entry in archive.infolist()
                       if entry.filename == "inventory.json"]
            _require(len(entries) == 1)
            entry = entries[0]
            _require(entry.orig_filename == "inventory.json"
                     and not entry.is_dir())
            _require(stat.S_IFMT(entry.external_attr >> 16)
                     in (0, stat.S_IFREG))
            _require(type(entry.file_size) is int
                     and 0 < entry.file_size <= payload.MAX_INVENTORY_BYTES)
            with archive.open(entry) as member:
                raw = member.read(payload.MAX_INVENTORY_BYTES + 1)
    except (BadZipFile, EOFError, NotImplementedError, OSError, RuntimeError,
            ValueError, zlib.error, UnicodeError):
        raise RuntimeError(_FAILURE) from None
    _require(0 < len(raw) <= payload.MAX_INVENTORY_BYTES
             and len(raw) == entry.file_size)
    return raw


def _download_payload(reader, pins, archive_bytes, directory):
    with tempfile.TemporaryFile(mode="w+b", dir=directory) as stream:
        reader.download(_zip_path(pins.artifact_id), archive_bytes, stream)
        stream.flush()
        stream.seek(0, os.SEEK_END)
        size = stream.tell()
        _require(size == archive_bytes)
        stream.seek(0)
        _require(_sha256_stream(stream) == pins.archive_sha256)
        stream.seek(0)
        inventory_raw = _read_inventory(stream)
        _require("sha256:" + sha256(inventory_raw).hexdigest()
                 == pins.inventory_sha256)
        stream.seek(0)
        raw_archive = stream.read()
    _require(0 < len(raw_archive) <= MAX_PAYLOAD_BYTES
             and len(raw_archive) == archive_bytes)
    return raw_archive, inventory_raw


def _check_receipt_zip(stream, receipt_raw):
    expected = {
        RECEIPT_MEMBER: (
            "sha256:" + sha256(receipt_raw).hexdigest(), len(receipt_raw),
        ),
    }
    try:
        check_zip_members(stream, expected)
    except Blocked:
        raise RuntimeError(_FAILURE) from None
    except (BadZipFile, EOFError, NotImplementedError, OSError, RuntimeError,
            ValueError, zlib.error, UnicodeError):
        raise RuntimeError(_FAILURE) from None
    stream.seek(0)
    try:
        with ZipFile(stream) as archive:
            entries = archive.infolist()
            _require(len(entries) == 1
                     and entries[0].filename == RECEIPT_MEMBER)
            entry = entries[0]
            _require(entry.file_size == len(receipt_raw))
            with archive.open(entry) as member:
                raw = member.read(MAX_RECEIPT_BYTES + 1)
    except (BadZipFile, EOFError, NotImplementedError, OSError, RuntimeError,
            ValueError, zlib.error, UnicodeError):
        raise RuntimeError(_FAILURE) from None
    _require(raw == receipt_raw)


def _download_receipt(reader, artifact_id, receipt_raw, directory,
                      metadata, pins, *, name=RECEIPT_ARTIFACT_NAME):
    with tempfile.TemporaryFile(mode="w+b", dir=directory) as stream:
        reader.download(_zip_path(artifact_id), MAX_RECEIPT_ZIP_BYTES, stream)
        stream.flush()
        stream.seek(0, os.SEEK_END)
        size = stream.tell()
        _require(0 < size <= MAX_RECEIPT_ZIP_BYTES)
        stream.seek(0)
        digest = _sha256_stream(stream)
        _validate_artifact_record(
            metadata, artifact_id=artifact_id, name=name,
            size=size, digest=digest, pins=pins,
        )
        stream.seek(0)
        _check_receipt_zip(stream, receipt_raw)


def make_reader(*, gh_path, token, allow_run_artifacts=False,
                max_zip_bytes=None, run_id=None, reuse_run_id=None):
    """Return a reader for fixed Client by-ID artifact routes and limits."""
    try:
        executable = Path(gh_path)
        _require(executable.is_absolute() and executable.is_file()
                 and os.access(executable, os.X_OK))
    except (OSError, TypeError, ValueError):
        raise RuntimeError(_FAILURE) from None
    _require(type(token) is str
             and re.fullmatch(r"[!-~]+", token) is not None)
    if max_zip_bytes is None:
        max_zip_bytes = MAX_PAYLOAD_BYTES
    _validate_zip_limit(allow_run_artifacts, max_zip_bytes)
    allowed = set()
    for label, value in (("run", run_id), ("reuse run", reuse_run_id)):
        if value is not None:
            _require(_positive_int(value))
            allowed.add(value)
    if allow_run_artifacts:
        _require(bool(allowed))
    return _Reader(str(executable), token, allow_run_artifacts,
                   max_zip_bytes, frozenset(allowed))


class _Reader:
    __slots__ = ("_executable", "_token", "_allow_run_artifacts",
                 "_max_zip_bytes", "_allowed_run_ids")

    def __init__(self, executable, token, allow_run_artifacts=False,
                 max_zip_bytes=MAX_PAYLOAD_BYTES, allowed_run_ids=()):
        self._executable = executable
        self._token = token
        self._allow_run_artifacts = allow_run_artifacts
        self._max_zip_bytes = max_zip_bytes
        self._allowed_run_ids = frozenset(allowed_run_ids)

    def fetch(self, path, limit):
        return self._invoke(path, limit, None)

    def download(self, path, limit, sink):
        _require(callable(getattr(sink, "write", None)))
        self._invoke(path, limit, sink)

    def _invoke(self, path, limit, sink):
        _check_route(path, limit,
                     allow_run_artifacts=self._allow_run_artifacts,
                     max_zip_bytes=self._max_zip_bytes,
                     allowed_run_ids=self._allowed_run_ids)
        try:
            with tempfile.TemporaryDirectory(dir=_TEMP_ROOT) as home:
                environment = {
                    "HOME": home, "GH_TOKEN": self._token,
                    "GH_PROMPT_DISABLED": "1",
                    "GH_NO_UPDATE_NOTIFIER": "1",
                    "GH_NO_EXTENSION_UPDATE_NOTIFIER": "1",
                }
                return _read_cli(
                    self._executable, path, limit, home, environment, sink,
                )
        except (OSError, ValueError, subprocess.SubprocessError):
            raise RuntimeError(_FAILURE) from None


def _read_cli(executable, path, limit, home, environment, sink):
    deadline = time.monotonic() + _TIMEOUT_SECONDS
    child = subprocess.Popen(
        [executable, "api", "--hostname", "github.com", "--method", "GET",
         "--allow-escape-sequences", path],
        cwd=home, env=environment, stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
    )
    data = bytearray() if sink is None else None
    total = 0
    try:
        with selectors.DefaultSelector() as ready:
            ready.register(child.stdout, selectors.EVENT_READ)
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise RuntimeError(_FAILURE)
                if not ready.select(remaining):
                    raise RuntimeError(_FAILURE)
                # Read at most one extra byte to distinguish overflow from an
                # exact-limit response. Only EOF after a zero exit is success.
                chunk = os.read(
                    child.stdout.fileno(), min(65536, limit - total + 1),
                )
                if not chunk:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise RuntimeError(_FAILURE)
                    if (child.wait(timeout=remaining) != 0
                            or time.monotonic() >= deadline):
                        raise RuntimeError(_FAILURE)
                    _require(total > 0)
                    return bytes(data) if data is not None else None
                if total + len(chunk) > limit:
                    raise RuntimeError(_FAILURE)
                if sink is None:
                    data.extend(chunk)
                else:
                    sink.write(chunk)
                total += len(chunk)
    finally:
        try:
            if child.poll() is None:
                child.kill()
            child.wait(timeout=_REAP_SECONDS)
        finally:
            child.stdout.close()


_EPOCH = re.compile(r"[1-9][0-9]{0,11}")


def _expected_build_info(environ, pins):
    version = environ.get("RELEASE_VERSION")
    epoch = environ.get("RELEASE_SOURCE_DATE_EPOCH")
    _require(type(version) is str and version == payload.PRODUCT_VERSION)
    _require(_matches(_EPOCH, epoch))
    return build_info_record.expected(
        version=version, commit=pins.source_revision, source_date_epoch=int(epoch),
        account_values=payload._POLICY.account_config()[0],
    )


def _verify_from_environment(environ):
    pins = _load_pins(environ)
    receipt_raw, receipt = _load_receipt(environ)
    _validate_receipt(receipt, pins)
    _validate_current_context(environ, pins)
    expected = _expected_build_info(environ, pins)
    receipt_artifact_id = _receipt_artifact_id(environ)
    _require(receipt_artifact_id != pins.artifact_id)
    try:
        caller = rehearsal.purpose_from_environ(environ)
        payload_name = rehearsal.artifact_name(
            ARTIFACT_NAME, caller["purpose"])
        receipt_name = rehearsal.artifact_name(
            RECEIPT_ARTIFACT_NAME, caller["purpose"])
    except ValueError as error:
        raise RuntimeError(_refusal_message(error)) from None
    reader = make_reader(
        gh_path=environ.get("INTCAD_LINUX_BUILD_GH_PATH"),
        token=environ.get("INTCAD_LINUX_BUILD_GH_TOKEN"),
    )
    with tempfile.TemporaryDirectory(dir=_TEMP_ROOT) as directory:
        payload_metadata = _fetch_metadata(reader, pins.artifact_id)
        size = payload_metadata.get("size_in_bytes")
        _require(type(size) is int and 0 < size <= MAX_PAYLOAD_BYTES)
        _validate_artifact_record(
            payload_metadata, artifact_id=pins.artifact_id, name=payload_name,
            size=size, digest=pins.archive_sha256, pins=pins,
        )
        receipt_metadata = _fetch_metadata(reader, receipt_artifact_id)
        _validate_artifact_record(
            receipt_metadata, artifact_id=receipt_artifact_id,
            name=receipt_name, size=None, digest=None, pins=pins,
        )
        raw_archive, inventory_raw = _download_payload(
            reader, pins, size, directory,
        )
        _download_receipt(
            reader, receipt_artifact_id, receipt_raw, directory,
            receipt_metadata, pins, name=receipt_name,
        )
    facts = payload.verify_linux_build_payload(
        artifact=payload_metadata, producer=receipt,
        raw_archive=raw_archive, inventory_raw=inventory_raw, pins=pins,
        expected_name=payload_name, expected_purpose=caller["purpose"],
        expected_lane=caller["lane"],
    )
    payload.verify_linux_build_info(raw_archive=raw_archive, pins=pins, expected=expected)
    output_path = environ.get("INTCAD_LINUX_BUILD_FACTS_OUTPUT")
    if output_path:
        _require(type(output_path) is str and os.path.isabs(output_path))
        _write_facts(output_path, facts)
    return facts


_PREPARE_ROOT = "intcad-linux-build-payload"


def _environment_text(environ, name):
    value = environ.get(name)
    _require(type(value) is str and bool(value))
    return value


def _environment_pattern(environ, name, pattern):
    value = _environment_text(environ, name)
    _require(_matches(pattern, value))
    return value


def _prepare_documents(environ):
    _require(environ.get("RELEASE_APPROVED") == "true")
    binding = _environment_pattern(environ, "RELEASE_BINDING_SHA256", payload.SHA256)
    qualification = _environment_pattern(
        environ, "RELEASE_QUALIFICATION_SHA256", payload.SHA256,
    )
    release_engine = _environment_pattern(environ, "RELEASE_ENGINE_REVISION", payload.COMMIT)
    release_source = _environment_pattern(environ, "RELEASE_SOURCE_REVISION", payload.COMMIT)
    release_tree = _environment_pattern(environ, "RELEASE_SOURCE_TREE", payload.COMMIT)
    release_lock = _environment_pattern(environ, "RELEASE_LOCK_SHA256", payload.SHA256)
    release_run = _environment_number(environ, "RELEASE_RUN_ID")
    release_attempt = _environment_number(environ, "RELEASE_RUN_ATTEMPT")
    release_workflow = _environment_pattern(environ, "RELEASE_WORKFLOW_SHA", payload.COMMIT)

    artifact_id = _environment_number(environ, "BUILD_ARTIFACT_ID")
    receipt_artifact_id = _environment_number(environ, "BUILD_RECEIPT_ARTIFACT_ID")
    archive_sha256 = _environment_pattern(environ, "BUILD_ARCHIVE_SHA256", payload.SHA256)
    build_run = _environment_number(environ, "BUILD_RUN_ID")
    build_attempt = _environment_number(environ, "BUILD_RUN_ATTEMPT")
    build_workflow = _environment_pattern(environ, "BUILD_WORKFLOW_SHA", payload.COMMIT)
    build_source = _environment_pattern(environ, "BUILD_SOURCE_REVISION", payload.COMMIT)
    build_tree = _environment_pattern(environ, "BUILD_SOURCE_TREE", payload.COMMIT)
    build_lock = _environment_pattern(environ, "BUILD_LOCK_SHA256", payload.SHA256)
    build_engine = _environment_pattern(environ, "BUILD_ENGINE_REVISION", payload.COMMIT)
    inventory_sha256 = _environment_pattern(environ, "BUILD_INVENTORY_SHA256", payload.SHA256)
    inventory_bytes = _environment_number(environ, "BUILD_INVENTORY_BYTES")
    intcad_sha256 = _environment_pattern(environ, "BUILD_INTCAD_SHA256", payload.SHA256)
    intcad_bytes = _environment_number(environ, "BUILD_INTCAD_BYTES")
    intcad_cli_sha256 = _environment_pattern(environ, "BUILD_INTCAD_CLI_SHA256", payload.SHA256)
    intcad_cli_bytes = _environment_number(environ, "BUILD_INTCAD_CLI_BYTES")

    run = _environment_number(environ, "GITHUB_RUN_ID")
    attempt = _environment_number(environ, "GITHUB_RUN_ATTEMPT")
    workflow = _environment_pattern(environ, "GITHUB_WORKFLOW_SHA", payload.COMMIT)
    repository_id = _environment_number(environ, "GITHUB_REPOSITORY_ID")

    _require(environ.get("GITHUB_REPOSITORY") == REPOSITORY
             and repository_id == REPOSITORY_ID)
    _require(release_attempt == 1 and build_attempt == 1 and attempt == 1)
    _require(release_run == build_run == run)
    _require(release_workflow == build_workflow == workflow)
    _require(release_source == build_source
             and release_tree == build_tree and release_lock == build_lock)
    _require(release_engine == build_engine == payload.ENGINE_REVISION)
    _require(receipt_artifact_id != artifact_id)
    _require(inventory_bytes <= payload.MAX_INVENTORY_BYTES
             and intcad_bytes <= payload.MAX_ARCHIVE_BYTES
             and intcad_cli_bytes <= payload.MAX_ARCHIVE_BYTES)
    # Validated admission pins are not payload facts. Keep the checks explicit
    # so a caller cannot substitute an unbound or malformed release identity.
    _require(bool(binding) and bool(qualification))

    pins = {
        "artifact_id": artifact_id,
        "run_id": build_run,
        "run_attempt": build_attempt,
        "workflow_sha": build_workflow,
        "engine_revision": release_engine,
        "source_revision": release_source,
        "source_tree": release_tree,
        "lock_sha256": release_lock,
        "archive_sha256": archive_sha256,
        "inventory_sha256": inventory_sha256,
        "inventory_bytes": inventory_bytes,
        "binaries": [
            {"name": "intcad", "sha256": intcad_sha256, "bytes": intcad_bytes},
            {"name": "intcad-cli", "sha256": intcad_cli_sha256,
             "bytes": intcad_cli_bytes},
        ],
    }
    receipt = {
        "schemaVersion": 1,
        "kind": payload.PRODUCER_KIND,
        "repositoryId": REPOSITORY_ID,
        "runId": build_run,
        "runAttempt": build_attempt,
        "workflowSha": build_workflow,
        "artifactId": artifact_id,
        "archiveSha256": archive_sha256,
    }
    return pins, receipt


def _write_private_json(root, name, value):
    raw = json.dumps(value, separators=(",", ":"), sort_keys=True).encode() + b"\n"
    descriptor = os.open(root / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    os.fchmod(descriptor, 0o600)
    with os.fdopen(descriptor, "wb") as output:
        output.write(raw)
    return root / name


def _prepare_from_environment(environ):
    pins, receipt = _prepare_documents(environ)
    runner_temp = environ.get("RUNNER_TEMP")
    output_path = environ.get("GITHUB_OUTPUT")
    _require(type(runner_temp) is str and os.path.isabs(runner_temp))
    _require(type(output_path) is str and os.path.isabs(output_path))
    if not Path(runner_temp).is_dir():
        raise RuntimeError(_PREPARE_FAILURE)
    root = Path(runner_temp) / _PREPARE_ROOT
    try:
        root.mkdir(mode=0o700)
    except FileExistsError:
        raise RuntimeError(_PREPARE_FAILURE) from None
    pins_path = _write_private_json(root, "pins.json", pins)
    receipt_path = _write_private_json(root, "receipt.json", receipt)
    with Path(output_path).open("a", encoding="utf-8") as output:
        print(f"pins={pins_path}", file=output)
        print(f"receipt={receipt_path}", file=output)
    return pins_path, receipt_path


def prepare_from_environment(environ=None):
    """Write the private caller inputs from admitted job outputs only."""
    environ = os.environ if environ is None else environ
    try:
        return _prepare_from_environment(environ)
    except RuntimeError as error:
        if str(error) == _PREPARE_FAILURE:
            raise
        raise RuntimeError(_PREPARE_FAILURE) from None
    except Exception:
        raise RuntimeError(_PREPARE_FAILURE) from None


def _write_facts(path, facts):
    values = {
        "verified": "true",
        "artifact_id": facts["artifactId"],
        "archive_sha256": facts["archiveSha256"],
        "archive_bytes": facts["archiveBytes"],
        "inventory_sha256": facts["inventorySha256"],
        "inventory_bytes": facts["inventoryBytes"],
        "intcad_sha256": facts["binaries"]["intcad"]["sha256"],
        "intcad_bytes": facts["binaries"]["intcad"]["bytes"],
        "intcad_cli_sha256": facts["binaries"]["intcad-cli"]["sha256"],
        "intcad_cli_bytes": facts["binaries"]["intcad-cli"]["bytes"],
        "engine_revision": facts["engineRevision"],
        "source_revision": facts["sourceRevision"],
        "source_tree": facts["sourceTree"],
        "lock_sha256": facts["lockSha256"],
        "workflow_sha": facts["workflowSha"],
        "run_id": facts["runId"],
        "run_attempt": facts["runAttempt"],
    }
    with Path(path).open("a", encoding="utf-8") as output:
        for key, value in values.items():
            _require("\n" not in str(value) and "\r" not in str(value))
            print(f"{key}={value}", file=output)


def verify_from_environment(environ):
    """Read the trusted inputs from ``environ`` and return verified facts.

    Refusals carry only the fixed category and the verifier's fixed reason;
    unexpected control exceptions print only the fixed failed category.
    """
    try:
        return _verify_from_environment(environ)
    except payload.LinuxBuildPayloadError as error:
        raise RuntimeError(_refusal_message(error)) from None
    except RuntimeError as error:
        message = str(error)
        if message == REFUSED_MESSAGE or message.startswith(REFUSED_MESSAGE + " "):
            raise
        raise RuntimeError(FAILED_MESSAGE) from None
    except Exception:
        raise RuntimeError(FAILED_MESSAGE) from None


def main():
    """Print only the fixed verified payload facts, or fail closed."""
    try:
        facts = verify_from_environment(os.environ)
    except Exception as error:
        message = str(error)
        if (message in (REFUSED_MESSAGE, FAILED_MESSAGE)
                or (message.startswith(REFUSED_MESSAGE + " ")
                    and "\n" not in message and "\r" not in message)):
            print(message, file=sys.stderr)
        else:
            print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    print(json.dumps(facts, sort_keys=True, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
