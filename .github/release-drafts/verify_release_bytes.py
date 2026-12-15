"""Read back the exact eight Client packages, their transport archives and supplemental files.

The protected caller supplies the current --repository-id, --run-id and
--run-attempt, and separate --expected, --upload-receipts and --downloads
metadata with independent SHA-256 pins. Use isolated, immutable --packages
and --transports directories containing only the expected flat file sets,
and a --supplemental directory holding exactly the supplemental files the
contract requires for the released formats: Git's source archive, because the
Flatpak bundles Git, at the size and digest the contract pins.
The --contract must match the independent contract pin. The offered
--inventory is untrusted.
Each transport is a ZIP containing exactly its assigned regular package
members at the root, without sidecars or ZIP64. Streamed entries use a data
descriptor with the ZIP signature marker. The verifier measures member bytes
without extracting them and checks them against the independent package
digests and the sizes of the verified loose copies.

--expected is JSON with the version, source_sha, run_id, run_attempt,
contract_sha256, qualification_sha256, and assets fields of ExpectedRelease.
Each asset uses the ExpectedAsset field names. --upload-receipts is a JSON
array of versioned receipts emitted in the protected upload jobs. --downloads
maps each transport basename to `requestedArtifactId` (the actual ID requested
by the independent download step) and `metadata` (the by-ID REST response).
Get the observations and their pin from the trusted fetch boundary, not from
the artifact. REST metadata does not supply the upload attempt.

Use client_release_formats.v1.json and client_release_contract.py from the
same trusted draft revision (imported unchanged from contract candidate
21cbc73e06a6e99863f79d31efca1e6ea97e9018). This tool only measures local data.
It also validates a pinned historical producer snapshot, a refreshed current
authority selection, and the final freeze/promotion authorization only after
the exact-eight bytes pass. It does not fetch or authenticate provenance,
check current artifact availability online, validate lifecycle execution,
rebuild, sign, publish, or grant release authorization.
"""

import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import struct
from zipfile import BadZipFile, ZipFile, ZIP_DEFLATED, ZIP_STORED
import zlib

from client_release_contract import (
    ExpectedAsset,
    ExpectedRelease,
    ReleaseContractError,
    check_inventory,
    load_contract,
    required_supplemental,
)
from release_upload_receipts import ReceiptError, check_receipts


MAX_METADATA = 256 * 1024
BLOCK = 1024 * 1024
SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
GIT_SHA = re.compile(r"[0-9a-f]{40}")
TIMESTAMP = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z")
PRODUCER_KIND = "intcad-client-release-producer"
PRODUCER_FIELDS = {
    "schemaVersion", "kind", "repositoryId", "runId", "runAttempt", "workflowSha",
    "capturedAt", "expiresAt", "schedulerSha256",
}
AUTHORITY_KIND = "intcad-client-release-promotion-authority"
AUTHORITY_FIELDS = {
    "schemaVersion", "kind", "refreshedAt", "expiresAt", "decision", "activePromotionSha256",
}
DECISION_FIELDS = {"repositoryId", "workflowRef", "workflowSha", "runId", "runAttempt"}
PROMOTION_KIND = "intcad-client-release-promotion-authorization"
PROMOTION_FIELDS = {
    "schemaVersion", "kind", "decidedAt", "expiresAt", "revoked",
    "producer", "decision", "candidate", "approvals", "formats",
}
CONTEXT_FIELDS = {"repositoryId", "runId", "runAttempt", "workflowSha"}
CANDIDATE_FIELDS = {
    "version", "sourceRef", "sourceRevision", "sourceTree", "lockSha256",
    "engineRevision", "bindingSha256", "expectedSha256",
}
APPROVAL_FIELDS = {"qualificationSha256", "contractSha256"}
WORKFLOW_REF = re.compile(
    r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+/\.github/workflows/[A-Za-z0-9_.-]+"
    r"@refs/(?:heads|tags)/[A-Za-z0-9._/-]+"
)
LOCAL_ZIP_HEADER = struct.Struct("<4s5H3I2H")
ZIP_DESCRIPTOR = struct.Struct("<4s3I")


class Blocked(ValueError):
    """Byte readback cannot establish a required check."""


def require(condition, message):
    if not condition:
        raise Blocked(message)


@contextmanager
def regular(path, label, dir_fd=None):
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=dir_fd)
    except OSError:
        raise Blocked(f"cannot open {label} file") from None
    try:
        info = os.fstat(fd)
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1,
                f"{label} must be a regular file with exactly one link")
        with os.fdopen(fd, "rb", closefd=False) as stream:
            yield stream
    finally:
        os.close(fd)


