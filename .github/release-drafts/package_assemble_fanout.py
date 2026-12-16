"""Assemble the inputs of the two Linux fan-out lanes: Arch and Flatpak.

Both lanes repackage the release's own Linux tarball (``linux_tar_formats.py``):
they install the tarball the tar lane produced and uploaded, and build from
that tree. So they need no staged files of their own. Each needs one small
document, ``approval.json``, that names the release binding, the tarball's
SHA-256 and the lane's tools, and beside it the tools themselves:

* Arch: the pinned ``zstd``; the document lists the package dependencies.
* Flatpak: the pinned ``flatpak`` and ``ostree``, the ``metadata`` file
  written here and ``extra.tar``, the Git tree built in the pinned Sdk
  (``build_git_tree``, ``flatpak_git.py``); the document carries the digest
  of ``runtime-abi.json`` and the tree's inventory (``extraFiles``), which
  the lane installs under ``/app`` and reads back from the bundle.

The tarball does not exist when the inputs are assembled, so its digest is
predicted: ``predict_tarball`` runs the tar lane's own producer
(``make_linux_tarball.produce_from_verified_payload``) on the tar inputs
``package_assemble.assemble("tar", ...)`` wrote. That producer is
deterministic and uses the measured Jammy ``tar`` and ``gzip`` of the release
runner, so the tar lane later produces the same bytes; if it did not, the
fan-out lanes would refuse their documents. ``assemble`` for these kinds reads
the predicted tarball back against the staged inventory before it names it.

Where the application finds the agent: the lanes install the tarball's ``lib``
unchanged, under ``/usr`` in the Arch package and under ``/app`` in the
Flatpak, and the application looks in ``<program folder>/../lib/intcad``
(``packaged_runtime.rs`` ``roots_named``), so ``/usr/lib/intcad/mastra-agent``
and ``/app/lib/intcad/mastra-agent``.

Reviewed values that the admitted tree does not carry are constants here:
the Arch dependencies (the Arch names of the admitted recipe's DEB
dependencies; see ``DEB_TO_ARCH``), the Flatpak permissions of the published v0.1.3
package with network access added for the built-in agent, the environment
that tells the bundled Git where its helpers and templates are (no
permission), and one GNOME 51 runtime and SDK commit.

A ``.flatpak`` bundle cannot bind a runtime commit. It names the runtime
branch, which the lane fixes (``linux_tar_formats.produce_flatpak``), and a
user's Flatpak installs whatever commit branch 51 is at when they install or
update. So the commit constants constrain nothing a user gets: they name the
one runtime the agent can be tested in. ``check_flatpak_runtime`` does that
test: it deploys exactly that commit, runs the bundled Node and loads the
agent's native add-ons inside its sandbox. Only when its record for this
staged tree is given to ``assemble`` does ``runtime-abi.json`` say PASS, with
the commit that was deployed; otherwise it says NOT_RUN and why.

Everything lands in the new directory ``work/<kind>``: ``kit/``,
``approval.zip`` (artifact ``intcad-<kind>-approval``) and ``evidence/``. The
result is checked with the lane's own ``_approval`` before it is returned. The
refusals of the other lanes hold: the source must be the admitted tree, the
agent must have passed its check and its smoke, and the staged tree must be
this release's.
"""

import configparser
from dataclasses import dataclass
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import tarfile
from types import MappingProxyType
from typing import Mapping

import flatpak_git
import linux_format_readback as readback
import linux_tar_formats as formats
import linux_tarball_workflow as intake
import make_linux_tarball as producer
import package_assemble as base
import package_inputs
import package_tools


Refused = intake.Refused

