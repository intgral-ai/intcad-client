"""Offline tests for the pinned official GitHub CLI provisioner.

No test opens a network connection or uses a real credential. The archive is a
synthetic tar.gz built in a private temporary directory; one optional local
check outside the suite uses the controller's downloaded official archive.
"""

from contextlib import redirect_stderr
import hashlib
import io
from pathlib import Path
import stat
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import desktop_build_gh as gh


BINARY = b"synthetic pinned gh binary\n"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def make_archive(members):
    stream = io.BytesIO()
    with tarfile.open(fileobj=stream, mode="w:gz") as archive:
        for name, content, kind in members:
            info = tarfile.TarInfo(name)
            info.mode = 0o755
            if kind == "file":
                info.size = len(content)
                archive.addfile(info, io.BytesIO(content))
            elif kind == "symlink":
                info.type = tarfile.SYMTYPE
                info.linkname = content.decode()
                archive.addfile(info)
            elif kind == "directory":
                info.type = tarfile.DIRTYPE
                archive.addfile(info)
            else:
                raise AssertionError(kind)
    return stream.getvalue()


class GhCliContractTests(unittest.TestCase):
    def test_contract_pins_the_official_linux_amd64_release(self):
        self.assertEqual(
            gh.URL,
            "https://github.com/cli/cli/releases/download/v2.102.0/"
            "gh_2.102.0_linux_amd64.tar.gz",
        )
        self.assertEqual(
            gh.ARCHIVE_SHA256,
            "bb766f710eef8ede859c18578c72c327597cd4c8a85b06001b1f3843c6019386",
        )
        self.assertEqual(gh.MEMBER, "gh_2.102.0_linux_amd64/bin/gh")
        self.assertEqual(
            gh.BINARY_SHA256,
            "7469124f706944133d6a169691dd1c6c3511b12e85878d255e044e2948df4c9b",
        )
        self.assertLessEqual(gh.MAX_ARCHIVE_BYTES, 32 * 1024 * 1024)
        self.assertLessEqual(gh.MAX_BINARY_BYTES, 64 * 1024 * 1024)

    def test_provisioner_never_reads_a_token_or_searches_path(self):
        source = Path(gh.__file__).read_text(encoding="utf-8")
        for forbidden in ("GH_TOKEN", '"Authorization"', "shutil.which",
                          "os.environ.get(\"PATH\")"):
            with self.subTest(forbidden=forbidden):
                self.assertNotIn(forbidden, source)


class GhCliProvisionTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.archive = make_archive([
            ("gh_2.102.0_linux_amd64/LICENSE", b"license\n", "file"),
            (gh.MEMBER, BINARY, "file"),
            ("gh_2.102.0_linux_amd64/share/man/man1/gh.1", b"man\n", "file"),
        ])
        self.target = self.root / "provisioned"

    def provision(self, **changes):
        arguments = {
            "archive_sha256": digest(self.archive),
            "binary_sha256": digest(BINARY),
        }
        arguments.update(changes)
        return gh.provision_archive(self.archive, self.target, **arguments)

    def test_provisions_only_the_exact_regular_member_into_private_directory(self):
        path = self.provision()
        self.assertEqual(path, self.target / "gh")
        self.assertEqual(path.read_bytes(), BINARY)
        self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o700)
        self.assertEqual(stat.S_IMODE(self.target.stat().st_mode), 0o700)
        self.assertEqual({item.name for item in self.target.iterdir()}, {"gh"})

    def test_refuses_archive_digest_before_opening_the_tar(self):
        with patch.object(gh.tarfile, "open", side_effect=AssertionError("must not extract")):
            with self.assertRaises(gh.GhCliError):
                self.provision(archive_sha256=digest(b"other"))
        self.assertFalse(self.target.exists())

    def test_refuses_missing_duplicate_symlink_directory_or_nested_target(self):
        cases = {
            "missing": [("gh_2.102.0_linux_amd64/LICENSE", b"license\n", "file")],
            "duplicate": [(gh.MEMBER, BINARY, "file"), (gh.MEMBER, BINARY, "file")],
            "symlink": [(gh.MEMBER, b"elsewhere", "symlink")],
            "directory": [(gh.MEMBER, b"", "directory")],
            "nested name": [("nested/" + gh.MEMBER, BINARY, "file")],
        }
        for name, members in cases.items():
            with self.subTest(case=name):
                archive = make_archive(members)
                with self.assertRaises(gh.GhCliError):
                    gh.provision_archive(
                        archive, self.root / name,
                        archive_sha256=digest(archive),
                        binary_sha256=digest(BINARY),
                    )
                self.assertFalse((self.root / name).exists())

    def test_refuses_binary_digest_and_size_mismatch(self):
        with self.assertRaises(gh.GhCliError):
            self.provision(binary_sha256=digest(b"other"))
        self.assertFalse(self.target.exists())
        with patch.object(gh, "MAX_BINARY_BYTES", len(BINARY) - 1):
            with self.assertRaises(gh.GhCliError):
                self.provision()
        self.assertFalse(self.target.exists())

    def test_refuses_an_existing_target_directory_and_never_overwrites(self):
        self.target.mkdir(mode=0o700)
        marker = self.target / "gh"
        marker.write_bytes(b"keep")
        with self.assertRaises(gh.GhCliError):
            self.provision()
        self.assertEqual(marker.read_bytes(), b"keep")


