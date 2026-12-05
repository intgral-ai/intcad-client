"""Copy verified Platform seeds into one Client-owned S3 prefix.

The caller must independently admit the protected workflow and artifact,
then supply its selected workflow SHA, run ID and receipt SHA-256. The
S3 client is injected; this module neither acquires credentials nor
enables a workflow. A failure never returns an importable ledger.
"""

import base64
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import tempfile

BUCKET = "intgral-intcad-ci-cache-568714296605-eu-west-2"
OWNER = "568714296605"
MAX_COUNT = 8
MAX_OBJECT = 8 * 1024 * 1024
MAX_TOTAL = 32 * 1024 * 1024
PLATFORM_REVISION = "bf8988db47105666e33d29a5fad32d4d95d857db"


class TransferError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise TransferError(message)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def strict_json(raw):
    def reject_duplicates(pairs):
        fields = dict(pairs)
        require(len(fields) == len(pairs), "duplicate evidence field")
        return fields
    return json.loads(raw, object_pairs_hook=reject_duplicates)


def _build_context(receipt):
    compile = receipt.get("compile")
    lock = receipt.get("lock_sha256")
    package = f"git+https://github.com/intgral-ai/intcad-platform?rev={PLATFORM_REVISION}#solidcraft-geom@0.1.3"
    require(receipt.get("platform_revision") == PLATFORM_REVISION
            and isinstance(lock, str) and re.fullmatch(r"[a-f0-9]{64}", lock)
            and isinstance(compile, dict)
            and set(compile) == {"package_id", "features", "profile", "target", "invocation_sha256"}
            and compile["package_id"] == package and compile["target"] == "x86_64-unknown-linux-gnu"
            and compile["profile"] == "release", "missing or unexpected build context")
    invocation = compile["invocation_sha256"]
    features = compile["features"]
    require(isinstance(invocation, str) and re.fullmatch(r"[a-f0-9]{64}", invocation)
            and isinstance(features, list) and all(isinstance(f, str) for f in features)
            and features == sorted(set(features)), "invalid invocation context")
    context = {key: receipt[key] for key in ("platform_revision", "lock_sha256", "compile")}
    return sha256(json.dumps(context, separators=(",", ":"), sort_keys=True).encode())


def _load_admitted(raw, digest):
    require(isinstance(raw, bytes) and 0 < len(raw) <= 64 * 1024 and sha256(raw) == digest,
            "input bytes are not the admitted bytes")
    try:
        value = strict_json(raw)
    except (json.JSONDecodeError, UnicodeError) as exc:
        raise TransferError("malformed admitted input") from exc
    require(isinstance(value, dict), "expected an admitted record")
    return value


def _receipt(raw, digest, workflow_sha, producer_run, *, canonical=False):
    receipt = _load_admitted(raw, digest)
    require(isinstance(workflow_sha, str) and re.fullmatch(r"[0-9a-f]{40}", workflow_sha),
            "missing admitted workflow SHA")
    require(all(type(receipt.get(n)) is int for n in ("schema", "repository_id", "attempt", "run_id"))
            and (receipt["schema"], receipt["repository_id"], receipt["attempt"], receipt["run_id"])
                == (1, 1472230006, 1, producer_run)
            and receipt.get("workflow_sha") == workflow_sha, "producer identity mismatch")
    if canonical:
        require(set(receipt) == {"schema", "repository_id", "attempt", "run_id", "workflow_sha",
                                "platform_revision", "lock_sha256", "compile", "objects", "rust", "sccache"}
                and receipt["rust"] == "1.99.1" and receipt["sccache"] == "0.18.0",
                "publication prewarm receipt is not canonical or uses unexpected toolchain versions")
    return _build_context(receipt), _object_rows(receipt.get("objects"))


