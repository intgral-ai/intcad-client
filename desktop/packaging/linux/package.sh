#!/usr/bin/env bash
# Adapted from PhotoCraft's packaging (storytold/photocraft, Apache-2.0; see ATTRIBUTION.md).
# Private desktop adaptation: read-only input preflight. No build, hooks, download or packaging
# is enabled in this source intake. See desktop/SOURCES.md for the frozen package contract.
set -euo pipefail

# Anchor the helper to the physical entry, not to an invocation alias.
ENTRY="$(realpath -ms -- "${BASH_SOURCE[0]}")"
if [[ "$ENTRY" != */desktop/packaging/linux/package.sh ||
      "$(realpath -m -- "${BASH_SOURCE[0]}")" != "$ENTRY" || -L "$ENTRY" ]]; then
  echo "error: invalid Linux preflight entry; run desktop/packaging/linux/package.sh without symlinks" >&2
  exit 1
fi
HELPER="${ENTRY%/linux/package.sh}/env.sh"
if [[ -L "$HELPER" || ! -f "$HELPER" || ! -r "$HELPER" ]]; then
  echo "error: invalid Linux preflight helper: $HELPER" >&2
  exit 1
fi
# shellcheck source=../env.sh
. "$HELPER"

usage() {
  cat <<'HELP'
Usage: packaging/linux/package.sh [--skip-build] [--formats "appimage deb rpm tar"]

Reports prerequisites only. Packaging is on hold; even a complete-looking
input set does not authorize a build or create output. --skip-build is retained
for compatibility; preflight never builds.
HELP
}

FORMATS="appimage deb rpm tar"
while [ $# -gt 0 ]; do
  case "$1" in
    --skip-build) shift ;;
    --formats)
      if [ $# -lt 2 ]; then echo "error: --formats needs a value" >&2; exit 2; fi
      FORMATS="$2"; shift 2 ;;
    -h | --help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
read -r -a formats <<<"$FORMATS"
if [ "${#formats[@]}" = 0 ] || [[ "$FORMATS" == *$'\n'* ]]; then
  echo "error: expected a space-separated list of Linux formats" >&2
  exit 2
fi
for fmt in "${formats[@]}"; do
  case "$fmt" in
    appimage | deb | rpm | tar) ;;
    *) echo "unsupported format: $fmt" >&2; exit 2 ;;
  esac
done
has() { [[ " ${formats[*]} " == *" $1 "* ]]; }

ARCH="${CROSS_ARCH:-$(uname -m)}"
case "$ARCH" in
  x86_64 | riscv64) ;;
  aarch64 | arm64) ARCH=aarch64 ;;
  *) echo "unsupported architecture: $ARCH" >&2; exit 2 ;;
esac
if [ "${CROSS_TARGET:-$ARCH-unknown-linux-gnu}" != "$ARCH-unknown-linux-gnu" ]; then
  echo "error: CROSS_TARGET does not match the Linux GNU architecture $ARCH" >&2
  exit 2
fi

required_file() {
  if ! desktop_input_path "$1" || [[ ! -f "$1" || ! -r "$1" || ! -s "$1" ]]; then
    printf 'missing or invalid input: %s (%s)\n' "$1" "$2" >&2
  fi
}

required_executable() {
  if ! desktop_input_path "$1" || [[ ! -f "$1" || ! -r "$1" || ! -s "$1" || ! -x "$1" ]]; then
    printf 'missing or invalid executable: %s (%s)\n' "$1" "$2" >&2
  fi
}

