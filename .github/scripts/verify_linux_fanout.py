"""Check one held Linux tarball input for tar lifecycle, Arch or Flatpak.

The controller binding and tarball SHA-256 are independently trusted values
supplied by the caller, not extracted from the offered handoff. This check
does not establish their origin, approve a release, run a lifecycle, or build
a package. Keep the measured file immutable in an isolated staging directory
until the consumer is done.
"""

import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import stat


_HANDOFF_KIND = "intcad-client-linux-tarball-handoff"
_MAX_METADATA_BYTES = 16 * 1024
_SHA40 = re.compile("[0-9a-f]{40}")
_SHA256 = re.compile("sha256:[0-9a-f]{64}")
_REF = re.compile(r"refs/(?:heads|tags)/[A-Za-z0-9][A-Za-z0-9._/-]*")
_NUMBER = r"(?:0|[1-9][0-9]*)"
_PRERELEASE = rf"(?:{_NUMBER}|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
_VERSION = re.compile(rf"{_NUMBER}\.{_NUMBER}\.{_NUMBER}(?:-{_PRERELEASE}(?:\.{_PRERELEASE})*)?")
_POSITIVE_FIELDS = ("repositoryId", "runId", "runAttempt")
_TEXT_FIELDS = {
    "workflowSha": _SHA40,
    "version": _VERSION,
    "sourceRef": _REF,
    "sourceRevision": _SHA40,
    "sourceTree": _SHA40,
    "lockSha256": _SHA256,
    "qualificationSha256": _SHA256,
    "contractSha256": _SHA256,
}
_BINDING_FIELDS = (*_POSITIVE_FIELDS, *_TEXT_FIELDS)


class IntakeError(ValueError):
    """Local refusal; messages contain no untrusted evidence values."""


def _require(condition, message):
    if not condition:
        raise IntakeError(message)


def _matches(pattern, value):
    return type(value) is str and pattern.fullmatch(value) is not None


def _exact_fields(value, fields):
    return type(value) is dict and set(value) == set(fields)


@contextmanager
def _regular_file(path, label):
    # Do not follow a final symlink or block on a FIFO in downloaded input.
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        _require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode), f"{label} must be a regular file")
        yield stream


def _unique_object(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate field")
    return result


def _read_json(path, label):
    with _regular_file(path, label) as stream:
        data = stream.read(_MAX_METADATA_BYTES + 1)
    _require(len(data) <= _MAX_METADATA_BYTES, f"{label} exceeds metadata size limit")
    try:
        return json.loads(data, object_pairs_hook=_unique_object)
    except (ValueError, RecursionError):
        raise IntakeError(f"invalid {label} JSON") from None


def check_binding(value, label):
    """Validate the release binding shape without granting authority.

    A rehearsal binding adds exactly ``purpose: "rehearsal"``, which is part of
    its canonical digest. An ordinary release binding keeps its exact fields.
    """
    _require(type(value) is dict, f"invalid {label} binding fields")
    fields = set(_BINDING_FIELDS)
    if "purpose" in value:
        _require(value["purpose"] == "rehearsal" and type(value["purpose"]) is str,
                 f"invalid {label} binding field: purpose")
        fields.add("purpose")
    _require(set(value) == fields, f"invalid {label} binding fields")
    for key in _POSITIVE_FIELDS:
        _require(type(value[key]) is int and value[key] > 0, f"invalid {label} binding field: {key}")
    for key, pattern in _TEXT_FIELDS.items():
        _require(_matches(pattern, value[key]), f"invalid {label} binding field: {key}")


def _verify_inputs(binding_path, expected_sha256, handoff_path, tarball_path):
    _require(_matches(_SHA256, expected_sha256), "invalid expected tarball SHA-256")
    expected = _read_json(binding_path, "expected binding")
    check_binding(expected, "expected")
    offered = _read_json(handoff_path, "handoff")
    _require(
        _exact_fields(offered, ("schemaVersion", "kind", "binding", "tarball"))
        and type(offered["schemaVersion"]) is int and offered["schemaVersion"] == 1
        and offered["kind"] == _HANDOFF_KIND,
        "invalid Linux tarball handoff schema",
    )
    binding = offered["binding"]
    check_binding(binding, "handoff")
    for key in _BINDING_FIELDS:
        _require(binding[key] == expected[key], f"binding mismatch: {key}")
    _require(binding.get("purpose") == expected.get("purpose"),
             "binding mismatch: purpose")

    name = f'intcad-{expected["version"]}-linux-x86_64.tar.gz'
    tarball = offered["tarball"]
    _require(_exact_fields(tarball, ("name", "sha256")), "invalid handoff tarball fields")
    _require(tarball["name"] == name, "handoff tarball name is not canonical")
    _require(tarball_path.name == name, "tarball name is not canonical")
    _require(tarball["sha256"] == expected_sha256, "handoff digest does not match expected tarball SHA-256")

    measured = hashlib.sha256()
    with _regular_file(tarball_path, "tarball") as stream:
        first = stream.read(1024 * 1024)
        _require(bool(first), "tarball is empty")
        measured.update(first)
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            measured.update(block)
    _require("sha256:" + measured.hexdigest() == expected_sha256, "tarball bytes do not match expected SHA-256")
    return expected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--consumer", choices=("tar", "arch", "flatpak"), required=True)
    parser.add_argument("--expected-binding", type=Path, required=True)
    parser.add_argument("--expected-sha256", required=True)
    parser.add_argument("--handoff", type=Path, required=True)
    parser.add_argument("--tarball", type=Path, required=True)
    args = parser.parse_args()
    try:
        binding = _verify_inputs(args.expected_binding, args.expected_sha256, args.handoff, args.tarball)
    except IntakeError as error:
        parser.exit(1, f"Fan-out intake refused: {error}\n")
    except OSError:
        parser.exit(1, "Fan-out intake refused: cannot read fan-out inputs\n")
    print(f'PASS: {args.consumer} tarball input verified '
          f'(run {binding["runId"]}/{binding["runAttempt"]}, {args.expected_sha256}); no release authorization.')


if __name__ == "__main__":
    main()
