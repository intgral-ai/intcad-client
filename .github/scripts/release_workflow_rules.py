"""Release-path rules over every workflow, read through a strict YAML subset.

GitHub reads a workflow as YAML. These rules read only the forms this
repository's workflows use and refuse every other form, so a workflow cannot
hide an environment, a call or a cache step behind syntax the rules misread.

Read:
- block mappings and block sequences, each level at one indent, taken from
  its first line; a sequence is indented under its key; keys are unquoted;
- one-line scalars: plain, single-quoted, or double-quoted without escapes;
  block scalars (``|``, ``>``) as opaque text;
- flow sequences of plain names or aliases (``[a, b]``, ``[*step]``) and the
  empty mapping ``{}``;
- an anchor on a node, and an alias to an earlier anchor, read as a copy of
  the anchored node wherever it is used.

Refused: tabs, carriage returns, document markers, directives, quoted,
complex or merge keys, tags, other flow collections, multi-line plain or
quoted scalars, and any key GitHub does not define for a workflow, job or
step.

The rules (design W, sections 3 and 4):
- ``signing_jobs``: the jobs that reference ``release-signing``. Every
  environment is one literal name, the name appears nowhere outside a job,
  no workflow calls a signing workflow, and a signing workflow has no
  ``workflow_call`` trigger.
- ``cache_jobs``: the jobs that restore or save through a GitHub Actions
  cache: ``actions/cache``, ``rust-cache``, or a ``setup-*`` action's cache.
- ``environment_jobs``: every job that declares an environment (one literal
  name); no build or release caller job may declare one.
- ``retired_approval_mentions``: workflows whose text mentions the retired
  approval environment, an owner environment pin or the acceptance pin.
- ``secret_reads``: the secret expressions each job reads (``secrets.NAME``
  or ``secrets[...]``), so the sole admitted credential can be pinned.
"""

from dataclasses import dataclass, field, replace
from pathlib import Path
import re


GITHUB = Path(__file__).resolve().parents[1]
SIGNING = "release-signing"
# (workflow, job) pairs that may reference the release-signing environment.
SIGNING_JOBS = frozenset({
    ("workflows/verify-release-secrets.yml", "verify"),
    ("workflows/release-publish.yml", "publish"),
})
# (caller workflow, caller job, signing workflow) calls that are allowed.
# desktop-repackage.yml joins this set with its own caller job in T13.
SIGNING_CALLERS = frozenset({
    ("workflows/desktop-release.yml", "publish",
     "workflows/release-publish.yml"),
})
# (workflow, job) pairs that may use a GitHub Actions cache. None may: release
# runs restore no cache (design W, section 4), and no other workflow needs one.
CACHE_JOBS = frozenset()

WORKFLOW_KEYS = frozenset({
    "name", "run-name", "on", "permissions", "env", "defaults", "concurrency", "jobs"})
JOB_KEYS = frozenset({
    "name", "permissions", "needs", "if", "runs-on", "environment", "concurrency",
    "outputs", "env", "defaults", "steps", "timeout-minutes", "strategy",
    "continue-on-error", "container", "services", "uses", "with", "secrets"})
STEP_KEYS = frozenset({
    "id", "if", "name", "uses", "run", "shell", "with", "env", "continue-on-error",
    "timeout-minutes", "working-directory"})

_KEY = r"[A-Za-z_][A-Za-z0-9_-]*"
_ANCHOR = r"[A-Za-z0-9_-]+"
_ENVIRONMENT = re.compile(r"'([A-Za-z0-9_-]+)'|\"([A-Za-z0-9_-]+)\"|([A-Za-z0-9_-]+)")
_FLOW_ITEM = re.compile(rf"[A-Za-z0-9_./-]+|\*{_ANCHOR}")
_CACHE = re.compile(r"(?:actions/cache|swatinem/rust-cache)(?:[/@]|$)", re.IGNORECASE)
_SETUP = re.compile(r"[A-Za-z0-9_.-]+/setup-([A-Za-z0-9_-]+)(?:[/@]|$)", re.IGNORECASE)
_SIGNING_FILE = re.compile(
    r"(?:^|/)\.github/workflows/(verify-release-secrets|release-publish)\.ya?ml(?:@|$)")