# The diagnostic checkout can point its target back into this workspace.
# Resolve only that fixed alias for comparison; candidate paths must still
# pass the desktop-only, no-symlink check before any input is inspected.
DIAGNOSTIC_TARGET="$(realpath -m -- "${ROOT%/*}/target")"
overlaps_diagnostic_target() {
  [[ "$1" == "$DIAGNOSTIC_TARGET" ||
     "$1" == "${DIAGNOSTIC_TARGET%/}/"* ||
     "$DIAGNOSTIC_TARGET" == "$1/"* ]]
}

echo "==> Preflight for intcad-$VERSION-linux-$ARCH ($FORMATS; no output to $DIST)"
required_file "$ROOT/Cargo.lock" "desktop workspace lock"
required_file "$ROOT/apps/solidcraft/Cargo.toml" "native desktop"
required_file "$ROOT/apps/solidcraft-cli/Cargo.toml" "native CLI"
BIN="$(desktop_path "$CARGO_TARGET_DIR/${CROSS_TARGET:+$CROSS_TARGET/}release")"
if ! desktop_input_path "$BIN"; then
  echo "invalid desktop binary path: symlink or outside desktop root (no diagnostic target): $BIN" >&2
elif overlaps_diagnostic_target "$BIN"; then
  echo "invalid desktop binary path: overlaps diagnostic target: $BIN" >&2
else
  required_executable "$BIN/intcad" "native desktop"
  required_executable "$BIN/intcad-cli" "native CLI"
fi

for suffix in desktop mime.xml metainfo.xml.in; do
  required_file "$ROOT/assets/platforms/linux/$APP_ID.$suffix" "Linux installer metadata"
done
for size in 16 24 32 48 64 128 256 512; do
  required_file "$ROOT/assets/icons/app/linux/exports/hicolor/${size}x${size}/apps/$APP_ID.png" "canonical application icon"
done
for name in ATTRIBUTION.md LICENSE-MIT LICENSE-APACHE NOTICE NOTICE-BUNDLE.md THIRD-PARTY-LICENSES.txt; do
  required_file "$ROOT/$name" "package attribution or licence"
done
# All package formats, including AppImage, must keep these in usr/share/doc/intcad.
required_file "$ROOT/packages/assistant-web/THIRD-PARTY-NOTICES.txt" "ASSISTANT-THIRD-PARTY-NOTICES.txt"
required_file "$ROOT/packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt" "WEB-VIEW-PLATFORM-NOTICES.txt"

# Historical staging prerequisites, not imported or run. Presence is not approval.
required_file "$ROOT/packaging/mastra/stage-agent.sh" "bundled Agent staging"
for path in agent/main.mjs agent-package/package-lock.json agent-package/adapted-from.json \
  scripts/agent-package.mjs scripts/agent-smoke.mjs; do
  required_file "$ROOT/packages/mastra-runtime/$path" "bundled Agent assembly or validation"
done
if [ "$ARCH" = x86_64 ]; then
  AGENT="$(desktop_path "${SOLIDCRAFT_MASTRA_AGENT_DIR:-$CARGO_TARGET_DIR/mastra-agent/x86_64-unknown-linux-gnu}")"
  if ! desktop_input_path "$AGENT"; then
    echo "invalid bundled Agent path: symlink or outside desktop root: $AGENT" >&2
  elif overlaps_diagnostic_target "$AGENT"; then
    echo "invalid bundled Agent path: overlaps diagnostic target: $AGENT" >&2
  else
    required_executable "$AGENT/node" "bundled Agent Node runtime"
    for path in agent.json agent/main.mjs licenses/THIRD-PARTY-LICENSES.txt licenses/NODE-LICENSE.txt; do
      required_file "$AGENT/$path" "bundled Agent payload or licence"
    done
  fi
else
  echo "no bundled Agent target approved for $ARCH; no agent-less release" >&2
fi

if has deb || has rpm; then
  required_file "$ROOT/packaging/linux/nfpm.yaml" "deb/rpm package layout"
  required_file "$ROOT/packaging/linux/postinst.sh" "deb/rpm install/remove hook"
  echo "unapproved tool pin: nfpm 2.47.0 (historical version, no approved executable digest)" >&2
fi
if has appimage; then
  required_file "$ROOT/packaging/linux/AppRun" "AppImage entry point"
  echo "unapproved tool pins: appimagetool, AppImage runtime and zsyncmake (no floating download)" >&2
fi
if has tar; then
  echo "unapproved tool pins: tar and gzip" >&2
fi

echo "error: Linux packaging is on hold: requires a verified same-revision desktop and CLI build," >&2
echo "       approved bundled Agent and notices, approved tool pins, and producer review." >&2
exit 1
