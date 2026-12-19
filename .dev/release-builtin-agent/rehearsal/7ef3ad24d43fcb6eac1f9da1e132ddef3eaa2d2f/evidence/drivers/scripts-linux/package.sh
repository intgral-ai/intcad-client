#!/bin/sh
set -eu
mkdir -p /run/dbus && dbus-daemon --system --fork
cd /home/hyjing/.cache/opencode-r1/scripts
export R1_ROOT=/home/hyjing/.cache/opencode-r1 R1_FLATPAK_RUNTIME_CHECK=1
exec python3 -B "${R1_SCRIPT:-package.py}"
