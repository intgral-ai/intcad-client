"""Intake of pinned Linux packaging tools and byte-level package readback."""

from pathlib import PurePosixPath
import calendar
import datetime
import hashlib
import os
import re
import stat
import tarfile
import tempfile

from make_linux_tarball import Refused, SHA, _matches, _measure, _regular, _require


MAX_TOOL_BYTES = 512 * 1024 * 1024
MAX_MEMBERS = 100_000


def copy_pinned_tool(source, destination, digest, *, executable):
    """Copy exact approved bytes into a private tool directory before use."""
    _require(_matches(SHA, digest), "invalid tool digest")
    with _regular(source) as incoming, tempfile.TemporaryFile(dir=destination.parent) as spool:
        size, actual = _measure(incoming, spool, MAX_TOOL_BYTES)
        _require(size > 0 and actual == digest, "tool digest mismatch")
        spool.seek(0)
        with destination.open("xb") as output:
            _measure(spool, output, size)
        destination.chmod(0o500 if executable else 0o400)
    return destination


def verify_deb_data(stream, approved_files, *, epoch=None, md5sums=None):
    """Verify the complete dpkg-deb data tar, without extracting or running it.

    ``epoch`` requires every member's modification time to be that second.
    ``md5sums`` is the control archive's checksum list (approved path to MD5):
    it must name each data file with the MD5 of the bytes read here.
    """
    measured = {} if md5sums is not None else None
    verify_tar_members(stream, {"usr/" + name: facts for name, facts in approved_files.items()},
                       root_owned=True, epoch=epoch, md5=measured)
    _require(md5sums is None
             or {"usr/" + name: value for name, value in md5sums.items()} == measured,
             "DEB checksum list differs from the data archive")


def verify_tar_members(stream, expected, *, root_owned=False, epoch=None, md5=None):
    """Validate a streamed package tar against a canonical installed layout.

    ``root_owned`` also requires every member to be owned by user and group 0,
    named ``root`` or not named, and every directory to have mode 0755.
    ``epoch`` requires every member's modification time; ``md5`` is filled
    with the MD5 of each file read.
    """
    directories = {str(parent) for name in expected for parent in PurePosixPath(name).parents}
    seen, files = set(), set()
    try:
        with tarfile.open(fileobj=stream, mode="r|") as data:
            for index, member in enumerate(data):
                _require(index < MAX_MEMBERS, "too many package members")
                name = member.name.removeprefix("./")
                _require(name not in seen, "duplicate package member")
                seen.add(name)
                _require(not root_owned or (
                    (member.uid, member.gid) == (0, 0)
                    and member.uname in ("", "root") and member.gname in ("", "root")
                    and (not member.isdir() or stat.S_IMODE(member.mode) == 0o755)),
                    "package member owner or directory mode mismatch")
                _require(epoch is None or member.mtime == epoch,
                         "package member time is not the release time")
                if member.isdir():
                    _require(name in directories and member.size == 0,
                             "unexpected package directory")
                    continue
                _require(member.isreg() and not member.issparse() and name in expected,
                         "unexpected package member")
                facts = expected[name]
                _require(member.size == facts["size"] and
                         stat.S_IMODE(member.mode) == int(facts["mode"], 8),
                         "package member size or mode mismatch")
                source = data.extractfile(member)
                _require(source is not None, "package member unreadable")
                with source:
                    if md5 is not None:
                        source = _Md5Reader(source)
                    size, digest = _measure(source, byte_limit=member.size)
                if md5 is not None:
                    md5[name] = source.digest.hexdigest()
                _require(size == facts["size"] and digest == facts["sha256"],
                         "package member digest mismatch")
                files.add(name)
    except (tarfile.TarError, OSError, EOFError) as error:
        raise Refused("invalid DEB data archive") from error
    _require(files == set(expected), "missing package members")


class _Md5Reader:
    """Read through to a stream, also taking the MD5 a DEB checksum list names."""

    def __init__(self, stream):
        self.stream = stream
        self.digest = hashlib.md5(usedforsecurity=False)

    def read(self, size=-1):
        block = self.stream.read(size)
        self.digest.update(block)
        return block


# The build host recorded in an RPM, so no runner name reaches a package.
BUILD_HOST = "intcad-release"
APP_METAINFO = "share/metainfo/ai.intgral.intcad.metainfo.xml"
_RELEASE = re.compile(r'<release\b[^<>]*\bversion="([^"<>]*)"[^<>]*>')
_RELEASE_DATE = re.compile(r'\bdate="([0-9]{4})-([0-9]{2})-([0-9]{2})"')


