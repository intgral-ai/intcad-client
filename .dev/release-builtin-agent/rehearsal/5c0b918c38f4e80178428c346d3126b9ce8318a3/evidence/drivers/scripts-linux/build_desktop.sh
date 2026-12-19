#!/bin/sh
# Container entry for the R4 desktop build. Bootstrap only what a GitHub
# ubuntu-22.04 runner already has (python3, sudo, rustup); the recipe itself
# (desktop_build_run.py) installs every native build dependency.
set -eu
export DEBIAN_FRONTEND=noninteractive
start=$(date +%s)
apt-get update -qq
apt-get install -y -qq --no-install-recommends python3 sudo ca-certificates curl >/dev/null
curl -sSf -o /tmp/rustup-init https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init
chmod 755 /tmp/rustup-init
CARGO_HOME=/opt/rustup-bootstrap RUSTUP_HOME=/opt/rustup-bootstrap/home /tmp/rustup-init -y -q \
  --no-modify-path --profile minimal --default-toolchain none >/dev/null
ln -s /opt/rustup-bootstrap/bin/rustup /usr/local/bin/rustup
echo "R4 bootstrap: $(( $(date +%s) - start )) s; $(python3 --version); $(rustup --version 2>/dev/null)"
exec python3 -B /r7/scripts/build_desktop.py
