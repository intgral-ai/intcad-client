import base64
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from importlib.util import find_spec
from io import BytesIO, StringIO
import json
import logging
import os
import time
import traceback
import unittest
from unittest.mock import patch
from urllib.parse import parse_qs, urlsplit
from urllib.request import HTTPSHandler

import client_cache_pilot_session as broker
from client_cache_pilot_admission import PilotBinding
from client_cache_pilot_session import SessionError, mint_session

# The STS request is built by the pinned SDK (cache-copy-requirements.txt),
# which the runner's system Python does not have.
needs_sdk = unittest.skipIf(find_spec("botocore") is None,
                            "requires pinned SDK to build the STS request")


SHA = "a" * 40
REF = "refs/heads/main"
WORKFLOW = "intgral-ai/intcad-client/.github/workflows/client-cache-pilot.yml@refs/heads/main"
GITHUB_URL = "https://pipelines.actions.githubusercontent.com/oidc/token?api-version=2.0"
STS_URL = "https://sts.eu-west-2.amazonaws.com/"
KEYS = {
    "AWS_ACCESS_KEY_ID": "ASIAEXAMPLE",
    "AWS_SECRET_ACCESS_KEY": "fakeSecretKey",
    "AWS_SESSION_TOKEN": "fakeSessionToken",
}
STS_XML = b"""<AssumeRoleWithWebIdentityResponse xmlns="https://sts.amazonaws.com/doc/2011-06-15/">
  <AssumeRoleWithWebIdentityResult>
    <Credentials><AccessKeyId>ASIAEXAMPLE</AccessKeyId><SecretAccessKey>fakeSecretKey</SecretAccessKey>
      <SessionToken>fakeSessionToken</SessionToken><Expiration>2026-12-06T14:00:00Z</Expiration></Credentials>
  </AssumeRoleWithWebIdentityResult>
  <ResponseMetadata><RequestId>example</RequestId></ResponseMetadata>
</AssumeRoleWithWebIdentityResponse>"""
CLAIMS = {
    "iss": "https://token.actions.githubusercontent.com",
    "aud": "sts.amazonaws.com",
    "sub": "repo:intgral-ai@317688259/intcad-client@1472230509:ref:refs/heads/main",
    "repository_id": "1472230509",
    "ref": REF,
    "workflow_ref": WORKFLOW,
    "workflow_sha": SHA,
    "sha": SHA,
    "run_id": "12345",
    "actor_id": "874",
    "run_attempt": "1",
    "event_name": "workflow_dispatch",
}
RUNNER = {
    "GITHUB_REPOSITORY": "intgral-ai/intcad-client",
    "GITHUB_REPOSITORY_ID": "1472230509",
    "GITHUB_WORKFLOW_REF": WORKFLOW,
    "GITHUB_REF": REF,
    "GITHUB_REF_PROTECTED": "true",
    "GITHUB_EVENT_NAME": "workflow_dispatch",
    "GITHUB_RUN_ID": "12345",
    "GITHUB_RUN_NUMBER": "42",
    "GITHUB_RUN_ATTEMPT": "1",
    "GITHUB_SHA": SHA,
    "GITHUB_WORKFLOW_SHA": SHA,
    "GITHUB_ACTOR_ID": "874",
    "ACTIONS_ID_TOKEN_REQUEST_URL": GITHUB_URL,
    "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "fakeGitHubBearer",
}


def jwt(raw_claims):
    def encode(raw):
        return base64.urlsafe_b64encode(raw).decode().rstrip("=")

    return ".".join((encode(b'{"alg":"RS256"}'), encode(raw_claims), encode(b"mock signature")))


class Response(BytesIO):
    def __init__(self, body, code=200, headers=None):
        super().__init__(body)
        self.code = code
        self.msg = "test response"
        self.headers = {} if headers is None else headers

    def info(self):
        return self.headers

    def read(self, size=-1):
        if not 0 < size <= 65537:
            raise AssertionError("Expected bounded read")
        return super().read(size)