def release_epoch(metainfo, version):
    """Return the one build time of a package: its release date, midnight UTC.

    The date is read from the approved AppStream metadata, the staged
    ``APP_METAINFO``, whose ``<release>`` for the approved version carries the
    release run's creation date. It is already part of every package, so using
    it as the time of every member adds nothing a package does not hold, and
    no producer clock is read.
    """
    def refuse():
        raise Refused("approved metadata does not give one release date")

    try:
        text = metainfo.decode("utf-8")
    except UnicodeError:
        refuse()
    elements = [match[0] for match in _RELEASE.finditer(text) if match[1] == version]
    dates = _RELEASE_DATE.findall(elements[0]) if len(elements) == 1 else []
    if len(dates) != 1:
        refuse()
    year, month, day = map(int, dates[0])
    try:
        epoch = calendar.timegm(datetime.date(year, month, day).timetuple())
    except ValueError:
        refuse()
    if year < 1980:
        refuse()
    return epoch


def set_tree_times(root, epoch):
    """Give a staged tree, its folders and links included, one modification time.

    nfpm takes the time of a file it finds in a ``tree`` from the file itself,
    whatever ``SOURCE_DATE_EPOCH`` says, so the staged files must carry it.
    """
    for current, directories, names in os.walk(root):
        for name in directories + names:
            os.utime(os.path.join(current, name), (epoch, epoch), follow_symlinks=False)
    os.utime(root, (epoch, epoch))


def verify_tree_times(root, epoch):
    """Require every entry of an extracted tree to have the release time."""
    for current, directories, names in os.walk(root):
        for name in directories + names:
            _require(int(os.lstat(os.path.join(current, name)).st_mtime) == epoch,
                     "package member time is not the release time")


def verify_deb_container(path, epoch):
    """Require the DEB's three ar members, in order, at the release time."""
    names = []
    try:
        with _regular(path) as stream:
            _require(stream.read(8) == b"!<arch>\n", "invalid DEB container")
            while True:
                header = stream.read(60)
                if not header:
                    break
                _require(len(header) == 60 and header[58:] == b"`\n" and len(names) < 3,
                         "invalid DEB container member")
                fields = header[:58].decode("ascii")
                size = int(fields[48:58])
                _require((int(fields[16:28]), int(fields[28:34]), int(fields[34:40]))
                         == (epoch, 0, 0),
                         "DEB container member time or owner is not the release's")
                names.append(fields[:16].strip().rstrip("/"))
                body = stream.read(size + size % 2)
                _require(len(body) == size + size % 2, "truncated DEB container")
    except (OSError, ValueError) as error:
        raise Refused("invalid DEB container") from error
    _require(names == ["debian-binary", "control.tar.gz", "data.tar.gz"],
             "unexpected DEB container members")


def verify_rpm_data(stream, approved_files):
    """Verify the rpm2cpio newc stream without extracting or running a package.

    A member is named by its install path in one of three spellings, and one
    archive uses one spelling throughout: ``/usr/...`` (the pinned nfpm 2.47,
    whose rpmpack 0.7.1 writes the absolute install path), ``./usr/...``
    (rpmbuild) or ``usr/...``. Only that prefix is taken off; what remains must
    already be a clean relative path, so an empty, ``.`` or ``..`` component is
    refused, and one file under two names is a duplicate.
    """
    expected = {"usr/" + name: facts for name, facts in approved_files.items()}
    directories = {str(parent) for name in expected for parent in PurePosixPath(name).parents}
    seen, files, spelling = set(), set(), None

    def exact(size):
        data = stream.read(size)
        _require(len(data) == size, "truncated RPM data archive")
        return data

    for _ in range(MAX_MEMBERS + 1):
        header = exact(110)
        _require(header[:6] == b"070701" and re.fullmatch(rb"[0-9A-Fa-f]{104}", header[6:]),
                 "invalid RPM newc header")
        fields = [int(header[i:i + 8], 16) for i in range(6, 110, 8)]
        _, mode, _, _, links, _, size, _, _, _, _, namesize, checksum = fields
        _require(1 < namesize <= 4096 and checksum == 0, "invalid RPM member header")
        path = exact(namesize)
        _require(path.endswith(b"\0") and b"\0" not in path[:-1], "invalid RPM member path")
        exact(-(110 + namesize) % 4)
        try:
            name = path[:-1].decode("utf-8")
        except UnicodeError as error:
            raise Refused("invalid RPM member path") from error
        if name == "TRAILER!!!":
            _require(size == 0 and files == set(expected), "missing package members")
            tail = stream.read(512)
            _require(len(tail) < 512 and not any(tail), "unexpected RPM trailing bytes")
            return
        prefix = next((item for item in ("/", "./") if name.startswith(item)), "")
        _require(spelling in (None, prefix), "invalid RPM member path")
        spelling = prefix
        name = name[len(prefix):]
        _require(all(part not in ("", ".", "..") for part in name.split("/")),
                 "invalid RPM member path")
        _require(name not in seen, "duplicate package member")
        seen.add(name)
        if stat.S_ISDIR(mode):
            _require(name in directories and size == 0, "unexpected package directory")
            continue
        _require(stat.S_ISREG(mode) and links == 1 and name in expected, "unexpected package member")
        facts = expected[name]
        _require(size == facts["size"] and stat.S_IMODE(mode) == int(facts["mode"], 8),
                 "package member size or mode mismatch")
        remaining, digest = size, hashlib.sha256()
        while remaining:
            block = exact(min(remaining, 1024 * 1024))
            digest.update(block)
            remaining -= len(block)
        _require("sha256:" + digest.hexdigest() == facts["sha256"], "package member digest mismatch")
        exact(-size % 4)
        files.add(name)
    raise Refused("too many package members")