def metadata(path, label):
    with regular(path, label) as stream:
        raw = stream.read(MAX_METADATA + 1)
    require(len(raw) <= MAX_METADATA, f"{label} exceeds metadata limit")
    return raw


def unique_object(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs), "duplicate metadata key")
    return result


def pinned_bytes(path, digest, label):
    require(SHA256.fullmatch(digest), f"invalid {label} digest pin")
    raw = metadata(path, label)
    require("sha256:" + hashlib.sha256(raw).hexdigest() == digest, f"{label} digest mismatch")
    return raw


def pinned_json(path, digest, label):
    return json.loads(pinned_bytes(path, digest, label), object_pairs_hook=unique_object)


def _prefixed_digest(value):
    return type(value) is str and SHA256.fullmatch(value) is not None


def _positive_int(value):
    return type(value) is int and 0 < value < 10**20


def _promotion_time(value, label):
    require(type(value) is str and TIMESTAMP.fullmatch(value) is not None, f"invalid {label}")
    try:
        return datetime.fromisoformat(value[:-1] + "+00:00")
    except ValueError:
        raise Blocked(f"invalid {label}") from None


def _clock(now):
    current = now if now is not None else datetime.now(timezone.utc)
    require(type(current) is datetime and current.utcoffset() is not None, "invalid promotion clock")
    return current


def _decision(value):
    require(type(value) is dict and value.keys() == DECISION_FIELDS,
            "invalid promotion decision fields")
    require(all(_positive_int(value[key]) for key in ("repositoryId", "runId", "runAttempt"))
            and type(value["workflowRef"]) is str
            and WORKFLOW_REF.fullmatch(value["workflowRef"]) is not None
            and type(value["workflowSha"]) is str
            and GIT_SHA.fullmatch(value["workflowSha"]) is not None,
            "invalid promotion decision fields")


def check_producer_snapshot(record, *, now=None):
    """Return the historical producer context from a pinned snapshot record.

    The accepted producer run must be its first attempt. This is a property of
    the historical release run, not of the later promotion decision context.
    """
    require(type(record) is dict and record.keys() == PRODUCER_FIELDS,
            "invalid producer snapshot fields")
    require(type(record["schemaVersion"]) is int and record["schemaVersion"] == 1
            and record["kind"] == PRODUCER_KIND, "invalid producer snapshot schema")
    require(all(_positive_int(record[key]) for key in ("repositoryId", "runId", "runAttempt"))
            and type(record["workflowSha"]) is str
            and GIT_SHA.fullmatch(record["workflowSha"]) is not None,
            "invalid producer snapshot identity")
    require(record["runAttempt"] == 1,
            "historical producer run attempt must be the first attempt")
    require(_prefixed_digest(record["schedulerSha256"]),
            "invalid producer snapshot scheduler digest")
    captured = _promotion_time(record["capturedAt"], "producer snapshot capture time")
    expires = _promotion_time(record["expiresAt"], "producer snapshot expiry time")
    current_time = _clock(now)
    require(captured < expires, "invalid producer snapshot window")
    require(captured <= current_time, "producer snapshot capture time is in the future")
    require(current_time < expires, "producer snapshot has expired")
    return {key: record[key] for key in CONTEXT_FIELDS}


def check_promotion_authority(record, *, decision, now=None):
    """Return the active authorization pin from a refreshed current control."""
    require(type(record) is dict and record.keys() == AUTHORITY_FIELDS,
            "invalid promotion authority fields")
    require(type(record["schemaVersion"]) is int and record["schemaVersion"] == 1
            and record["kind"] == AUTHORITY_KIND, "invalid promotion authority schema")
    refreshed = _promotion_time(record["refreshedAt"], "promotion authority refresh time")
    expires = _promotion_time(record["expiresAt"], "promotion authority expiry time")
    current_time = _clock(now)
    require(refreshed < expires, "invalid promotion authority window")
    require(refreshed <= current_time, "promotion authority refresh time is in the future")
    require(current_time < expires, "promotion authority has expired")
    _decision(record["decision"])
    require(record["decision"] == decision,
            "promotion authority decision differs from the current decision")
    require(_prefixed_digest(record["activePromotionSha256"]),
            "invalid promotion authority active selection")
    return record["activePromotionSha256"]


