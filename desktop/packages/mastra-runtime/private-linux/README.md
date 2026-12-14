# Private Linux x64 Agent construction

INT-1510 authorizes an offline private build against the INT-1501 source
intake. Review this controller before the first real `build`. It produces a
quarantine directory, never an installed or distribution-approved Agent.

Run from a trusted, quiescent checkout with Python 3.11+, system rootless
Podman and an already loaded Ubuntu 22.04 amd64 image (image config ID in
`inputs.json`). Supply absolute canonical paths to:

* `NODE_DIR/node`: the official v22.23.4 Linux x64 executable extracted from
  the verified archive (`1805bcd35e6815559bd2eb97db438d3fdb0eb3a5e6a977b7c1badca76337e9ce`).
* `NPM_DIR/npm.tgz`: the registry archive of npm 11.19.0.
* `CACHE_DIR/_cacache/content-v2/sha512/`: the content-only offline cache
  used by the prior locked Linux install. No cache index, npm config, logs,
  credential file, installed tree, or host home is mounted.

```sh
args=(--target x86_64-unknown-linux-gnu --node-dir "$NODE_DIR" \
      --npm-dir "$NPM_DIR" --cache-dir "$CACHE_DIR")
python3 -I admit.py probe "${args[@]}"
```

Both commands assemble the same allowlisted snapshot and run the same gate
inside the container. `probe` installs only the inert `ms` fixture; its
postinstall would fail if executed. Before either command can pass the gate,
the worker hashes the installed JS witness and compares it with its pinned
SHA-256. The controller independently checks it again after Podman exits.
`build` additionally runs the historical producer
and its built-in check. The caller cannot supply its flags or output path
inside the namespace. Use a new name under an owned mode-0700 directory:

```sh
python3 -I admit.py build "${args[@]}" --output "$PRIVATE_PARENT/quarantine" \
  --retained-index "$EVIDENCE/retained-byte-readback.tsv"
```

The index is an input to **host-side** readback, pinned by SHA-256, never
visible to the producer. `quarantine/mastra-agent/` is the historical folder;
`quarantine/private-readback.json` records actual types, modes, regular file
sizes and SHA-256, including generated files and empty directories. Hash this
receipt independently alongside the controller revision and run log. Keep
the directory private and quiescent for independent review. The desktop's
`agent_chat/agents.rs::packaged_builtin` discovers the packaged `node` and
`agent/main.mjs` via `roots_named`, not through host `PATH`. Later installed
validation must exercise `usr/lib/intcad/mastra-agent` in the product layout;
a successful `probe` or a developer Agent override cannot prove discovery.
The controller assembles the payload and receipt privately under the requested
destination's parent and reads back the serialized receipt byte for byte.
It publishes both together with Linux `renameat2(RENAME_NOREPLACE)`. If the
receipt fails, another process claims the name first, or the filesystem or
libc lacks no-replace rename support, nothing is published at that name.

To run all fixture tests, export the three input directory variables and run
`python3 -B test_admission.py` here. The handoff tests mount an inert program
at the fixed producer path in a test-only snapshot. It checks the full argv
and spawns the pinned npm in the output directory. That substitution is not
available through either controller command.

## Derivation and limits

`inputs.json` binds each source to its path relative to **desktop/** and its
mode. It selects the private intake at `de4f00bde2822508f973250de0ae39d163e3e154`;
this is input provenance, not a required value for current HEAD.
`agent-package.mjs` and `remove-enterprise.mjs` are pinned at the restored
donor bytes of `70e6855475aa55906128f8b7fd022259fbf062a4`: the INT-1501
entry-point hold was lifted on the owner's decision of 2026-12-14
(intcad-client#204), so the files no longer carry the archived line framing.
The controller still reconstructs framed bytes if a pin names a `donor`
digest. All fifteen Agent modules, standalone pins, Node notice and both
skill sets use the reviewed intake bytes. New unlisted files are not mounted.
Stage/smoke and the workflow runtime are not inputs.

The 713 distinct archive contents are verified against lock SHA-512s. The
sorted, newline-separated lowercase hex digests (no final newline) must hash
to `archive_set`, freezing the available optional dependency set as well.
The image, Node and npm are pinned separately from the lock. The namespace
gate checks seven namespace identities against the host, loopback-only
interfaces, mount destinations, read-only inputs and root, non-root uid,
capabilities and `NoNewPrivs`. The container gets a fresh home, private
temporary files and an empty output spool. A trusted local kernel, Podman,
Python and reviewed controller are prerequisites; unknown mount layouts fail
closed. Nothing in this process signs artifacts or updates policy approvals.

After container exit the host checks all 10,703 expected retained dependency
files, runtime, first-party files and copied notice bytes, rejects links,
special files, unsafe modes, extra/missing files and the original EE chunk.
It records rather than approves the generated stand-in, both skill stamps,
`agent.json` and generated third-party text. Independent review must read
those bytes, compare expected directory and executable modes, recompute
stamps, audit removal/replacement and native closure, and reconcile the full
notice set **before** any staging or product acceptance.

## Terms and notices still open

The locked Core and SDK `LICENSE.md` distinguish Apache-covered material,
third-party components and separately licensed `ee/` material. Mastra's
[public license guide](https://mastra.ai/docs/license) and
[EE terms](https://github.com/mastra-ai/mastra/blob/main/ee/LICENSE) distinguish
development/testing, production entitlements and redistribution. Current
public terms are not version-bound approval for these locked bytes. Replacing
one chunk and dropping EE paths neither grants rights nor proves every
ordinary chunk free of EE-derived instructions.

The historical generator collects root license/notice filenames and
declarations. Nineteen retained paths lack a recognized root file. Three
remain declaration-only (`standard-json`, nested `standard-openapi`,
`promise-limit`); nested and inline texts, native/embedded components,
tokenizer data and AWS source bindings still require separate review. Carry
the session adaptation attribution (Mastra AI and contributors; modified by
Intcad) and reconcile the Node notice. Do not substitute the generated
notice, the legacy runtime NOTICE, or `desktop/NOTICE-BUNDLE.md` (window and
accessibility crates) for approved Agent notices. Final public-facing
Help/About and `usr/share/doc/intcad` delivery, including the
`MASTRA-AGENT-THIRD-PARTY-LICENSES.txt` and `MASTRA-AGENT-NODE-LICENSE.txt`
copies, require installed readback. The controller does not lift that gate.