# What the recipe may say outside the parts read below. Anything else could add
# a relation, a script or a file property the readback does not know about.
RECIPE_KEYS = frozenset({
    "name", "arch", "platform", "version", "version_schema", "release", "section",
    "priority", "maintainer", "vendor", "homepage", "description", "overrides",
    "contents", "scripts",
})
RECIPE_SCRIPT = "packaging/linux/postinst.sh"
MAX_RECIPE_BYTES = 64 * 1024
_RECIPE_ITEM = re.compile(r"[A-Za-z0-9(/][!-~]*(?: [!-~]+)*")


def recipe_declarations(raw):
    """Read what the pinned nfpm recipe declares that a package must show.

    This is not a YAML reader. It accepts the one layout the candidate's
    ``packaging/linux/nfpm.yaml`` has and refuses anything else: top-level
    ``name`` and ``release``; under ``overrides``, for ``deb`` and ``rpm``, the
    plain block lists ``depends`` and ``recommends``; and under ``scripts``
    exactly ``postinstall`` and ``postremove``, both the one hook file. A
    top-level key outside ``RECIPE_KEYS`` is refused, so the recipe cannot
    declare a relation, a scriptlet or a package option that is not returned.
    """
    def refuse(reason):
        raise Refused(f"package recipe is not understood: {reason}")

    try:
        text = raw.decode("utf-8")
    except UnicodeError:
        refuse("not UTF-8")
    if len(raw) > MAX_RECIPE_BYTES or "\t" in text or "\r" in text:
        refuse("size, tab or carriage return")
    blocks, key = {}, None
    for line in text.split("\n"):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if line[0] != " ":
            match = re.fullmatch(r"([a-z_]+):(?: (.*))?", line)
            if match is None or match[1] in blocks or match[1] not in RECIPE_KEYS:
                refuse(f"top-level line {line!r}")
            key = match[1]
            blocks[key] = [match[2] or ""]
        elif key is None:
            refuse("indented text before any key")
        else:
            blocks[key].append(line)
    name, release = blocks.get("name", [""]), blocks.get("release", [""])
    if len(name) != 1 or re.fullmatch(r"[a-z][a-z0-9+.-]*", name[0]) is None:
        refuse("name")
    if len(release) != 1 or re.fullmatch(r"[1-9][0-9]*", release[0]) is None:
        refuse("release")
    result = {"name": name[0], "release": release[0],
              "deb": {"depends": [], "recommends": []},
              "rpm": {"depends": [], "recommends": []}}
    section = items = None
    seen = set()
    for line in blocks.get("overrides", [""])[1:]:
        packager = re.fullmatch(r"  (deb|rpm):", line)
        relation = re.fullmatch(r"    (depends|recommends):", line)
        item = re.fullmatch(r"      - (.+)", line)
        if packager is not None and packager[1] not in seen:
            section, items = packager[1], None
            seen.add(section)
        elif relation is not None and section and (section, relation[1]) not in seen:
            seen.add((section, relation[1]))
            items = result[section][relation[1]]
        elif (item is not None and items is not None
              and _RECIPE_ITEM.fullmatch(item[1]) is not None
              and not any(mark in item[1] for mark in ("\"", "'", " #", ": "))):
            items.append(item[1])
        else:
            refuse(f"overrides line {line!r}")
    if blocks.get("overrides", [""])[0]:
        refuse("overrides value")
    if blocks.get("scripts") != ["", f"  postinstall: {RECIPE_SCRIPT}",
                                 f"  postremove: {RECIPE_SCRIPT}"]:
        refuse("scripts")
    return result


