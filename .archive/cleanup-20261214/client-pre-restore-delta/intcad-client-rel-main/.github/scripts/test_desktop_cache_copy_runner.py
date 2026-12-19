import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
from shutil import which
import subprocess
from threading import Thread
import unittest
from unittest.mock import Mock, patch

import desktop_cache_copy_runner as runner
from desktop_cache_transfer import TransferError
from test_desktop_cache_transfer import PRIVATE, SHARED, SUFFIX
import test_desktop_cache_admission as fixtures

try:
    from botocore.exceptions import BotoCoreError, ClientError
    from botocore.session import Session
except ImportError:
    Session = None


class CopyRunnerTests(unittest.TestCase):
    def setUp(self):
        self.fixture = fixtures.ProducerAdmissionTests()
        self.fixture.setUp()

    def test_broker_admits_github_evidence_before_requesting_scoped_store(self):
        pin, artifact, archive = self.fixture.package()
        fetch = Mock(return_value=(self.fixture.run | {"actor": {"id": 80}}, self.fixture.jobs, artifact, archive))
        store = Mock()
        with self.assertRaises(TransferError):
            runner.copy_from_github(pin, fetch, store, 42, PRIVATE)
        store.assert_not_called()
        fetch.return_value = (self.fixture.run, self.fixture.jobs, artifact, archive)
        store.return_value = self.fixture.store
        runner.copy_from_github(pin, fetch, store, 42, PRIVATE)
        store.assert_called_once_with(SHARED, PRIVATE, SUFFIX)

    def test_client_policy_scopes_shared_read_and_private_conditional_write(self):
        policy = runner.client_policy(SHARED, PRIVATE, SUFFIX, 42)
        statements = json.loads(policy)["Statement"]
        puts = [row for row in statements if row["Action"] == "s3:PutObject"]
        self.assertEqual(puts, [{
            "Effect": "Allow", "Action": "s3:PutObject",
            "Resource": f"arn:aws:s3:::intgral-intcad-ci-cache-568714296605-eu-west-2/{PRIVATE}{SUFFIX}",
            "Condition": {"StringEquals": {"s3:if-none-match": "*",
                                           "s3:x-amz-server-side-encryption": "AES256"}},
        }])
        self.assertEqual({row["Condition"]["StringEquals"]["s3:prefix"] for row in statements
                          if row["Action"] == "s3:ListBucket"}, {SHARED, PRIVATE})
        self.assertEqual({row["Resource"].split("/", 1)[1] for row in statements
                          if row["Action"] == "s3:GetObject"}, {SHARED + SUFFIX, PRIVATE + SUFFIX})
        with self.assertRaises(TransferError):
            runner.client_policy(SHARED, SHARED, SUFFIX, 42)

    def test_copy_is_disabled_without_explicit_main_authority(self):
        sha = "b" * 40
        env = {
            "GITHUB_REPOSITORY": "intgral-ai/intcad-client", "GITHUB_REPOSITORY_ID": "1472230509",
            "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REF": "refs/heads/main",
            "GITHUB_REF_PROTECTED": "true", "GITHUB_RUN_ID": "42", "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": sha, "GITHUB_WORKFLOW_SHA": sha, "GITHUB_ACTOR_ID": "1234",
            "GITHUB_WORKFLOW_REF": "intgral-ai/intcad-client/.github/workflows/cache-private-copy.yml@refs/heads/main",
            "CACHE_COPY_APPROVED_SHA": sha, "CACHE_COPY_APPROVED_ACTOR_ID": "1234",
            "CACHE_COPY_HOST_OIDC_BOUNDARY": "trusted-setup-v1",
            "CACHE_COPY_PLATFORM_SHA": "c" * 40, "CACHE_COPY_PLATFORM_RUN": "41",
            "CACHE_COPY_PLATFORM_ACTOR": "1234", "CACHE_COPY_ARTIFACT_ID": "77",
            "CACHE_COPY_ARCHIVE_SHA256": "d" * 64,
        }
        approved = {**env, "CACHE_COPY_ENABLED": "true"}
        manifest = (
            f"trusted-setup-v1\n{sha}\n1234\narn:aws:iam::568714296605:role/IntCAD-Client-CI-Cache\n"
            f"{env['CACHE_COPY_PLATFORM_SHA']}\n41\n1234\n77\n{env['CACHE_COPY_ARCHIVE_SHA256']}\n"
        )
        approved["CACHE_COPY_AUTHORITY_DIGEST"] = hashlib.sha256(manifest.encode()).hexdigest()
        for mismatch in ({"CACHE_COPY_ENABLED": ""}, {"GITHUB_REF_PROTECTED": "false"},
                         {"CACHE_COPY_ARTIFACT_ID": "78"}, {"GITHUB_RUN_ATTEMPT": "2"}):
            with self.subTest(mismatch=mismatch), self.assertRaises(TransferError):
                runner.authorize(approved | mismatch)
        pin, run = runner.authorize(approved)
        self.assertEqual((pin.artifact_id, pin.run_id, run), (77, 41, 42))
        workflow = Path(runner.__file__).resolve().parents[1] / "workflows/cache-private-copy.yml"
        content = workflow.read_text().split("\n  copy:\n", 1)[1]
        self.assertNotIn("\n    environment:", content)
        first, checkout, *_ = content.split("\n    steps:\n", 1)[1].split("\n      - ")
        self.assertTrue(first.startswith("      - name: Check authority and producer pins before checkout\n"))
        self.assertTrue(checkout.startswith("uses: actions/checkout@"))
        command = [which("bash"), "-ec", first.split("\n        run: |\n", 1)[1]]
        v2 = approved | {"CACHE_COPY_HOST_OIDC_BOUNDARY": "trusted-desktop-v2",
                         "CACHE_COPY_AUTHORITY_DIGEST": hashlib.sha256(
                             manifest.replace("trusted-setup-v1", "trusted-desktop-v2").encode()).hexdigest()}
        self.assertNotEqual(subprocess.run(command, env=approved | {"PATH": os.environ["PATH"]},
                                           capture_output=True, timeout=5).returncode, 0)
        self.assertEqual(subprocess.run(command, env=v2 | {"PATH": os.environ["PATH"]},
                                        capture_output=True, timeout=5).returncode, 0)
        self.assertNotEqual(subprocess.run(command, env=v2 | {"PATH": os.environ["PATH"],
                                                                  "CACHE_COPY_ARTIFACT_ID": "78"},
                                           capture_output=True, timeout=5).returncode, 0)

    def test_operator_zip_must_match_pin_and_github_metadata_is_fetched_without_secrets(self):
        pin, artifact, archive = self.fixture.package()
        with patch.object(runner, "build_opener") as factory:
            with self.assertRaises(TransferError):
                runner.fetch_github(pin, base64.b64encode(archive + b"!").decode())
            factory.assert_not_called()
            opener = factory.return_value
            opener.open.side_effect = [io.BytesIO(json.dumps(record).encode()) for record in
                                       (self.fixture.run, self.fixture.jobs, artifact)]
            self.assertEqual(runner.fetch_github(pin, base64.b64encode(archive).decode()),
                             (self.fixture.run, self.fixture.jobs, artifact, archive))
            requests = [call.args[0] for call in opener.open.call_args_list]
            self.assertEqual([request.full_url.removeprefix(runner.API) for request in requests],
                             ["/runs/41", "/runs/41/attempts/1/jobs", "/artifacts/77"])
            self.assertTrue(all(request.get_header("Authorization") is None for request in requests))

    def test_aws_egress_rejects_non_service_destinations(self):
        for url in ("http://s3.eu-west-2.amazonaws.com/seed",
                    "https://s3.eu-west-2.amazonaws.com.example.org/seed",
                    "https://example.org@s3.eu-west-2.amazonaws.com/seed",
                    "https://s3.eu-west-2.amazonaws.com:444/seed"):
            with self.subTest(url=url), self.assertRaises(TransferError):
                runner.require_aws_destination("s3", request=Mock(url=url))
        runner.require_aws_destination("s3", request=Mock(url="https://s3.eu-west-2.amazonaws.com/bucket?list-type=2"))

    @unittest.skipIf(Session is None, "requires pinned SDK for fixed-endpoint verification")
    def test_bad_sts_endpoint_never_sends_web_identity(self):
        sdk = Session()
        create = sdk.create_client
        captured = {}

        def endpoint(service, **kwargs):
            captured[service] = kwargs.copy()
            kwargs["endpoint_url"] = "https://127.0.0.1:4443"
            client = create(service, **kwargs)
            client._endpoint.http_session.send = captured["send"] = Mock()
            return client

        with (patch.object(runner, "_oidc_token", return_value="fake.header.signature"),
              patch("botocore.session.Session", return_value=sdk), patch.object(sdk, "create_client", endpoint)):
            with self.assertRaisesRegex(TransferError, "AWS destination"):
                runner._client_store({}, 42, SHARED, PRIVATE, SUFFIX)
        self.assertEqual(captured["sts"]["endpoint_url"], "https://sts.eu-west-2.amazonaws.com")
        self.assertEqual(captured["sts"]["config"].proxies, {})
        captured["send"].assert_not_called()

    @unittest.skipIf(Session is None, "requires pinned SDK for HTTP loopback")
    def test_seed_reader_rejects_non_object_put_before_http_sender(self):
        sts = Mock()
        sts.assume_role_with_web_identity.return_value = {"Credentials": {
            "AccessKeyId": "fake", "SecretAccessKey": "fake", "SessionToken": "fake",
        }}
        sdk = Session()
        create = sdk.create_client
        sender = Mock(side_effect=AssertionError("seed reader sent a mutating HTTP request"))

        def client(service, **kwargs):
            if service == "sts":
                return sts
            s3 = create(service, **kwargs)
            s3._endpoint.http_session.send = sender
            return s3

        with (patch.object(runner, "_oidc_token", return_value="token"),
              patch("botocore.session.Session", return_value=sdk), patch.object(sdk, "create_client", client)):
            store = runner._store_with_policy({}, 42, "seed-read", "{}")
            with self.assertRaisesRegex(TransferError, "read-only cache session"):
                store.put_bucket_tagging(Bucket=runner.BUCKET, Tagging={"TagSet": [{"Key": "k", "Value": "v"}]})
        sender.assert_not_called()

    @unittest.skipIf(Session is None, "requires pinned SDK for HTTP loopback")
    def test_private_writer_blocks_regional_redirect_before_second_http_put(self):
        sent = []

        class Redirect(BaseHTTPRequestHandler):
            def log_message(self, *_args):
                pass

            def do_PUT(self):
                sent.append(self.rfile.read(int(self.headers["Content-Length"])))
                self.send_response(307)
                self.send_header("x-amz-bucket-region", "eu-west-1")
                self.end_headers()
                self.wfile.write(b"<Error><Code>TemporaryRedirect</Code></Error>")

        with ThreadingHTTPServer(("127.0.0.1", 0), Redirect) as loopback:
            worker = Thread(target=loopback.serve_forever, daemon=True)
            worker.start()
            try:
                sts = Mock()
                sts.assume_role_with_web_identity.return_value = {"Credentials": {
                    "AccessKeyId": "fake", "SecretAccessKey": "fake", "SessionToken": "fake",
                }}
                sdk = Session()
                create = sdk.create_client

                def endpoint(service, **kwargs):
                    kwargs["endpoint_url"] = f"http://127.0.0.1:{loopback.server_port}"
                    return (sts if service == "sts" else
                            create(service, **kwargs))

                with (patch.object(runner, "_oidc_token", return_value="token"),
                      patch.object(runner, "require_aws_destination", return_value=None),
                      patch("botocore.session.Session", return_value=sdk), patch.object(sdk, "create_client", endpoint)):
                    sts.meta.events = Mock()
                    store = runner._client_store({}, 42, SHARED, PRIVATE, SUFFIX)
                    with self.assertRaises((BotoCoreError, ClientError, TransferError)):
                        store.put_object(Bucket="loopback-bucket", Key=PRIVATE + SUFFIX, Body=b"seed", ContentLength=4)
                self.assertEqual(sent, [b"seed"])
                self.assertEqual(sts.assume_role_with_web_identity.call_args.kwargs["RoleArn"],
                                 "arn:aws:iam::568714296605:role/IntCAD-Client-CI-Cache")
            finally:
                loopback.shutdown()
                worker.join()
