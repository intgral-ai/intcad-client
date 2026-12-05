"""Detach the bytes written by the stock sccache daemon.

Never source export bytes from a path supplied to a build sandbox; a
post-build read is only an equality check. The supported stock store shape
is one complete write into a named tempfile, one successful
renameat to the admitted key, and one successful close of the same fd. The
controller-owned trace must tie those calls to one daemon thread and enclose
them between the put_raw record and acknowledged store completion. This
does not establish exclusive access to the on-disk inode during commit.
"""

import ast
import re

from desktop_cache_transfer import TransferError, require

QUOTED = r'"(?:[^"\\]|\\.)*"'
# Qualification tracks a deliberately small novel object. The 8 MiB S3
# seed/export format limit is not the trace capture budget.
MAX_TRACED_OBJECT = 64 * 1024
MAX_ESCAPED_WRITE_LINE = 4 * MAX_TRACED_OBJECT + 4096


class StoreSnapshot:
    def __init__(self, root, key):
        require(re.fullmatch(r"/cache(?:-[A-Za-z0-9_-]+)?", root)
                and re.fullmatch(r"[a-f0-9]{64}", key), "invalid daemon store identity")
        self.destination = f"{root}/{key[0]}/{key[1]}/{key}"
        self.temporary = re.escape(root) + r"/\.sccachetmp[A-Za-z0-9]+"
        self.patterns = {
            "write": re.compile(rf"write\((\d+)<({self.temporary})>, ({QUOTED}), (\d+)\) = (\d+)$"),
            "rename": re.compile(rf'renameat\(AT_FDCWD<[^>]+>, "({self.temporary})", '
                                 rf'AT_FDCWD<[^>]+>, "{re.escape(self.destination)}"\) = 0$'),
            "close": re.compile(rf"close\((\d+)<{re.escape(self.destination)}>\) = 0$"),
        }
        self.records = []
        self.root = root

    def observe(self, sequence, pid, text):
        if (text.startswith(("write(", "writev(", "pwrite64("))
                and f"<{self.root}/.sccachetmp" in text):
            kind = "write"
        elif text.startswith(("rename(", "renameat(", "renameat2(")) and (
            f' "{self.root}/.sccachetmp' in text or f'"{self.destination}"' in text
        ):
            kind = "rename"
        elif text.startswith("close(") and f"<{self.destination}>" in text:
            kind = "close"
        else:
            return
        require(len(self.records) < 16, "daemon store witness exceeds record budget")
        # Preserve unsuccessful or unrecognized operations as missing proof,
        # not as absent evidence that another recorded write can mask.
        self.records.append((kind, sequence, pid, self.patterns[kind].fullmatch(text)))

    def detach(self, *, expected_bytes, opened_after, sealed_before, is_daemon_thread):
        require(type(expected_bytes) is int and 0 < expected_bytes <= MAX_TRACED_OBJECT
                and [kind for kind, *_ in self.records] == ["write", "rename", "close"],
                "missing unique complete daemon store witness")
        (_, write_at, pid, write), (_, rename_at, renamer, rename), (_, close_at, closer, close) = self.records
        require(write is not None and rename is not None and close is not None
                and opened_after < write_at < rename_at < close_at < sealed_before
                and pid == renamer == closer and is_daemon_thread(pid)
                and write[1] == close[1] and write[2] == rename[1]
                and int(write[4]) == int(write[5]) == expected_bytes,
                "untrusted, partial or uncommitted daemon store witness")
        try:
            content = ast.literal_eval("b" + write[3])
        except (ValueError, SyntaxError) as error:
            raise TransferError("invalid daemon write byte encoding") from error
        require(type(content) is bytes and len(content) == expected_bytes, "truncated daemon write bytes")
        return content