# Retired with the waiting-run approval environment (T8d).
RETIRED_APPROVAL = re.compile(
    r"intcad-linux-tarball-approval|INTCAD_RELEASE_ACCEPTANCE_PIN"
    r"|[A-Za-z0-9_]*_ENVIRONMENT_PIN\b", re.IGNORECASE)
# The release build, caller and reusable publisher may read only the listed
# credentials in the listed jobs.
SECRET_WORKFLOWS = frozenset({
    "workflows/desktop-build.yml",
    "workflows/desktop-release.yml",
    "workflows/desktop-rehearsal.yml",
    "workflows/release-publish.yml",
    "workflows/verify-release-secrets.yml",
})
SECRET_READ_ALLOWED = frozenset({
    ("workflows/desktop-build.yml", "release_admission",
     "secrets.PLATFORM_EVIDENCE_TOKEN"),
    ("workflows/desktop-release.yml", "qualify",
     "secrets.PLATFORM_EVIDENCE_TOKEN"),
    ("workflows/desktop-release.yml", "publish",
     "secrets.MINISIGN_SECRET_KEY"),
    ("workflows/desktop-release.yml", "publish",
     "secrets.MINISIGN_PASSWORD"),
    ("workflows/desktop-release.yml", "publish",
     "secrets.RELEASE_APP_PRIVATE_KEY"),
    ("workflows/desktop-rehearsal.yml", "qualify",
     "secrets.PLATFORM_EVIDENCE_TOKEN"),
    ("workflows/release-publish.yml", "publish",
     "secrets.MINISIGN_SECRET_KEY"),
    ("workflows/release-publish.yml", "publish",
     "secrets.MINISIGN_PASSWORD"),
    ("workflows/release-publish.yml", "publish",
     "secrets.RELEASE_APP_PRIVATE_KEY"),
    ("workflows/verify-release-secrets.yml", "verify",
     "secrets.MINISIGN_SECRET_KEY"),
    ("workflows/verify-release-secrets.yml", "verify",
     "secrets.MINISIGN_PASSWORD"),
    ("workflows/verify-release-secrets.yml", "verify",
     "secrets.RELEASE_APP_PRIVATE_KEY"),
})
_SECRET_PROPERTY = re.compile(
    r"\s*(?:\.\s*(?P<dot>[A-Za-z_][A-Za-z0-9_]*)"
    r"|\[\s*(?P<quote>['\"])(?P<bracket>[A-Za-z_][A-Za-z0-9_]*)(?P=quote)\s*\])")


class Refused(ValueError):
    """A workflow uses a form these rules do not read, or breaks a rule."""


@dataclass(frozen=True)
class Node:
    path: tuple
    kind: str        # "open" (block mapping, sequence or null), "seq", "map",
    text: str = ""   # "scalar", "block" or "alias"; text is the value, the
    raw: str = ""    # block content or the alias name; raw is as written.
    line: int = 0
    anchor: str = ""
    copied: bool = False


@dataclass
class _Frame:
    col: int
    name: object
    open: bool = False
    kind: str = ""
    child: int = -1
    keys: set = field(default_factory=set)
    items: int = 0


def _strip_comment(raw):
    """Drop a trailing comment; leave anything unreadable for the caller."""
    if raw.startswith("#"):
        return ""
    if raw[:1] in ("'", '"'):
        quote, index = raw[0], 1
        while index < len(raw):
            if raw[index] == quote:
                if quote == "'" and raw[index + 1:index + 2] == "'":
                    index += 2
                    continue
                break
            index += 2 if quote == '"' and raw[index] == "\\" else 1
        tail = raw[index + 1:]
        if index < len(raw) and (not tail.strip() or re.match(r"\s+#", tail)):
            return raw[:index + 1]
        return raw
    comment = re.search(r"\s#", raw)
    return raw[:comment.start()].rstrip() if comment else raw


