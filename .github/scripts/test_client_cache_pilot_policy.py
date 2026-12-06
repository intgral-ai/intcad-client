import json
import unittest

from client_cache_pilot_policy import session_policy


BUCKET_ARN = "arn:aws:s3:::intgral-intcad-ci-cache-568714296605-eu-west-2"
PREFIX = (
    "client-private/d2/sccache/diagnostic-v1/"
    "linux-x86_64-ubuntu2404-rust1.99.1-sccache0.18.0/"
)

READ_STATEMENTS = [
    {
        "Effect": "Allow",
        "Action": "s3:GetObject",
        "Resource": f"{BUCKET_ARN}/{PREFIX}*",
    },
    {
        "Effect": "Allow",
        "Action": "s3:ListBucket",
        "Resource": BUCKET_ARN,
        "Condition": {"StringEquals": {"s3:prefix": PREFIX}},
    },
]


class ClientCachePilotPolicyTest(unittest.TestCase):
    def assert_policy(self, mode: str, expected: list[dict[str, object]]) -> None:
        policy = json.loads(json.dumps(session_policy(mode)))
        self.assertEqual(set(policy), {"Version", "Statement"})
        self.assertEqual(policy["Version"], "2012-10-17")
        self.assertCountEqual(policy["Statement"], expected)

    def test_reader_can_only_get_and_list_the_pinned_subtree(self) -> None:
        self.assert_policy("reader", READ_STATEMENTS)

    def test_writer_adds_only_put_for_compile_objects_and_probe(self) -> None:
        self.assert_policy("writer", [
            *READ_STATEMENTS,
            {
                "Effect": "Allow",
                "Action": "s3:PutObject",
                # Matches both nested compiler keys and the root .sccache_check.
                "Resource": f"{BUCKET_ARN}/{PREFIX}*",
            },
        ])

    def test_rejects_modes_other_than_exact_reader_or_writer(self) -> None:
        for invalid in ("", "read", "Writer", "reader ", "writer\n", True, None, b"reader", []):
            with self.subTest(mode=invalid):
                with self.assertRaises(ValueError):
                    session_policy(invalid)


if __name__ == "__main__":
    unittest.main()
