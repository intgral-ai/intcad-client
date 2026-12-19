"""Fetch pinned public GitHub evidence and copy one cache seed as private Client."""

import argparse
import base64
from functools import partial
import json
import os
from pathlib import Path
import re
from urllib.parse import parse_qsl, urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener

from desktop_cache_admission import MAX_ARCHIVE, ProducerPin, copy_pending_seed
from desktop_cache_transfer import BUCKET, OWNER, TransferError, require, sha256, strict_json, validate_run_prefix

ROLE = f"arn:aws:iam::{OWNER}:role/IntCAD-Client-CI-Cache"
SUBJECT = "repo:intgral-ai@317688259/intcad-client@1472230509:ref:refs/heads/main"
WORKFLOW_REF = "intgral-ai/intcad-client/.github/workflows/cache-private-copy.yml@refs/heads/main"
QUALIFIED_SUFFIX = "3/2/d/32dad12969aa44dd19be21d397d58b4c37d0db0cb93a9b5bfcac5e90ce0691b1"
PLATFORM_WORKFLOW_ID = 441586717
HOST_BOUNDARY = "trusted-setup-v1"
DESKTOP_HOST_BOUNDARY = "trusted-desktop-v2"
API = "https://api.github.com/repos/intgral-ai/intcad-platform/actions"
BUCKET_ARN = f"arn:aws:s3:::{BUCKET}"
MAX_API_BODY = 256 * 1024
AWS_ENDPOINTS = {"sts": "sts.eu-west-2.amazonaws.com", "s3": "s3.eu-west-2.amazonaws.com"}
SYSTEM_CA = "/etc/ssl/certs/ca-certificates.crt"


def authorize(env, *, proof=False):
    require(env.get("CACHE_COPY_ENABLED") == "true", "private cache copy is disabled")
    sha, actor = env.get("CACHE_COPY_APPROVED_SHA", ""), env.get("CACHE_COPY_APPROVED_ACTOR_ID", "")
    p_sha, p_run, p_actor, artifact, archive = (env.get(f"CACHE_COPY_{field}", "") for field in
        ("PLATFORM_SHA", "PLATFORM_RUN", "PLATFORM_ACTOR", "ARTIFACT_ID", "ARCHIVE_SHA256"))
    run = env.get("GITHUB_RUN_ID", "")
    require(all(isinstance(value, str) and re.fullmatch(r"[1-9][0-9]{0,19}", value)
                for value in (actor, p_run, p_actor, artifact, run))
            and all(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{40}", value) for value in (sha, p_sha))
            and isinstance(archive, str) and re.fullmatch(r"[0-9a-f]{64}", archive), "invalid approved copy pins")
    host = DESKTOP_HOST_BOUNDARY if proof else HOST_BOUNDARY
    expected = {"GITHUB_REPOSITORY": "intgral-ai/intcad-client", "GITHUB_REPOSITORY_ID": "1472230509",
                "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REF": "refs/heads/main",
                "GITHUB_REF_PROTECTED": "true", "GITHUB_RUN_ATTEMPT": "1", "GITHUB_SHA": sha,
                "GITHUB_WORKFLOW_SHA": sha, "GITHUB_ACTOR_ID": actor, "GITHUB_WORKFLOW_REF": WORKFLOW_REF,
                "CACHE_COPY_HOST_OIDC_BOUNDARY": host}
    require(all(env.get(field) == value for field, value in expected.items()), "unapproved Client run")
    manifest = "\n".join((host, sha, actor, ROLE, p_sha, p_run, p_actor, artifact, archive, ""))
    require(env.get("CACHE_COPY_AUTHORITY_DIGEST") == sha256(manifest.encode()), "copy authority digest mismatch")
    return ProducerPin(PLATFORM_WORKFLOW_ID, p_sha, int(p_run), int(p_actor), int(artifact), archive,
                       QUALIFIED_SUFFIX), int(run)


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *_args, **_kwargs):
        return None


def _read(response, limit):
    raw = response.read(limit + 1)
    require(0 < len(raw) <= limit, "invalid GitHub response length")
    return raw


