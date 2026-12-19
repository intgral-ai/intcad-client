# A04 `brief.md` — controller steps (ruling 18.2), run when the A04 runner reports "project created, waiting for brief.md"

Source file: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/a04-brief.md` (LF, UTF-8; record its SHA-256
in the evidence). Copy it into the project folder the way a person drops a file there; touch nothing else.

```sh
E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e; S=/home/hyjing/Code/intgral/.worktrees/client-154-agent-first
F=/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/a04-brief.md
# Linux
"$E" --source "$S" --task p4-lnx-eng ssh 'cat > "/home/intcad/A04-Brief/brief.md"; sha256sum "/home/intcad/A04-Brief/brief.md"' < "$F"
# Windows (stdin → file, bytes unchanged)
"$E" --source "$S" --platform windows --task p4-win-eng ssh '$b=[Console]::OpenStandardInput(); $o=[IO.File]::Create("C:\Users\intcad\A04-Brief\brief.md"); $b.CopyTo($o); $o.Close(); (Get-FileHash -Algorithm SHA256 "C:\Users\intcad\A04-Brief\brief.md").Hash' < "$F"
```

Then tell the runner to continue. If the app does not record `brief.md` in version history on its next in-app version
and the Assistant cannot read it as a project file, make **one** commit with the app's own author identity
(`git -c core.autocrlf=false -c core.eol=lf --no-optional-locks -C <project> add brief.md && … commit -m "Add the brief"`
using the `user.name`/`user.email` already in the project's config), record it in the evidence as a controller-prepared
input, and do nothing else by hand.
