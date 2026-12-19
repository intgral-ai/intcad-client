# Task 4 — record Assistant saves with their original actor (#158)

Checkout `intcad-client-work-items-t2fix`, branch
`feat/work-items-agent-first-p2t3`, based on `91887bb5`. No push or CI.

## Tests first

- `99263d3a`, `p2-4-red.log`, exit 101: the old generic control save
  returned success without recording, and the common Save As path accepted
  a destination under the project's metadata folder. Both tests failed on
  those assertions.
- `b5575aed`, `p2-4-red-bound.log`, exit 101: the native bound-save entry
  was missing at compilation. `f7cc3a4f` added the bound path; its first
  run passed four cases and showed that the other two fixtures needed to
  account for the native `.bak` file. The app intentionally keeps that file.
- `16d54316`, `p2-4-red-bridge.log`, exit 101: the bound, authenticated
  bridge fixture could not compile without the forwarded-save seam.
  `f98c7a42` reused the original bridge journal; its first run showed that
  a logic-only window did not receive the bridge admission from the draw
  loop. `2a824e1e` moved that polling to window logic; all eight cases then
  passed. `f1d12b36` preserved explicit, standalone Direct Control saves
  outside a project and kept worker-side protected-path refusals no-effect.

## Save behavior and evidence

- The unbound choice is **refuse before writing**. Generic Assistant
  execute, batch, script and Save As cannot supply the window lease or
  silently save a project design. The window and reply say the Assistant
  did not save it and give the person the next step. Generic record-command
  holds and MCP allowlists remain unchanged.
- The native save entry takes the original actor and editing copy from
  the admitted lease. It uses the normal save worker, takes the saved
  snapshot before replying, and uses the normal adoption worker to verify
  the exact bytes and publish an attributed version. Generic Ctrl+S keeps
  its normal local identity, including signed out. A bound capture does
  not take a fresh snapshot under a later account.
- `window_work_save_is_recorded`: no reply after disk success alone;
  exactly one new version, one path (`Box.sc`), the admitted actor, and the
  exact on-disk bytes in the version. The journal has no pending entries
  and the normal untracked backup does not block writes.
- `window_work_save_after_chat_close`: after the worker's writer check,
  closing chat and replacing Alice with Bob does not cancel or reattribute
  the save. The recorded actor is `Agent(alice, fixture-agent)`.
- `window_work_saved_not_recorded_on_worker_loss`: when the record worker
  cannot start, the file differs from the repository version, the tip
  stays fixed, and the reply and window state report saved-not-recorded.
  Bob cannot retry the capture.
- `window_work_saved_not_recorded_when_the_capture_is_superseded`: a
  concurrent disk edit survives; there is no new version or completion
  claim for the superseded capture.
- `window_work_save_bridge_settles_once_after_the_record`: a headless
  window with chat ended still returns the recorded result. The original
  journal ends charged after one finalization; disk success alone triggers
  no finalization.
- `window_work_save_bridge_releases_only_under_its_original_account`:
  revocation before the writer check prevents writing. The original
  journal keeps the durable release intent; Bob's journal receives no row
  and neither account finalizes under the switched authority.
- `window_work_save_unbound_agent_cannot_write_through_generic_commands`
  and `window_work_save_protects_project_metadata_in_the_common_save_path`
  verify unchanged original bytes and tip, no alternate save, and refusal
  of the metadata destination.

The production save seam expects a native lease and uses the durable,
authenticated bridge for paid requests. No wire tool or readiness gate
was enabled here; that is the later routing task. English and Chinese copy
is in `desktop/assets/locales/pending/window-work-save.json` and the
working hashes are in `desktop/SOURCES.tsv`. The web bundle is unchanged.

## Final verification

All final logs below start with the clean tested SHA
`f1d12b367277fa0537a55345686ef500a636e416` and end with the process exit.

| Log suffix | Result |
| --- | --- |
| `green-final` | 8 passed. The three successful fixtures proved `HEAD:Box.sc` matched the saved bytes with actor `alice` / `fixture-agent`, at blob IDs `627a58a5ba2995f601bd6ebe513b0daf6994fc50`, `83c04a89b8472084f6fd8c82c1faeb398caf72e3`, and `c1c130c7f09d92cee30c147b77061953185a8c40`. Each retired its adoption journal. |
| `record` | 150 passed, 1 ignored, including the existing signed-out native save, recovery, and identity fixtures. |
| `assistant-guards`, `tickets` | 58 and 123 passed. |
| `ui` | 84 account entry, 1 billing log, 3 Work Items recovery guard passed. |
| `project`, `project-support` | 714 and 723 passed; 27 ignored in each. |
| `mcp`, `clippy`, `wasm` | 13 MCP tests passed; strict project Clippy and UI wasm check passed. |
| `attribution`, `inventory` | 15 attribution tests passed; 1,325 rows, 1,322 files checked, `stale=0 verbatim_changed=0`. |
| `whole-host` | One run: 818 passed, 3 failed, 1 ignored; exit 101. All three failures match the previous baseline. |

