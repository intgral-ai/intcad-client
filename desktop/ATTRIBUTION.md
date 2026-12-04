# Intcad Desktop Attribution

Intcad is an Intgral fork of SolidCraft. Copyright © 2026 SolidCraft contributors.
The original SolidCraft code and resources retain their MIT or Apache License 2.0
terms. See **Help → About → Licences** for the licence texts provided by this build.

## Interface artwork and language

- The interface icon masters, drawing code, Windows application icon, and built-in
  theme mappings are by SolidCraft contributors, under MIT OR Apache-2.0.
  The window caption glyphs adapt geometry from
  [VectorCraft](https://github.com/storytold/vectorcraft) by its contributors,
  under MIT OR Apache-2.0.
- The included language catalogs are original translations of the SolidCraft
  catalog, under MIT OR Apache-2.0. Credits: SolidCraft contributors, Abdullah
  (A-AL-ANAZI), A.Hakim (a-hakim), Alex Pro (del000), cyryllo, David
  Machakhelidze (devius), DuBearte, Igor Bronovskyi (BrunIF), jawler, macrulz54,
  Pablo López (pablopeza), potuzai, rlartot, Tarik Sijercic (tsijercic1), and
  vandang890615.

### Theme palette credits

- Akari and Okibi: [Okibi design system](https://kaievns.github.io/okibi-akiri-design-system-spec/) by Kai Evans.
- Catppuccin Mocha: [Catppuccin](https://github.com/catppuccin/catppuccin) by the Catppuccin organisation (MIT).
- Gruvbox Light and Dark: [Gruvbox](https://github.com/morhetz/gruvbox) by Pavel Pertsev (MIT).
- Nord: [Nord](https://github.com/nordtheme/nord) by Sven Greb and contributors (MIT).
- Nosferatu: [Dracula](https://github.com/dracula/dracula-theme) by Zeno Rocha and contributors (MIT).
- One Dark: [Atom One Dark](https://github.com/atom/atom) by GitHub Atom (MIT).
- Solarized Light: [Solarized](https://github.com/altercation/solarized) by Ethan Schoonover (MIT).
- Tokyo Night: [Tokyo Night](https://github.com/enkia/tokyo-night-vscode-theme) by enkia (MIT).
- CGA uses the 16 IBM Color Graphics Adapter colours.

## Fonts, previews, and rendering

- [IBM Plex Sans and IBM Plex Mono](https://github.com/IBM/plex) by IBM Corp.,
  SIL Open Font License 1.1. Retain each family's accompanying `OFL.txt`.
- The six Home sample thumbnails are original SolidCraft contributor artwork,
  under MIT OR Apache-2.0.
- The 3D Mouse preview is reduced geometry from the
  [classic 3DBenchy](https://www.3dbenchy.com/license/), published by CreativeTools,
  designed by Daniel Norée and published by Paulo Kiefe, under CC0 1.0 Universal.
- The included render assets and SELENE catalogs are original SolidCraft
  contributor work, under MIT OR Apache-2.0.

## Assistant and platform components

The embedded Assistant frontend and the platform WebView have separate notices
shown under **Help → About → Assistant page notices** and
**Help → About → Web view notices**. These notices do not cover distribution
of a standalone Mastra runtime.

The window and accessibility components have a separate notice bundle covering
winit, egui-winit, egui-wgpu, AccessKit for macOS, and their credited upstream
material. This attribution summary is not a substitute for that bundle, the
font licence texts, or platform-specific notices.

## Linux packaging inputs

- `packaging/env.sh` and `packaging/linux/{package.sh,nfpm.yaml,AppRun,postinst.sh}`
  derive from the SolidCraft release packaging adapted from
  [PhotoCraft](https://github.com/storytold/photocraft), Apache-2.0. The first two
  producer files were changed for the private desktop's read-only preflight.
- `assets/platforms/linux/ai.intgral.intcad.{desktop,mime.xml,metainfo.xml.in}`:
  PhotoCraft / SolidCraft contributors, Apache-2.0; PhotoCraft templates adapted
  for SolidCraft.
- The eight `assets/icons/app/linux/exports/hicolor/*/apps/ai.intgral.intcad.png`
  exports (16, 24, 32, 48, 64, 128, 256 and 512 px) are by SolidCraft
  contributors, MIT OR Apache-2.0. They were generated from
  `assets/icons/app/shared/source/app_icon.rs` with the original CLI/ICO
  encoders.

These records cover only the Linux intake paths in `SOURCES.tsv`. The existing
Assistant and WebView notices remain separate and must accompany every Linux
format, including AppImage. This is not a redistribution approval.