# Header tags an nfpm package of this recipe does not have: no epoch, no
# scriptlet other than post-install and post-remove, no trigger, no file
# capability, no relocation, and no relation other than Requires, Provides and
# Recommends.
RPM_ABSENT = (
    "EPOCH", "PREIN", "PREUN", "PRETRANS", "POSTTRANS", "VERIFYSCRIPT",
    "PREINPROG", "PREUNPROG", "PRETRANSPROG", "POSTTRANSPROG", "VERIFYSCRIPTPROG",
    "TRIGGERNAME", "TRIGGERSCRIPTS", "FILETRIGGERNAME", "FILETRIGGERSCRIPTS",
    "TRANSFILETRIGGERNAME", "TRANSFILETRIGGERSCRIPTS", "SUGGESTNAME",
    "SUPPLEMENTNAME", "ENHANCENAME", "CONFLICTNAME", "OBSOLETENAME", "ORDERNAME",
    "FILECAPS", "PREFIXES",
)
# One ``rpm -qp --qf`` format per answer ``verify_rpm_header`` reads. Each
# presence test is printed as ``TAG=0,``: rpm 4.17 drops one result when
# such tests follow each other with nothing between them.
RPM_QUERIES = {
    "summary": ("%{NAME}\\n%{VERSION}\\n%{RELEASE}\\n%{ARCH}\\n%{OS}\\n"
                "%{FILEDIGESTALGO}\\n%{POSTINPROG}\\n%{POSTUNPROG}\\n"
                "%{BUILDTIME}\\n%{BUILDHOST}\\n"
                + "".join(f"{tag}=%|{tag}?{{1}}:{{0}}|," for tag in RPM_ABSENT) + "\\n"),
    "relations": ("[R\\t%{REQUIRENEVRS}\\n][P\\t%{PROVIDENEVRS}\\n]"
                  "[W\\t%{RECOMMENDNEVRS}\\n]"),
    "files": ("[%{FILEMODES:octal}\\t%{FILEUSERNAME}\\t%{FILEGROUPNAME}\\t"
              "%{FILESIZES}\\t%{FILEDIGESTS}\\t%{FILEFLAGS}\\t%{FILELINKTOS}\\t"
              "%{FILEMTIMES}\\t%{FILENAMES}\\n]"),
    "postin": "%{POSTIN}",
    "postun": "%{POSTUN}",
}
MAX_RPM_ANSWER_BYTES = 64 * 1024 * 1024


def verify_rpm_header(answers, approved_files, *, version, recipe, script, epoch):
    """Compare the package header, as the pinned rpm prints it, with the approval.

    ``answers`` maps each ``RPM_QUERIES`` name to that query's output. The
    header must name the recipe's package at the approved version, release and
    x86_64; carry SHA-256 file digests; list every approved file, and no other,
    with its mode, size and digest, owned by root; list only directories that
    hold approved files, 0755 and owned by root; run the pinned hook file, and
    nothing else, after install and after removal with ``/bin/sh``; and have
    exactly the recipe's Requires and Recommends and its own name as the one
    Provides. The build time and every file time must be ``epoch`` and the
    build host ``BUILD_HOST``, so the header holds no clock or runner name.
    """
    def check(condition, detail):
        _require(condition, f"RPM header differs from the approval: {detail}")

    check(type(answers) is dict and set(answers) == set(RPM_QUERIES)
          and all(type(value) is bytes for value in answers.values()), "answers")
    name, release = recipe["name"], recipe["release"]
    check(answers["summary"] == "".join(line + "\n" for line in (
        name, version, release, "x86_64", "linux", "8", "/bin/sh", "/bin/sh",
        str(epoch), BUILD_HOST, "".join(f"{tag}=0," for tag in RPM_ABSENT))).encode(),
        "identity, scriptlets or absent tags")
    check(answers["postin"] == script and answers["postun"] == script and bool(script),
          "post-install or post-remove script")
    check(sorted(answers["relations"].split(b"\n")) == sorted(
        [b""] + [f"R\t{item}".encode() for item in recipe["rpm"]["depends"]]
        + [f"P\t{name} = {version}-{release}".encode()]
        + [f"W\t{item}".encode() for item in recipe["rpm"]["recommends"]]),
        "Requires, Provides or Recommends")
    expected = {"/usr/" + path: facts for path, facts in approved_files.items()}
    directories = {str(parent) for path in expected
                   for parent in PurePosixPath(path).parents} - {"/"}
    rows = answers["files"].split(b"\n")
    check(rows[-1] == b"" and len(rows) <= MAX_MEMBERS, "file list")
    seen = set()
    for row in rows[:-1]:
        try:
            fields = row.decode("utf-8").split("\t")
        except UnicodeError:
            fields = ()
        check(len(fields) == 9, "file row")
        mode, user, group, size, digest, flags, link, mtime, path = fields
        check(path not in seen and (user, group, flags, link, mtime)
              == ("root", "root", "0", "", str(epoch)),
              f"owner, flags, link, time or duplicate of {path!r}")
        seen.add(path)
        if path in directories:
            check((mode, digest) == ("40755", ""), f"directory {path!r}")
            continue
        facts = expected.get(path)
        check(facts is not None and mode == "100" + facts["mode"][1:]
              and size == str(facts["size"]) and "sha256:" + digest == facts["sha256"],
              f"file {path!r}")
    check(seen >= set(expected), "missing files")


