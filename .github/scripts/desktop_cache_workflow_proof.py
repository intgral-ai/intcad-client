"""Bridge the Client copy ledger to the offline proof without creating early write authority."""

import json

from desktop_cache_desktop_controller import qualify_traced_desktop
from desktop_cache_proof_sessions import proof_session_factories
from desktop_cache_seed_volume import seed_volume
from desktop_cache_transfer import sha256


def run_desktop_proof(ledger, *, run, private, context, mint):
    raw = json.dumps(ledger, sort_keys=True, separators=(",", ":")).encode()
    read, write = proof_session_factories(private, run, mint)
    with seed_volume(context.scratch) as parent:
        return qualify_traced_desktop(
            make_reader=read, make_writer=write, ledger=raw, ledger_sha256=sha256(raw),
            run=run, prefix=private, cache_parent=parent, context=context,
        )
