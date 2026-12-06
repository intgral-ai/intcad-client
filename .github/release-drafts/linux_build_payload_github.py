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
    ``lock_sha256``, ``archive_sha256``, ``archive_bytes``,
    ``inventory_sha256`` and ``binaries`` (a list of ``name``, ``sha256`` and
    ``bytes``). ``run_id`` must be the current ``GITHUB_RUN_ID``,
    ``run_attempt`` must be the current first attempt, and ``workflow_sha``
    must be the current ``GITHUB_WORKFLOW_SHA``.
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

Fixed routes are only the Client by-ID artifact metadata endpoint, the Client
artifact ZIP endpoint and the same endpoints for the separately pinned receipt
artifact. No run, job, log, release or other repository route is accepted.

The payload ZIP is streamed into an unnamed file in a private mode-0700
temporary directory with a 256 MiB bound, then read into ``bytes`` only after
its exact pinned size and digest match. The current protected producer's
observed archive is 141,958,579 bytes, so this keeps the transport bound well
above the actual payload while avoiding a 1 GiB in-memory allocation. The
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
    "archive_bytes", "inventory_sha256", "binaries",
}
BINARY_FIELDS = {"name", "sha256", "bytes"}

_PREFIX = f"repos/{REPOSITORY}/actions/"
_ID = r"[1-9][0-9]{0,19}"
_METADATA_ROUTE = re.compile(re.escape(_PREFIX) + rf"artifacts/{_ID}")
_ZIP_ROUTE = re.compile(re.escape(_PREFIX) + rf"artifacts/{_ID}/zip")
_TIMEOUT_SECONDS = 300
_REAP_SECONDS = 5
_TEMP_ROOT = "/tmp"
_FAILURE = "Linux build payload GitHub read failed."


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


def _check_route(path, limit):
    _require(type(path) is str and type(limit) is int)
    if _METADATA_ROUTE.fullmatch(path) is not None:
        _require(limit == MAX_METADATA_BYTES)
        return
    _require(_ZIP_ROUTE.fullmatch(path) is not None)
    _require(limit in (MAX_PAYLOAD_BYTES, MAX_RECEIPT_ZIP_BYTES))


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
                 for key in ("artifact_id", "run_id", "archive_bytes")))
    _require(type(document["run_attempt"]) is int
             and document["run_attempt"] == 1)
    _require(_matches(payload.COMMIT, document["workflow_sha"]))
    _require(_matches(payload.COMMIT, document["engine_revision"]))
    _require(document["engine_revision"] == payload.ENGINE_REVISION)
    _require(_matches(payload.COMMIT, document["source_revision"]))
    _require(_matches(payload.COMMIT, document["source_tree"]))
    _require(_matches(payload.SHA256, document["lock_sha256"]))
    _require(_matches(payload.SHA256, document["archive_sha256"]))
    _require(_matches(payload.SHA256, document["inventory_sha256"]))
    _require(document["archive_bytes"] <= MAX_PAYLOAD_BYTES)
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
        archive_bytes=document["archive_bytes"],
        inventory_sha256=document["inventory_sha256"],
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


def _download_payload(reader, pins, directory):
    with tempfile.TemporaryFile(mode="w+b", dir=directory) as stream:
        reader.download(_zip_path(pins.artifact_id), MAX_PAYLOAD_BYTES, stream)
        stream.flush()
        stream.seek(0, os.SEEK_END)
        size = stream.tell()
        _require(size == pins.archive_bytes)
        stream.seek(0)
        _require(_sha256_stream(stream) == pins.archive_sha256)
        stream.seek(0)
        inventory_raw = _read_inventory(stream)
        _require("sha256:" + sha256(inventory_raw).hexdigest()
                 == pins.inventory_sha256)
        stream.seek(0)
        raw_archive = stream.read()
    _require(0 < len(raw_archive) <= MAX_PAYLOAD_BYTES
             and len(raw_archive) == pins.archive_bytes)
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
                      metadata, pins):
    with tempfile.TemporaryFile(mode="w+b", dir=directory) as stream:
        reader.download(_zip_path(artifact_id), MAX_RECEIPT_ZIP_BYTES, stream)
        stream.flush()
        stream.seek(0, os.SEEK_END)
        size = stream.tell()
        _require(0 < size <= MAX_RECEIPT_ZIP_BYTES)
        stream.seek(0)
        digest = _sha256_stream(stream)
        _validate_artifact_record(
            metadata, artifact_id=artifact_id, name=RECEIPT_ARTIFACT_NAME,
            size=size, digest=digest, pins=pins,
        )
        stream.seek(0)
        _check_receipt_zip(stream, receipt_raw)