class PilotSessionTests(unittest.TestCase):
    def setUp(self):
        self.binding = PilotBinding("reader", SHA, "12345", "42")
        self.requests = []
        self.token = jwt(json.dumps(CLAIMS).encode())
        self.oidc = None
        self.sts = STS_XML
        fake = patch.object(HTTPSHandler, "https_open", autospec=True, side_effect=self.send)
        fake.start()
        self.addCleanup(fake.stop)
        socket_guard = patch("socket.create_connection", side_effect=AssertionError("Network is forbidden"))
        self.socket_guard = socket_guard.start()
        self.addCleanup(socket_guard.stop)
        self.addCleanup(self.socket_guard.assert_not_called)

    def send(self, handler, request):
        self.requests.append(request)
        self.assertFalse(request.has_proxy())
        self.assertIsNone(handler._context.keylog_filename)
        host = urlsplit(request.full_url).netloc
        if host == "pipelines.actions.githubusercontent.com":
            return self.oidc if self.oidc is not None else Response(json.dumps({"value": self.token}).encode())
        if request.full_url == STS_URL:
            if isinstance(self.sts, Exception):
                raise self.sts
            return self.sts if isinstance(self.sts, Response) else Response(self.sts)
        raise AssertionError(f"unexpected destination: {host}")

    def mint(self, binding=None, env=None, **expectations):
        expected = {
            "expected_run_id": "12345",
            "expected_sha": SHA,
            "expected_ref": REF,
            "expected_actor_id": "874",
        }
        # Observe actual HTTP request objects in this process. Separate tests
        # exercise the real fork, result pipe and teardown.
        with patch.object(broker, "_supervise", side_effect=lambda _deadline, exchange, *args: exchange(*args)):
            return mint_session(self.binding if binding is None else binding,
                                RUNNER if env is None else env, **(expected | expectations))

    def denied(self, *args, **kwargs):
        with self.assertRaisesRegex(SessionError, r"^Client cache pilot session unavailable\.$") as raised:
            self.mint(*args, **kwargs)
        self.assertIsNone(raised.exception.__context__)
        return raised.exception

    @needs_sdk
    def test_one_unsigned_regional_sts_request_with_closed_arm_policy(self):
        bucket = "arn:aws:s3:::intgral-intcad-ci-cache-568714296605-eu-west-2"
        prefix = "client-private/d2/sccache/diagnostic-v1/linux-x86_64-ubuntu2404-rust1.99.1-sccache0.18.0/"
        object_arn = f"{bucket}/{prefix}*"
        for arm in ("reader", "writer"):
            with self.subTest(arm=arm):
                self.requests.clear()
                values = self.mint(replace(self.binding, mode=arm))
                self.assertEqual(dict(values), KEYS)
                for secret in KEYS.values():
                    self.assertNotIn(secret, repr(values))
                self.assertEqual(len(self.requests), 2)
                oidc, sts = self.requests
                self.assertEqual(oidc.full_url, GITHUB_URL + "&audience=sts.amazonaws.com")
                self.assertEqual(oidc.get_method(), "GET")
                self.assertEqual(oidc.get_header("Authorization"), "Bearer fakeGitHubBearer")
                self.assertEqual(sts.full_url, STS_URL)
                self.assertEqual(sts.get_method(), "POST")
                self.assertIsNone(sts.get_header("Authorization"))
                self.assertIsNone(sts.get_header("X-amz-security-token"))
                request = {key: vals[0] for key, vals in parse_qs(sts.data.decode()).items()}
                policy = json.loads(request.pop("Policy"))
                self.assertEqual(request, {
                    "Action": "AssumeRoleWithWebIdentity", "Version": "2011-06-15",
                    "RoleArn": "arn:aws:iam::568714296605:role/IntCAD-Client-CI-Cache",
                    "RoleSessionName": f"int1452-12345-{arm}",
                    "WebIdentityToken": self.token, "DurationSeconds": "3600",
                })
                statements = [
                    {"Effect": "Allow", "Action": "s3:GetObject", "Resource": object_arn},
                    {"Effect": "Allow", "Action": "s3:ListBucket", "Resource": bucket,
                     "Condition": {"StringEquals": {"s3:prefix": prefix}}},
                ]
                if arm == "writer":
                    statements.append({"Effect": "Allow", "Action": "s3:PutObject", "Resource": object_arn})
                self.assertEqual(policy, {"Version": "2012-10-17", "Statement": statements})

    def test_bad_binding_runner_metadata_or_independent_expectation_never_sends(self):
        for field in RUNNER.keys() - {"ACTIONS_ID_TOKEN_REQUEST_URL", "ACTIONS_ID_TOKEN_REQUEST_TOKEN"}:
            with self.subTest(field=field):
                self.denied(env=RUNNER | {field: "wrong"})
        for field, value in (("mode", "cold-control"), ("run_id", "12346"), ("run_number", "43"),
                             ("sha", "b" * 40)):
            with self.subTest(binding=field):
                self.denied(replace(self.binding, **{field: value}))
        for field, value in (("expected_actor_id", "875"), ("expected_ref", "refs/heads/Main"),
                             ("expected_run_id", "12346"), ("expected_sha", "b" * 40)):
            with self.subTest(expected=field):
                self.denied(**{field: value})
        self.assertEqual(self.requests, [])

    def test_unsafe_oidc_url_or_bearer_never_sends(self):
        for url in (
            GITHUB_URL.replace("https:", "http:"),
            GITHUB_URL.replace(".com", ".com.example"),
            GITHUB_URL.replace(".com", ".com:443"),
            GITHUB_URL.replace("pipelines.", "user@"),
            GITHUB_URL.replace("pipelines.", "-invalid."),
            GITHUB_URL.replace("/oidc", "\\oidc"),
            "\t" + GITHUB_URL,
            GITHUB_URL + "#",
            GITHUB_URL + "&%61udience=anything",
            GITHUB_URL + "&AUDIENCE=anything",
            GITHUB_URL + "&unsafe=%zz",
        ):
            with self.subTest(url=url):
                self.denied(env=RUNNER | {"ACTIONS_ID_TOKEN_REQUEST_URL": url})
        for bearer in ("", "new\r\nheader", "two words", "x" * 32769):
            self.denied(env=RUNNER | {"ACTIONS_ID_TOKEN_REQUEST_TOKEN": bearer})
        self.assertEqual(self.requests, [])

    def test_oidc_claims_must_match_before_sts(self):
        variants = [CLAIMS | {claim: "wrong"} for claim in CLAIMS]
        variants += [
            CLAIMS | {"run_id": 12345},
            CLAIMS | {"environment": None},
            CLAIMS | {"job_workflow_ref": "another-workflow"},
            CLAIMS | {"job_workflow_sha": "b" * 40},
        ]
        for index, claims in enumerate(variants):
            with self.subTest(index=index):
                self.requests.clear()
                self.token = jwt(json.dumps(claims).encode())
                self.denied()
                self.assertEqual(len(self.requests), 1)

    def test_malformed_bounded_oidc_response_or_redirect_is_not_used(self):
        for response in (
            Response(b"x" * 32769),
            Response(b""),
            Response(b'{"value":"this.is.not-valid!"}'),
            Response(b'{"value":"a.b.c","value":"r.e.d"}'),
            Response(b'{"value":"' + jwt(b'{"sub":"x","sub":"y"}').encode() + b'"}'),
            Response(json.dumps({"value": self.token, "invalid": float("nan")}).encode()),
            Response(b"", code=302, headers={"location": GITHUB_URL}),
        ):
            with self.subTest(code=response.code):
                self.requests.clear()
                self.oidc = response
                self.denied()
                self.assertEqual(len(self.requests), 1)

    @needs_sdk
    def test_sts_errors_and_bad_credentials_are_fixed_failures_without_retry(self):
        for response in (
            RuntimeError("upstream " + self.token),
            Response(b"rejected", code=429),
            Response(b"", code=302, headers={"location": STS_URL}),
            Response(b"", code=303, headers={"location": STS_URL}),
            Response(b"", code=307, headers={"location": STS_URL}),
            STS_XML.replace(b"fakeSessionToken", b"a\nb"),
            STS_XML.replace(b"<AccessKeyId>", b"<Other><AccessKeyId>").replace(b"</AccessKeyId>", b"</AccessKeyId></Other>"),
            STS_XML.replace(b"</Credentials>", b"<SessionToken>more</SessionToken></Credentials>"),
            b"<!DOCTYPE x [<!ENTITY inject 'secret'>]>" + STS_XML,
            b"x" * 65537,
        ):
            self.requests.clear()
            self.sts = response
            error = self.denied()
            self.assertNotIn(self.token, "".join(traceback.format_exception(error)))
            self.assertEqual(len(self.requests), 2)

    @needs_sdk
    def test_ambient_credentials_endpoints_proxy_and_debug_do_not_leak(self):
        ambient = {
            "AWS_ACCESS_KEY_ID": "ambient-id",
            "AWS_SECRET_ACCESS_KEY": "ambient-key",
            "AWS_SESSION_TOKEN": "ambient-session",
            "AWS_PROFILE": "nonexistent-and-must-not-be-loaded",
            "AWS_CONFIG_FILE": "/not-for-use/config",
            "AWS_WEB_IDENTITY_TOKEN_FILE": "/not-for-use/token",
            "AWS_BEARER_TOKEN_STS": "ambient-bearer",
            "AWS_ENDPOINT_URL_STS": "https://untrusted.example",
            "AWS_DATA_PATH": "/not-for-use/models",
            "HTTPS_PROXY": "https://untrusted.example",
            "https_proxy": "https://untrusted.example",
            "SSLKEYLOGFILE": "/not-for-use/tls.log",
        }
        output = StringIO()
        logger = logging.getLogger()
        old_level = logger.level
        log_handler = logging.StreamHandler(output)
        logger.addHandler(log_handler)
        try:
            logger.setLevel(logging.DEBUG)
            with patch.dict(os.environ, ambient), redirect_stdout(output), redirect_stderr(output):
                result = self.mint()
                self.assertEqual(dict(result), KEYS)
                self.assertEqual(os.environ["AWS_ACCESS_KEY_ID"], "ambient-id")
        finally:
            logger.removeHandler(log_handler)
            logger.setLevel(old_level)
        self.assertEqual(len(self.requests), 2)
        _, sts = self.requests
        wire = repr(sts.header_items()) + sts.data.decode()
        for value in (self.token, RUNNER["ACTIONS_ID_TOKEN_REQUEST_TOKEN"], *KEYS.values(), *ambient.values()):
            self.assertNotIn(value, output.getvalue())
        for value in ambient.values():
            self.assertNotIn(value, wire)


