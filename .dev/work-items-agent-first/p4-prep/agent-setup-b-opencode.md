# Task B — install OpenCode in both guests, wired to the OpenDesign plan, and prove ACP works

First read `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/agent-setup-common.md` fully.

## Steps
1. **Get the current stable OpenCode release** (the public `opencode` CLI, GitHub releases of the
   OpenCode project; find the current repo/release with a web search or the GitHub releases API).
   Download on the host into a new empty folder `/home/hyjing/.local/state/intcad-e2e/extras/opencode/<version>/`:
   the Linux x64 archive and the Windows x64 archive. Record their SHA-256 and the release URL. Do not
   run anything from those archives on the host.
2. **Install**:
   - Linux guest: the `opencode` binary at `~/.opencode/bin/opencode` (mode 755).
   - Windows guest: `opencode.exe` at `C:\Users\intcad\.opencode\bin\opencode.exe`.
   (Transfer by scp/stdin; unpack in the guest or on the host into the extras folder.)
3. **Config** — create the guest config file `~/.config/opencode/opencode.json` (Windows:
   `C:\Users\intcad\.config\opencode\opencode.json`) with exactly this content:
   ```json
   {
     "$schema": "https://opencode.ai/config.json",
     "autoupdate": false,
     "share": "disabled",
     "enabled_providers": ["opendesign"],
     "model": "opendesign/deepseek-v4.1-flash",
     "small_model": "opendesign/deepseek-v4.1-flash",
     "provider": {
       "opendesign": {
         "npm": "@ai-sdk/openai-compatible",
         "name": "OpenDesign GO Plus",
         "options": {
           "baseURL": "https://amr-link.open-design.ai/v1",
           "apiKey": "{file:./opendesign.key}"
         },
         "models": {
           "deepseek-v4.1-flash": {
             "name": "DeepSeek V4.1 Flash",
             "tool_call": true,
             "reasoning": true,
             "limit": { "context": 1000000, "output": 32000 }
           }
         }
       }
     }
   }
   ```
   Put the key file next to it as `opendesign.key` (copied from
   `/home/hyjing/.local/state/intcad-e2e/secrets/opendesign.key` by file transfer, never printed).
   Linux: `chmod 600`. Windows: remove inheritance and grant only the `intcad` user
   (`icacls <file> /inheritance:r /grant:r intcad:F`). If this OpenCode version rejects a config key,
   remove only that key, and say so in your reply.
4. **Verify in each guest** (log the outputs, never the key):
   a. `opencode --version`.
   b. One smoke request: `opencode run "Reply with exactly the word: ready"` (it uses the configured
      model). Linux: run it with `timeout 180`; Windows: wrap it in a job with a 180 s limit. Record the
      reply text. Only one try; on a quota/billing/auth error stop and report.
   c. ACP handshake: start `opencode acp` with its working folder set to a new empty temp folder, write
      one line `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}}}`
      to its stdin, read stdout for up to 30 s, and record the `result` (protocolVersion, agentInfo,
      authMethods). Then end the process.
   Run these as the guest user from `ssh`; nothing on screen is touched.
5. Log to `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4-opencode-guests.log`
   (first line the candidate SHA, last line `EXIT=<n>`).

Return: OpenCode version + archive hashes + release URL, per platform the smoke reply and the ACP
`initialize` result summary, any config key you had to drop, the log path, and `Simpler alternatives:`.