def fetch_github(pin, archive_b64):
    # The operator downloads the public, typed ZIP with their existing
    # GitHub login. Its bytes never confer trust; GitHub metadata and the
    # approved SHA-256 must corroborate them before any STS request.
    require(isinstance(archive_b64, str) and 0 < len(archive_b64) <= 48 * 1024,
            "missing or oversized typed receipt handoff")
    try:
        archive = base64.b64decode(archive_b64, validate=True)
    except ValueError as error:
        raise TransferError("invalid typed receipt handoff") from error
    require(0 < len(archive) <= MAX_ARCHIVE and sha256(archive) == pin.archive_sha256,
            "handoff ZIP SHA-256 does not match approval")
    opener = build_opener(ProxyHandler({}), NoRedirect())
    headers = {"Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28"}

    def get_json(path):
        with opener.open(Request(API + path, headers=headers), timeout=15) as response:
            return strict_json(_read(response, MAX_API_BODY))

    run = get_json(f"/runs/{pin.run_id}")
    jobs = get_json(f"/runs/{pin.run_id}/attempts/1/jobs")
    artifact = get_json(f"/artifacts/{pin.artifact_id}")
    return run, jobs, artifact, archive


def copy_from_github(pin, fetch, make_store, run, private_prefix):
    github_run, jobs, artifact, raw = fetch(pin)
    return copy_pending_seed(make_store, pin, github_run, jobs, artifact, raw, run, private_prefix)


def client_policy(shared, private, suffix, run):
    match = re.fullmatch(r"shared/d2/sccache/int1501/[0-9a-f]{64}/run-([1-9][0-9]{0,19})-1/", shared)
    require(match is not None, "unexpected shared prefix")
    validate_run_prefix(private, "client-private", run)
    key = suffix.rsplit("/", 1)[-1]
    require(re.fullmatch(r"[0-9a-f]{64}", key) and suffix == f"{key[0]}/{key[1]}/{key[2]}/{key}",
            "invalid original cache key")
    statements = []
    for prefix in (shared, private):
        statements.extend((
            {"Effect": "Allow", "Action": "s3:ListBucket", "Resource": BUCKET_ARN,
             "Condition": {"StringEquals": {"s3:prefix": prefix}}},
            {"Effect": "Allow", "Action": "s3:GetObject", "Resource": f"{BUCKET_ARN}/{prefix}{suffix}"},
        ))
    statements.append({"Effect": "Allow", "Action": "s3:PutObject", "Resource": f"{BUCKET_ARN}/{private}{suffix}",
                       "Condition": {"StringEquals": {"s3:if-none-match": "*",
                                                      "s3:x-amz-server-side-encryption": "AES256"}}})
    return json.dumps({"Version": "2012-10-17", "Statement": statements}, separators=(",", ":"))


def _oidc_token(env, run):
    endpoint = env.get("ACTIONS_ID_TOKEN_REQUEST_URL", "")
    bearer = env.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN", "")
    parts = urlsplit(endpoint)
    require(parts.scheme == "https" and re.fullmatch(r"(?:[a-z0-9-]+\.)*actions\.githubusercontent\.com",
                                                    parts.netloc, re.ASCII)
            and not parts.fragment and parts.path
            and "audience" not in dict(parse_qsl(parts.query, keep_blank_values=True))
            and re.fullmatch(r"[\x21-\x7e]+", bearer), "invalid GitHub OIDC endpoint")
    url = endpoint + ("&" if parts.query else "?") + "audience=sts.amazonaws.com"
    request = Request(url, headers={"Authorization": f"Bearer {bearer}", "Accept": "application/json"})
    with build_opener(ProxyHandler({}), NoRedirect()).open(request, timeout=10) as response:
        record = strict_json(_read(response, 32768))
    token = record.get("value") if isinstance(record, dict) else None
    require(isinstance(token, str) and re.fullmatch(r"[\w-]+\.[\w-]+\.[\w-]+", token, re.ASCII),
            "invalid GitHub OIDC token")
    _, payload, _ = token.split(".")
    claims = strict_json(base64.b64decode(payload + "=" * (-len(payload) % 4), altchars=b"-_", validate=True))
    expected = {"iss": "https://token.actions.githubusercontent.com", "aud": "sts.amazonaws.com", "sub": SUBJECT,
                "repository_id": "1472230509", "ref": "refs/heads/main", "workflow_ref": WORKFLOW_REF,
                "workflow_sha": env["GITHUB_SHA"], "sha": env["GITHUB_SHA"], "run_id": str(run),
                "run_attempt": "1", "actor_id": env["GITHUB_ACTOR_ID"], "event_name": "workflow_dispatch"}
    require(isinstance(claims, dict) and "environment" not in claims
            and all(claims.get(field) == value for field, value in expected.items()),
            "GitHub OIDC claims do not match the approved Client run")
    return token


def require_aws_destination(service, request, **_kwargs):
    target = urlsplit(request.url)
    require(target.scheme == "https" and target.netloc == AWS_ENDPOINTS[service] and not target.fragment,
            "unexpected AWS destination")


def _client_store(env, run, shared, private, suffix):
    return _store_with_policy(env, run, "copy", client_policy(shared, private, suffix, run))