def check_promotion(record, *, producer_context, decision, frozen, binding, release, controller,
                    evidence, now=None):
    """Refuse a freeze/promotion authorization that is missing, stale or changed.

    The record must arrive through a separately pinned control channel outside
    the offered stage, selected by the current authority record. Its producer
    is the historical accepted run; its decision is the current final-decision
    context. This binds the authorization to the already verified exact-eight
    bytes and the current frozen Client, Engine and qualification context. Each
    formats entry repeats the protected job's independently approved per-format
    tool/rights/staging/lifecycle dossier digest, so seven formats cannot roll
    forward. It grants no signing, publication or release authorization.
    """
    require(type(record) is dict and record.keys() == PROMOTION_FIELDS,
            "invalid promotion authorization fields")
    require(type(record["schemaVersion"]) is int and record["schemaVersion"] == 1
            and record["kind"] == PROMOTION_KIND, "invalid promotion authorization schema")
    require(type(record["revoked"]) is bool and record["revoked"] is False,
            "release promotion authorization is revoked")
    decided = _promotion_time(record["decidedAt"], "promotion decision time")
    expires = _promotion_time(record["expiresAt"], "promotion expiry time")
    current_time = _clock(now)
    require(decided < expires, "invalid promotion decision window")
    require(decided <= current_time, "promotion decision time is in the future")
    require(current_time < expires, "promotion authorization has expired")

    _decision(record["decision"])
    require(record["decision"] == decision,
            "promotion authorization decision differs from the current decision")

    producer = record["producer"]
    require(type(producer) is dict and producer.keys() == CONTEXT_FIELDS,
            "invalid promotion producer fields")
    require(all(_positive_int(producer[key]) for key in ("repositoryId", "runId", "runAttempt"))
            and type(producer["workflowSha"]) is str
            and GIT_SHA.fullmatch(producer["workflowSha"]) is not None,
            "invalid promotion producer fields")
    require(producer["repositoryId"] == producer_context["repositoryId"] == binding["repositoryId"]
            and producer["runId"] == producer_context["runId"] == release.run_id
            and producer["runAttempt"] == producer_context["runAttempt"] == release.run_attempt,
            "promotion producer differs from the historical release run")
    require(producer["workflowSha"] == producer_context["workflowSha"]
            == controller["workflowSha"] == binding["workflowSha"],
            "promotion producer workflow differs")

    candidate = record["candidate"]
    require(type(candidate) is dict and candidate.keys() == CANDIDATE_FIELDS,
            "invalid promotion candidate fields")
    require(type(candidate["version"]) is str and type(candidate["sourceRef"]) is str
            and all(type(candidate[key]) is str and GIT_SHA.fullmatch(candidate[key]) is not None
                    for key in ("sourceRevision", "sourceTree", "engineRevision"))
            and all(_prefixed_digest(candidate[key])
                    for key in ("lockSha256", "bindingSha256", "expectedSha256")),
            "invalid promotion candidate fields")
    require(candidate["version"] == binding["version"] == release.version,
            "promotion candidate version differs from the release")
    require(candidate["sourceRef"] == binding["sourceRef"],
            "promotion candidate source ref differs from the admission binding")
    require(candidate["sourceRevision"] == binding["sourceRevision"] == release.source_sha,
            "promotion candidate source revision differs from the frozen release")
    require(candidate["sourceRevision"] == frozen["sourceRevision"],
            "current frozen source revision differs")
    require(candidate["sourceTree"] == binding["sourceTree"],
            "promotion candidate source tree differs from the frozen release")
    require(candidate["sourceTree"] == frozen["sourceTree"],
            "current frozen source tree differs")
    require(candidate["lockSha256"] == binding["lockSha256"],
            "promotion candidate lock differs from the frozen release")
    require(candidate["lockSha256"] == frozen["lockSha256"],
            "current frozen lock differs")
    require(candidate["engineRevision"] == frozen["engineRevision"],
            "current frozen Engine differs")
    require(candidate["bindingSha256"] == controller["bindingSha256"],
            "promotion candidate binding differs from the controller")
    require(candidate["expectedSha256"] == controller["expectedSha256"],
            "promotion candidate expectations differ from the controller")

    approvals = record["approvals"]
    require(type(approvals) is dict and approvals.keys() == APPROVAL_FIELDS,
            "invalid promotion approval fields")
    require(all(_prefixed_digest(approvals[key]) for key in APPROVAL_FIELDS),
            "invalid promotion approval fields")
    require(approvals["qualificationSha256"] == binding["qualificationSha256"]
            == release.qualification_sha256,
            "promotion qualification differs from the admission binding")
    require(approvals["qualificationSha256"] == frozen["qualificationSha256"],
            "current frozen qualification differs")
    require(approvals["contractSha256"] == binding["contractSha256"] == release.contract_sha256,
            "promotion contract differs from the release expectations")

    formats = record["formats"]
    require(type(formats) is dict and formats.keys() == evidence.keys()
            and len(formats) == 8,
            "promotion authorization must cover exactly eight formats")
    for job, digest in evidence.items():
        row = formats[job]
        require(type(row) is dict and row.keys() == {"evidenceSha256"}
                and _prefixed_digest(row["evidenceSha256"])
                and row["evidenceSha256"] == digest,
                f"promotion format evidence differs: {job}")