# The Arch package's dependencies mirror the DEB dependencies of the admitted
# recipe, desktop/packaging/linux/nfpm.yaml, and must change with it: the
# recipe is read when the inputs are assembled, every DEB entry must be a key
# here, and the mapped packages with ARCH_EXTRA must be exactly
# ARCH_DEPENDENCIES, or the assembly is refused. The recipe names the libraries
# the program loads at run time as well as the ones it links, so nothing is
# left to another package's dependencies: winit loads libxkbcommon-x11 with
# dlopen and does not start on X11 without it.
DEB_TO_ARCH = MappingProxyType({
    "libc6 (>= 2.35)": "glibc",
    "libgcc-s1": "gcc-libs",
    "libxkbcommon0": "libxkbcommon",
    "libxkbcommon-x11-0": "libxkbcommon-x11",
    "libwayland-client0": "wayland",
    "libx11-6": "libx11",
    "libx11-xcb1": "libx11",
    "libxcb1": "libxcb",
    "libxcursor1": "libxcursor",
    "libxi6": "libxi",
    "libvulkan1 | libegl1": "vulkan-icd-loader",
    "libgtk-3-0t64 | libgtk-3-0": "gtk3",
    "libwebkit2gtk-4.1-0": "webkit2gtk-4.1",
})
# What the recipe does not name and Arch needs: intcad links libglib-2.0 and
# libgobject-2.0 directly (readelf NEEDED; a DEB gets them with GTK), the
# bundled Node links libstdc++, which Arch's gcc-libs brings with libgcc, and
# the package installs icons into folders hicolor-icon-theme owns.
ARCH_EXTRA = ("glib2", "hicolor-icon-theme")
ARCH_DEPENDENCIES = (
    "glibc", "gcc-libs", "glib2", "gtk3", "webkit2gtk-4.1", "libxkbcommon",
    "libxkbcommon-x11", "wayland", "libx11", "libxcb", "libxcursor", "libxi",
    "vulkan-icd-loader", "hicolor-icon-theme",
)
# The recipe's DEB recommendations and their Arch names. The lane's .PKGINFO
# writer has only ``depend`` lines (linux_tar_formats.produce_arch), so these
# are recorded in the evidence and not declared in the package.
DEB_RECOMMENDS_TO_ARCH = MappingProxyType({
    "mesa-vulkan-drivers": "vulkan-driver",
    "libegl-mesa0": "mesa",
    "xdg-desktop-portal": "xdg-desktop-portal",
})
# The finish-args of the v0.1.3 manifest
# (packaging/linux/flatpak/ai.intgral.intcad.bundle.yml), and network access,
# which v0.1.3 withheld: the built-in agent has to reach the model service.
# Then the bundled Git's environment (flatpak_git.ENVIRONMENT): not a permission.
FLATPAK_FINISH_ARGS = (
    "--socket=wayland", "--socket=x11", "--share=ipc", "--device=dri",
    "--filesystem=xdg-documents",
    "--filesystem=~/.var/app/ai.storyteller.solidcraft:ro",
    "--filesystem=~/.var/app/ai.storyteller.solvecraft:ro",
    "--share=network",
    "--env=GIT_EXEC_PATH=/app/libexec/git-core",
    "--env=GIT_TEMPLATE_DIR=/app/share/git-core/templates",
)
FLATPAK_ENVIRONMENT = flatpak_git.ENVIRONMENT
# The same permissions as Flatpak writes them in an application's metadata.
FLATPAK_CONTEXT = (
    ("shared", ("network", "ipc")),
    ("sockets", ("x11", "wayland")),
    ("devices", ("dri",)),
    ("filesystems", ("xdg-documents", "~/.var/app/ai.storyteller.solidcraft:ro",
                     "~/.var/app/ai.storyteller.solvecraft:ro")),
)
FLATPAK_RUNTIME = "org.gnome.Platform/x86_64/51"
FLATPAK_SDK = flatpak_git.SDK_REF
# Flathub's commits of the two refs on 2026-12-14 (GNOME 51.2, built
# 2026-12-12), read with ``flatpak remote-info --show-commit`` from the
# GPG-verified remote. ``check_flatpak_runtime`` deploys the runtime commit
# and ``build_git_tree`` the Sdk commit, the build input of the bundled Git;
# nothing here says the check was run (see the module text above).
FLATPAK_RUNTIME_COMMITS = MappingProxyType({
    "runtime": "18d6cb3c63a9e3578f1ae8607f67c8889bce00df7d7b57b60b282a9947a3bc1a",
    "sdk": flatpak_git.SDK_COMMIT,
})
FLATPAK_REMOTE = MappingProxyType({
    "url": "https://dl.flathub.org/repo/", "collection": "org.flathub.Stable"})
MAX_APPROVAL_BYTES = 64 * 1024
MAX_METADATA_BYTES = 64 * 1024
MAX_TOOL_BYTES = 128 * 1024 * 1024
# Kit members per kind: member -> tool lock entry (None: written here; BUILT:
# the Git tree's archive). The limits above are linux_tar_formats.prepare_format's.
BUILT = "built"
KIT = MappingProxyType({
    "arch": {"zstd": "zstd"},
    "flatpak": {"flatpak": "flatpak", "ostree": "ostree", "metadata": None,
                formats.EXTRA_MEMBER: BUILT},
})
GIT_BUILD_TIMEOUT = 3600


@dataclass(frozen=True)
class Tarball:
    """The Linux tarball the fan-out lanes will install, by name and digest."""

    path: Path
    name: str
    sha256: str
    bytes: int


@dataclass(frozen=True)
class RuntimeCheck:
    """What ``check_flatpak_runtime`` measured in the pinned runtime.

    The three Git fields are optional for the old waiting-run/rehearsal path;
    on the same-run release path they are required and bind the runtime
    result to the verified Git tree and pinned Sdk commit.
    """

    subject: str
    staged_identity: str
    runtime_commit: str
    node_version: str
    native_addons: int
    flatpak_sha256: str
    bundle_sha256: str | None
    sdk_commit: str | None = None
    git_version: str | None = None
    git_archive_sha256: str | None = None


@dataclass(frozen=True)
class FanoutArtifacts:
    """The assembled inputs of one fan-out lane."""

    kind: str
    root: Path
    kit: Path
    approval: Path
    approval_sha256: str
    approval_artifact: str
    kit_archive: Path
    kit_archive_sha256: str
    evidence: Mapping[str, Path]
    tarball: Tarball
    files: Mapping[str, Mapping[str, object]]
    file_count: int
    total_bytes: int