class _Response:
    def __init__(self, body, url=gh.URL, status=200):
        self.body = body
        self.url = url
        self.status = status
        self.offset = 0

    def read(self, limit):
        chunk = self.body[self.offset:self.offset + limit]
        self.offset += len(chunk)
        return chunk

    def geturl(self):
        return self.url

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False


class _Opener:
    def __init__(self, response):
        self.response = response
        self.requests = []

    def open(self, request, timeout):
        self.requests.append((request, timeout))
        return self.response


class GhCliDownloadTests(unittest.TestCase):
    def setUp(self):
        self.archive = make_archive([(gh.MEMBER, BINARY, "file")])

    def test_bounded_https_download_has_no_authorization_header(self):
        opener = _Opener(_Response(self.archive))
        with patch.object(gh, "ARCHIVE_SHA256", digest(self.archive)):
            self.assertEqual(gh.download_archive(opener), self.archive)
        self.assertEqual(len(opener.requests), 1)
        request, timeout = opener.requests[0]
        self.assertEqual(request.full_url, gh.URL)
        self.assertIsNone(request.get_header("Authorization"))
        self.assertNotIn("TOKEN", repr(request.header_items()))
        self.assertGreater(timeout, 0)

    def test_refuses_wrong_digest(self):
        with self.assertRaises(gh.GhCliError):
            gh.download_archive(_Opener(_Response(self.archive)))

    def test_refuses_oversized_body(self):
        with patch.object(gh, "ARCHIVE_SHA256", digest(self.archive)), \
                patch.object(gh, "MAX_ARCHIVE_BYTES", len(self.archive)):
            with self.assertRaises(gh.GhCliError):
                gh.download_archive(_Opener(_Response(self.archive + b"x")))

    def test_refuses_non_https_final_url(self):
        with patch.object(gh, "ARCHIVE_SHA256", digest(self.archive)):
            with self.assertRaises(gh.GhCliError):
                gh.download_archive(
                    _Opener(_Response(self.archive, url="http://example.test/gh")),
                )

    def test_environment_provisioning_emits_only_the_absolute_path(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        output = Path(root.name) / "output"
        archive = make_archive([(gh.MEMBER, BINARY, "file")])
        environment = {
            "RUNNER_TEMP": root.name,
            "GITHUB_OUTPUT": str(output),
        }
        with patch.object(gh, "download_archive", return_value=archive), \
                patch.multiple(
                    gh, ARCHIVE_SHA256=digest(archive),
                    BINARY_SHA256=digest(BINARY),
                ):
            path = gh.provision_from_environment(environment)
        self.assertEqual(path, Path(root.name) / "intcad-gh-cli/gh")
        self.assertEqual(output.read_text().splitlines(), [f"path={path}"])


class GhCliFailureTests(unittest.TestCase):
    def test_main_prints_fixed_refusal_and_unexpected_categories(self):
        sentinel = "synthetic-gh-secret https://example.test/api"
        cases = (
            (gh.GhCliError(gh._FAILURE), gh._FAILURE),
            (RuntimeError(sentinel), gh.FAILED_MESSAGE),
        )
        for error, expected in cases:
            with self.subTest(error=type(error).__name__):
                stderr = io.StringIO()
                with patch.object(gh, "provision_from_environment",
                                  side_effect=error), \
                        patch.dict({"GH_TOKEN": sentinel}), \
                        redirect_stderr(stderr):
                    status = gh.main()
                self.assertEqual(status, 1)
                self.assertEqual(stderr.getvalue(), expected + "\n")
                self.assertNotIn(sentinel, stderr.getvalue())
                self.assertNotIn("example.test", stderr.getvalue())


if __name__ == "__main__":
    unittest.main(verbosity=2)
