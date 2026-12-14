#!/usr/bin/env python3
"""Write MASTRA-AGENT-THIRD-PARTY-LICENSES.txt for Intcad's built-in agent.

The input is one or more agent folders made by
`desktop/packages/mastra-runtime/scripts/agent-package.mjs` (each has
`agent.json` and `node_modules/`). With one folder the file describes that
target; with several it describes their union and says which packages are
carried only for some targets.

Packages are found the way the builder finds them: every folder with a
`package.json` in `node_modules`, scoped and nested copies included. A folder
without a `package.json` is not a package and is skipped; a `package.json`
that cannot be read as a JSON object is an error. For each package the file
gives its name, version, the licence its `package.json` declares and the
licence files at the package root (names starting with licence, license,
copying or unlicense, any case). Identical texts are printed once with the
packages they cover.

Notice files at the package root (names starting with notice or copyright, or
containing "third party notices" with or without separators, any case) are
carried in a part of their own, each under the name of its file. A notice
does not stand in for a licence file.

A package with no licence file is an error unless it has a reviewed entry in
`desktop/packaging/mastra/agent-licence-exceptions.json`. A `resolved` entry
points at a text stored in the repository together with the upstream URL,
commit and SHA-256 it was taken from; the stored bytes are checked against
that SHA-256 on every run. An `open` entry has no text from a primary source
and is printed as an open exception with what was checked. An entry binds the
package name, version and declared licence, so a lock move reopens the review.

This is a separate tool from `third_party_licences.py`: that one walks the
`cargo metadata` graph and owns a checked-in file, while this one reads built
`node_modules` trees that are not in the repository. There is no `--check`
mode because no generated file is committed.

Usage:
    python3 desktop/tools/agent_licences.py --output OUT.txt AGENT_DIR [AGENT_DIR ...]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

FILE = "MASTRA-AGENT-THIRD-PARTY-LICENSES.txt"
LICENCE_FILE = re.compile(r"^(licen[sc]e|copying|unlicense)", re.IGNORECASE)
NOTICE_FILE = re.compile(r"^(notice|copyright)|third[-_ .]?party[-_ .]?notices", re.IGNORECASE)
DEFAULT_TABLE = Path(__file__).resolve().parents[1] / "packaging/mastra/agent-licence-exceptions.json"
RULE = "=" * 80
# The one Intcad file in the agent that is adapted from a third-party file.
ADAPTED_FILE = "agent/session.mjs"


class LicenceError(Exception):
    """The agent folders could not be turned into a complete licence text."""


def normalise(data: bytes, where: str) -> str:
    """A licence text with CRLF normalised and surrounding whitespace removed."""
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as error:
        raise LicenceError(f"{where}: not UTF-8 ({error})") from error
    return text.replace("\r\n", "\n").strip()


def declared_licence(manifest: dict) -> str:
    """The licence a package.json states, read as the builder reads it."""
    licence = manifest.get("license")
    if licence is None:
        licence = manifest.get("licenses")
    if isinstance(licence, list):
        licence = " OR ".join(str(item.get("type", item)) if isinstance(item, dict) else str(item) for item in licence)
    if isinstance(licence, dict):
        licence = licence.get("type")
    return licence.strip() if isinstance(licence, str) else ""


def scan(modules: Path) -> list[dict]:
    """Every installed package below `modules`, nested copies too."""
    found: list[dict] = []

    def visit(directory: Path, prefix: str) -> None:
        for entry in sorted(directory.iterdir(), key=lambda path: path.name):
            if entry.name.startswith(".") or entry.is_symlink() or not entry.is_dir():
                continue
            if entry.name.startswith("@"):
                folders = sorted((inner for inner in entry.iterdir()), key=lambda path: path.name)
            else:
                folders = [entry]
            for folder in folders:
                manifest_path = folder / "package.json"
                if not manifest_path.is_file():
                    continue
                relative = prefix + folder.relative_to(directory).as_posix()
                try:
                    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
                except (OSError, ValueError) as error:
                    raise LicenceError(f"node_modules/{relative}/package.json: cannot be read ({error})") from error
                if not isinstance(manifest, dict):
                    raise LicenceError(f"node_modules/{relative}/package.json: not a JSON object")
                texts = []
                notices = []
                for path in sorted(folder.iterdir(), key=lambda path: path.name):
                    licence = LICENCE_FILE.match(path.name)
                    if not (licence or NOTICE_FILE.search(path.name)) or not path.is_file() or path.is_symlink():
                        continue
                    text = normalise(path.read_bytes(), f"node_modules/{relative}/{path.name}")
                    if not text:
                        continue
                    if licence:
                        texts.append(text)
                    else:
                        notices.append((path.name, text))
                found.append(
                    {
                        "name": str(manifest.get("name") or folder.relative_to(directory).as_posix()),
                        "version": str(manifest.get("version") or ""),
                        "license": declared_licence(manifest),
                        "path": relative,
                        "folder": folder,
                        "files": texts,
                        "notices": notices,
                    }
                )
                nested = folder / "node_modules"
                if nested.is_dir():
                    visit(nested, relative + "/node_modules/")

    if not modules.is_dir():
        raise LicenceError(f"{modules}: no node_modules folder")
    visit(modules, "")
    return found


def read_agent(directory: Path) -> dict:
    """One agent folder: its target name and its installed packages."""
    try:
        record = json.loads((directory / "agent.json").read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise LicenceError(f"{directory}: cannot read agent.json ({error})") from error
    target = record.get("target") if isinstance(record, dict) else None
    if not isinstance(target, str) or not target:
        raise LicenceError(f"{directory}: agent.json names no target")
    return {
        "target": target,
        "node": str(record.get("node") or ""),
        "adapted": (directory / ADAPTED_FILE).is_file(),
        "packages": scan(directory / "node_modules"),
    }


def load_exceptions(table: Path) -> dict[tuple[str, str], dict]:
    """The reviewed table, with every stored text checked against its SHA-256."""
    try:
        document = json.loads(table.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise LicenceError(f"{table}: cannot read the exceptions table ({error})") from error
    entries = document.get("exceptions") if isinstance(document, dict) else None
    if not isinstance(entries, list):
        raise LicenceError(f"{table}: no `exceptions` list")

    result: dict[tuple[str, str], dict] = {}
    for entry in entries:
        name, version = entry.get("name"), entry.get("version")
        label = f"{table.name}: {name} {version}"
        if not name or not version or not entry.get("declared"):
            raise LicenceError(f"{label}: name, version and declared are required")
        if (name, version) in result:
            raise LicenceError(f"{label}: listed twice")
        status = entry.get("status")
        if status == "open":
            checked = entry.get("checked")
            if entry.get("texts") or not checked or not all(isinstance(item, str) and item.strip() for item in checked):
                raise LicenceError(f"{label}: an open entry carries no text and must say what was checked")
            texts: list[dict] = []
        elif status == "resolved":
            texts = []
            if not entry.get("texts"):
                raise LicenceError(f"{label}: a resolved entry needs at least one text")
            for source in entry["texts"]:
                for field in ("file", "sha256", "url", "path"):
                    if not source.get(field):
                        raise LicenceError(f"{label}: a text needs `{field}`")
                if not str(source["url"]).startswith("https://"):
                    raise LicenceError(f"{label}: the source URL must be https")
                if not source.get("commit") and not source.get("archive_sha256"):
                    raise LicenceError(f"{label}: a text needs the commit or the archive SHA-256 it was read from")
                path = table.parent / source["file"]
                try:
                    data = path.read_bytes()
                except OSError as error:
                    raise LicenceError(f"{label}: cannot read {source['file']} ({error})") from error
                digest = hashlib.sha256(data).hexdigest()
                if digest != source["sha256"]:
                    raise LicenceError(f"{label}: {source['file']} is {digest}, the table records {source['sha256']}")
                text = normalise(data, source["file"])
                if not text:
                    raise LicenceError(f"{label}: {source['file']} is empty")
                texts.append({**source, "text": text})
        else:
            raise LicenceError(f"{label}: status must be `resolved` or `open`")
        result[(name, version)] = {**entry, "texts": texts}
    return result


def wrap(text: str, width: int = 100) -> str:
    """Wrap a long package list at `width` columns."""
    out = ""
    column = 0
    for word in text.split(" "):
        if column > 0 and column + len(word) + 1 > width:
            out += "\n"
            column = 0
        elif column > 0:
            out += " "
            column += 1
        out += word
        column += len(word)
    return out


def merge(agents: list[dict], exceptions: dict[tuple[str, str], dict], require_all_used: bool) -> list[dict]:
    """One record per name and version across the targets, checked against the table."""
    if not agents:
        raise LicenceError("no agent folder given")
    targets = [agent["target"] for agent in agents]
    if len(set(targets)) != len(targets):
        raise LicenceError(f"the same target is given twice: {', '.join(targets)}")

    merged: dict[tuple[str, str], dict] = {}
    for agent in agents:
        for package in agent["packages"]:
            key = (package["name"], package["version"])
            record = merged.setdefault(
                key,
                {"name": key[0], "version": key[1], "licenses": [], "files": [], "notices": [], "targets": [], "paths": [], "folders": []},
            )
            if package["license"] not in record["licenses"]:
                record["licenses"].append(package["license"])
            for text in package["files"]:
                if text not in record["files"]:
                    record["files"].append(text)
            for notice in package["notices"]:
                if notice not in record["notices"]:
                    record["notices"].append(notice)
            if agent["target"] not in record["targets"]:
                record["targets"].append(agent["target"])
            if package["path"] not in record["paths"]:
                record["paths"].append(package["path"])
            record["folders"].append(package["folder"])

    problems: list[str] = []
    used: set[tuple[str, str]] = set()
    for key, record in sorted(merged.items()):
        label = f"{key[0]} {key[1]}"
        if len(record["licenses"]) != 1:
            problems.append(f"{label}: copies declare different licences ({', '.join(repr(item) for item in record['licenses'])})")
            continue
        record["license"] = record["licenses"][0]
        if not record["license"]:
            problems.append(f"{label}: package.json states no licence")
        record["exception"] = None
        if record["files"]:
            if key in exceptions:
                problems.append(f"{label}: has a licence file but is in the exceptions table; remove the entry")
            continue
        entry = exceptions.get(key)
        if entry is None:
            problems.append(
                f"{label} ({record['license'] or 'no licence stated'}) in node_modules/{record['paths'][0]}: "
                "no licence file and no entry in the exceptions table"
            )
            continue
        used.add(key)
        if entry["declared"] != record["license"]:
            problems.append(f"{label}: declares {record['license']!r}, the table was reviewed for {entry['declared']!r}")
        for source in entry["texts"]:
            inside = source.get("contained_in")
            if not inside:
                continue
            for folder in record["folders"]:
                try:
                    shipped = normalise((folder / inside).read_bytes(), f"{label}: {inside}")
                except OSError:
                    shipped = ""
                if source["text"] not in shipped:
                    problems.append(f"{label}: {source['file']} is not part of the package's {inside}")
                    break
        record["exception"] = entry
    if require_all_used:
        for key in sorted(set(exceptions) - used):
            if key not in merged:
                problems.append(f"{key[0]} {key[1]}: in the exceptions table but in none of the agent folders")
    if problems:
        raise LicenceError("review the packages and the exceptions table:\n  " + "\n  ".join(problems))
    return [merged[key] for key in sorted(merged)]


def render(agents: list[dict], exceptions: dict[tuple[str, str], dict], require_all_used: bool | None = None) -> str:
    """The complete file for the given agent folders."""
    if require_all_used is None:
        require_all_used = len(agents) > 1
    records = merge(agents, exceptions, require_all_used)
    targets = sorted(agent["target"] for agent in agents)

    out = "Third-party packages in Intcad's built-in agent\n\n"
    if len(agents) == 1:
        out += f"Target: {targets[0]} ({len(agents[0]['packages'])} installed packages, {len(records)} distinct name and version).\n"
    else:
        out += f"Union of {len(agents)} targets, {len(records)} distinct name and version:\n"
        for agent in sorted(agents, key=lambda agent: agent["target"]):
            out += f"  {agent['target']}: {len(agent['packages'])} installed packages\n"
    out += (
        "Generated by `desktop/tools/agent_licences.py` from the agent's node_modules and\n"
        "`desktop/packaging/mastra/agent-licence-exceptions.json`.\n\n"
        "Each package below is carried as its publisher released it, under the licence it states, except\n"
        "that @mastra/core is carried without its enterprise-licensed content: the directories named `ee`\n"
        "and the `ee-*` chunk are removed, and one file written by Intcad stands in that chunk's place.\n"
    )
    if any(agent["adapted"] for agent in agents):
        out += (
            "The agent's own `agent/session.mjs` is adapted from `dist/acp/runtime.js` of @mastra/code-sdk\n"
            "(Apache-2.0): Mastra AI and contributors; modified by Intcad.\n"
        )
    out += "The Node.js program beside the agent has its own notice in MASTRA-AGENT-NODE-LICENSE.txt.\n\n"

    for record in records:
        line = f"{record['name']} {record['version']}  ({record['license']})"
        if len(agents) > 1 and sorted(record["targets"]) != targets:
            line += f"  [only {', '.join(sorted(record['targets']))}]"
        out += line + "\n"

    by_text: dict[str, list[str]] = {}
    for record in records:
        for text in record["files"]:
            by_text.setdefault(text, []).append(f"{record['name']} {record['version']}")
    if by_text:
        out += f"\n{RULE}\nLicence texts shipped in the packages\n{RULE}\n"
    for names, text in sorted(((names, text) for text, names in by_text.items()), key=lambda item: (item[0], item[1])):
        out += f"\n{RULE}\n{wrap(', '.join(names))}\n{RULE}\n\n{text}\n"

    by_notice: dict[tuple[str, str], list[str]] = {}
    for record in records:
        for notice in record["notices"]:
            by_notice.setdefault(notice, []).append(f"{record['name']} {record['version']}")
    if by_notice:
        out += (
            f"\n{RULE}\n"
            "Notice files shipped in the packages. These are the copyright and third-party notices the\n"
            "packages carry beside their licence; they are not the packages' licence texts.\n"
            f"{RULE}\n"
        )
    for names, (file_name, text) in sorted(((names, notice) for notice, names in by_notice.items()), key=lambda item: (item[0], item[1])):
        out += f"\n{RULE}\n{wrap(', '.join(names))}\nNotice file: {file_name}\n{RULE}\n\n{text}\n"

    resolved = [record for record in records if record["exception"] and record["exception"]["status"] == "resolved"]
    if resolved:
        out += (
            f"\n{RULE}\n"
            "Packages that ship no licence file. The texts below were taken from each package's upstream\n"
            "source, named with it; they are not part of the package as published.\n"
            f"{RULE}\n"
        )
        upstream: dict[str, dict] = {}
        for record in resolved:
            for source in record["exception"]["texts"]:
                group = upstream.setdefault(source["text"], {"names": [], "sources": []})
                group["names"].append(f"{record['name']} {record['version']}")
                where = f"{source['url']} ({source['path']}"
                if source.get("lines"):
                    where += f", lines {source['lines']}"
                if source.get("commit"):
                    where += f"; commit {source['commit']}"
                if source.get("ref"):
                    where += f"; {source['ref']}"
                where += f"); SHA-256 {source['sha256']}"
                if where not in group["sources"]:
                    group["sources"].append(where)
        for text, group in sorted(upstream.items(), key=lambda item: (item[1]["names"], item[0])):
            out += f"\n{RULE}\n{wrap(', '.join(group['names']))}\n"
            for where in group["sources"]:
                out += f"Source: {where}\n"
            out += f"{RULE}\n\n{text}\n"

    still_open = [record for record in records if record["exception"] and record["exception"]["status"] == "open"]
    if still_open:
        out += (
            f"\n{RULE}\n"
            "OPEN EXCEPTIONS: packages that ship no licence file and for which no licence text was found at\n"
            "a primary source. Only the licence each package.json states is known.\n"
            f"{RULE}\n"
        )
        for record in still_open:
            out += f"\n{record['name']} {record['version']}: {record['license']}\n"
            for item in record["exception"]["checked"]:
                out += f"  checked: {item}\n"
    return out


def summary(agents: list[dict], exceptions: dict[tuple[str, str], dict]) -> str:
    """One line per target: installed packages, missing licence files and notices carried."""
    lines = []
    for agent in sorted(agents, key=lambda agent: agent["target"]):
        without = sorted({(package["name"], package["version"]) for package in agent["packages"] if not package["files"]})
        still_open = [key for key in without if exceptions.get(key, {}).get("status") == "open"]
        lines.append(
            f"licences: {agent['target']}: {len(agent['packages'])} packages, "
            f"{len(without)} without a licence file ({len(still_open)} open), "
            f"{sum(1 for package in agent['packages'] if package['notices'])} with notice files"
        )
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=f"Write the built-in agent's {FILE}.")
    parser.add_argument("agents", nargs="+", type=Path, metavar="AGENT_DIR", help="an agent folder made by agent-package.mjs")
    parser.add_argument("--output", type=Path, required=True, help="the file to write")
    parser.add_argument("--exceptions", type=Path, default=DEFAULT_TABLE, help="the reviewed exceptions table")
    parser.add_argument("--fail-on-open", action="store_true", help="fail while any exception is still open")
    arguments = parser.parse_args(argv)

    try:
        exceptions = load_exceptions(arguments.exceptions)
        agents = [read_agent(directory) for directory in arguments.agents]
        text = render(agents, exceptions)
    except LicenceError as error:
        print(f"licences: {error}", file=sys.stderr)
        return 1

    arguments.output.write_text(text, encoding="utf-8", newline="\n")
    report = summary(agents, exceptions)
    print(report)
    print(f"licences: wrote {arguments.output}")
    if arguments.fail_on_open and any(
        exceptions.get((package["name"], package["version"]), {}).get("status") == "open"
        for agent in agents
        for package in agent["packages"]
        if not package["files"]
    ):
        print("licences: open exceptions remain", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