def expected_release(raw):
    require(type(raw) is dict and type(raw.get("assets")) is list,
            "invalid independent expectations")
    try:
        return ExpectedRelease(**(raw | {"assets": tuple(ExpectedAsset(**row) for row in raw["assets"])}))
    except TypeError:
        raise Blocked("invalid independent expectation fields") from None


def measure(stream):
    digest = hashlib.sha256()
    size = 0
    for block in iter(lambda: stream.read(BLOCK), b""):
        size += len(block)
        digest.update(block)
    return "sha256:" + digest.hexdigest(), size


def measure_payload(stream, compressed_size, method, expected_size):
    """Measure a bounded ZIP member stream, including its real end."""
    require(method in (ZIP_STORED, ZIP_DEFLATED), "unsupported transport ZIP member")
    decoder = zlib.decompressobj(-zlib.MAX_WBITS) if method == ZIP_DEFLATED else None
    digest, crc, size = hashlib.sha256(), 0, 0
    remaining, pending = compressed_size, b""
    while remaining or pending or (decoder is not None and not decoder.eof):
        if not pending and remaining:
            count = min(remaining, BLOCK)
            pending = stream.read(count)
            require(len(pending) == count, "incomplete transport ZIP stream")
            remaining -= count
        if decoder is None:
            data, pending = pending, b""
        else:
            data = decoder.decompress(pending, min(BLOCK, expected_size - size + 1))
            require(pending or data or decoder.eof, "incomplete transport ZIP stream")
            pending = decoder.unconsumed_tail
            require(not (decoder.unused_data or (decoder.eof and (remaining or pending))),
                    "trailing transport ZIP stream data")
        size += len(data)
        require(size <= expected_size, "transport member size mismatch")
        digest.update(data)
        crc = zlib.crc32(data, crc)
    require(size == expected_size, "transport member size mismatch")
    return "sha256:" + digest.hexdigest(), crc


def read_local_header(stream, row):
    """Check local metadata against the central record and seek to its payload."""
    stream.seek(row.header_offset)
    header = stream.read(LOCAL_ZIP_HEADER.size)
    require(len(header) == LOCAL_ZIP_HEADER.size, "incomplete transport ZIP header")
    signature, version, flags, method, _, _, crc, compressed, size, names, extra = LOCAL_ZIP_HEADER.unpack(header)
    require((signature, flags, method) == (b"PK\x03\x04", row.flag_bits, row.compress_type),
            "inconsistent transport ZIP header")
    require(max(version, row.extract_version) < 45
            and max(row.compress_size, row.file_size) < 0xFFFFFFFF, "unsupported ZIP64 transport member")
    has_descriptor = bool(flags & 8)
    local = (crc, compressed, size)
    central = (row.CRC, row.compress_size, row.file_size)
    require(local == central or (has_descriptor and local == (0, 0, 0)),
            "inconsistent transport ZIP header")
    stream.seek(names + extra, os.SEEK_CUR)
    return has_descriptor


