"""Private, candidate-specific arguments and stock original keys.

The hit argv comes from the archived full Client build. The novel request
matches that archive and its codegen argv/key were measured in two independent
locked offline Cargo builds. Payload digests are deliberately not pins.
"""

_DEPS = "/target/x86_64-unknown-linux-gnu/release/deps"
_JSON = "diagnostic-rendered-ansi,artifacts,future-incompat"
_EMIT = "dep-info,metadata,link"
_PROFILING_HEAD = (
    "/tools/bin/rustc", "--crate-name", "profiling", "--edition=2018",
    "/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/profiling-1.0.18/src/lib.rs",
)
_FLAGS = ("-C", "opt-level=3", "-C", "embed-bitcode=no", "--check-cfg", "cfg(docsrs,test)")
_OUTPUT = (
    "--out-dir", _DEPS, "--target", "x86_64-unknown-linux-gnu", "-C", "strip=debuginfo",
    "-L", f"dependency={_DEPS}", "-L", "dependency=/target/release/deps",
)
_PROFILING_TAIL = (
    *_FLAGS, "--check-cfg",
    'cfg(feature, values("default", "optick", "procmacros", "profile-with-optick", '
    '"profile-with-puffin", "profile-with-superluminal", "profile-with-tracing", "profile-with-tracy", '
    '"profiling-procmacros", "puffin", "superluminal-perf", "tracing", "tracy-client", "type-check"))',
    "-C", "metadata=2698efe2764d8d01", "-C", "extra-filename=-8503a750ac7896a1", *_OUTPUT,
    "--cap-lints", "allow",
)

CANDIDATE = "4bcdb87ff99abca300ca6abd54fc6eed49f52243"
CANDIDATE_TREE = "8ad07de755c26a7319300559864ee46d1ee5fbd0"
CANDIDATE_LOCK = "2fca839509a241ffed1f33d7236f1123e718d8ba3bd3c4257cebbc285f1a6dd3"
RUST_RELEASE = "1.99.1"

SEED_KEY = "32dad12969aa44dd19be21d397d58b4c37d0db0cb93a9b5bfcac5e90ce0691b1"
SEED_ARGV = (
    "/tools/bin/rustc", "--crate-name", "solidcraft_geom", "--edition=2024",
    "/cargo/git/checkouts/intcad-platform-8294e6339660c5b2/bf8988d/crates/geom/src/lib.rs",
    "--error-format=json", f"--json={_JSON}", "--crate-type", "lib", f"--emit={_EMIT}",
    *_FLAGS, "--check-cfg", "cfg(feature, values())",
    "-C", "metadata=21f2ec9b158925c3", "-C", "extra-filename=-ed4aaffb8e4e2b6a", *_OUTPUT,
    "--extern", f"serde={_DEPS}/libserde-18ec96f827ed2ca3.rmeta",
    "--extern", f"solidcore_record={_DEPS}/libsolidcore_record-518048852e2d124f.rmeta",
    "--extern", f"thiserror={_DEPS}/libthiserror-a938e7caba295d88.rmeta",
    "--cap-lints", "allow",
)
NOVEL_KEY = "42c7ea95b043777659864e919b89d95f8506e00a71bd8072ed627fda59762f8d"
NOVEL_ARGV = (
    *_PROFILING_HEAD, "--error-format=json", f"--json={_JSON}", "--crate-type", "lib", f"--emit={_EMIT}",
    *_PROFILING_TAIL,
)
NOVEL_CODEGEN_ARGV = (
    *_PROFILING_HEAD, "--error-format", "json", "--json", _JSON, "--crate-type", "rlib", "--emit", _EMIT,
    *_PROFILING_TAIL,
)
