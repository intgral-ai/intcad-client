"""Protected Linux format acquisition, token-free production, and uploaded-byte readback."""

import argparse
import os
import re
import sys

import linux_deb_producer as deb
import linux_appimage_producer as appimage
import linux_appimage_zsync as appimage_zsync
import linux_tarball_workflow as intake


ARTIFACT = "intcad-client-linux-deb-x86_64"
REFUSED_MESSAGE = "Linux package refused."
FAILED_MESSAGE = "Linux package failed: unexpected control error."
APPIMAGE_READBACK_DIR = "appimage-readback"
APPIMAGE_NAME = re.compile(
    r"intcad-([0-9]+\.[0-9]+\.[0-9]+)-linux-x86_64\.AppImage")


def stage(environ, format_name="deb"):
    context = intake._current_context(environ)
    digest = intake._environment_text(environ, "RELEASE_BINDING_SHA256", intake.SHA)
    selection = intake._validate_policy_selection(
        environ, context=context, binding_sha256=digest, format_name=format_name)
    pin = selection["pin"]
    manifest, staging, binding, approval, auxiliary, payload, facts = intake._load_manifest(
        environ, context=context, binding_sha256=digest, pin=pin)
    intake._require(manifest["policySha256"] == selection["policySha256"],
                    "DEB acquisition policy mismatch")
    produce = appimage.produce if format_name == "appimage" else deb.produce
    options = {} if format_name == "appimage" else {"format_name": format_name}
    package = produce(
        assets={name: staging / name for name in deb.FORMAT_TOOLS[format_name]},
        output=intake._work(environ, create=False) / f"{format_name}-result",
        inputs={"payload_zip": payload, "verified_facts": facts, "expected_binding": binding,
                "approval_path": approval,
                "approval_sha256": pin["approval"]["approvalSha256"],
                "auxiliary_snapshot": auxiliary}, **options,
    )
    record = intake._file_record(package)
    intake._write_output(environ, {"package": str(package), "name": package.name,
                                  "sha256": record["sha256"], "bytes": str(record["bytes"])})


def readback(environ, format_name="deb"):
    intake._load_policy(environ, require_enabled=True)
    context = intake._current_context(environ)
    prefix = format_name.upper()
    suffix = "AppImage" if format_name == "appimage" else format_name
    name = intake._environment_text(environ, f"{prefix}_PACKAGE_NAME",
        re.compile(rf"intcad-[0-9]+\.[0-9]+\.[0-9]+-linux-x86_64\.{re.escape(suffix)}"))
    digest = intake._environment_text(environ, f"{prefix}_PACKAGE_SHA256", intake.SHA)
    size = intake._environment_number(environ, f"{prefix}_PACKAGE_BYTES")
    artifact = intake._environment_number(environ, f"{prefix}_ARTIFACT_ID")
    archive = intake._environment_text(environ, f"{prefix}_ARTIFACT_SHA256", intake.SHA)
    reader = intake.transport.make_reader(gh_path=environ.get("INTCAD_LINUX_TAR_GH_PATH"),
                                          token=environ.get("INTCAD_LINUX_TAR_GH_TOKEN"))
    work = intake._work(environ, create=False)
    path = work / f"{format_name}-readback.zip"
    intake._download_artifact(reader, artifact, f"intcad-client-linux-{format_name}-x86_64", archive,
                              intake.MAX_UPLOAD_ARCHIVE_BYTES, path, same_run=context)
    try:
        if format_name == "appimage":
            appimage_zsync.extract_readback(
                path, name=name, digest=digest, size=size,
                directory=work / APPIMAGE_READBACK_DIR)
        else:
            with path.open("rb") as stream:
                intake.check_zip_members(stream, {name: (digest, size)})
    except (intake.Refused, intake.Held):
        raise
    except Exception as error:
        raise intake.Refused("uploaded package member differs from staged bytes") from error
    intake._write_output(environ, {"verified": "true"})


def zsync(environ):
    """Make and verify the .zsync from the verified local AppImage read-back bytes."""
    intake._load_policy(environ, require_enabled=True)
    intake._current_context(environ)
    work = intake._work(environ, create=False)
    name = intake._environment_text(environ, "APPIMAGE_PACKAGE_NAME", APPIMAGE_NAME)
    match = APPIMAGE_NAME.fullmatch(name)
    digest = intake._environment_text(environ, "APPIMAGE_PACKAGE_SHA256", intake.SHA)
    size = intake._environment_number(environ, "APPIMAGE_PACKAGE_BYTES")
    epoch = intake._environment_number(environ, "APPIMAGE_SOURCE_DATE_EPOCH")
    intake._require(epoch <= appimage_zsync.MAX_EPOCH,
                    "invalid APPIMAGE_SOURCE_DATE_EPOCH")
    readback = work / APPIMAGE_READBACK_DIR
    intake._require(readback.is_dir() and not readback.is_symlink(),
                    "AppImage readback is missing")
    source = readback / name
    try:
        measured, actual = intake._hash_path(source)
    except intake.Refused:
        raise
    except Exception:
        raise intake.Refused("AppImage readback is unreadable") from None
    intake._require(measured == size and actual == digest,
                    "AppImage readback bytes differ from the staged package")
    lock = intake._load_tool_lock(environ)
    output = work / "appimage-zsync-result"
    package = appimage_zsync.produce(
        source=source, output=output, version=match.group(1), epoch=epoch, lock=lock)
    record = intake._file_record(package)
    values = {"package": str(package), "name": package.name,
              "sha256": record["sha256"], "bytes": str(record["bytes"])}
    intake._write_output(environ, values)
    return values


def main():
    parser = intake._RefusingArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("acquire", "stage", "readback", "zsync"))
    parser.add_argument("--format", choices=("deb", "rpm", "appimage"), default="deb")
    try:
        args = parser.parse_args()
    except (intake.Refused, SystemExit):
        print(REFUSED_MESSAGE, file=sys.stderr)
        return 1
    try:
        if args.mode == "acquire":
            intake.acquire_from_environment(format_name=args.format)
        elif args.mode == "stage":
            stage(os.environ, args.format)
        elif args.mode == "zsync":
            if args.format != "appimage":
                raise intake.Refused("invalid zsync format")
            zsync(os.environ)
        else:
            readback(os.environ, args.format)
    except (intake.Refused, deb.Refused, appimage.Refused,
            appimage_zsync.Refused):
        print(REFUSED_MESSAGE, file=sys.stderr)
        return 1
    except Exception:
        print(FAILED_MESSAGE, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
