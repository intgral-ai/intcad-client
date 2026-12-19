#!/bin/bash
# Runs once inside the golden image during provisioning (cloud-init runcmd).
set -euxo pipefail
export DEBIAN_FRONTEND=noninteractive

# 1. A graphical session that starts at boot and logs intcad in without a prompt.
systemctl set-default graphical.target
systemctl enable --now qemu-guest-agent
systemctl enable ssh
install -d /etc/lightdm/lightdm.conf.d
cat >/etc/lightdm/lightdm.conf.d/60-intcad-e2e.conf <<'EOF'
[Seat:*]
autologin-user=intcad
autologin-user-timeout=0
user-session=xfce
greeter-hide-users=true
EOF

# No screen locking or blanking while an E2E run is inspecting the desktop.
rm -f /etc/xdg/autostart/light-locker.desktop || true
mkdir -p /home/intcad/.config/autostart /home/intcad/.config/xfce4
chown -R intcad:intcad /home/intcad/.config

cat >/home/intcad/.config/autostart/intcad-e2e-display.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=IntCAD E2E display setup
Exec=/usr/local/bin/intcad-e2e-display
Terminal=false
X-GNOME-Autostart-enabled=true
EOF

cat >/usr/local/bin/intcad-e2e-display <<'EOF'
#!/bin/sh
# Runs inside the XFCE session. Keep the display awake and pick the largest
# supported mode so whole-desktop screenshots are useful.
xset s off -dpms || true
xset s noblank || true
xfconf-query -c xfce4-power-manager -p /xfce4-power-manager/dpms-enabled -n -t bool -s false >/dev/null 2>&1 || true
xfconf-query -c xfce4-power-manager -p /xfce4-power-manager/blank-on-ac -n -t int -s 0 >/dev/null 2>&1 || true
xfconf-query -c xfce4-power-manager -p /xfce4-power-manager/dpms-on-ac-sleep -n -t int -s 0 >/dev/null 2>&1 || true
out="$(xrandr 2>/dev/null | awk '/ connected/ {print $1; exit}')"
if [ -n "$out" ]; then
  for mode in 1600x1000 1440x900 1280x1024 1280x800 1024x768; do
    if xrandr 2>/dev/null | grep -q " $mode "; then
      xrandr --output "$out" --mode "$mode" >/dev/null 2>&1 || true
      break
    fi
  done
fi
EOF
chmod 0755 /usr/local/bin/intcad-e2e-display

# 2. Cua Driver: installed for intcad, started inside the graphical session.
su - intcad -c 'curl -fsSL https://cua.ai/driver/install.sh | bash -s -- --no-connect --no-test --no-modify-path' \
  >/var/log/intcad-e2e-cua-install.log 2>&1

cat >/usr/local/bin/intcad-e2e-cua-serve <<'EOF'
#!/bin/sh
# Keep the driver in the logged-in graphical session, with its log beside it.
export PATH="$HOME/.local/bin:$PATH"
exec "$HOME/.local/bin/cua-driver" serve >>"$HOME/cua-driver-serve.log" 2>&1
EOF
chmod 0755 /usr/local/bin/intcad-e2e-cua-serve

cat >/home/intcad/.config/autostart/cua-driver.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Cua Driver
Exec=/usr/local/bin/intcad-e2e-cua-serve
Terminal=false
X-GNOME-Autostart-enabled=true
EOF
chown intcad:intcad /home/intcad/.config/autostart/cua-driver.desktop

# 3. A terminal the agent can type a probe into, and a stable window title.
cat >/home/intcad/.config/autostart/intcad-e2e-xterm.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=IntCAD E2E terminal
Exec=xterm -title intcad-e2e-probe -geometry 100x28+40+40
Terminal=false
X-GNOME-Autostart-enabled=true
EOF
chown intcad:intcad /home/intcad/.config/autostart/intcad-e2e-xterm.desktop

# 4. Do not let the guest spend boot time on update checks.
systemctl disable --now unattended-upgrades.service 2>/dev/null || true
systemctl disable --now apt-daily.timer apt-daily-upgrade.timer 2>/dev/null || true

# 5. Marker the host waits for. Everything above has completed by now.
install -d /var/lib/intcad-e2e
date -u +%FT%TZ >/var/lib/intcad-e2e/golden-ready
echo "intcad-e2e: golden provisioning complete" >/var/lib/intcad-e2e/golden.log