def predict_tarball(artifacts: base.Artifacts,
                    release: package_inputs.ReleaseInputs
                    | package_inputs.LinuxInputs,
                    work: Path) -> Tarball:
    """Produce the tarball the tar lane will produce, from its assembled inputs.

    ``artifacts`` is what ``package_assemble.assemble("tar", ...)`` returned
    for ``release``. ``release`` is the waiting-run ``ReleaseInputs`` or the
    verified same-run ``LinuxInputs`` lane. The lane's own code takes the
    document and the auxiliary archive in and runs the deterministic producer
    in the new directory ``work``; it refuses unless ``/usr/bin/tar`` and
    ``/usr/bin/gzip`` are the measured Jammy programs.
    """
    intake._require(type(artifacts) is base.Artifacts and artifacts.kind == "tar",
                    "predicting the tarball needs the tar lane's assembled inputs")
    if type(release) is package_inputs.LinuxInputs:
        context = base._context(release)
        base._require_selected_lane(context, "linux")
        facts = base._linux_facts(release, context)
        binding = context.binding
        payload = release.payload
    elif type(release) is package_inputs.ReleaseInputs:
        context = base._context(release)
        facts = base._linux_facts(release, context)
        binding = context.binding
        payload = release.linux_payload
    else:
        raise Refused("invalid release inputs")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "package work directory must be absolute")
    base._new_directory(work)
    raw = intake._read_zip_entries(
        artifacts.kit_archive, {"approval.json": intake.MAX_APPROVAL_BYTES})["approval.json"]
    approval = intake._validate_approval(
        raw, pin=artifacts.approval_sha256, binding=binding, facts=facts)
    intake._check_auxiliary(artifacts.auxiliary_archive, approval)
    auxiliary = intake._extract_auxiliary(artifacts.auxiliary_archive, approval,
                                          work / "auxiliary")
    paths = {name: work / name for name in ("approval.json", "binding.json", "facts.json")}
    base._write(paths["approval.json"], raw, 0o644)
    base._write(paths["binding.json"], json.dumps(binding).encode(), 0o644)
    base._write(paths["facts.json"], json.dumps(facts).encode(), 0o644)
    try:
        tarball, _ = producer.produce_from_verified_payload(
            payload_zip=payload, verified_facts=paths["facts.json"],
            expected_binding=paths["binding.json"], approval_path=paths["approval.json"],
            approval_sha256=artifacts.approval_sha256, auxiliary_snapshot=auxiliary,
            output=work / "tarball")
    except producer.Refused as error:
        raise Refused(f"the tar lane's producer refused: {error}; predicting the "
                      "tarball needs the measured Jammy tar and gzip") from None
    size, digest = intake._hash_path(tarball)
    return Tarball(path=tarball, name=tarball.name, sha256=digest, bytes=size)


def _host_run(argv, *, env, timeout):
    """Run one command with exactly ``env``; return its status and output."""
    try:
        done = subprocess.run(argv, env=env, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                              timeout=timeout)
    except (OSError, subprocess.SubprocessError):
        return 1, b""
    return done.returncode, done.stdout


# Loads every native add-on below the folder given as its argument.
_ADDON_SCRIPT = (
    "const fs=require('fs'),path=require('path');let loaded=0;const failed=[];"
    "const walk=d=>{for(const e of fs.readdirSync(d,{withFileTypes:true})){"
    "const f=path.join(d,e.name);if(e.isDirectory())walk(f);"
    "else if(f.endsWith('.node')){try{process.dlopen({exports:{}},f);loaded++}"
    "catch(x){failed.push(f+': '+String(x.message).slice(0,200))}}}};"
    "walk(process.argv[1]);console.log(JSON.stringify({loaded,failed}))")
RUNTIME_INSTALL_TIMEOUT = 3600
RUNTIME_RUN_TIMEOUT = 300


def _pinned_flatpak(tools, flatpak):
    """Return the digest of the host's flatpak, which must be the tool lock's bytes."""
    try:
        with producer._regular(flatpak) as stream:
            digest = producer._measure(stream)[1]
    except (OSError, producer.Refused):
        digest = None
    intake._require(digest == tools.tool("flatpak").executable_sha256,
                    "the host's flatpak is not the pinned flatpak")
    return digest


def _flatpak_home(home):
    """Create the user installation's runtime folder; return the commands' environment."""
    try:
        (home / "run").mkdir(parents=True, exist_ok=True)
        os.chmod(home / "run", 0o700)
    except OSError:
        raise Refused("Flatpak home cannot be created") from None
    return {"HOME": str(home), "XDG_RUNTIME_DIR": str(home / "run"),
            "PATH": "/usr/bin:/bin", "LC_ALL": "C"}


def _flatpak_runner(runner, env):
    def run(label, *argv, timeout=RUNTIME_INSTALL_TIMEOUT):
        status, output = runner([str(part) for part in argv], env=dict(env),
                                timeout=timeout)
        intake._require(status == 0, f"{label} failed")
        return output.decode("utf-8", "replace").strip()
    return run


def deploy_flatpak_runtime(home: Path, ref: str, commit: str, *, runner=_host_run,
                           flatpak: Path = Path("/usr/bin/flatpak")) -> str:
    """Deploy exactly ``commit`` of the runtime ``ref`` into the user installation at ``home``.

    Installs from Flathub when the ref is missing, moves it to ``commit``
    when another commit is deployed, and reads the deployed commit back.
    Nothing is downloaded when ``commit`` is already deployed.
    """
    intake._require(isinstance(home, Path) and home.is_absolute(),
                    "Flatpak home must be absolute")
    label = "Sdk" if ref == FLATPAK_SDK else "runtime"
    env = _flatpak_home(home)
    run = _flatpak_runner(runner, env)
    quiet = ("--user", "-y", "--noninteractive")
    info = (flatpak, "info", "--user", "--show-commit", ref)
    status, output = runner([str(part) for part in info], env=dict(env),
                            timeout=RUNTIME_RUN_TIMEOUT)
    if status != 0:
        run("flatpak remote-add", flatpak, "remote-add", "--user", "--if-not-exists",
            "flathub", formats.RUNTIME_REPO)
        run(f"flatpak install of the {label}", flatpak, "install", *quiet, "--no-related",
            "flathub", "runtime/" + ref)
    if status != 0 or output.decode("utf-8", "replace").strip() != commit:
        run(f"flatpak update to the pinned {label} commit", flatpak, "update", *quiet,
            "--no-related", f"--commit={commit}", "runtime/" + ref)
    deployed = run("flatpak info", *info, timeout=RUNTIME_RUN_TIMEOUT)
    intake._require(deployed == commit,
                    f"deployed {label} commit is not the pinned {label} commit")
    return deployed


