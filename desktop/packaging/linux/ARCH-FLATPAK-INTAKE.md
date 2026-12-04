# INT-1501: Held Arch and Flatpak source intake

The `ARCH-FLATPAK.md` prelaunch approval covers only the five rows of
`arch-flatpak-intake.tsv` (SHA-256
`f5c65c33294d78c397d800d87382bb688f86f4bcbf13e0ae033adfcdd5c41355`).
Donor: Intcad `70e6855475aa55906128f8b7fd022259fbf062a4`.
Intake baseline: `de4f00bde2822508f973250de0ae39d163e3e154`.

Paths are relative to the donor root and to `desktop/` here. All modes
match the donor. [`SOURCES.tsv`](../../SOURCES.tsv) records both SHA-256
digests for each path.

| Path | Git mode | Frozen blob | Disposition |
| --- | --- | --- | --- |
| `packaging/linux/arch-depends.sh` | `100755` | `02ed6a6888d4aa354929a8fc0e8b83c611908e4a` | Held helper |
| `packaging/linux/arch-agent.sh` | `100755` | `09de28c6d6081edcc52c0c617b6b18867044ca81` | Held helper |
| `packaging/linux/flatpak-bundle.sh` | `100755` | `9c37f66f1d08eb7b5b9d755711c170a28bebbc86` | Held helper |
| `packaging/linux/flatpak/ai.intgral.intcad.bundle.yml` | `100644` | `96fd2328b142e8949eefb25ee4af53ccb72336e9` | Byte-exact manifest data |
| `packaging/linux/flatpak-smoke.py` | `100644` | `a54919deed7d8f1f68d82312bdace9bc06abafed` | Held smoke entry point |

The three shell helpers exit with status 78 before reading arguments or
running a helper. The Python smoke entry point raises `SystemExit(78)`
before any import or other logic, even when loaded as a module. There is
no bypass flag. Under the archive marker, stripping `# ` from nonempty
lines and `#` from blank lines recovers the whole donor, including the
original shebang and final newline.

The manifest keeps `ai.intgral.intcad`, GNOME Platform and SDK `51`, and
the frozen sandbox permissions. It does not grant application network
access. Historical comments and build directives are retained as data,
not instructions to use them. The frozen manifest credits the PhotoCraft
packaging template (Apache-2.0). This records provenance, not new rights
clearance or permission to redistribute; notices are unchanged.

Shared Linux staging and the existing Agent, installer, and release holds
are unchanged. No Arch producer or `PKGBUILD`, Flatpak remote or override,
publication workflow, tool, build, package or Agent payload is added or
enabled. The historical `arch-package` action pin
`fa5ef18780cf5e7d5d3b8de068de56cffc83cac5` is a reference only.

Arch and Flatpak package acceptance remains separate. Arch still needs an
approved producer and checks for dependency, pacman ownership and upgrade
behavior. Flatpak still needs approved runtime and SDK commits, same-revision
payload and ABI checks, and signed-in and installed lifecycle checks in the
unchanged sandbox. Neither frozen source verification nor Linux tarball
evidence qualifies either package. Both still require the approved Agent
and packaged notice readback.