class _Reader:
    def __init__(self, name):
        self.name = name
        self.nodes = []
        self.anchors = {}
        self.frames = [_Frame(-1, None, open=True)]
        self.block = None

    def refuse(self, number, why):
        raise Refused(f"{self.name}:{number}: {why}")

    def read(self, text):
        if "\t" in text or "\r" in text or text.startswith("﻿"):
            self.refuse(0, "tab, carriage return or byte-order mark")
        for number, line in enumerate(text.split("\n"), 1):
            stripped = line.strip()
            indent = len(line) - len(line.lstrip(" "))
            if self.block is not None:
                if not stripped or indent > self.block[0]:
                    self.block[2].append(line)
                    continue
                self.end_block()
            if not stripped or stripped.startswith("#"):
                continue
            rest = line[indent:].rstrip()
            if indent == 0 and rest.startswith(("---", "...", "%")):
                self.refuse(number, "document marker or directive")
            if rest == "-" or rest.startswith("- "):
                self.item(number, indent, rest)
            else:
                self.key(number, indent, rest)
        if self.block is not None:
            self.end_block()
        return self.nodes

    def end_block(self):
        _, index, lines = self.block
        self.nodes[index] = replace(self.nodes[index], text="\n".join(lines))
        self.block = None

    def path(self):
        return tuple(frame.name for frame in self.frames[1:])

    def attach(self, number, parent, kind, col):
        if not parent.open:
            self.refuse(number, "a value continues on another line")
        if not parent.kind:
            if col <= parent.col:
                self.refuse(number, "not indented under its key")
            parent.kind, parent.child = kind, col
        elif parent.kind != kind:
            self.refuse(number, "mapping and sequence mixed")
        elif parent.child != col:
            self.refuse(number, "not aligned with the first line at this level")

    def key(self, number, col, rest, parent=None):
        match = re.fullmatch(rf"({_KEY}):(?: +(.*))?", rest)
        if match is None:
            if rest[:1] in ("'", '"', "?", "{", "["):
                self.refuse(number, "quoted, complex or flow key")
            self.refuse(number, f"unreadable line {rest!r}")
        name = match.group(1)
        if parent is None:
            while self.frames[-1].col >= col:
                self.frames.pop()
            parent = self.frames[-1]
        self.attach(number, parent, "map", col)
        if name in parent.keys:
            self.refuse(number, f"duplicate key {name}")
        parent.keys.add(name)
        frame = _Frame(col, name)
        self.frames.append(frame)
        self.value(number, col, match.group(2) or "", frame)

    def item(self, number, col, rest):
        if rest == "-" or rest[2:3] in ("", " "):
            self.refuse(number, "a sequence entry is '- ' and a value on the same line")
        while self.frames[-1].col > col or (
                self.frames[-1].col == col and isinstance(self.frames[-1].name, int)):
            self.frames.pop()
        parent = self.frames[-1]
        self.attach(number, parent, "seq", col)
        frame = _Frame(col, parent.items)
        parent.items += 1
        self.frames.append(frame)
        content = rest[2:]
        if re.match(rf"{_KEY}:(?: |$)", content):
            frame.open = True
            self.nodes.append(Node(self.path(), "open", line=number))
            self.key(number, col + 2, content, parent=frame)
        elif re.match(r"""(['"]).*?\1\s*:(?: |$)|[?{]""", content):
            self.refuse(number, "quoted, complex key or flow mapping in a sequence")
        else:
            self.value(number, col, content, frame)

    def value(self, number, col, raw, frame):
        path = self.path()
        raw = _strip_comment(raw)
        anchor = ""
        anchored = re.fullmatch(rf"&({_ANCHOR})(?: +(.*))?", raw)
        if anchored:
            anchor, raw = anchored.group(1), anchored.group(2) or ""
            if anchor in self.anchors:
                self.refuse(number, f"anchor {anchor} defined twice")
            self.anchors[anchor] = path
        node = Node(path, "scalar", raw, raw, number, anchor)
        if raw == "":
            frame.open = True
            node = replace(node, kind="open")
        elif re.fullmatch(rf"\*{_ANCHOR}", raw):
            if anchor:
                self.refuse(number, "anchor on an alias")
            node = replace(node, kind="alias", text=self.alias(number, raw[1:], path))
        elif re.fullmatch(r"[|>][+-]?", raw):
            self.block = (col, len(self.nodes), [])
            node = replace(node, kind="block", text="")
        elif raw.startswith("'"):
            quoted = re.fullmatch(r"'((?:[^']|'')*)'", raw)
            if quoted is None:
                self.refuse(number, "single-quoted scalar not closed on its line")
            node = replace(node, text=quoted.group(1).replace("''", "'"))
        elif raw.startswith('"'):
            quoted = re.fullmatch(r'"([^"\\]*)"', raw)
            if quoted is None:
                self.refuse(number, "double-quoted scalar with an escape or line break")
            node = replace(node, text=quoted.group(1))
        elif raw.startswith("["):
            node = replace(node, kind="seq", text="")
            self.nodes.append(node)
            self.flow(number, path, raw)
            return
        elif raw == "{}":
            node = replace(node, kind="map", text="")
        elif raw[0] in "{}[]!%@`?:,#|>&*" or raw.startswith("- ") or ": " in raw or raw.endswith(":"):
            self.refuse(number, f"unreadable value {raw!r}")
        self.nodes.append(node)

    def flow(self, number, path, raw):
        inner = re.fullmatch(r"\[\s*(.*?)\s*\]", raw)
        if inner is None:
            self.refuse(number, "flow sequence not closed on its line")
        items = [item.strip() for item in inner.group(1).split(",")] if inner.group(1) else []
        for index, item in enumerate(items):
            if not _FLOW_ITEM.fullmatch(item):
                self.refuse(number, f"flow sequence item {item!r}")
            if item.startswith("*"):
                self.nodes.append(Node(path + (index,), "alias",
                                       self.alias(number, item[1:], path + (index,)), item, number))
            else:
                self.nodes.append(Node(path + (index,), "scalar", item, item, number))

    def alias(self, number, name, path):
        base = self.anchors.get(name)
        if base is None:
            self.refuse(number, f"alias to an unknown or later anchor {name}")
        if path[:len(base)] == base:
            self.refuse(number, f"alias {name} inside its own anchor")
        return name