Whole-host failures:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`keyring_store::tests::account_namespace_is_exclusive_until_its_owner_releases_it`)
and **#193** (`control_server::tests::guarded_control_capability_is_additive_and_pending_preserves_metadata`)
both passed. No ruling is needed for the Task 4 changes. Tests ran on the
native Linux host and the wasm build; there was no native Windows run.

## Review fix 1

- RED at `a00dd7d7`, `p2-4-fix1-red.log` (exit 101): the assigned
  third-result save stayed dirty, generic export accepted the OBJ material
  destination and URDF wrote through a mesh sidecar, a known no-write
  refusal journaled `Unknown`, and the queued Assistant reply still
  proposed an unavailable session control. The OBJ fixture at `fb02de08`
  paints a body so the Engine actually generates material bytes:
  `p2-4-fix1-red-obj.log` proves the protected file was overwritten in that
  scratch fixture too (exit 101).
- GREEN at `12a72616`, `p2-4-fix1-green.log`: all 13 Task 4 tests passed.
  The headless comparison fixture creates a real `.git/intcad-work-items/worktrees`
  editor. Its queued Assistant save leaves the assigned bytes unchanged;
  the person saves through the native worker, and comparison import reads
  the exact resulting bytes without moving shared refs.
- The shared export check covers the pinned Engine's `.mtl` destination
  and its sanitized URDF mesh-name family in the output directory. The
  test leaves the protected file untouched and creates both normal outputs
  when the link is absent. The Engine pin is unchanged.
- Read-only and changed-on-disk Engine refusals match the exact pinned
  no-write diagnostics. Both keep the file and branch unchanged, show
  plain localized text, and persist and finalize one release under the
  admitting account. Outcomes without no-write proof keep the original
  unverified behavior.
- A queued Assistant request proves the English and Chinese unbound
  refusal identically in the reply and window status. The next step is
  to save in the window. Updated the pending strings and `SOURCES.tsv`.

Final `p2-4-fix1-*.log` runs at clean `12a72616`: third-result 2 passed
(1 ignored helper), comparison 4, export 2, recording 155 (1 ignored),
Assistant guards 58, Tickets 123, and UI 88 (84 account entry, 1 billing
log, 3 recovery guard). Project passed in both modes (714 / 723, 27 ignored
each); MCP 13, strict project Clippy, UI wasm, attribution 15, and inventory
also passed. Inventory: 1,325 rows, 1,322 files checked, no stale or changed
verbatim entries.

Whole host ran once: 823 passed, 3 failed, 1 ignored, exit 101. The three
baseline failures were:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`keyring_store::tests::account_namespace_is_exclusive_until_its_owner_releases_it`)
and **#193** (`control_server::tests::guarded_control_capability_is_additive_and_pending_preserves_metadata`)
passed. No new rulings. Native Windows was not exercised.

## Review fix 2

- `1086ee80`, `p2-4-fix2-red.log`: five failing export cases. The guard
  rejected ordinary material and mesh symlinks, a mesh name the simple
  URDF fixture never writes, and an unused OBJ material library. It
  described a symlink loop as protected project records.
- The fix follows relative and dangling sidecar targets before checking
  protected data. Both export fixtures overwrite an ordinary file through
  a link, and refuse existing `.intcad` and dangling `.git` destinations
  with the records message, leaving both the protected data and the
  primary output untouched. Unresolvable candidates have their own
  localized destination message.
- OBJ checks its selected, painted bodies when a possible material
  destination is problematic, so an uncolored export does not claim a
  material write. For URDF without component occurrences only the base
  mesh names can match; unrelated links, including a link aimed into
  `.git`, stay untouched. Assemblies keep the conservative name-family
  scan because exact suffixes depend on the generated meshes; ordinary
  destinations do not cause a refusal there. The Engine pin is unchanged.

GREEN at `6d8df481` (`p2-4-fix2-green.log`, exit 0): all 16 Task 4
cases passed. Dedicated export filter: 5 passed. Third-result: 2 passed,
1 ignored. Recording: 158 passed, 1 ignored. Assistant guards: 58 passed;
Tickets: 123; account/billing/recovery: 88. Default project: 714 passed,
27 ignored. Strict project Clippy, UI wasm, attribution (15), and inventory
(1,325 rows, 1,322 files checked, no stale or changed verbatim entries)
passed. All final logs have the clean tested SHA and process exit.

Whole host ran once: 826 passed, 3 failed, 1 ignored. The same three prior
failures remain:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** and **#193** both passed. The symlink regressions ran on
Linux; native Windows was not exercised.