DEB_CONTROL_FIELDS = frozenset({
    "Package", "Version", "Section", "Priority", "Architecture", "Maintainer",
    "Installed-Size", "Depends", "Recommends", "Homepage", "Description",
})
MAX_CONTROL_MEMBER_BYTES = 16 * 1024 * 1024


def verify_deb_control(stream, approved_files, *, version, recipe, script, maintainer,
                       epoch):
    """Compare the control archive (``dpkg-deb --ctrl-tarfile``) with the approval.

    Its members must be exactly ``control``, ``md5sums``, ``postinst`` and
    ``postrm``, regular and owned by root: so no other maintainer script, no
    triggers and no conffiles. Both scripts must be the pinned hook file, 0755.
    ``control`` must have only the fields the recipe produces, with the recipe's
    package name, the approved version and release, amd64, the given maintainer
    and exactly the recipe's Depends and Recommends. ``md5sums`` must list the
    approved files and no other. Every member's time must be ``epoch``.
    Returns the checksum list, approved path to MD5, for ``verify_deb_data`` to
    compare with the data archive's bytes. ``Installed-Size`` must be the
    approved file total in whole KiB, which is what the pinned nfpm writes.
    """
    def check(condition, detail):
        _require(condition, f"DEB control differs from the approval: {detail}")

    members = {}
    try:
        with tarfile.open(fileobj=stream, mode="r|") as archive:
            for member in archive:
                name = member.name.removeprefix("./")
                if member.isdir() and name in ("", "."):
                    continue
                check(member.isreg() and name not in members
                      and (member.uid, member.gid, member.mtime) == (0, 0, epoch)
                      and member.uname in ("", "root") and member.gname in ("", "root")
                      and member.size <= MAX_CONTROL_MEMBER_BYTES and len(members) < 16,
                      f"member {name!r}")
                members[name] = (stat.S_IMODE(member.mode), archive.extractfile(member).read())
    except (tarfile.TarError, OSError, EOFError) as error:
        raise Refused("DEB control differs from the approval: unreadable archive") from error
    check(set(members) == {"control", "md5sums", "postinst", "postrm"}, "member set")
    check(members["postinst"] == (0o755, script) and members["postrm"] == (0o755, script)
          and bool(script), "maintainer scripts")
    fields, last = {}, None
    try:
        lines = members["control"][1].decode("utf-8").split("\n")
    except UnicodeError:
        lines = [""]
    check(lines[-1] == "", "control text")
    for line in lines[:-1]:
        if line.startswith(" ") and last is not None:
            continue
        key, separator, value = line.partition(": ")
        check(bool(separator) and key not in fields and key in DEB_CONTROL_FIELDS,
              f"control field {key!r}")
        fields[key] = last = value
    relations = recipe["deb"]
    wanted = {"Package": recipe["name"], "Version": f"{version}-{recipe['release']}",
              "Architecture": "amd64", "Maintainer": maintainer,
              "Installed-Size": str(
                  sum(facts["size"] for facts in approved_files.values()) // 1024),
              "Depends": ", ".join(relations["depends"]) or None,
              "Recommends": ", ".join(relations["recommends"]) or None}
    check(all(fields.get(key) == value for key, value in wanted.items()),
          "package identity or relations")
    try:
        sums = members["md5sums"][1].decode("utf-8").split("\n")
    except UnicodeError:
        sums = []
    listed = {line[38:]: line[:32] for line in sums[:-1]
              if re.fullmatch(r"[0-9a-f]{32}  usr/[^\x00-\x1f]+", line)}
    check(bool(sums) and sums[-1] == "" and len(listed) == len(sums) - 1
          and set(listed) == set(approved_files), "checksum list")
    return listed