class Workflow:
    """One read workflow: every node by path, aliases replaced by copies."""

    def __init__(self, name, nodes):
        self.name = name
        self.nodes = nodes
        self.paths = {}
        for node in nodes:
            if node.path in self.paths:
                raise Refused(f"{name}:{node.line}: {node.path} read twice")
            self.paths[node.path] = node

    def get(self, path):
        return self.paths.get(tuple(path))

    def children(self, path):
        path, seen = tuple(path), []
        for node in self.nodes:
            if len(node.path) == len(path) + 1 and node.path[:len(path)] == path:
                seen.append(node.path[-1])
        return seen

    def refuse(self, node, why):
        raise Refused(f"{self.name}:{node.line if node else 0}: {why}")


def _expand(nodes, anchors, name):
    out = []
    for node in nodes:
        if node.kind != "alias":
            out.append(node)
            continue
        base = anchors[node.text]
        copies = [other for other in out if other.path[:len(base)] == base]
        if not copies:
            raise Refused(f"{name}:{node.line}: alias {node.text} copies nothing")
        out.extend(replace(other, path=node.path + other.path[len(base):], line=node.line,
                           anchor="", copied=True) for other in copies)
    return out


def _check_structure(doc):
    for key in doc.children(()):
        if key not in WORKFLOW_KEYS:
            doc.refuse(doc.get((key,)), f"unknown workflow key {key!r}")
    jobs = doc.get(("jobs",))
    names = doc.children(("jobs",))
    if jobs is None or jobs.kind != "open" or not names:
        doc.refuse(jobs, "no block mapping of jobs")
    for job in names:
        node = doc.get(("jobs", job))
        keys = doc.children(("jobs", job))
        if not isinstance(job, str) or node.kind != "open" or not keys:
            doc.refuse(node, f"job {job!r} is not a block mapping")
        for key in keys:
            if key not in JOB_KEYS:
                doc.refuse(doc.get(("jobs", job, key)), f"unknown job key {key!r}")
        _environment(doc, job)
        uses = doc.get(("jobs", job, "uses"))
        if uses is not None and uses.kind != "scalar":
            doc.refuse(uses, "uses is not one scalar")
        for path in steps(doc, job):
            for key in doc.children(path):
                if key not in STEP_KEYS:
                    doc.refuse(doc.get(path + (key,)), f"unknown step key {key!r}")
            uses = doc.get(path + ("uses",))
            if uses is not None and (uses.kind != "scalar" or uses.text.startswith("./")):
                doc.refuse(uses, "a step uses a local action, whose steps are not read, "
                                 "or not one scalar")


