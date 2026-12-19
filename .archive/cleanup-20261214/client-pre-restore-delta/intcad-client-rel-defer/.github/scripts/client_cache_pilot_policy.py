"""Offline S3 session policy for the Client diagnostic cache pilot."""


_BUCKET_ARN = "arn:aws:s3:::intgral-intcad-ci-cache-568714296605-eu-west-2"
_PREFIX = (
    "client-private/d2/sccache/diagnostic-v1/"
    "linux-x86_64-ubuntu2404-rust1.99.1-sccache0.18.0/"
)
_OBJECT_ARN = f"{_BUCKET_ARN}/{_PREFIX}*"


def session_policy(mode: str) -> dict[str, object]:
    """Build a JSON-compatible session overlay, not proof of effective AWS access."""
    if type(mode) is not str or mode not in ("reader", "writer"):
        raise ValueError("Cache pilot mode must be reader or writer.")

    statements = [
        {"Effect": "Allow", "Action": "s3:GetObject", "Resource": _OBJECT_ARN},
        {
            "Effect": "Allow",
            "Action": "s3:ListBucket",
            "Resource": _BUCKET_ARN,
            "Condition": {"StringEquals": {"s3:prefix": _PREFIX}},
        },
    ]
    if mode == "writer":
        # Stock sccache 0.18.0 writes both compiler entries and .sccache_check.
        statements.append(
            {"Effect": "Allow", "Action": "s3:PutObject", "Resource": _OBJECT_ARN}
        )

    return {"Version": "2012-10-17", "Statement": statements}