def build_git_tree(tools: package_tools.ToolLock, home: Path, work: Path, *,
                   runner=_host_run, flatpak: Path = Path("/usr/bin/flatpak"),
                   opener=None, jobs: int | None = None) -> flatpak_git.GitTree:
    """Build the Flatpak's Git in the pinned Sdk and require the pinned tree.

    The control-code step of the dedicated Git job (``flatpak_git.py``). The
    release archive is fetched and verified from the tool lock into the new
    folder ``work``; the host's flatpak, which must be the lock's bytes,
    deploys ``FLATPAK_RUNTIME_COMMITS["sdk"]`` into the user installation at
    ``home``; ``flatpak_git.RECIPE`` runs in that Sdk without network and
    with only ``flatpak_git.BUILD_ENVIRONMENT``. The shipped files are copied
    out (``flatpak_git.compose_tree``), written to ``work/extra.tar``, and the
    result must be exactly ``flatpak_git.GIT_FILES``.

    This needs the network (kernel.org once, Flathub: about 1 GB for the Sdk
    once), the Flatpak package, a system bus, ``dbus-run-session`` and a host
    where ``bwrap`` may create its sandbox.
    """
    intake._require(type(tools) is package_tools.ToolLock, "invalid tool lock")
    intake._require(isinstance(work, Path) and work.is_absolute(),
                    "Git work folder must be absolute")
    source_tool = tools.tool(flatpak_git.SOURCE_TOOL)
    _pinned_flatpak(tools, flatpak)
    base._new_directory(work)
    opener = package_tools.tool_opener() if opener is None else opener
    unpacked = package_tools.fetch_tool(tools, flatpak_git.SOURCE_TOOL, work / "tools", opener)
    source = unpacked / flatpak_git.SOURCE_ROOT
    intake._require(source.is_dir() and not source.is_symlink(),
                    "Git release archive has no source folder")
    deploy_flatpak_runtime(home, FLATPAK_SDK, FLATPAK_RUNTIME_COMMITS["sdk"],
                           runner=runner, flatpak=flatpak)
    install = work / "install"
    base._mkdir(install)
    if jobs is None:
        jobs = os.cpu_count() or 1
    intake._require(type(jobs) is int and 0 < jobs <= 256, "invalid Git build jobs")
    argv = ["/usr/bin/dbus-run-session", "--", flatpak, "run", "--user", "--no-a11y-bus",
            "--no-documents-portal", "--unshare=network", f"--filesystem={work}",
            "--command=/usr/bin/env", FLATPAK_SDK, "-i", *flatpak_git.BUILD_ENVIRONMENT,
            "/bin/sh", "-euc", flatpak_git.RECIPE, "sh", source, install, str(jobs)]
    status, output = runner([str(part) for part in argv], env=_flatpak_home(home),
                            timeout=GIT_BUILD_TIMEOUT)
    tail = output.decode("utf-8", "replace")[-600:]
    intake._require(status == 0, f"Git build in the pinned Sdk failed: {tail}")
    files = flatpak_git.compose_tree(install / "app", source, work / "tree", source_tool)
    archive = work / formats.EXTRA_MEMBER
    flatpak_git.write_archive(work / "tree", files, archive)
    size, digest = intake._hash_path(archive)
    tree = flatpak_git.GitTree(root=work / "tree", files=MappingProxyType(files),
                               archive=archive, archive_sha256=digest, archive_bytes=size)
    flatpak_git.verify_git_tree(tree)
    return tree


