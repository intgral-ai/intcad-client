#!/bin/sh
# R4 Linux packaging container entry (tar and DEB only; no dbus or flatpak).
set -eu
cd /home/hyjing/.cache/opencode-r6/scripts-linux
export R4_ROOT=/home/hyjing/.cache/opencode-r6
exec python3 -B "${R4_SCRIPT:-package_linux.py}"
