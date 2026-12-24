# Assistant and Tickets desktop page

This package supplies the page embedded in the existing Assistant and Tickets
panels. The Rust host provides state and handles a fixed set of page actions.
Desktop builds use the checked-in `dist/` and do not need Node.js.

The host serves `IBMPlexSans-Variable.ttf` alongside the bundle from the desktop's
existing `assets/fonts/ibm-plex-sans` directory. It is deliberately a runtime URL,
not an additional asset from the external playground. The browser fixture serves
the same file. Keep the root size in CSS pixels: the native host already applies
the window's display scale and the user's UI zoom.

The first-party page source and build tooling were restored from
[IntCAD `70e6855`](https://github.com/intgral-ai/intcad/tree/70e6855475aa55906128f8b7fd022259fbf062a4/packages/assistant-web),
the source of the previously frozen Client bundle. `mastra.json` identifies
the external Mastra checkout. No Mastra source is copied into this package.

## Rebuild or verify

Use the repository and commit in `mastra.json`. In a clean checkout of that
commit, install the playground UI and its dependencies using its pinned
package manager and lockfile:

```sh
corepack pnpm --filter './packages/playground-ui...' install --frozen-lockfile
```

From the Client repository root, verify the bundle with:

```sh
node desktop/packages/assistant-web/tools/build.mjs --check --mastra /path/to/mastra
```

After editing the source, run the same command with `--write` instead of
`--check`. Review and commit the resulting `dist/`, `inventory.json`, and
`THIRD-PARTY-NOTICES.txt` together. Do not edit the generated bundle by hand.
The tool rejects an incorrect Mastra revision and modules under its `ee/`
directories. The inventory and notices describe build inputs; they do not
authorize distribution.
