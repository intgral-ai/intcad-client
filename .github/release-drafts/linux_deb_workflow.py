"""Protected DEB acquisition, token-free production, and uploaded-byte readback."""

import argparse
import os
import re
import sys

import linux_deb_producer as deb
import linux_tarball_workflow as intake


ARTIFACT = "intcad-client-linux-deb-x86_64"


def stage(environ):
    context = intake._current_context(environ)
    digest = intake._environment_text(environ, "RELEASE_BINDING_SHA256", intake.SHA)
    selection = intake._validate_policy_selection(environ, context=context, binding_sha256=digest)
    pin = selection["pin"]
    manifest, staging, binding, approval, auxiliary, payload, facts = intake._load_manifest(
        environ, context=context, binding_sha256=digest, pin=pin)
    intake._require(manifest["policySha256"] == selection["policySha256"],
                    "DEB acquisition policy mismatch")
    package = deb.produce(
        assets={name: staging / name for name in deb.ASSETS},
        output=intake._work(environ, create=False) / "deb-result",
        inputs={"payload_zip": payload, "verified_facts": facts, "expected_binding": binding,
                "approval_path": approval, "approval_sha256": pin["approval"]["sha256"],
                "auxiliary_snapshot": auxiliary},
    )
    record = intake._file_record(package)
    intake._write_output(environ, {"package": str(package), "name": package.name,
                                  "sha256": record["sha256"], "bytes": str(record["bytes"])})


def readback(environ):
    intake._load_policy(environ, require_enabled=True)
    context = intake._current_context(environ)
    name = intake._environment_text(
        environ, "DEB_PACKAGE_NAME", re.compile(r"intcad-[0-9]+\.[0-9]+\.[0-9]+-linux-x86_64\.deb"))
    digest = intake._environment_text(environ, "DEB_PACKAGE_SHA256", intake.SHA)
    size = intake._environment_number(environ, "DEB_PACKAGE_BYTES")
    artifact = intake._environment_number(environ, "DEB_ARTIFACT_ID")
    archive = intake._environment_text(environ, "DEB_ARTIFACT_SHA256", intake.SHA)
    reader = intake.transport.make_reader(gh_path=environ.get("INTCAD_LINUX_TAR_GH_PATH"),
                                          token=environ.get("INTCAD_LINUX_TAR_GH_TOKEN"))
    path = intake._work(environ, create=False) / "deb-readback.zip"
    intake._download_artifact(reader, artifact, ARTIFACT, archive,
                              intake.MAX_UPLOAD_ARCHIVE_BYTES, path, same_run=context)
    try:
        with path.open("rb") as stream:
            intake.check_zip_members(stream, {name: (digest, size)})
    except intake.Blocked as error:
        raise intake.Refused("uploaded DEB member differs from staged bytes") from error
    intake._write_output(environ, {"verified": "true"})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("acquire", "stage", "readback"))
    mode = parser.parse_args().mode
    try:
        if mode == "acquire":
            intake.acquire_from_environment(format_name="deb")
        elif mode == "stage":
            stage(os.environ)
        else:
            readback(os.environ)
    except (intake.Refused, intake.Held, deb.Refused) as error:
        print(f"DEB refused: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
