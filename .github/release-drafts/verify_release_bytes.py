"""Read back the exact eight Client packages and their transport archives.

The protected caller supplies the current --run-id/--run-attempt, trusted
--expected and --origins metadata with their independent --*-sha256 pins,
and isolated, immutable --packages and --transports directories. Each
directory contains only the expected flat file set. The --contract must
match the independent contract pin. The offered --inventory is untrusted.
Each transport is a ZIP containing exactly its assigned regular package
members at the root, without sidecars. The verifier measures their bytes
without extracting them and checks them against the independent package
digests and the sizes of the verified loose copies.

--expected is JSON with the version, source_sha, run_id, run_attempt,
contract_sha256, qualification_sha256, and assets fields of ExpectedRelease.
Each asset uses the ExpectedAsset field names. --origins maps each transport
basename to its authenticated download runId, runAttempt, and transport
sha256. Obtain the origins and their pin from the trusted fetch boundary,
not from an artifact or by restamping old downloads with the current attempt.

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
from zipfile import BadZipFile, ZipFile, ZIP_DEFLATED, ZIP_STORED
import zlib

from client_release_contract import (
    ExpectedAsset,
    ExpectedRelease,
    ReleaseContractError,
    check_inventory,
    load_contract,
)


MAX_METADATA = 256 * 1024
BLOCK = 1024 * 1024
SHA256 = re.compile(r"sha256:[0-9a-f]{64}")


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


def check_origins(origins, archives, run_id, attempt):
    require(type(origins) is dict and origins.keys() == archives.keys(), "transport origin set mismatch")
    for name, receipt in origins.items():
        require(type(receipt) is dict and receipt.keys() == {"runId", "runAttempt", "sha256"},
                "invalid transport origin fields")
        require(type(receipt["runId"]) is int and type(receipt["runAttempt"]) is int
                and (receipt["runId"], receipt["runAttempt"]) == (run_id, attempt),
                "transport origin run/attempt mismatch")
        require(receipt["sha256"] == archives[name], "transport origin digest mismatch")


def measure(stream):
    digest = hashlib.sha256()
    size = 0
    for block in iter(lambda: stream.read(BLOCK), b""):
        size += len(block)
        digest.update(block)
    return "sha256:" + digest.hexdigest(), size


def check_zip_members(stream, expected):
    try:
        with ZipFile(stream) as archive:
            entries = archive.infolist()
            require(len(entries) == len(expected) and {row.filename for row in entries} == expected.keys(),
                    "transport member set mismatch")
            for row in entries:
                name = row.filename
                require(row.orig_filename == name and not row.is_dir()
                        and stat.S_IFMT(row.external_attr >> 16) in (0, stat.S_IFREG),
                        "transport member must be a regular file")
                require(row.compress_type in (ZIP_STORED, ZIP_DEFLATED) and not row.flag_bits & 1,
                        "unsupported transport ZIP member")
                digest, size = expected[name]
                require(row.file_size == size, f"transport member size mismatch: {name}")
                with archive.open(row) as member:
                    actual, observed_size = measure(member)
                require(observed_size == size, f"transport member size mismatch: {name}")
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


def verify(args):
    release = expected_release(pinned_json(args.expected, args.expected_sha256, "expectation"))
    require((release.run_id, release.run_attempt) == (args.run_id, args.run_attempt),
            "expected run/attempt mismatch")
    contract = load_contract(metadata(args.contract, "contract"))
    check_inventory(contract, metadata(args.inventory, "inventory"), release)

    packages = {row.name: row.sha256 for row in release.assets}
    transports = {row.archive_name: row.archive_sha256 for row in release.assets}
    origins = pinned_json(args.origins, args.origins_sha256, "origin")
    check_origins(origins, transports, args.run_id, args.run_attempt)
    sizes = measure_set(args.packages, packages, "package")
    members = {name: {} for name in transports}
    for row in release.assets:
        members[row.archive_name][row.name] = (row.sha256, sizes[row.name])
    measure_set(args.transports, transports, "transport", zip_members=members)
    return len(packages), len(transports)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("contract", "expected", "inventory", "origins", "packages", "transports"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    for name in ("expected-sha256", "origins-sha256"):
        parser.add_argument(f"--{name}", required=True)
    for name in ("run-id", "run-attempt"):
        parser.add_argument(f"--{name}", type=int, required=True)
    args = parser.parse_args()
    try:
        packages, transports = verify(args)
    except (Blocked, ReleaseContractError) as exc:
        parser.exit(1, f"Release byte readback blocked: {exc}\n")
    except OSError:
        parser.exit(1, "Release byte readback blocked: cannot read local inputs\n")
    except (ValueError, RecursionError):
        parser.exit(1, "Release byte readback blocked: invalid local metadata\n")
    print(f"PASS: {packages} packages and {transports} transports match for "
          f"run {args.run_id}/{args.run_attempt}; no release authorization.")


if __name__ == "__main__":
    main()