def _store_with_policy(env, run, phase, policy):
    from botocore import UNSIGNED
    from botocore.config import Config
    from botocore.session import Session

    require(phase in ("copy", "seed-read", "novel-write"), "unexpected Client cache session phase")
    token = _oidc_token(env, run)  # Unverified local checks only; STS verifies signature.
    session = Session()
    settings = {"region_name": "eu-west-2", "retries": {"mode": "standard", "total_max_attempts": 1},
                "connect_timeout": 5, "read_timeout": 15, "ignore_configured_endpoint_urls": True,
                "proxies": {}, "use_dualstack_endpoint": False, "use_fips_endpoint": False}
    sts = session.create_client("sts", endpoint_url=f"https://{AWS_ENDPOINTS['sts']}", verify=SYSTEM_CA,
                                config=Config(signature_version=UNSIGNED, **settings))
    sts.meta.events.register_first("before-send.sts", partial(require_aws_destination, "sts"))
    credentials = sts.assume_role_with_web_identity(RoleArn=ROLE, RoleSessionName=f"int1452-{run}-{phase}",
        WebIdentityToken=token, DurationSeconds=900, Policy=policy).get("Credentials")
    require(isinstance(credentials, dict) and all(isinstance(credentials.get(field), str) and credentials[field]
                for field in ("AccessKeyId", "SecretAccessKey", "SessionToken")), "missing explicit Client session")
    store = session.create_client(
        "s3", endpoint_url=f"https://{AWS_ENDPOINTS['s3']}", verify=SYSTEM_CA,
        config=Config(s3={"addressing_style": "path"}, **settings), aws_access_key_id=credentials["AccessKeyId"],
        aws_secret_access_key=credentials["SecretAccessKey"], aws_session_token=credentials["SessionToken"],
    )
    attempted = False

    def one_put(**_kwargs):
        nonlocal attempted
        require(phase != "seed-read" and not attempted, "private cache PUT is forbidden in this session")
        attempted = True

    def check_store_destination(request, **kwargs):
        if phase == "seed-read":
            require(request.method in ("GET", "HEAD"), "read-only cache session forbids mutating HTTP methods")
        require_aws_destination("s3", request, **kwargs)

    store.meta.events.register_first("before-send.s3", check_store_destination)
    store.meta.events.register_first("before-send.s3.PutObject", one_put)
    return store


def write_private_receipt(path, receipt):
    with os.fdopen(os.open(path, os.O_WRONLY | os.O_EXCL | os.O_CREAT, 0o600), "w", encoding="utf-8") as stream:
        print(json.dumps(receipt, sort_keys=True, separators=(",", ":")), file=stream)


def main():
    parser = argparse.ArgumentParser(description="Protected private copy and optional traced desktop proof")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check-admission", action="store_true")
    mode.add_argument("--ledger", type=Path)
    parser.add_argument("--desktop-proof", action="store_true")
    args = parser.parse_args()
    try:
        pin, run = authorize(os.environ, proof=args.desktop_proof)
        if args.check_admission:
            print("Copy admission passed; no provider operations.")
            return
        context = sha256(f"{os.environ['GITHUB_SHA']}\n{pin.archive_sha256}\n".encode())
        private = f"client-private/d2/sccache/int1501/{context}/run-{run}-1/"
        if args.desktop_proof:
            from desktop_cache_workflow_proof import prepare_desktop_context, run_desktop_proof

            proof_context = prepare_desktop_context(Path(os.environ["GITHUB_WORKSPACE"]) / "candidate", {
                "run_id": run, "run_attempt": 1, "workflow_sha": os.environ["GITHUB_SHA"],
                "workflow_ref": WORKFLOW_REF, "actor_id": int(os.environ["GITHUB_ACTOR_ID"]),
            })
        ledger = copy_from_github(pin, lambda p: fetch_github(p, os.environ.get("CACHE_COPY_RECEIPTS_ZIP_B64")),
                                 lambda *scope: _client_store(os.environ, run, *scope), run, private)
        write_private_receipt(args.ledger, ledger)
        if args.desktop_proof:
            proof = run_desktop_proof(ledger, run=run, private=private, context=proof_context,
                                      mint=lambda phase, policy: _store_with_policy(os.environ, run, phase, policy))
            write_private_receipt(args.ledger.with_name("desktop-proof.json"), proof)
            print("Desktop qualification and novel private readback verified.")
        print("Shared bytes independently verified and private copy read back.")
    except Exception:
        # Provider exceptions and signed redirect URLs must not reach job logs.
        parser.exit(1, "Client cache transfer did not verify; do not retry any write.\n")


if __name__ == "__main__":
    main()
