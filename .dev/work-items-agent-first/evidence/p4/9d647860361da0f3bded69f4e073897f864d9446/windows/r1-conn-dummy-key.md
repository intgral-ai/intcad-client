# Windows R1 — OpenRouter dummy key

Intcad 0.1.4 MSI, Windows 11, `p4-win-eng`. In the expanded Assistant’s Connections page, used **API keys → OpenRouter → Add key**, entered `intcad-e2e-dummy-key-not-real-0000`, clicked **Save**, and waited 10 seconds.

- **Added:** The dialog closed. Assistant showed “Using OpenRouter” and “Ready,” with no error visible. Reopening Connections showed “Key saved,” “In use,” “Update key,” and “Remove” on the OpenRouter row.
- **Removed:** Clicked “Remove.” The OpenRouter row returned to “Add key,” and Assistant showed “Not connected” and “Sign-in needed.” Left Intcad running and signed out.
- **`app.ron` after removal:** The `mastra` match was on line 4 in `solidcraft.prefs`: `mastra_custom: []`, `mastra_runtime_command: ""`, and `mastra_workflow_id: ""`. Line 5 was the closing `}`.

The built-in OpenRouter path reported a successful save, unlike the earlier custom-address attempt. This check did not independently inspect the Windows key store or test whether the fake key could authenticate.

## Screenshots

- [10 seconds after Save](</home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/r1-dummy-after-save.png>)
- [OpenRouter row with key saved](</home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/r1-dummy-openrouter-added.png>)
- [After removal](</home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/r1-dummy-after-remove.png>)
