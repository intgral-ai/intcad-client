"""R4: control-side checks of the two Windows executables from the payload ZIP, on this host.

- windows_crt_imports (main 288df223) on both: every imported and delay-loaded
  DLL, and vc_runtime_imports (must be empty).
- The build-info record (INTCAD_BUILD_INFO_V1, develop #232) in intcad.exe,
  read as build_info.rs's "Reading it" says, and its account digest recomputed
  from the three production values.
- The embedded account values and revision, as R2 checked them.
"""
import hashlib
import io
import json
import zipfile

import r4common as c

import windows_crt_imports as crt

PAYLOAD = c.R4 / "payload/intcad-native-package-payload-windows-2025.zip"
ACCOUNT = ("client_01M8205FBR6WS6BV934T7V0SSD", "https://cuddly-globe-52.authkit.app",
           "https://api-production-02512b4a.up.railway.app")
MARKER = b"INTCAD_BUILD_INFO_V1\x00"


def build_info(raw):
    records = []
    start = raw.find(MARKER)
    while start != -1:
        end = raw.index(b"\x1e", start + len(MARKER))
        body = raw[start + len(MARKER):end]
        assert body.endswith(b"\x00"), "record does not end with NUL before RS"
        pieces = body[:-1].split(b"\x00")
        fields = [piece.decode("ascii").split("=", 1) for piece in pieces]
        records.append({"offset": start, "fields": fields})
        start = raw.find(MARKER, start + 1)
    return records


result = {"payloadZipSha256": c.sha(PAYLOAD.read_bytes()), "binaries": {}}
with zipfile.ZipFile(PAYLOAD) as archive:
    for name in ("intcad.exe", "intcad-cli.exe"):
        raw = archive.read(name)
        imports = crt.dll_imports(io.BytesIO(raw))
        path = c.R4 / "payload" / name
        path.write_bytes(raw)
        vc = crt.vc_runtime_imports(path)
        entry = {"sha256": c.sha(raw), "bytes": len(raw), "imports": imports, "vcRuntimeImports": vc,
                 "importCheck": "PASS" if not vc else "FAIL",
                 "embedded": {value: raw.count(value.encode()) for value in (*ACCOUNT, c.SOURCE_COMMIT)}}
        records = build_info(raw)
        entry["buildInfoRecords"] = records
        result["binaries"][name] = entry

account = hashlib.sha256(b"INTCAD_ACCOUNT_CONFIG_V1\x00" + b"\x00".join(v.encode() for v in ACCOUNT)
                         + b"\x00\x1e").hexdigest()
expected = [["release", "1"], ["version", "0.1.4"], ["commit", c.SOURCE_COMMIT],
            ["date", "2026-12-18"], ["account", "sha256:" + account]]
records = result["binaries"]["intcad.exe"]["buildInfoRecords"]
result["buildInfo"] = {"expected": expected, "records": len(records),
                       "status": "PASS" if len(records) == 1 and records[0]["fields"] == expected else "FAIL"}
result["cliHasNoRecord"] = not result["binaries"]["intcad-cli.exe"]["buildInfoRecords"]
(c.R4 / "evidence/binary-checks.json").write_text(json.dumps(result, indent=1, default=str))
print(json.dumps({k: {kk: vv for kk, vv in v.items() if kk != "imports"} if k == "binaries" else v
                  for k, v in result.items()}, indent=1, default=str)[:4000])
for name, entry in result["binaries"].items():
    print(name, "imports:", entry["imports"])