def make_reader(*, gh_path, token):
    """Return a reader for the fixed Client by-ID artifact routes."""
    try:
        executable = Path(gh_path)
        _require(executable.is_absolute() and executable.is_file()
                 and os.access(executable, os.X_OK))
    except (OSError, TypeError, ValueError):
        raise RuntimeError(_FAILURE) from None
    _require(type(token) is str
             and re.fullmatch(r"[!-~]+", token) is not None)
    return _Reader(str(executable), token)


class _Reader:
    __slots__ = ("_executable", "_token")

    def __init__(self, executable, token):
        self._executable = executable
        self._token = token

    def fetch(self, path, limit):
        return self._invoke(path, limit, None)

    def download(self, path, limit, sink):
        _require(callable(getattr(sink, "write", None)))
        self._invoke(path, limit, sink)

    def _invoke(self, path, limit, sink):
        _check_route(path, limit)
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


def _verify_from_environment(environ):
    pins = _load_pins(environ)
    receipt_raw, receipt = _load_receipt(environ)
    _validate_receipt(receipt, pins)
    _validate_current_context(environ, pins)
    receipt_artifact_id = _receipt_artifact_id(environ)
    _require(receipt_artifact_id != pins.artifact_id)
    reader = make_reader(
        gh_path=environ.get("INTCAD_LINUX_BUILD_GH_PATH"),
        token=environ.get("INTCAD_LINUX_BUILD_GH_TOKEN"),
    )
    with tempfile.TemporaryDirectory(dir=_TEMP_ROOT) as directory:
        payload_metadata = _fetch_metadata(reader, pins.artifact_id)
        _validate_artifact_record(
            payload_metadata, artifact_id=pins.artifact_id, name=ARTIFACT_NAME,
            size=pins.archive_bytes, digest=pins.archive_sha256, pins=pins,
        )
        receipt_metadata = _fetch_metadata(reader, receipt_artifact_id)
        _validate_artifact_record(
            receipt_metadata, artifact_id=receipt_artifact_id,
            name=RECEIPT_ARTIFACT_NAME, size=None, digest=None, pins=pins,
        )
        raw_archive, inventory_raw = _download_payload(reader, pins, directory)
        _download_receipt(
            reader, receipt_artifact_id, receipt_raw, directory,
            receipt_metadata, pins,
        )
    return payload.verify_linux_build_payload(
        artifact=payload_metadata, producer=receipt,
        raw_archive=raw_archive, inventory_raw=inventory_raw, pins=pins,
    )


def verify_from_environment(environ):
    """Read the trusted inputs from ``environ`` and return verified facts."""
    try:
        return _verify_from_environment(environ)
    except RuntimeError as error:
        if str(error) == _FAILURE:
            raise
        raise RuntimeError(_FAILURE) from None
    except Exception:
        raise RuntimeError(_FAILURE) from None


def main():
    """Print only the fixed verified payload facts, or fail closed."""
    try:
        facts = verify_from_environment(os.environ)
    except Exception:
        print(_FAILURE, file=sys.stderr)
        return 1
    print(json.dumps(facts, sort_keys=True, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