class BrokerWorkerTests(unittest.TestCase):
    def test_worker_returns_only_a_bounded_result(self):
        expected = dict(expected_run_id="12345", expected_sha=SHA, expected_ref=REF, expected_actor_id="874")
        with patch.object(broker, "_exchange", return_value=KEYS):
            result = mint_session(PilotBinding("reader", SHA, "12345", "42"), RUNNER, **expected)
        self.assertEqual(dict(result), KEYS)
        self.assertNotIn(KEYS["AWS_SESSION_TOKEN"], repr(result))

        for result in (KEYS | {"unexpected": "must not pass"}, KEYS | {"AWS_SESSION_TOKEN": "x" * 16384}):
            with (patch.object(broker, "_exchange", return_value=result),
                  self.assertRaisesRegex(SessionError, r"^Client cache pilot session unavailable\.$")):
                mint_session(PilotBinding("reader", SHA, "12345", "42"), RUNNER, **expected)

    @needs_sdk
    def test_one_deadline_kills_and_reaps_worker_during_second_request(self):
        token = jwt(json.dumps(CLAIMS).encode())
        marks, mark = os.pipe()
        output, out = os.pipe()
        self.addCleanup(os.close, marks)
        self.addCleanup(os.close, output)

        def slow_exchange(_opener, request, _limit):
            phase = request.get_method()
            os.write(mark, f"{os.getpid()}:{phase}\n".encode())
            os.write(1, b"fake raw stdout " + token.encode())
            os.write(2, b"fake raw stderr fakeSessionToken")
            if phase == "GET":
                time.sleep(0.4)
                return json.dumps({"value": token}).encode()
            time.sleep(0.55)
            os.write(mark, b"completed\n")
            return STS_XML

        saved_out, saved_err = os.dup(1), os.dup(2)
        error = None
        try:
            os.dup2(out, 1)
            os.dup2(out, 2)
            with (patch.object(broker, "_DEADLINE_SECONDS", 0.7, create=True),
                  patch.object(broker, "_fetch", side_effect=slow_exchange)):
                try:
                    mint_session(PilotBinding("reader", SHA, "12345", "42"), RUNNER,
                                 expected_run_id="12345", expected_sha=SHA, expected_ref=REF,
                                 expected_actor_id="874")
                except SessionError as failure:
                    error = failure
        finally:
            os.dup2(saved_out, 1)
            os.dup2(saved_err, 2)
            for fd in (saved_out, saved_err, mark, out):
                os.close(fd)

        self.assertIsNotNone(error, "both requests exhausted their combined deadline")
        self.assertEqual(str(error), "Client cache pilot session unavailable.")
        self.assertIsNone(error.__context__)
        for fd in (marks, output):
            os.set_blocking(fd, False)
        first, second = os.read(marks, 1024).decode().splitlines()
        child, phase = first.split(":")
        self.assertEqual(phase, "GET")
        self.assertEqual(second, f"{child}:POST")
        self.assertNotEqual(int(child), os.getpid())
        with self.assertRaises(ChildProcessError):
            os.waitpid(int(child), os.WNOHANG)
        self.assertEqual(os.read(output, 1024), b"")