def steps(doc, job):
    steps = doc.get(("jobs", job, "steps"))
    if steps is None:
        return []
    if steps.kind not in ("open", "seq"):
        doc.refuse(steps, "steps is not a sequence")
    paths = []
    for index in doc.children(("jobs", job, "steps")):
        path = ("jobs", job, "steps", index)
        step = doc.get(path)
        if not isinstance(index, int) or step.kind != "open" or not doc.children(path):
            doc.refuse(step, "a step is not a block mapping")
        paths.append(path)
    return paths


def _environment(doc, job):
    """Return the job's literal environment name, or None; refuse any other form."""
    path = ("jobs", job, "environment")
    node = doc.get(path)
    if node is None:
        return None
    if node.kind == "open" and not node.anchor and not node.copied:
        keys = doc.children(path)
        if "name" not in keys or set(keys) - {"name", "url"}:
            doc.refuse(node, "environment mapping is not exactly a name and a url")
        node = doc.get(path + ("name",))
    literal = _ENVIRONMENT.fullmatch(node.raw) if node.kind == "scalar" else None
    if literal is None or node.anchor or node.copied:
        doc.refuse(node, f"environment is not one literal name: {node.raw!r}")
    return next(group for group in literal.groups() if group)


def load(texts):
    """Read {name: workflow text}; refuse any form or structure not understood."""
    docs = {}
    for name, text in texts.items():
        reader = _Reader(name)
        nodes = reader.read(text)
        doc = Workflow(name, _expand(nodes, reader.anchors, name))
        _check_structure(doc)
        docs[name] = doc
    return docs


def repository():
    """Every workflow the repository registers or drafts, by path under .github."""
    paths = sorted({*GITHUB.glob("workflows/*.yml"), *GITHUB.glob("workflows/*.yaml"),
                    *GITHUB.glob("release-drafts/*.yml"), *GITHUB.glob("release-drafts/*.yaml")})
    return {path.relative_to(GITHUB).as_posix(): path.read_text(encoding="utf-8")
            for path in paths}


def job_names(doc):
    return doc.children(("jobs",))


