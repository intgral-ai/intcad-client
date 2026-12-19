"""Capability scopes for the private, same-run desktop proof."""

import json

from desktop_cache_release_pins import NOVEL_KEY, SEED_KEY
from desktop_cache_transfer import BUCKET, require, validate_run_prefix


def _suffix(key):
    return f"{key[0]}/{key[1]}/{key[2]}/{key}"


_SEED = (_suffix(SEED_KEY),)
_NOVEL = (_suffix(NOVEL_KEY),)
_BUCKET_ARN = f"arn:aws:s3:::{BUCKET}"


def private_session_policy(private, seeds, novel, run):
    validate_run_prefix(private, "client-private", run)
    require(seeds == _SEED and novel in ((), _NOVEL), "unapproved desktop cache session keys")
    statements = [{"Effect": "Allow", "Action": "s3:ListBucket", "Resource": _BUCKET_ARN,
                   "Condition": {"StringEquals": {"s3:prefix": private}}}]
    statements.extend({"Effect": "Allow", "Action": "s3:GetObject", "Resource": f"{_BUCKET_ARN}/{private}{suffix}"}
                      for suffix in (*seeds, *novel))
    if novel:
        statements.append({"Effect": "Allow", "Action": "s3:PutObject", "Resource": f"{_BUCKET_ARN}/{private}{novel[0]}",
                           "Condition": {"StringEquals": {"s3:if-none-match": "*",
                                                          "s3:x-amz-server-side-encryption": "AES256"}}})
    return json.dumps({"Version": "2012-10-17", "Statement": statements}, separators=(",", ":"))


def proof_session_factories(private, run, mint):
    """Supply one seed reader and one later writer to the trusted proof gate."""
    validate_run_prefix(private, "client-private", run)
    reader_requested = reader_open = writer_requested = False

    def read(prefix, seeds):
        nonlocal reader_requested, reader_open
        require(prefix == private and not reader_requested, "unapproved or repeated desktop seed reader")
        policy = private_session_policy(prefix, seeds, (), run)
        reader_requested = True
        client = mint("seed-read", policy)
        reader_open = True
        return client

    def write(prefix, seeds, novel):
        nonlocal writer_requested
        require(prefix == private and reader_open and not writer_requested and novel == _NOVEL,
                "unapproved, premature or repeated desktop cache writer")
        policy = private_session_policy(prefix, seeds, novel, run)
        writer_requested = True
        return mint("novel-write", policy)

    return read, write