def check_flatpak_runtime(staged: base.Staged, tools: package_tools.ToolLock,
                          home: Path, *, bundle: Path | None = None,
                          runner=_host_run,
                          flatpak: Path = Path("/usr/bin/flatpak"),
                          git_tree: flatpak_git.GitTree | None = None) -> RuntimeCheck:
    """Run the bundled Node and its native add-ons inside the pinned runtime.

    The host's ``flatpak``, which must be the tool lock's bytes, deploys the
    runtime at exactly ``FLATPAK_RUNTIME_COMMITS["runtime"]`` into a user
    installation below ``home`` (kept, so a later call downloads nothing),
    and the deployed commit is read back. Then, in that runtime's sandbox:
    ``node --version`` must be the version the agent states, and every
    ``*.node`` file of the agent must load. Without ``bundle`` the staged
    agent folder is mounted read-only into the runtime; its record is what
    ``assemble("flatpak", ..., runtime_check=...)`` takes. With ``bundle``
    the produced bundle is installed and its own ``/app`` agent is run; that
    record cannot enter the evidence the bundle was made from.

    When ``git_tree`` is given (the verified tree built by
    ``build_git_tree``), the tree is also mounted read-only in the same
    runtime and its exact ``bin/git`` binary is executed, requiring
    ``git version 2.56.1``; the record then binds the tree archive digest,
    the Sdk commit and the measured version. This is a staged-tree check:
    a bundle check does not take a Git tree.

    This needs the network (Flathub, about 435 MB once), the Flatpak package,
    a system bus, ``dbus-run-session`` and a host where ``bwrap`` may create
    its sandbox. It does not start the application or reach a model service.
    """
    intake._require(git_tree is None or bundle is None,
                    "a bundle check does not take a Git tree")
    if git_tree is not None:
        git_archive = flatpak_git.verify_git_tree(git_tree)
        git_archive_sha256 = intake._sha(git_archive)
        intake._require(git_archive_sha256 == git_tree.archive_sha256,
                        "Git tree archive differs from its recorded digest")
    intake._require(type(staged) is base.Staged, "invalid staged tree")
    intake._require(type(tools) is package_tools.ToolLock, "invalid tool lock")
    intake._require(isinstance(home, Path) and home.is_absolute(),
                    "Flatpak home must be absolute")
    digest = _pinned_flatpak(tools, flatpak)
    agent = staged.stage / base.AGENT.rstrip("/")
    addons = sum(1 for name in staged.files
                 if name.startswith(base.AGENT + "node_modules/") and name.endswith(".node"))
    intake._require(addons > 0, "staged agent has no native add-ons to load")
    try:
        with producer._regular(agent / "agent.json") as stream:
            raw = stream.read(1024 * 1024)
        manifest = json.loads(raw)
    except (OSError, ValueError, producer.Refused):
        raise Refused("staged agent manifest is unreadable") from None
    intake._require(
        intake._sha(raw) == staged.files[base.AGENT + "agent.json"]["sha256"]
        and type(manifest) is dict and type(manifest.get("node")) is str,
        "staged agent manifest differs from its inventory or names no Node")
    env = _flatpak_home(home)
    run = _flatpak_runner(runner, env)
    quiet = ("--user", "-y", "--noninteractive")
    deployed = deploy_flatpak_runtime(home, FLATPAK_RUNTIME, FLATPAK_RUNTIME_COMMITS["runtime"],
                                      runner=runner, flatpak=flatpak)
    session = ("/usr/bin/dbus-run-session", "--", flatpak, "run", "--user",
               "--no-a11y-bus", "--no-documents-portal")
    if bundle is None:
        node, inside, target = agent / "node", agent, FLATPAK_RUNTIME
        session += (f"--filesystem={staged.stage}:ro",)
        if git_tree is not None:
            session += (f"--filesystem={git_tree.root}:ro",)
        bundle_digest = None
    else:
        bundle_digest = intake._hash_path(bundle)[1]
        run("flatpak install of the bundle", flatpak, "install", *quiet, "--reinstall",
            "--bundle", bundle)
        inside = PurePosixPath("/app") / base.AGENT.rstrip("/")
        node, target = inside / "node", formats.APP_ID
    version = run("sandbox run of the bundled Node", *session, f"--command={node}",
                  target, "--version", timeout=RUNTIME_RUN_TIMEOUT)
    intake._require(version == "v" + manifest["node"],
                    "bundled Node did not report the agent's Node version in the runtime")
    answer = run("sandbox run of the native add-ons", *session, f"--command={node}",
                 target, "-e", _ADDON_SCRIPT, inside / "node_modules",
                 timeout=RUNTIME_RUN_TIMEOUT)
    try:
        loaded = json.loads(answer.splitlines()[-1])
        count, failed = loaded["loaded"], loaded["failed"]
    except (ValueError, KeyError, IndexError, TypeError):
        raise Refused("native add-ons gave no answer in the runtime") from None
    intake._require(failed == [] and count == addons,
                    f"native add-ons did not all load in the runtime: {failed!r}"[:600])
    if git_tree is not None:
        # The verified binary is reached only through the read-only mount,
        # never through the host's PATH or /usr/bin/git.
        git_binary = git_tree.root / "bin" / "git"
        reported = run(
            "sandbox run of the verified Git binary", *session,
            f"--command={git_binary}", target, "--version",
            timeout=RUNTIME_RUN_TIMEOUT)
        expected = f"git version {flatpak_git.GIT_VERSION}"
        intake._require(reported == expected,
                        "verified Git binary did not report git version 2.56.1 in the runtime")
        git_fields = {
            "sdk_commit": FLATPAK_RUNTIME_COMMITS["sdk"],
            "git_version": flatpak_git.GIT_VERSION,
            "git_archive_sha256": git_archive_sha256,
        }
    else:
        git_fields = {}
    return RuntimeCheck(
        subject="staged-tree" if bundle is None else "bundle",
        staged_identity=staged.identity, runtime_commit=deployed, node_version=version,
        native_addons=count, flatpak_sha256=digest, bundle_sha256=bundle_digest,
        **git_fields)