def signing_jobs(docs):
    """Return the (workflow, job) pairs that reference release-signing."""
    found = set()
    for name, doc in docs.items():
        for node in doc.nodes:
            if node.path[-1:] == ("uses",):
                called = _SIGNING_FILE.search(node.text)
                caller = (name, node.path[1] if node.path[0] == "jobs" else None)
                if called and caller + (f"workflows/{called.group(1)}.yml",) not in SIGNING_CALLERS:
                    doc.refuse(node, f"calls the signing workflow {called.group(1)}")
            if SIGNING not in (node.text + "\n" + node.raw).lower():
                continue
            if node.path[0] != "jobs" or len(node.path) < 3:
                doc.refuse(node, f"names {SIGNING} outside a job")
            found.add((name, node.path[1]))
        for job in job_names(doc):
            if (_environment(doc, job) or "").lower() == SIGNING:
                found.add((name, job))
        stem = re.fullmatch(r"workflows/(verify-release-secrets|release-publish)\.ya?ml", name)
        if stem and not any(target == f"workflows/{stem.group(1)}.yml"
                            for *_, target in SIGNING_CALLERS):
            for node in doc.nodes:
                if node.path[0] == "on" and ("workflow_call" in node.path
                                             or "workflow_call" in node.text):
                    doc.refuse(node, "a signing workflow can be called")
    return found


def environment_jobs(docs):
    """Return the (workflow, job) pairs that declare a literal environment."""
    found = set()
    for name, doc in docs.items():
        for job in job_names(doc):
            if _environment(doc, job) is not None:
                found.add((name, job))
    return found


def retired_approval_mentions(texts):
    """Return workflows whose text mentions a retired approval environment or pin."""
    return {name for name, text in texts.items()
            if RETIRED_APPROVAL.search(text) is not None}


def _validate_expression_fragment(text, *, name, line):
    """Validate the string parts of a bare (implicit-if) expression body."""
    index, length = 0, len(text)
    while index < length:
        char = text[index]
        if char == '"':
            raise Refused(
                f"{name}:{line}: double quotes are not valid in GitHub expressions")
        if char == "'":
            index += 1
            while True:
                if index >= length:
                    raise Refused(
                        f"{name}:{line}: unterminated GitHub expression string")
                if text[index] == '"':
                    raise Refused(
                        f"{name}:{line}: double quotes are not valid in GitHub expressions")
                if text[index] == "'":
                    if index + 1 < length and text[index + 1] == "'":
                        index += 2
                        continue
                    index += 1
                    break
                index += 1
            continue
        index += 1


def _scan_expressions(text, *, name, line):
    """Return each complete ${{ ... }} body, refusing malformed expressions.

    GitHub expressions use single-quoted strings ('' escapes); double quotes
    are refused. ``}}`` and ``${{`` inside a string never close or nest an
    expression. An unterminated expression or string and a nested ``${{`` are
    refused. A stray ``}}`` outside ``${{`` is ordinary text and is allowed.
    """
    bodies = []
    index, length = 0, len(text)
    while index < length:
        start = text.find("${{", index)
        if start == -1:
            break
        index = start + 3
        body_start = index
        closed = False
        while index < length:
            char = text[index]
            if char == '"':
                raise Refused(
                    f"{name}:{line}: double quotes are not valid in GitHub expressions")
            if char == "'":
                index += 1
                while True:
                    if index >= length:
                        raise Refused(
                            f"{name}:{line}: unterminated GitHub expression string")
                    if text[index] == '"':
                        raise Refused(
                            f"{name}:{line}: double quotes are not valid in GitHub expressions")
                    if text[index] == "'":
                        if index + 1 < length and text[index + 1] == "'":
                            index += 2
                            continue
                        index += 1
                        break
                    index += 1
                continue
            if text.startswith("${{", index):
                raise Refused(f"{name}:{line}: nested ${{{{ inside GitHub expression")
            if char == "}" and index + 1 < length and text[index + 1] == "}":
                bodies.append(text[body_start:index])
                index += 2
                closed = True
                break
            index += 1
        if not closed:
            raise Refused(f"{name}:{line}: unterminated GitHub expression")
    return bodies


def _expressions(name, node):
    """Yield each GitHub expression in a node; an if condition may omit ${{ }}."""
    text = node.text
    if not text:
        return
    bodies = _scan_expressions(text, name=name, line=node.line)
    if bodies:
        yield from bodies
    elif node.path and node.path[-1] == "if":
        _validate_expression_fragment(text, name=name, line=node.line)
        yield text


