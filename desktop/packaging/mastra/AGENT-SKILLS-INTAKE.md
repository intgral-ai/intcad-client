# INT-1501: Bundled Agent skill source intake

The follow-up approval in `APPROVED-NEXT.md` covers private source intake of
the eight `checking-skills-intake` rows in `bundled-agent-intake.tsv`
(SHA-256 `074c2654d7b5bc127b3a9e4fc01c246e3e30f250c49bb0fc97774e0915ee8110`)
and reuse of the seven existing MCP Markdown files below as inputs to a
future Agent bundle. It does not authorize packaging, execution, or release.

## Frozen checking files

Donor: Intcad `70e6855475aa55906128f8b7fd022259fbf062a4`.
Intake baseline: `9f8fae95e90512c6bf91c31c5bd67c811826bc7c`.
The paths below are relative to the donor root and to `desktop/` in this
repo. Each file retains its Git blob and mode. The corresponding eight
[`SOURCES.tsv`](../../SOURCES.tsv) rows record the source and intake SHA-256
digests.

| Path | Git mode | Donor blob |
| --- | --- | --- |
| `skills/solidcraft-checking/scripts/compare_step.py` | `100644` | `82a5423e48b37ca7c90d808abfb55014e9a1c09d` |
| `skills/solidcraft-checking/scripts/run.py` | `100755` | `ca4a310b59de0ffed0000a6be381b2727795353e` |
| `skills/solidcraft-checking/scripts/scb.py` | `100644` | `780e07f7c8457998db57ee36cc04a7ad14a8d49a` |
| `skills/solidcraft-checking/scripts/tests/test_compare_step.py` | `100644` | `95107d3e513cabf5f853770a2d44939edf898e89` |
| `skills/solidcraft-checking/scripts/tests/test_facts.py` | `100644` | `f5e70967cd8974a013132f93648b340dfd4eda3a` |
| `skills/solidcraft-checking/scripts/tests/test_run.py` | `100644` | `ceb99e18d292c88da3fe9e609c8260698af82d9d` |
| `skills/solidcraft-checking/scripts/tests/test_scb.py` | `100644` | `af944397b0c361aafced6edcbba49080166a391e` |
| `skills/solidcraft-checking/templates/test_design.py` | `100644` | `21a0da7accd93e5a5e64f7320985b8869df70d80` |

## Existing MCP Markdown eligible for reuse

Reuse the existing sources in place if Agent packaging is approved later.
Their bytes, modes, and existing `SOURCES.tsv` records remain unchanged.

- `skills/solidcraft-checking/SKILL.md`
- `skills/solidcraft-checking/reference/porting.md`
- `skills/solidcraft-editing/SKILL.md`
- `skills/solidcraft-mechanisms/SKILL.md`
- `skills/solidcraft-mechanisms/reference.md`
- `skills/solidcraft-modeling/SKILL.md`
- `skills/solidcraft-modeling/reference.md`

At this intake no producer was enabled. The files supply CAD checking source without changing
the frozen skill selection. The four entry-point holds in the
[earlier Agent source intake](AGENT-SOURCE-INTAKE.md) remain in effect. The
standalone lock, `.nvmrc`, policy, and desktop dispatch are unchanged. No
checking script or test was run, and no Agent payload was built or approved.

Subsequently INT-1510 admitted these exact skill inputs to the
[private Linux controller](../../packages/mastra-runtime/private-linux/README.md).