def assemble_fanout(kind, release, agent, tools, work, *, source, staged, tarball,
                    opener, image, zstd, local_reference, runtime_check=None,
                    git_tree=None):
    """Write one fan-out lane's document, kit and evidence.

    Called by ``package_assemble.assemble`` for ``arch`` and ``flatpak``, with
    its arguments. ``release``/``agent`` are the waiting-run pair or the
    verified same-run ``LinuxInputs``/``AgentInputs`` pair. ``staged`` is the
    tree ``package_assemble.stage`` wrote and ``tarball`` what
    ``predict_tarball`` returned; both are required. The Flatpak also requires
    ``git_tree``, what ``build_git_tree`` returned (or its artifact, read
    back): it must be exactly ``flatpak_git.GIT_FILES``.
    """
    intake._require(kind in KIT, f"unknown package kind {kind!r}")
    intake._require(type(tools) is package_tools.ToolLock, "invalid tool lock")
    same_run = base._arguments(release, agent, work, source)
    intake._require(type(staged) is base.Staged,
                    "a fan-out lane needs the staged tree its tarball was made from")
    intake._require(type(tarball) is Tarball,
                    "a fan-out lane needs the predicted tarball")
    context = base._context(release)
    base._require_selected_lane(context, "linux")
    facts = base._linux_facts(release, context)
    agent_build, pins = base._prepare_agent(
        agent, context, lane="linux", local_reference=local_reference)
    binding = context.binding
    if not same_run:
        _require_runtime_check(kind, False, staged, tools, runtime_check)
    candidate = package_inputs.read_candidate(source, release)
    rows = base._agent(agent_build, local_reference)
    version = binding["version"]
    # linux_tar_formats.stage_for_format looks for the policy version's name.
    intake._require(version == producer.payload.PRODUCT_VERSION,
                    "release version is not the build policy's product version, "
                    "whose tarball the fan-out lanes look for")
    if kind == "flatpak":
        intake._require(git_tree is not None,
                        "the Flatpak needs the Git tree built in the pinned Sdk")
        git_archive = flatpak_git.verify_git_tree(git_tree)
    else:
        intake._require(git_tree is None, "only the Flatpak takes a Git tree")
        git_archive = None
    members = _kit_plan(kind, tools, git_archive)
    optional = _arch_dependencies(candidate) if kind == "arch" else None
    if image is None:
        image = package_tools.host_image(tools)
    base._verify_staged(
        staged, base._identity(context, agent_build, rows, candidate,
                               local_reference, pins=pins, facts=facts))
    base._check_stage_build_info(context, "linux", staged.stage)
    if same_run:
        _require_runtime_check(kind, True, staged, tools, runtime_check,
                               git_tree=git_tree)
    files = dict(staged.files)
    _verify_tarball(tarball, f"intcad-{version}-linux-x86_64", files)

    root = work / kind
    base._new_directory(root)
    kit, evidence = root / "kit", root / "evidence"
    base._fetch_kit(members, tools, root / "tools", opener, image, zstd)
    base._mkdir(kit)
    for name, member in members.items():
        base._write(kit / name, member["raw"], member["mode"])

    def document(name, **fields):
        return {"schemaVersion": 1, "kind": base.EVIDENCE_KIND, "document": name,
                "format": kind, "target": base.TARGET,
                "bindingSha256": context.binding_sha256,
                "source": base._source_identity(binding, candidate),
                "tarballSha256": tarball.sha256, **fields}

    digests = {name: intake._sha(member["raw"]) for name, member in members.items()}
    documents = {"toolchain": document(
        "toolchain", lockSha256=tools.sha256,
        hostImage={"runner": image.label, "imageOS": image.image_os,
                   "imageVersion": image.image_version,
                   "architecture": image.architecture},
        tarball={"name": tarball.name, "bytes": tarball.bytes},
        **({"artifactPins": pins} if pins is not None else {}),
        **({"dependencies": list(ARCH_DEPENDENCIES),
            "optionalDependenciesNotDeclared": optional,
            "dependencySource": {
                "path": base.RECIPES + "nfpm.yaml",
                "gitBlob": candidate.blobs[base.RECIPES + "nfpm.yaml"][1]}}
           if kind == "arch" else {}),
        members=[{"member": name, "sha256": digests[name],
                  "bytes": len(member["raw"]), "mode": f"{member['mode']:04o}",
                  **_member_origin(member, tools, git_tree)}
                 for name, member in members.items()])}
    if kind == "flatpak":
        documents["runtimeAbi"] = document(
            "runtime-abi", metadataSha256=digests["metadata"],
            finishArgs=list(FLATPAK_FINISH_ARGS),
            environment=dict(FLATPAK_ENVIRONMENT),
            runtime={"ref": "runtime/" + FLATPAK_RUNTIME,
                     "commit": FLATPAK_RUNTIME_COMMITS["runtime"]},
            sdk={"ref": "runtime/" + FLATPAK_SDK,
                 "commit": FLATPAK_RUNTIME_COMMITS["sdk"]},
            remote=dict(FLATPAK_REMOTE),
            agentInstalledAt="/app/" + base.AGENT.rstrip("/"),
            git={"version": flatpak_git.GIT_VERSION, "installedAt": "/app",
                 "files": len(git_tree.files)},
            **_runtime_checks(runtime_check))
    base._mkdir(evidence)
    paths = {}
    for key, value in documents.items():
        paths[key] = evidence / ("runtime-abi.json" if key == "runtimeAbi"
                                 else "toolchain.json")
        base._write(paths[key], base._encode(value), 0o644)

    approval = {"format": kind, "bindingSha256": context.binding_sha256,
                "tarballSha256": tarball.sha256, "tools": digests}
    if kind == "arch":
        approval["dependencies"] = list(ARCH_DEPENDENCIES)
    else:
        approval["runtimeAbiSha256"] = intake._sha(paths["runtimeAbi"].read_bytes())
        approval["extraFiles"] = {name: dict(row) for name, row in git_tree.files.items()}
    raw = (json.dumps(approval, sort_keys=True, separators=(",", ":")) + "\n").encode()
    intake._require(len(raw) <= MAX_APPROVAL_BYTES,
                    "package document exceeds the lane's size limit")
    base._write(kit / "approval.json", raw, 0o644)
    for written in (kit, evidence):
        base._fix_times(written)
    kit_archive = root / "approval.zip"
    base._zip(kit_archive, [(name, kit / name, 0o644 if name == "approval.json"
                             else members[name]["mode"])
                            for name in ("approval.json", *members)])
    size, kit_digest = intake._hash_path(kit_archive)
    intake._require(size <= intake.MAX_APPROVAL_ARCHIVE_BYTES,
                    "approval.zip exceeds the lane's transport limit")

    # The lane's own acceptance of exactly what was written
    # (linux_tar_formats.prepare_format and _approval).
    pin = intake._sha(raw)
    entries = intake._read_zip_entries(kit_archive, {
        "approval.json": MAX_APPROVAL_BYTES,
        **{name: member["limit"] for name, member in members.items()}})
    accepted = formats._approval(kind, kit / "approval.json", pin, {
        "RELEASE_BINDING_SHA256": context.binding_sha256,
        "INTCAD_LINUX_TAR_TARBALL_SHA256": tarball.sha256})
    intake._require(set(members) == set(formats.TOOLS[kind])
                    and all(intake._sha(entries[name]) == accepted["tools"][name]
                            for name in members),
                    "kit member differs from the package document")
    return FanoutArtifacts(
        kind=kind, root=root, kit=kit, approval=kit / "approval.json",
        approval_sha256=pin, approval_artifact=f"intcad-{kind}-approval",
        kit_archive=kit_archive, kit_archive_sha256=kit_digest,
        evidence=MappingProxyType(paths), tarball=tarball,
        files=MappingProxyType(files), file_count=len(files),
        total_bytes=sum(row["size"] for row in files.values()))