def _object_rows(objects):
    require(isinstance(objects, list) and 1 <= len(objects) <= MAX_COUNT, "object count outside limit")
    verified = {}
    total = 0
    for row in objects:
        require(isinstance(row, dict) and set(row) == {"suffix", "bytes", "sha256"}, "invalid object row")
        suffix, size, digest = (row[n] for n in ("suffix", "bytes", "sha256"))
        require(isinstance(suffix, str) and isinstance(digest, str) and re.fullmatch(r"[0-9a-f]{64}", digest)
                and type(size) is int and 0 < size <= MAX_OBJECT, "object metadata outside limits")
        key = suffix.rsplit("/", 1)[-1]
        require(re.fullmatch(r"[0-9a-f]{64}", key) and suffix == f"{key[0]}/{key[1]}/{key[2]}/{key}"
                and suffix not in verified, "noncanonical or duplicate suffix")
        verified[suffix] = row
        total += size
    require(total <= MAX_TOTAL, "aggregate object budget exceeded")
    return verified


def _list(store, prefix):
    objects = {}
    tokens = set()
    args = {"Bucket": BUCKET, "ExpectedBucketOwner": OWNER, "Prefix": prefix, "MaxKeys": MAX_COUNT + 1}
    for _ in range(MAX_COUNT + 1):
        listing = store.list_objects_v2(**args)
        require(type(listing.get("IsTruncated")) is bool and not listing.get("CommonPrefixes"),
                "incomplete listing")
        for item in listing.get("Contents", []):
            key, size, etag = (item.get(n) for n in ("Key", "Size", "ETag"))
            require(isinstance(key, str) and key.startswith(prefix) and key not in objects
                    and type(size) is int and isinstance(etag, str) and etag, "invalid listing entry")
            objects[key] = (size, etag)
            require(len(objects) <= MAX_COUNT, "prefix exceeds object budget")
        if not listing["IsTruncated"]:
            return objects
        token = listing.get("NextContinuationToken")
        require(isinstance(token, str) and token and token not in tokens, "invalid listing continuation")
        tokens.add(token)
        args["ContinuationToken"] = token
    raise TransferError("listing exceeds page budget")


def _read(store, key, etag, row):
    result = store.get_object(Bucket=BUCKET, ExpectedBucketOwner=OWNER, Key=key, IfMatch=etag)
    body = result["Body"]
    try:
        size = row["bytes"]
        require(result.get("ContentLength") == size and result.get("ServerSideEncryption") == "AES256",
                "unexpected object size or encryption")
        content = body.read(size + 1)
        require(len(content) == size and sha256(content) == row["sha256"], "object bytes changed")
        return content
    finally:
        body.close()


def _create(store, key, row, content):
    store.put_object(Bucket=BUCKET, ExpectedBucketOwner=OWNER, Key=key,
                     Body=content, ContentLength=row["bytes"], IfNoneMatch="*",
                     ChecksumSHA256=base64.b64encode(bytes.fromhex(row["sha256"])).decode("ascii"),
                     ServerSideEncryption="AES256")


def validate_run_prefix(prefix, scope, run):
    require(type(run) is int and 0 < run < 10**20, "invalid run ID")
    require(scope in ("shared", "client-private") and isinstance(prefix, str)
            and re.fullmatch(rf"{scope}/d2/sccache/int1501/[0-9a-f]{{64}}/run-{run}-1/", prefix),
            "unexpected prefix")