def check_zip_members(stream, expected):
    try:
        with ZipFile(stream) as archive:
            entries = archive.infolist()
            require(len(entries) == len(expected) and {row.filename for row in entries} == expected.keys(),
                    "transport member set mismatch")
            for row in entries:
                name = row.filename
                require(row.orig_filename == name and not row.is_dir() and not (row.external_attr & 0x18)
                        and stat.S_IFMT(row.external_attr >> 16) in (0, stat.S_IFREG),
                        "transport member must be a regular file")
                require(row.compress_type in (ZIP_STORED, ZIP_DEFLATED) and not row.flag_bits & 1,
                        "unsupported transport ZIP member")
                digest, size = expected[name]
                require(row.file_size == size, f"transport member size mismatch: {name}")
                # Use zipfile to validate the local name and entry bounds, but
                # not to measure bytes: ZipExtFile stops at a header's size.
                with archive.open(row):
                    pass
                has_descriptor = read_local_header(stream, row)
                actual, crc = measure_payload(stream, row.compress_size, row.compress_type, size)
                if has_descriptor:
                    descriptor = ZIP_DESCRIPTOR.pack(b"PK\x07\x08", row.CRC, row.compress_size, row.file_size)
                    require(stream.read(len(descriptor)) == descriptor, "inconsistent transport ZIP descriptor")
                require(crc == row.CRC, f"transport member CRC mismatch: {name}")
                require(actual == digest, f"transport member digest mismatch: {name}")
    except (BadZipFile, EOFError, RuntimeError, zlib.error):
        raise Blocked("invalid transport ZIP") from None


def measure_set(folder, expected, label, *, zip_members=None):
    sizes = {}
    directory = os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        require(set(os.listdir(directory)) == expected.keys(), f"{label} file set mismatch")
        for name, digest in expected.items():
            with regular(name, label, dir_fd=directory) as stream:
                actual, sizes[name] = measure(stream)
                require(actual == digest, f"{label} digest mismatch: {name}")
                if zip_members is not None:
                    stream.seek(0)
                    check_zip_members(stream, zip_members[name])
    finally:
        os.close(directory)
    return sizes


def verify_supplemental(folder, contract, formats):
    """Require exactly the contract's supplemental files of ``formats``, by digest and size.

    The Flatpak's release must carry Git's source archive, and a release
    without the Flatpak must not carry it.
    """
    files = required_supplemental(contract, set(formats))
    sizes = measure_set(folder, {name: row.sha256 for name, row in files.items()}, "supplemental")
    for name, row in files.items():
        require(sizes[name] == row.bytes, f"supplemental size mismatch: {name}")
    return len(files)


def load_expectations(args):
    release = expected_release(pinned_json(args.expected, args.expected_sha256, "expectation"))
    require((release.run_id, release.run_attempt) == (args.run_id, args.run_attempt),
            "expected run/attempt mismatch")
    return release


def verify_release(args, release, receipts):
    """Verify bytes with receipts supplied by an already trusted input channel."""
    contract = load_contract(metadata(args.contract, "contract"))
    check_inventory(contract, metadata(args.inventory, "inventory"), release)
    supplemental = verify_supplemental(args.supplemental, contract,
                                       {row.format for row in release.assets})

    packages = {row.name: row.sha256 for row in release.assets}
    transports = {row.archive_name: row.archive_sha256 for row in release.assets}
    downloads = pinned_json(args.downloads, args.downloads_sha256, "downloads")
    check_receipts(receipts, downloads, transports, repository_id=args.repository_id,
                   run_id=args.run_id, attempt=args.run_attempt)
    sizes = measure_set(args.packages, packages, "package")
    members = {name: {} for name in transports}
    for row in release.assets:
        members[row.archive_name][row.name] = (row.sha256, sizes[row.name])
    measure_set(args.transports, transports, "transport", zip_members=members)
    return len(packages), len(transports), supplemental


def verify(args):
    release = load_expectations(args)
    receipts = pinned_json(args.upload_receipts, args.upload_receipts_sha256, "upload receipts")
    return verify_release(args, release, receipts)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("contract", "expected", "inventory", "upload-receipts", "downloads", "packages",
                 "transports", "supplemental"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    for name in ("expected-sha256", "upload-receipts-sha256", "downloads-sha256"):
        parser.add_argument(f"--{name}", required=True)
    for name in ("repository-id", "run-id", "run-attempt"):
        parser.add_argument(f"--{name}", type=int, required=True)
    args = parser.parse_args()
    try:
        packages, transports, supplemental = verify(args)
    except (Blocked, ReceiptError, ReleaseContractError) as exc:
        parser.exit(1, f"Release byte readback blocked: {exc}\n")
    except OSError:
        parser.exit(1, "Release byte readback blocked: cannot read local inputs\n")
    except (ValueError, RecursionError):
        parser.exit(1, "Release byte readback blocked: invalid local metadata\n")
    print(f"PASS: {packages} packages, {transports} transports and {supplemental} "
          f"supplemental file{'' if supplemental == 1 else 's'} match for "
          f"run {args.run_id}/{args.run_attempt}; no release authorization.")


if __name__ == "__main__":
    main()
