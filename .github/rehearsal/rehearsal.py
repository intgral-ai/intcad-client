"""Local-only byte checks for the disposable synthetic Actions workflow."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re


FORMATS = {
    "msi": "msi", "dmg": "dmg", "deb": "deb", "rpm": "rpm",
    "appimage": "AppImage", "tar": "tar.gz", "arch": "pkg.tar.zst", "flatpak": "flatpak",
}
KIND = "private-synthetic-rehearsal"
MAX_PACKAGE = 32 << 20


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def unique(pairs):
    record = dict(pairs)
    require(len(record) == len(pairs), "duplicate receipt field")
    return record


def context_check(context):
    require(set(context) == {"run", "attempt", "sha"}, "invalid runner context")
    require(re.fullmatch(r"[1-9][0-9]{0,19}", context["run"])
            and context["attempt"] == "1"
            and re.fullmatch(r"[0-9a-f]{40}", context["sha"]), "not a bound first-attempt run")


def digest_ok(digest):
    return type(digest) is str and re.fullmatch(r"[0-9a-f]{64}", digest) is not None


def file_size(path, limit):
    require(path.is_file() and not path.is_symlink(), f"expected regular fixture file: {path.name}")
    size = path.stat().st_size
    require(0 < size <= limit, f"unexpected fixture size: {path.name}")
    return size


def file_sha(path):
    file_size(path, MAX_PACKAGE)
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def receipt_for(directory, fmt, context, input_sha):
    context_check(context)
    require(digest_ok(input_sha), "invalid input SHA-256")
    name = f"fixture.{FORMATS[fmt]}"
    obj = directory / name
    return {
        "kind": KIND, **context, "format": fmt, "file": name,
        "size": file_size(obj, MAX_PACKAGE), "sha256": file_sha(obj), "input_sha256": input_sha,
    }


def verify(root, context, seed_sha, tar_sha):
    context_check(context)
    require(digest_ok(seed_sha) and digest_ok(tar_sha), "missing upstream pins")
    names = {
        f"synthetic-{context['run']}-{context['attempt']}-{fmt}": fmt for fmt in FORMATS
    }
    require(set(p.name for p in root.iterdir()) == names.keys(), "artifact set is not exact-eight")
    result = {}
    for name, fmt in names.items():
        directory = root / name
        require(directory.is_dir() and not directory.is_symlink(), f"invalid artifact directory: {fmt}")
        filename = f"fixture.{FORMATS[fmt]}"
        require({p.name for p in directory.iterdir()} == {filename, "receipt.json"},
                f"unexpected artifact members: {fmt}")
        receipt_path = directory / "receipt.json"
        file_size(receipt_path, 4096)
        receipt = json.loads(receipt_path.read_text(encoding="utf-8"), object_pairs_hook=unique)
        expected = receipt_for(directory, fmt, context, tar_sha if fmt in ("arch", "flatpak") else seed_sha)
        require(type(receipt) is dict and type(receipt.get("size")) is int and receipt == expected,
                f"synthetic receipt or bytes mismatch: {fmt}")
        if fmt == "tar":
            require(receipt["sha256"] == tar_sha, "tar differs from independent fan-out pin")
        result[fmt] = receipt
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    seed = commands.add_parser("seed")
    seed.add_argument("directory", type=Path)
    check = commands.add_parser("check")
    check.add_argument("path", type=Path)
    check.add_argument("sha256")
    record = commands.add_parser("record")
    record.add_argument("format", choices=FORMATS)
    record.add_argument("directory", type=Path)
    record.add_argument("input_sha256")
    aggregate = commands.add_parser("verify")
    aggregate.add_argument("directory", type=Path)
    aggregate.add_argument("seed_sha256")
    aggregate.add_argument("tar_sha256")
    args = parser.parse_args()
    context = {k: os.environ.get(v, "") for k, v in (
        ("run", "GITHUB_RUN_ID"), ("attempt", "GITHUB_RUN_ATTEMPT"), ("sha", "GITHUB_SHA"),
    )}
    try:
        context_check(context)
        if args.command == "seed":
            args.directory.mkdir(parents=True, exist_ok=True)
            path = args.directory / "payload.txt"
            path.write_bytes(f"INT-1501 synthetic only: run {context['run']}/1 {context['sha']}\n".encode())
            print(file_sha(path))
        elif args.command == "check":
            require(digest_ok(args.sha256) and file_sha(args.path) == args.sha256, "upstream input mismatch")
        elif args.command == "record":
            value = receipt_for(args.directory, args.format, context, args.input_sha256)
            (args.directory / "receipt.json").write_text(json.dumps(value) + "\n", encoding="utf-8")
            print(value["sha256"])
        else:
            value = verify(args.directory, context, args.seed_sha256, args.tar_sha256)
            print("PASS: 8/8 synthetic artifacts; no release authorization.")
            for fmt, row in value.items():
                print(f"{fmt}: {row['size']} bytes, SHA-256 {row['sha256']}")
    except (OSError, ValueError, RecursionError) as exc:
        parser.exit(1, f"Synthetic rehearsal blocked: {exc}\n")


if __name__ == "__main__":
    main()