def copy_seed(store, raw_receipt, receipt_sha256, workflow_sha, producer_run, client_run,
              shared_prefix, private_prefix):
    """Copy and read back all objects. Never overwrite, delete, or write shared.

    The caller enforces exclusive run-prefix ownership and an immutable
    producer prefix. Listings and conditional object operations are not
    a cross-key atomic snapshot or a substitute for those controls.
    """
    for prefix, scope, run in ((shared_prefix, "shared", producer_run),
                                (private_prefix, "client-private", client_run)):
        validate_run_prefix(prefix, scope, run)
    context, rows = _receipt(raw_receipt, receipt_sha256, workflow_sha, producer_run)
    require(shared_prefix == f"shared/d2/sccache/int1501/{context}/run-{producer_run}-1/",
            "shared prefix does not bind the admitted build context")
    source = _list(store, shared_prefix)
    require(set(source) == {shared_prefix + suffix for suffix in rows}, "source object set mismatch")
    require(not _list(store, private_prefix), "private prefix must start empty")
    pending = {}
    for suffix, row in sorted(rows.items()):
        key = shared_prefix + suffix
        size, etag = source[key]
        require(size == row["bytes"], "source listing size mismatch")
        pending[suffix] = _read(store, key, etag, row)

    for suffix, content in pending.items():
        _create(store, private_prefix + suffix, rows[suffix], content)
    destination = _list(store, private_prefix)
    require(set(destination) == {private_prefix + suffix for suffix in rows}, "private object set mismatch")
    for suffix, row in sorted(rows.items()):
        public_key, private_key = shared_prefix + suffix, private_prefix + suffix
        size, etag = destination[private_key]
        require(size == row["bytes"], "destination listing size mismatch")
        _read(store, private_key, etag, row)
        _read(store, public_key, source[public_key][1], row)
    require(_list(store, shared_prefix) == source, "source changed during readback")
    require(_list(store, private_prefix) == destination, "private prefix changed during readback")
    return {"schema": 1, "receipt_sha256": receipt_sha256, "producer_workflow_sha": workflow_sha,
            "producer_run": producer_run, "client_run": client_run, "public_context_sha256": context,
            "shared_prefix": shared_prefix, "private_prefix": private_prefix,
            "objects": [rows[suffix] for suffix in sorted(rows)]}


def _private_rows(raw_ledger, ledger_sha256, client_run, private_prefix):
    require(type(client_run) is int and 0 < client_run < 10**20
            and isinstance(private_prefix, str)
            and re.fullmatch(rf"client-private/d2/sccache/int1501/[0-9a-f]{{64}}/run-{client_run}-1/",
                             private_prefix), "unexpected private prefix")
    ledger = _load_admitted(raw_ledger, ledger_sha256)
    require(type(ledger.get("schema")) is int and ledger["schema"] == 1
            and type(ledger.get("client_run")) is int and ledger["client_run"] == client_run
            and ledger.get("private_prefix") == private_prefix, "copy ledger identity mismatch")
    return _object_rows(ledger.get("objects"))


