"""Private Linux construction. Run with python3 -I; see README.md."""
import argparse
import base64
import ctypes
import errno
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import stat
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
DESKTOP = HERE.parents[2]
TARGET = "x86_64-unknown-linux-gnu"
manifest = (HERE / "inputs.json").read_bytes()
if hashlib.sha256(manifest).hexdigest() != "c58e783ab77369dee7fc93efd2e2229d2e971fa7242b6c9766ddf836ee4309ed":
    raise SystemExit("input manifest drift")
PINS = json.loads(manifest)
WORKER = {
    "worker.sh": "06ff1279d3170e88e94775d1fc4c7ce1b1806365951689eae3cdf1610f48f965",
    "gate.mjs": "bb30b7d7497865bca0d6290e2f1ea1d702f107372f1310a5cad64e240eaa9fc5",
}
STANDIN = "node_modules/@mastra/core/dist/ee-iTj2bRDt-By_B9ngH.js"
SYSTEM_PATH = "/run/current-system/sw/bin:/usr/bin:/bin"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def copy_checked(src, dest, digest, algorithm="sha256", mode=None):
    require(src.resolve(strict=True) == src and src.is_file(), f"not a canonical regular file: {src}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with src.open("rb") as source, dest.open("xb") as copied:
        if mode:
            require(stat.S_IMODE(os.fstat(source.fileno()).st_mode) == int(mode, 8),
                    f"source mode mismatch: {src}")
        shutil.copyfileobj(source, copied)
    with dest.open("rb") as copied:
        require(hashlib.file_digest(copied, algorithm).hexdigest() == digest, f"digest mismatch: {src}")
    dest.chmod(int(mode or "644", 8))


def snapshot(args, inputs):
    for name, digest in WORKER.items():
        copy_checked(HERE / name, inputs / name, digest)
    for name, folder in [("npm.tgz", args.npm_dir), ("node", args.node_dir)]:
        copy_checked(folder / name, inputs / name, PINS[name])
    (inputs / "node").chmod(0o755)
    for path, pin in PINS["source"].items():
        dest = inputs / "src" / path
        copy_checked(DESKTOP / path, dest, pin["sha256"], mode=pin["mode"])
        if "donor" in pin:
            lines = dest.read_bytes().splitlines(keepends=True)
            require(all(line.startswith(b"//") for line in lines[5:]), "invalid archive framing")
            restored = lines[0] + b"".join(line[2:] for line in lines[5:])
            require(hashlib.sha256(restored).hexdigest() == pin["donor"], "donor digest mismatch")
            dest.write_bytes(restored)

    lock = inputs / "src/packages/mastra-runtime/agent-package/package-lock.json"
    archives = {base64.b64decode(p["integrity"].removeprefix("sha512-"), validate=True).hex()
                for path, p in json.loads(lock.read_text())["packages"].items() if path}
    available = []
    for h in sorted(archives):
        rel = Path("_cacache/content-v2/sha512") / h[:2] / h[2:4] / h[4:]
        src = args.cache_dir / rel
        if src.exists():
            copy_checked(src, inputs / "cache" / rel, h, "sha512")
            available.append(h)
    require(hashlib.sha256("\n".join(available).encode()).hexdigest() == PINS["archive_set"],
            "different Linux offline archive set")


def expected_files(index, snapshot_path):
    copy_checked(index, snapshot_path, PINS["retained_index"])
    expected = {}
    for line in snapshot_path.read_text().splitlines():
        path, _, digest = line.split("\t")
        expected[path] = digest
    expected["node"] = PINS["node"]
    for path, pin in PINS["source"].items():
        for prefix, destination in [
            ("packages/mastra-runtime/agent/", "agent/"),
            ("packages/mastra-runtime/agent-skills/", "skills/context-skills/"),
            ("skills/", "skills/modelling-skills/"),
            ("packaging/mastra/NODE-LICENSE.txt", "licenses/NODE-LICENSE.txt"),
        ]:
            if path.startswith(prefix):
                expected[destination + path[len(prefix):]] = pin["sha256"]
    # Hash these for independent semantic/notice review. None is not approval.
    for path in (STANDIN, "agent.json", "licenses/THIRD-PARTY-LICENSES.txt",
                 "skills/context-skills/skill-set.json", "skills/modelling-skills/skill-set.json"):
        require(path not in expected, "generated path overlaps verbatim bytes")
        expected[path] = None
    return expected


def readback(root, expected):
    require(stat.S_ISDIR(root.lstat().st_mode), "unexpected payload root type")
    receipt, seen = {}, set()

    def visit(path):
        key = path.relative_to(root).as_posix()
        st = path.lstat()
        require(stat.S_ISDIR(st.st_mode) or (stat.S_ISREG(st.st_mode) and st.st_nlink == 1),
                f"unexpected entry type: {key}")
        mode = stat.S_IMODE(st.st_mode)
        require(not mode & 0o7022, f"unsafe mode: {key}")
        if stat.S_ISDIR(st.st_mode):
            receipt[key] = {"type": "directory", "mode": oct(mode)}
            for child in sorted(path.iterdir()):
                visit(child)
            return
        require(key in expected, f"unexpected file: {key}")
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        require(expected[key] in (None, digest), f"payload digest mismatch: {key}")
        if key == STANDIN:
            require(digest != "f5e4c704bc4fe05043a038fd49c2bdd438995ca33c635698c1e465d02c96a4cb",
                    "original enterprise chunk retained")
        seen.add(key)
        receipt[key] = {"type": "file", "mode": oct(mode), "size": st.st_size, "sha256": digest}
    visit(root)
    require(seen == set(expected), f"missing files: {sorted(set(expected) - seen)[:5]}")
    return receipt


def publish(staged, destination):
    """A single Linux directory rename. Never replace even an empty directory."""
    libc = ctypes.CDLL(None, use_errno=True)
    rename = getattr(libc, "renameat2", None)
    if rename is None:
        raise OSError(errno.ENOSYS, "atomic no-replace rename unavailable")
    rename.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint]
    rename.restype = ctypes.c_int
    at_fdcwd, rename_noreplace = -100, 1
    if rename(at_fdcwd, os.fsencode(staged), at_fdcwd, os.fsencode(destination), rename_noreplace) != 0:
        err = ctypes.get_errno()
        raise OSError(err, os.strerror(err), str(destination))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["probe", "build"])
    parser.add_argument("--target", choices=[TARGET], required=True)
    for name in ["node-dir", "npm-dir", "cache-dir"]:
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--retained-index", type=Path)
    args = parser.parse_args()
    out = args.output
    require(platform.system() == "Linux" and platform.machine() == "x86_64" and os.getuid() != 0,
            "requires an unprivileged Linux x86_64 host")
    require((out is not None) == (args.action == "build"), "only build requires --output")
    if out is not None:
        require(out == out.resolve() and not os.path.lexists(out) and out.parent.is_dir()
                and out.parent.stat().st_uid == os.getuid() and out.parent.stat().st_mode & 0o077 == 0,
                "output requires a fresh canonical path under an owned private directory")
    # Local trusted rootless Podman, never a selected remote or caller-supplied entrypoint.
    env = {k: os.environ[k] for k in ("HOME", "XDG_RUNTIME_DIR") if k in os.environ}
    env["PATH"] = SYSTEM_PATH
    podman = [shutil.which("podman", path=SYSTEM_PATH) or "/usr/bin/podman", "--remote=false"]
    rootless = subprocess.check_output([*podman, "info", "--format", "{{.Host.Security.Rootless}}"], env=env)
    require(rootless.strip() == b"true", "requires rootless isolation")
    with tempfile.TemporaryDirectory(dir=out.parent if out else None) as scratch:
        scratch = Path(scratch)
        require(":" not in str(scratch) and scratch == scratch.resolve(), "invalid private mount path")
        inputs, spool = scratch / "inputs", scratch / "spool"
        spool.mkdir()
        snapshot(args, inputs)
        if out:
            require(args.retained_index, "build requires --retained-index")
            expected = expected_files(args.retained_index, scratch / "retained.tsv")
        namespaces = ",".join(str(os.stat("/proc/self/ns/" + n).st_ino)
                              for n in ["mnt", "user", "net", "ipc", "pid", "uts", "cgroup"])
        subprocess.run([
            *podman, "run", "--rm", "--pull=never", "--network=none", "--ipc=private",
            "--uts=private", "--pid=private", "--cgroupns=private", "--userns=keep-id",
            "--read-only", "--cap-drop=all", "--security-opt=no-new-privileges",
            "--no-hosts", "--http-proxy=false", "--volume", f"{inputs}:/inputs:ro",
            "--volume", f"{spool}:/spool:rw", "--entrypoint=/usr/bin/env", PINS["image"],
            "-i", "PATH=/tmp/bin:/usr/bin:/bin", "HOME=/tmp/home", "npm_config_offline=true",
            "npm_config_cache=/tmp/cache", "npm_config_ignore_scripts=true",
            "npm_config_update_notifier=false", "/bin/sh", "/inputs/worker.sh", namespaces, args.action,
        ], check=True, env=env, stdin=subprocess.DEVNULL)
        copy_checked(spool / "probe-ms.js", scratch / "fixture-witness",
                     "e5f0b6a946a9b2b356a28557728410717df54ea2f599edb619f9839df6b7b0e9")
        if out:
            require({p.name for p in spool.iterdir()} == {"probe-ms.js", "mastra-agent"},
                    "unexpected producer output")
            evidence = readback(spool / "mastra-agent", expected)
            # Neither the index nor receipt nor requested path was mounted into the container.
            staged = scratch / "quarantine"
            staged.mkdir(mode=0o700)
            (spool / "mastra-agent").rename(staged / "mastra-agent")
            receipt = staged / "private-readback.json"
            serialized = json.dumps(evidence, sort_keys=True) + "\n"
            receipt.write_text(serialized, encoding="utf-8")
            require(receipt.read_bytes() == serialized.encode("utf-8"), "incomplete quarantine receipt")
            publish(staged, out)
            print("Quarantined for independent readback:", out)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError) as exc:
        raise SystemExit(str(exc))
