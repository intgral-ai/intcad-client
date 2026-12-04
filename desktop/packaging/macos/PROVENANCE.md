# INT-1501 macOS DMG source intake

Private source only; this is not a package. Client base:
`6cafa812d22876e485fc65fb9c33f51e7e80b887`. All ten inputs are the approved
`dmg-arm64` rows of `native-packaging-intake.tsv` (SHA-256
`9688cf36556625dc7ba9ba5171949212b78e8e6d91af69c20739e29f25ae01e3`).
Their frozen source is `70e6855475aa55906128f8b7fd022259fbf062a4`;
remove `desktop/` from each destination to locate its path in that commit.
Nine inputs retain exact bytes and modes. `package.sh` retains the path and
executable mode but is replaced in full by a local, silent `exit 2` hold,
with no input reads, writes, tool calls or bypass. The active historical
script remains in the frozen donor only. There is no helper copy or producer
wiring in this intake.

| Destination | Git mode | Frozen blob | Frozen SHA-256 | Working SHA-256 |
|---|---|---|---|---|
| `desktop/packaging/macos/package.sh` | `100755` | `f7189b5bea0ccd2c681662208bcf551330fb9ba7` | `9e6782969b3e3f3d4087eecfafce585d83756730e38e8415900b9b99b101753c` | `d7af4b320430bc282d1559b36006487807cbac0db6a5eee0188e6fb33b6a1c96` |
| `desktop/packaging/macos/dmg-requirements.txt` | `100644` | `81298a23b1a2d0e1fc00765f99549440784ba6be` | `420d5e7bea6c395b60ffca5cf15a0d437e1f4dbe95f9fac01f955e3c02a42162` | `420d5e7bea6c395b60ffca5cf15a0d437e1f4dbe95f9fac01f955e3c02a42162` |
| `desktop/packaging/macos/verify-assistant-bundle.py` | `100755` | `04f3d7dc0f48ad15318ccadc29a52568d0fabf87` | `74dc0c6c60514ee78e0502130b0ea0ba87a632053e922dd5822dd57773a04da4` | `74dc0c6c60514ee78e0502130b0ea0ba87a632053e922dd5822dd57773a04da4` |
| `desktop/assets/platforms/macos/Info.plist.in` | `100644` | `f59732396c442d6a9979156f7cedbefb832707bd` | `a8fbd03690bba8169fe430c39370f4f964ed831e6a64e4b6ed2da2841435f0ee` | `a8fbd03690bba8169fe430c39370f4f964ed831e6a64e4b6ed2da2841435f0ee` |
| `desktop/assets/platforms/macos/README.txt` | `100644` | `3ac60e5db80bf63859755acbfff3a8d2bcac4eb4` | `d3503edea6eaf65be866a472dff40c2982f83e92cfc1f4953ea223f4659b7c42` | `d3503edea6eaf65be866a472dff40c2982f83e92cfc1f4953ea223f4659b7c42` |
| `desktop/assets/platforms/macos/dmg/settings.py` | `100644` | `2132dd1b85c18245f244bae8a68f4324d433e848` | `2a6bdadf4689c143d0ca23168c2432a07ff5f7fa853ccb96ac77164fee40b1f2` | `2a6bdadf4689c143d0ca23168c2432a07ff5f7fa853ccb96ac77164fee40b1f2` |
| `desktop/assets/platforms/macos/dmg/layout.json` | `100644` | `918f65a8c6ef308e7f4cee4e746dba488b0e78e9` | `858cc4c5b0507a172c15cc417be4d12d6d06712b97f21bad3441564bd97c0acd` | `858cc4c5b0507a172c15cc417be4d12d6d06712b97f21bad3441564bd97c0acd` |
| `desktop/assets/platforms/macos/dmg/background.tiff` | `100644` | `c42197d04501c3345ecf951809390105059ad92b` | `d3ccf92566e5c3a20dcf1a488765a9c831610f3e399f36b68faf2ae75cf3a312` | `d3ccf92566e5c3a20dcf1a488765a9c831610f3e399f36b68faf2ae75cf3a312` |
| `desktop/assets/icons/app/macos/exports/icon.icns` | `100644` | `3254d9a0c7e86ad01f5ca5c1cd2a29c932c3a60c` | `1495eafb378fff226251c727cc0850536880e29d8d5b40dff10077fe2795e595` | `1495eafb378fff226251c727cc0850536880e29d8d5b40dff10077fe2795e595` |
| `desktop/packages/assistant-web/inventory.json` | `100644` | `c32fb2e5131f4f9c8ec3fb0dc0684beb7ba817b8` | `01523a49af13f13bc4aba83d5c8399425c4c38fc7d372c69a690c1e03f0e5a0c` | `01523a49af13f13bc4aba83d5c8399425c4c38fc7d372c69a690c1e03f0e5a0c` |

## Scoped attribution

- The historical `package.sh`, `Info.plist.in` and `README.txt` adapt
  [PhotoCraft](https://github.com/storytold/photocraft) packaging for SolidCraft.
  Credit: PhotoCraft and SolidCraft contributors, Apache-2.0. The replacement
  entry point is a local hold, not a copy of the active producer.
- `background.tiff` is SolidCraft contributor artwork, MIT OR Apache-2.0.
  The frozen attribution credits its blueprint design, IBM Plex Sans/Mono,
  and both 1x and 2x representations. The background generator is not imported.
  `layout.json` and `settings.py` are original SolidCraft contributor inputs,
  MIT OR Apache-2.0. The settings are for dmgbuild and copy no dmgbuild code.
- `icon.icns` is the Intgral brand asset: Intgral's V22 compact-integrated I
  mark on a light card, used with permission per the frozen attribution.
  No icon authoring sources or `Assets.car` are imported.
- The frozen requirements file records MIT-licensed dmgbuild, ds_store and
  mac_alias; it does not include their code or wheels. The Assistant bundle
  verifier is a SolidCraft packaging check. The Assistant inventory is
  metadata for the already-present embedded page, preserving its Mastra pin
  and dependency licence records. The existing Assistant and WebView
  notices and the Agent approval policy are unchanged.

## Target and boundary

The intended deliverable is arm64-only (`aarch64-apple-darwin`); the frozen
producer's universal, x86_64 and CLI ZIP paths are not authorized. The
historical identity is `Intcad.app`, bundle ID `ai.intgral.intcad`, with the
Intcad icon, TIFF background and `Applications` link to `/Applications`.
The plist, layout, image headers and hash-pinned dependency file are static
inputs, not evidence of an app or image assembled or read back.

Public release rights, legal texts, runtime payloads, native
verification, signing, and CI remain separate from this intake. Later
producer work must preserve the pre-output isolation rule without copying
the Linux staging helper or adding a second staging root.
