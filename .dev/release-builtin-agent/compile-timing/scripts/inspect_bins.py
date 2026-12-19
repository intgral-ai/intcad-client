"""Inspect timed-build executables on the VM: size, sha256, PE import DLLs, static-CRT
verdict and INTCAD_BUILD_INFO_V1 records. Read-only; prints JSON.

Usage: python -B inspect_bins.py OUT_ROOT V...
"""
import hashlib, json, struct, sys
from pathlib import Path

MARKER = b"INTCAD_BUILD_INFO_V1\x00"
BANNED = {"vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"}


def pe_imports(path):
    raw = path.read_bytes()
    if raw[:2] != b"MZ":
        raise ValueError("missing DOS header")
    pe = struct.unpack_from("<I", raw, 0x3C)[0]
    if raw[pe:pe + 4] != b"PE\0\0":
        raise ValueError("missing PE signature")
    sections = struct.unpack_from("<H", raw, pe + 6)[0]
    opt_size = struct.unpack_from("<H", raw, pe + 20)[0]
    opt = pe + 24
    magic = struct.unpack_from("<H", raw, opt)[0]
    ddir = opt + (96 if magic == 0x10B else 112 if magic == 0x20B else (_ for _ in ()).throw(ValueError("bad magic")))
    import_rva, import_size = struct.unpack_from("<II", raw, ddir + 8)
    sec = opt + opt_size
    table = []
    for i in range(sections):
        vsize, vaddr, rawsize, rawptr = struct.unpack_from("<IIII", raw, sec + i * 40 + 8)
        table.append((vaddr, vsize or rawsize, rawptr))

    def off(rva):
        for vaddr, vsize, rawptr in table:
            if vaddr <= rva < vaddr + vsize:
                return rawptr + (rva - vaddr)
        raise ValueError("rva outside sections")

    names = []
    if import_rva and import_size:
        p = off(import_rva)
        for _ in range(4096):
            name_rva = struct.unpack_from("<I", raw, p + 12)[0]
            if name_rva == 0:
                break
            q = off(name_rva)
            end = raw.index(b"\0", q)
            names.append(raw[q:end].decode("ascii"))
            p += 20
    return raw, names


def build_info(raw):
    records, start = [], raw.find(MARKER)
    while start != -1:
        end = raw.index(b"\x1e", start + len(MARKER))
        records.append([p.decode("ascii") for p in raw[start + len(MARKER):end].rstrip(b"\x00").split(b"\x00")])
        start = raw.find(MARKER, start + 1)
    return records


def main():
    out = Path(sys.argv[1])
    result = {}
    for v in sys.argv[2:]:
        for name in ("intcad.exe", "intcad-cli.exe"):
            path = out / v / name
            raw, imports = pe_imports(path)
            lower = {i.lower() for i in imports}
            result[f"{v}/{name}"] = {
                "bytes": len(raw),
                "sha256": hashlib.sha256(raw).hexdigest(),
                "imports": sorted(imports),
                "bannedCrtImports": sorted(lower & BANNED),
                "staticCrt": not (lower & BANNED),
                "buildInfoRecords": build_info(raw),
            }
    print(json.dumps(result, indent=1))


if __name__ == "__main__":
    main()
