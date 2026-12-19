import copy
import json
import sys
from pathlib import Path

pinned, override = (json.loads(Path(p).read_text()) for p in sys.argv[1:3])

def package(meta, name):
    p, = [p for p in meta["packages"] if p["name"] == name]
    return p

base = package(pinned, "solidcore")
trial = package(override, "solidcore")
record = package(pinned, "solidcore-record")
assert base["source"].endswith("#b8847093a112c576a5da026969be3a409e37cc39")
assert trial["source"] is None
assert Path(trial["manifest_path"]) == Path(sys.argv[3]) / "crates/solidcore/Cargo.toml"
assert record == package(override, "solidcore-record")
assert record["source"].endswith("#f5e8e9a29e0c9b7cf6c4040a5bc8878382b3c62f")
assert pinned["workspace_members"] == override["workspace_members"]
assert pinned["workspace_default_members"] == override["workspace_default_members"]
assert base["version"] == trial["version"]
assert sorted((p["id"], p) for p in pinned["packages"] if p != base) == sorted(
    (p["id"], p) for p in override["packages"] if p != trial)

def graph(meta, native):
    result = copy.deepcopy(meta["resolve"])
    def normalize(s):
        return "NATIVE" if s == native["id"] else s
    for node in result["nodes"]:
        node["id"] = normalize(node["id"])
        node["dependencies"] = sorted(normalize(d) for d in node["dependencies"])
        for dep in node["deps"]:
            dep["pkg"] = normalize(dep["pkg"])
            dep["dep_kinds"].sort(key=lambda d: json.dumps(d, sort_keys=True))
        node["deps"].sort(key=lambda d: (d["pkg"], d["name"]))
        node["features"].sort()
    result["nodes"].sort(key=lambda n: n["id"])
    return result

assert graph(pinned, base) == graph(override, trial)
print(f'{len(pinned["packages"])} packages; {len(pinned["resolve"]["nodes"])} resolved nodes')
print("All non-native package metadata equal; resolved edges, dependency kinds, and features equal with only native ID normalized")
for p in (base, trial, record):
    print(p["id"], p["source"], p["manifest_path"])