def _require_runtime_check(kind, same_run, staged, tools, runtime_check,
                           *, git_tree=None):
    """Require the Flatpak runtime evidence; same-run needs a full match."""
    if not same_run:
        # Old rehearsal/lane compatibility: a record is optional, but if
        # supplied it must already be for this staged tree and pinned runtime.
        intake._require(
            runtime_check is None or (
                kind == "flatpak" and type(runtime_check) is RuntimeCheck
                and runtime_check.subject == "staged-tree"
                and runtime_check.staged_identity == staged.identity
                and runtime_check.runtime_commit == FLATPAK_RUNTIME_COMMITS["runtime"]),
            "runtime check is not of this staged tree in the pinned runtime")
        return
    if kind != "flatpak":
        intake._require(runtime_check is None,
                        "only the Flatpak lane takes a runtime check")
        return
    intake._require(
        type(runtime_check) is RuntimeCheck
        and runtime_check.subject == "staged-tree"
        and runtime_check.bundle_sha256 is None
        and runtime_check.staged_identity == staged.identity
        and runtime_check.runtime_commit == FLATPAK_RUNTIME_COMMITS["runtime"],
        "runtime check is not a verified staged-tree record of this tree in "
        "the pinned runtime")
    locked = tools.tool("flatpak").executable_sha256
    intake._require(
        intake._matches(intake.SHA, runtime_check.flatpak_sha256)
        and runtime_check.flatpak_sha256 == locked,
        "runtime check does not name the locked flatpak program")
    agent = staged.stage / base.AGENT.rstrip("/")
    addons = sum(
        1 for name in staged.files
        if name.startswith(base.AGENT + "node_modules/") and name.endswith(".node"))
    intake._require(
        addons > 0 and type(runtime_check.native_addons) is int
        and runtime_check.native_addons == addons,
        "runtime check native add-on count differs from the staged tree inventory")
    try:
        with producer._regular(agent / "agent.json") as stream:
            raw = stream.read(1024 * 1024)
        manifest = json.loads(raw)
    except (OSError, ValueError, producer.Refused):
        raise Refused("runtime check cannot read the staged agent manifest") from None
    intake._require(
        intake._sha(raw) == staged.files[base.AGENT + "agent.json"]["sha256"]
        and type(manifest) is dict and type(manifest.get("node")) is str
        and bool(manifest["node"]),
        "staged agent manifest differs from its inventory or names no Node",
    )
    intake._require(
        runtime_check.node_version == "v" + manifest["node"],
        "runtime check Node version differs from the staged agent")
    intake._require(
        type(git_tree) is flatpak_git.GitTree
        and runtime_check.sdk_commit == FLATPAK_RUNTIME_COMMITS["sdk"]
        and runtime_check.git_version == flatpak_git.GIT_VERSION
        and intake._matches(intake.SHA, runtime_check.git_archive_sha256)
        and runtime_check.git_archive_sha256 == git_tree.archive_sha256,
        "runtime check does not bind the verified Git tree and pinned Sdk commit")


def _runtime_checks(record):
    """Say PASS only for what ``check_flatpak_runtime`` measured."""
    if record is None:
        return {"checks": {"nodeRunsInRuntime": "NOT_RUN",
                           "nativeAddonsLoadInRuntime": "NOT_RUN",
                           "agentSmokeInRuntime": "NOT_RUN"},
                "checksReason": "the runtime check was not run for this assembly"}
    checks = {"nodeRunsInRuntime": "PASS", "nativeAddonsLoadInRuntime": "PASS",
              # The check runs Node and loads the add-ons; no smoke.
              "agentSmokeInRuntime": "NOT_RUN"}
    measured = {"runtimeCommit": record.runtime_commit,
                "nodeVersion": record.node_version,
                "nativeAddons": record.native_addons,
                "flatpakSha256": record.flatpak_sha256}
    if record.git_version is not None or record.git_archive_sha256 is not None \
            or record.sdk_commit is not None:
        checks["gitRunsInRuntime"] = "PASS"
        measured.update({
            "sdkCommit": record.sdk_commit,
            "gitVersion": record.git_version,
            "gitArchiveSha256": record.git_archive_sha256,
        })
    return {"checks": checks, "measured": measured}


def _member_origin(member, tools, git_tree):
    """Say where one kit member came from, for the toolchain evidence."""
    if member["origin"] == "generated":
        return {"origin": "generated"}
    if member["origin"] == BUILT:
        source = tools.tool(flatpak_git.SOURCE_TOOL)
        return {"origin": BUILT, "build": {
            "git": flatpak_git.GIT_VERSION,
            "source": {"tool": source.name, **base._tool_pin(source)},
            "sdk": {"ref": "runtime/" + FLATPAK_SDK, "commit": FLATPAK_RUNTIME_COMMITS["sdk"]},
            "recipeSha256": intake._sha(flatpak_git.RECIPE.encode()),
            "files": len(git_tree.files),
            "bytes": sum(row["size"] for row in git_tree.files.values())}}
    return {"origin": "tool", "tool": member["tool"].name, **base._tool_pin(member["tool"])}


