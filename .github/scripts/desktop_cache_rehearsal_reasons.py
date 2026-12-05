"""Closed-set reason codes for a failed read-only strict verification."""

from desktop_build_policy import PolicyError
from desktop_cache_transfer import TransferError


# Keys are exact static errors from the host verifier. Never emit the key or
# derive output from it: an exception can contain a path or candidate data.
_STRICT_REASONS = {
    "ambiguous executable loaded by execveat": "execveat",
    "unreadable path of successful execve": "exec-path-unreadable",
    "malformed successful execve path": "exec-path-malformed",
    "noncanonical or descriptor-based cache control executable": "exec-path-noncanonical",
    "unidentified executable for a tracked crate": "exec-path-unidentified",
    "controller trace exceeds record budget": "trace-record-budget",
    "truncated or unbounded controller trace": "trace-line-bounds",
    "malformed controller trace encoding": "trace-encoding",
    "ambiguous unfinished trace syscall": "duplicate-unfinished-syscall",
    "unpaired resumed trace syscall": "unpaired-resumed-syscall",
    "controller trace ended inside a syscall": "unfinished-syscall",
    "unreadable control-tool invocation": "control-invocation-unreadable",
    "malformed control-tool argv": "control-argv-malformed",
    "malformed daemon write": "daemon-log-malformed",
    "partial daemon write": "daemon-log-partial",
    "incomplete daemon cache event": "daemon-log-incomplete",
    "ambiguous direct task exit": "task-exit-ambiguous",
    "tracked task exited unsuccessfully": "task-exit-failed",
    "missing unique successful task exit": "task-exit-missing",
    "cache client connection failed": "client-connect-failed",
    "startup is not an admitted cache request": "startup-connect-unadmitted",
    "unattributed or cross-lane cache socket connection": "control-connect-unattributed",
    "one controller process connected to multiple cache lanes": "control-connect-cross-lane",
    "live shutdown requires direct trace exits": "shutdown-exit-mode",
    "invalid traced cache lane": "lane-invalid",
    "cache lanes overlap": "lane-overlap",
    "ambiguous full desktop Cargo invocation": "cargo-invocation-ambiguous",
    "unexpected dual-binary Cargo argv": "cargo-argv-mismatch",
    "Cargo exited before its tracked build": "cargo-exit-order",
    "ambiguous compiler cache clients": "client-invocation-ambiguous",
    "opaque compiler response file": "compiler-response-file",
    "missing unique daemon start": "daemon-start-missing",
    "cache lanes share a daemon": "daemon-shared",
    "daemon is not a separate controller-started process": "daemon-start-lineage",
    "unadmitted or duplicate rustc cache request": "client-request-unadmitted",
    "cache request was not launched by Cargo": "client-request-lineage",
    "missing unique daemon lookup": "daemon-lookup-missing",
    "missing unique daemon terminal result": "daemon-terminal-missing",
    "lookup or terminal result does not match lane": "daemon-outcome-mismatch",
    "ambiguous daemon socket connection": "daemon-connect-ambiguous",
    "missing traced daemon stop": "daemon-stop-missing",
    "daemon or stop client outlived its supervisor": "daemon-stop-order",
    "cache daemon or request lineage/order mismatch": "daemon-request-lineage-order",
    "missing unique successful seed consumption": "seed-consumption-missing",
    "seed consumption was not a compiler-free hit": "seed-not-compiler-free-hit",
    "missing unique actual rustc compilation": "codegen-missing",
    "compiler execution does not match the admitted cache miss": "codegen-mismatch",
    "missing or conflicting daemon store completion": "store-completion",
    "daemon store exceeds trace capture limit": "store-size-limit",
    "trace did not complete a tracked task or daemon syscall": "tracked-syscall-incomplete",
    "unclassified rustc invocation during the full desktop build": "rustc-probe-unclassified",
    "invalid daemon store identity": "store-identity-invalid",
    "daemon store witness exceeds record budget": "store-record-budget",
    "missing unique complete daemon store witness": "store-witness-missing",
    "untrusted, partial or uncommitted daemon store witness": "store-witness-invalid",
    "invalid daemon write byte encoding": "store-witness-encoding",
    "truncated daemon write bytes": "store-witness-truncated",
    "missing trusted full desktop trace": "capture-invalid",
    "trace does not use the pinned offline release command": "capture-command-mismatch",
    "trace outcomes contradict the admitted bytes": "capture-outcome-mismatch",
    "post-build novel cache bytes disagree with the daemon write witness": "novel-readback-mismatch",
}


def strict_trace_reason(error):
    if type(error) is TransferError and len(error.args) == 1 and type(error.args[0]) is str:
        return _STRICT_REASONS.get(error.args[0], "unknown")
    if type(error) is PolicyError:
        # Safe bounded-read failures may include a private member path.
        return "evidence-file-policy"
    return "unknown"
