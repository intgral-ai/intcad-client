# Private render resource notice

These files are frozen first-party SolidCraft render authoring resources. They are
carried only in the private `intcad-client` desktop-separated workspace; they are not
exported to the public Platform and are not a runnable desktop by themselves.

## Scope

- The 216 binary resources listed in `PRIVATE-RESOURCES.tsv` (24 HDR environments and
  192 surface maps: base color, OpenGL normal, roughness and metallic). Each row
  records the authoring path, the frozen key, the SHA-256 and the frozen Git blob id.
- Two SELENE authoring catalogs:

- `assets/render/selene/materials/appearance-pack.json` — MIT OR Apache-2.0; frozen ATTRIBUTION.md row: original clean-room English appearance authoring data; Git blob `8d01c248cb5861e025932a6c99c560cbc85a6292`, SHA-256 `d71a4bb9a809d547c899800a5acbd0cfaeaf7374f5ac9acc64fb954bece13499`.
- `assets/render/selene/scenes/shots.json` — MIT OR Apache-2.0; frozen ATTRIBUTION.md row: original shot, framing and staged-sequence authoring specification; Git blob `e3296419fba354878e0fbf8bb1cfa014046712f2`, SHA-256 `eee532c924abadfb41faa8d3ddc9088e591fcee55f00f16b20db04ebdc64174e`.

The 48 height maps, the other render catalogs, the SELENE native design, native fonts,
and every other referenced payload are **not** included.

## Attribution and licence

All 218 assets are `SolidCraft contributors`, `MIT OR Apache-2.0`. The frozen
`ATTRIBUTION.md` rows describe the 216 maps as original authored data (analytic
relative-radiance HDR exports and authored surface maps) and the two catalogs as
original clean-room appearance/shot authoring data. The upstream copyright and
licence notice is carried verbatim at:

- `notices/LICENSE-APACHE` — SHA-256 `0d542e0c8804e39aa7f37eb00da5a762149dc682d7829451287e11b938e94594`, Git blob `f433b1a53f5b830a205fd2df78e2b34974656c7b`.
- `notices/LICENSE-MIT` — SHA-256 `1a26c1e94401d5d221896c74dd1c58d227edc64516da95aaac6f675567c8af63`, Git blob `bd0e0f2680c2ba9d654d3e57e92fe1a77837f641`.
- `notices/NOTICE` — SHA-256 `5d30e1a5739a5f75f58f97e99735b51527e6eb3f621c25956b5694a081516d22`, Git blob `c06bc0eacd016faedff3c6159f4759bca14fc546`.

The frozen SELENE `licenses/UFL.txt` covers fonts in the separately pinned native
design, which is not imported here; it is therefore not reproduced for these two
JSON catalogs.

Source: frozen desktop commit `70e6855475aa55906128f8b7fd022259fbf062a4` (tree `5c2a915b6ee47e796a4cbea62aa9178c3d11725f`).
Intake: `pack-intake.tsv` SHA-256 `e9ab998d246e8847e5eb5a453e16097c55848594d3cca4e3089736ac67e5b89a`.
