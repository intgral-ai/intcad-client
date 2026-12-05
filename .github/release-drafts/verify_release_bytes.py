"""Read back the exact eight Client packages and their transport archives.

The protected caller supplies the current --repository-id, --run-id and
--run-attempt, and separate --expected, --upload-receipts and --downloads
metadata with independent SHA-256 pins. Use isolated, immutable --packages
and --transports directories containing only the expected flat file sets.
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
It does not fetch or authenticate provenance, validate lifecycle execution,
sign, publish, or grant release authorization.
"""

import argparse
from contextlib import contextmanager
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
)
from release_upload_receipts import ReceiptError, check_receipts


MAX_METADATA = 256 * 1024
BLOCK = 1024 * 1024
SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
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


def pinned_json(path, digest, label):
    require(SHA256.fullmatch(digest), f"invalid {label} digest pin")
    raw = metadata(path, label)
    require("sha256:" + hashlib.sha256(raw).hexdigest() == digest, f"{label} digest mismatch")
    return json.loads(raw, object_pairs_hook=unique_object)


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


def load_expectations(args):
    release = expected_release(pinned_json(args.expected, args.expected_sha256, "expectation"))
    require((release.run_id, release.run_attempt) == (args.run_id, args.run_attempt),
            "expected run/attempt mismatch")
    return release


def verify_release(args, release, receipts):
    """Verify bytes with receipts supplied by an already trusted input channel."""
    contract = load_contract(metadata(args.contract, "contract"))
    check_inventory(contract, metadata(args.inventory, "inventory"), release)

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
    return len(packages), len(transports)


def verify(args):
    release = load_expectations(args)
    receipts = pinned_json(args.upload_receipts, args.upload_receipts_sha256, "upload receipts")
    return verify_release(args, release, receipts)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("contract", "expected", "inventory", "upload-receipts", "downloads", "packages", "transports"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    for name in ("expected-sha256", "upload-receipts-sha256", "downloads-sha256"):
        parser.add_argument(f"--{name}", required=True)
    for name in ("repository-id", "run-id", "run-attempt"):
        parser.add_argument(f"--{name}", type=int, required=True)
    args = parser.parse_args()
    try:
        packages, transports = verify(args)
    except (Blocked, ReceiptError, ReleaseContractError) as exc:
        parser.exit(1, f"Release byte readback blocked: {exc}\n")
    except OSError:
        parser.exit(1, "Release byte readback blocked: cannot read local inputs\n")
    except (ValueError, RecursionError):
        parser.exit(1, "Release byte readback blocked: invalid local metadata\n")
    print(f"PASS: {packages} packages and {transports} transports match for "
          f"run {args.run_id}/{args.run_attempt}; no release authorization.")


if __name__ == "__main__":
    main()
