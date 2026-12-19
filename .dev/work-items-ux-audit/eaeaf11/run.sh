#!/bin/sh
# Launch the IntCAD Work Items UX audit candidate (eaeaf11). Arguments pass through, e.g. --sample.
# The Tickets panel is an embedded WebKitGTK view that needs an X11 child window, so XWayland is
# forced unless SOLIDCRAFT_WAYLAND is already set. See README.md for WEBKIT_DISABLE_DMABUF_RENDERER.
here=$(cd "$(dirname "$0")" && pwd)
export SOLIDCRAFT_WAYLAND="${SOLIDCRAFT_WAYLAND:-0}"
exec "$here/bin/solidcraft" "$@"