def _kit_plan(kind, tools, git_archive=None):
    """Resolve every kit member's pin or bytes before anything is fetched."""
    members = {}
    for name, entry in sorted(KIT[kind].items()):
        if entry is None:
            members[name] = {"origin": "generated", "tool": None, "mode": 0o644,
                             "limit": MAX_METADATA_BYTES, "raw": _flatpak_metadata()}
            continue
        if entry == BUILT:
            # The source pin must be in the lock: publication attaches it.
            tools.tool(flatpak_git.SOURCE_TOOL)
            intake._require(type(git_archive) is bytes and 0 < len(git_archive) <= MAX_TOOL_BYTES,
                            "the Flatpak needs the Git tree built in the pinned Sdk")
            members[name] = {"origin": BUILT, "tool": None, "mode": 0o644,
                             "limit": MAX_TOOL_BYTES, "raw": git_archive}
            continue
        tool = tools.tool(entry)
        intake._require(tool.executable_path is not None,
                        f"tool {entry!r} pins no executable")
        members[name] = {"origin": "tool", "tool": tool, "mode": 0o755,
                         "limit": MAX_TOOL_BYTES, "sha256": tool.executable_sha256}
    if kind == "arch":
        # The lane's own rule for a dependency (linux_tar_formats.produce_arch).
        intake._require(
            len(set(ARCH_DEPENDENCIES)) == len(ARCH_DEPENDENCIES) and all(
                re.fullmatch(r"[a-z0-9@_+.-]+(?:[<>=]{1,2}[a-zA-Z0-9:._+-]+)?", name)
                for name in ARCH_DEPENDENCIES), "invalid Arch dependency list")
    return members


def _arch_dependencies(candidate):
    """Require the Arch list to mirror the admitted recipe; return the optional names."""
    raw = base._source_bytes(candidate, base.RECIPES + "nfpm.yaml", 64 * 1024)
    try:
        declared = readback.recipe_declarations(raw)["deb"]
    except producer.Refused as error:
        raise Refused(str(error)) from None
    for entry in declared["depends"]:
        intake._require(entry in DEB_TO_ARCH,
                        f"DEB dependency {entry!r} has no Arch package in DEB_TO_ARCH")
    for entry in declared["recommends"]:
        intake._require(entry in DEB_RECOMMENDS_TO_ARCH,
                        f"DEB recommendation {entry!r} has no Arch package in "
                        "DEB_RECOMMENDS_TO_ARCH")
    # Two DEB entries can share one Arch package (libx11-6, libx11-xcb1), so the
    # DEB list itself must be the mapped list: dropping or repeating one entry
    # would otherwise leave the Arch set unchanged.
    mirrored = {DEB_TO_ARCH[entry] for entry in declared["depends"]} | set(ARCH_EXTRA)
    intake._require(
        sorted(declared["depends"]) == sorted(DEB_TO_ARCH)
        and mirrored == set(ARCH_DEPENDENCIES) and len(set(ARCH_DEPENDENCIES)) == len(ARCH_DEPENDENCIES),
        "Arch dependencies differ from the admitted recipe's DEB dependencies: "
        f"{sorted(mirrored ^ set(ARCH_DEPENDENCIES))}")
    return [DEB_RECOMMENDS_TO_ARCH[entry] for entry in DEB_RECOMMENDS_TO_ARCH
            if entry in declared["recommends"]]


def _flatpak_metadata():
    """Return the application metadata ``flatpak build-finish`` is given."""
    lines = ["[Application]", f"name={formats.APP_ID}", f"runtime={FLATPAK_RUNTIME}",
             f"sdk={FLATPAK_SDK}", "command=intcad", "", "[Context]"]
    lines += [f"{key}={''.join(value + ';' for value in values)}"
              for key, values in FLATPAK_CONTEXT]
    lines += ["", "[Environment]", *(f"{key}={value}" for key, value in FLATPAK_ENVIRONMENT)]
    raw = ("\n".join(lines) + "\n").encode()
    # Every finish-arg is in the context or the environment, and they hold
    # nothing else.
    keys = {"share": "shared", "socket": "sockets", "device": "devices",
            "filesystem": "filesystems"}
    arguments = [argument[2:].split("=", 1) for argument in FLATPAK_FINISH_ARGS]
    declared = {(keys[name], value) for name, value in arguments if name != "env"}
    environment = [tuple(value.split("=", 1)) for name, value in arguments if name == "env"]
    intake._require(
        declared == {(key, value) for key, values in FLATPAK_CONTEXT for value in values}
        and len(declared) + len(environment) == len(FLATPAK_FINISH_ARGS)
        and tuple(environment) == tuple(FLATPAK_ENVIRONMENT),
        "Flatpak permissions and finish-args disagree")
    # The lane's own check of the application group (produce_flatpak).
    parsed = configparser.ConfigParser(interpolation=None)
    parsed.read_string(raw.decode())
    application = parsed["Application"]
    intake._require(
        application["name"] == formats.APP_ID and application["runtime"] == FLATPAK_RUNTIME
        and application["sdk"] == FLATPAK_SDK and application["command"] == "intcad",
        "Flatpak metadata differs from the lane's runtime contract")
    return raw


def _verify_tarball(tarball, root, files):
    """Require the tarball to be the tar lane's archive of the staged tree."""
    intake._require(
        isinstance(tarball.path, Path) and tarball.name == f"{root}.tar.gz"
        and tarball.path.name == tarball.name
        and intake._matches(intake.SHA, tarball.sha256),
        "tarball name is not the one the fan-out lanes look for")
    directories = {str(parent) for name in files
                   for parent in PurePosixPath(name).parents} - {"."}
    try:
        size, digest = intake._hash_path(tarball.path)
        intake._require((size, digest) == (tarball.bytes, tarball.sha256),
                        "tarball differs from its record")
        # The tar lane's own readback: every member, mode, owner, time and byte.
        intake._require(producer._readback(tarball.path, root, files, directories)
                        == tarball.sha256, "tarball changed while it was read")
    except (producer.Refused, tarfile.TarError, OSError, EOFError):
        raise Refused("tarball is not the tar lane's archive of the staged tree") from None