def import_seed(store, raw_ledger, ledger_sha256, client_run, private_prefix, cache_parent):
    """Re-read private objects and return a fresh local disk-cache directory.

    Use a private-only read session and a controller-owned parent inaccessible
    to candidate processes. The caller independently admits the copy job and
    passes a pinned ledger, expected run and exact prefix. Mount only the
    returned cache directory into a new offline sandbox after this succeeds.
    """
    parent = Path(cache_parent)
    require(parent.is_dir() and parent.resolve() == Path(os.path.abspath(parent)),
            "cache parent must be a real directory without symlinks")
    rows = _private_rows(raw_ledger, ledger_sha256, client_run, private_prefix)
    before = _list(store, private_prefix)
    require(set(before) == {private_prefix + suffix for suffix in rows}, "private seed set mismatch")
    pending = {}
    for suffix, row in sorted(rows.items()):
        key = private_prefix + suffix
        size, etag = before[key]
        require(size == row["bytes"], "private seed size mismatch")
        pending[suffix.rsplit("/", 1)[-1]] = _read(store, key, etag, row)
    require(_list(store, private_prefix) == before, "private seed changed during import")

    cache = Path(tempfile.mkdtemp(prefix="cache-seed-", dir=parent))
    try:
        for key, content in pending.items():
            dest = cache / key[0] / key[1] / key
            dest.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            with os.fdopen(os.open(dest, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "wb") as output:
                output.write(content)
            require(dest.read_bytes() == content, "local cache readback mismatch")
    except (OSError, TransferError):
        shutil.rmtree(cache)
        raise
    return cache


def _prepare_export(raw_ledger, ledger_sha256, raw_attribution, attribution_sha256,
                    client_run, private_prefix, build_sha256, objects):
    seeds = _private_rows(raw_ledger, ledger_sha256, client_run, private_prefix)
    receipt = _load_admitted(raw_attribution, attribution_sha256)
    require(isinstance(build_sha256, str) and re.fullmatch(r"[a-f0-9]{64}", build_sha256)
            and type(receipt.get("schema")) is int and receipt["schema"] == 1
            and type(receipt.get("client_run")) is int and receipt["client_run"] == client_run
            and receipt.get("private_prefix") == private_prefix and receipt.get("ledger_sha256") == ledger_sha256
            and receipt.get("build_sha256") == build_sha256, "attribution identity mismatch")
    stores = receipt.get("stores")
    require(isinstance(stores, list) and 0 < len(stores) <= MAX_COUNT, "invalid attributed store count")
    rows = []
    requests = set()
    for entry in stores:
        require(isinstance(entry, dict) and set(entry) ==
                {"request_id", "invocation_sha256", "outcome", "suffix", "sha256", "bytes"},
                "invalid attributed store")
        request_id, invocation = entry["request_id"], entry["invocation_sha256"]
        require(isinstance(request_id, str) and re.fullmatch(r"[A-Za-z0-9_-]{1,128}", request_id)
                and request_id not in requests and isinstance(invocation, str)
                and re.fullmatch(r"[a-f0-9]{64}", invocation) and entry["outcome"] == "stored",
                "store evidence missing or conflicting")
        requests.add(request_id)
        rows.append({key: entry[key] for key in ("suffix", "sha256", "bytes")})
    novel = _object_rows(rows)
    require(not (seeds.keys() & novel.keys()) and isinstance(objects, dict) and objects.keys() == novel.keys(),
            "seed collision or unattributed object")
    expected = seeds | novel
    require(len(expected) <= MAX_COUNT and sum(row["bytes"] for row in expected.values()) <= MAX_TOTAL,
            "private prefix would exceed object budget")
    validated = {}
    for suffix, row in novel.items():
        content = objects[suffix]
        require(type(content) is bytes and len(content) == row["bytes"] and sha256(content) == row["sha256"],
                "attributed object bytes changed")
        validated[suffix] = content
    return seeds, novel, stores, validated


def export_new(store, raw_ledger, ledger_sha256, raw_attribution, attribution_sha256,
               client_run, private_prefix, build_sha256, objects):
    """Export only independently observed successful stores to the private run prefix.

    The caller authenticates the controller's attribution record independently
    of candidate output and binds it to the completed build and copy ledger.
    Pinning bytes is not a substitute for that authentication. Submit detached
    bytes from the controller's snapshot, never candidate-provided paths.
    The private write session and exclusive prefix are caller preconditions.
    Failed or partial exports return no receipt and leave objects to expire.
    """
    seeds, novel, stores, validated = _prepare_export(
        raw_ledger, ledger_sha256, raw_attribution, attribution_sha256,
        client_run, private_prefix, build_sha256, objects,
    )
    expected = seeds | novel

    before = _list(store, private_prefix)
    require(set(before) == {private_prefix + suffix for suffix in seeds}, "private seed set mismatch")
    for suffix, row in sorted(seeds.items()):
        key = private_prefix + suffix
        size, etag = before[key]
        require(size == row["bytes"], "private seed size mismatch")
        _read(store, key, etag, row)
    for suffix, content in sorted(validated.items()):
        _create(store, private_prefix + suffix, novel[suffix], content)

    after = _list(store, private_prefix)
    require(set(after) == {private_prefix + suffix for suffix in expected}
            and all(after[key] == metadata for key, metadata in before.items()),
            "private object set or existing seed identity changed")
    for suffix, row in sorted(expected.items()):
        key = private_prefix + suffix
        size, etag = after[key]
        require(size == row["bytes"], "private listing size mismatch")
        _read(store, key, etag, row)
    require(_list(store, private_prefix) == after, "private prefix changed during export readback")
    return {"schema": 1, "client_run": client_run, "private_prefix": private_prefix,
            "build_sha256": build_sha256, "ledger_sha256": ledger_sha256,
            "attribution_sha256": attribution_sha256, "objects": sorted(stores, key=lambda row: row["suffix"])}