def _secret_context_refs(expression):
    """Return canonical secrets-context references in one expression body.

    Context names are case-insensitive and GitHub allows whitespace around the
    property access. A whole-context reference (for example toJSON(secrets))
    has no property and is reported as ``secrets``.
    """
    refs = set()
    index, length = 0, len(expression)
    while index < length:
        char = expression[index]
        if char in ("'", '"'):
            quote = char
            index += 1
            while index < length:
                if expression[index] == quote:
                    if (quote == "'" and index + 1 < length
                            and expression[index + 1] == "'"):
                        index += 2
                        continue
                    index += 1
                    break
                if (quote == '"' and expression[index] == "\\"
                        and index + 1 < length):
                    index += 2
                    continue
                index += 1
            continue
        if char.isalpha() or char == "_":
            start = index
            while (index < length
                   and (expression[index].isalnum() or expression[index] == "_")):
                index += 1
            word = expression[start:index]
            before = expression[:start].rstrip()
            previous = before[-1] if before else ""
            if word.lower() == "secrets" and previous != ".":
                match = _SECRET_PROPERTY.match(expression, index)
                if match is None:
                    refs.add("secrets")
                else:
                    prop = match.group("dot") or match.group("bracket")
                    refs.add("secrets." + prop.upper())
                    index = match.end()
            continue
        index += 1
    return refs


def secret_reads(docs):
    """Map each (workflow, job) location to its canonical secrets references.

    ``job`` is None for a workflow-level location such as top-level ``env``.
    Every GitHub expression location is read: workflow/job/step env, if, with,
    run and the caller's secrets mapping. Context lookup is case-insensitive
    and tolerates whitespace around property access.
    """
    found = {}
    for name, doc in docs.items():
        for node in doc.nodes:
            job = (node.path[1]
                   if node.path[:1] == ("jobs",) and len(node.path) > 1
                   else None)
            for expression in _expressions(name, node):
                refs = _secret_context_refs(expression)
                if refs:
                    found.setdefault((name, job), set()).update(refs)
    return found


def unclassified_secret_reads(docs):
    """Return (workflow, job, reference) entries outside the admitted allowlist."""
    return {
        (name, job, ref)
        for (name, job), refs in secret_reads(docs).items()
        if name in SECRET_WORKFLOWS
        for ref in refs
        if (name, job, ref) not in SECRET_READ_ALLOWED
    }


def check_secret_reads(docs):
    """Refuse any unclassified secrets-context reference in release workflows."""
    violations = sorted(
        unclassified_secret_reads(docs),
        key=lambda item: (item[0], "" if item[1] is None else item[1], item[2]))
    if violations:
        raise Refused("unclassified secrets context reference: " + ", ".join(
            f"{name}:{job if job is not None else '<workflow>'}:{ref}"
            for name, job, ref in violations))
    return secret_reads(docs)


def cache_jobs(docs):
    """Return the (workflow, job) pairs with a step that uses an Actions cache."""
    found = set()
    for name, doc in docs.items():
        for job in job_names(doc):
            for path in steps(doc, job):
                uses = doc.get(path + ("uses",))
                if uses is None:
                    continue
                setup = _SETUP.match(uses.text)
                cache = doc.get(path + ("with", "cache"))
                cache = None if cache is None else cache.text.strip().lower()
                if _CACHE.match(uses.text):
                    found.add((name, job))
                elif setup and cache not in (None, "", "false"):
                    found.add((name, job))
                elif setup and cache is None and setup.group(1).lower() == "go":
                    # setup-go caches unless told not to.
                    found.add((name, job))
                elif setup and cache is None and setup.group(1).lower() == "node":
                    # setup-node v5 caches by default when package.json names a manager.
                    manager = doc.get(path + ("with", "package-manager-cache"))
                    if manager is None or manager.text.strip().lower() != "false":
                        found.add((name, job))
    return found
