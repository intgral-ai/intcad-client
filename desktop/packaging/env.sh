# shellcheck shell=bash
# Shared setup for the packaging scripts. Source it: `. "$(dirname "$0")/../env.sh"`.
# Adapted from PhotoCraft's packaging (storytold/photocraft, Apache-2.0; see ATTRIBUTION.md).
#
# Private desktop adaptation: resolve paths beside desktop/Cargo.toml, never
# initialize an output directory while sourcing this helper.
#
# Exports:
#   ROOT                    desktop workspace root (not the diagnostic checkout root)
#   VERSION                 [workspace.package] version from Cargo.toml (override: SOLIDCRAFT_VERSION)
#
# Every SOLIDCRAFT_* override also accepts the pre-rename SOLVECRAFT_* name when the new one is
# unset (compatibility shim, see docs/compatibility.md).
#   DIST                    output directory for release artifacts (default: $ROOT/dist/release)
#   SOLIDCRAFT_BUILD_DATE   UTC build date, YYYY-MM-DD
#   CARGO_TARGET_DIR        cargo's target dir (default: $ROOT/target)

# No cd or CDPATH lookup: resolve the helper and derive its desktop root.
ENV_SOURCE="$(realpath -ms -- "${BASH_SOURCE[0]}")"
if [[ "$ENV_SOURCE" != */desktop/packaging/env.sh ||
      "$(realpath -m -- "${BASH_SOURCE[0]}")" != "$ENV_SOURCE" || -L "$ENV_SOURCE" ]]; then
  echo "error: invalid desktop packaging helper path" >&2
  exit 1
fi
ROOT="${ENV_SOURCE%/packaging/env.sh}"
export ROOT

# Check each path component before inspecting the next; do not follow symlink
# parents even if their apparent path stays under the desktop root.
desktop_input_path() {
  local prefix="$ROOT" rest part
  [[ "$1" == "$ROOT/"* ]] || return 1
  rest="${1#"$ROOT/"}"
  while [[ -n "$rest" ]]; do
    part="${rest%%/*}"
    [[ -n "$part" && "$part" != . && "$part" != .. ]] || return 1
    prefix="$prefix/$part"
    [[ ! -L "$prefix" ]] || return 1
    [[ "$rest" == */* ]] || return 0
    rest="${rest#*/}"
  done
  return 1
}

# The version lives in `[workspace.package]` in the desktop Cargo.toml.
MANIFEST="$ROOT/Cargo.toml"
if ! desktop_input_path "$MANIFEST" || [[ ! -f "$MANIFEST" || ! -r "$MANIFEST" || ! -s "$MANIFEST" ]]; then
  echo "error: invalid desktop workspace manifest: $MANIFEST" >&2
  exit 1
fi
workspace_version() {
  awk '
    /^\[/ { in_pkg = ($0 == "[workspace.package]") ; next }
    in_pkg && $1 == "version" { gsub(/[" ]/, "", $3); print $3; exit }
  ' "$MANIFEST"
}

VERSION="${SOLIDCRAFT_VERSION:-${SOLVECRAFT_VERSION:-$(workspace_version)}}"
if [ -z "$VERSION" ]; then
  echo "error: could not read [workspace.package] version from $MANIFEST" >&2
  exit 1
fi
export VERSION

desktop_path() {
  # Normalize without following links; input checks reject them explicitly.
  case "$1" in
    /*) realpath -ms -- "$1" ;;
    *) realpath -ms -- "$ROOT/$1" ;;
  esac
}

DIST="$(desktop_path "${DIST:-dist/release}")"
export DIST

export SOLIDCRAFT_BUILD_DATE="${SOLIDCRAFT_BUILD_DATE:-${SOLVECRAFT_BUILD_DATE:-$(date -u +%Y-%m-%d)}}"
CARGO_TARGET_DIR="$(desktop_path "${CARGO_TARGET_DIR:-target}")"
export CARGO_TARGET_DIR
# The reverse-DNS id: Flatpak app id, desktop, metainfo and MIME file names, icon name and the
# window's Wayland app_id / X11 class. Earlier releases used ai.storyteller.solidcraft (0.8 until
# the move to Tangency Labs) and ai.storyteller.solvecraft (before 0.8); the Flatpak repository
# rebases both to this one (packaging/flatpak-site.sh, docs/compatibility.md).
APP_ID=ai.intgral.intcad
export APP_ID
