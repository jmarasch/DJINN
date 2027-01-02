#!/bin/sh
# Puts DJINN into a Debian-family system at ROOT (a mounted image, or / when
# run inside the installer's target): the program in /opt/djinn, a system
# account `djinn` in the audio group, /etc/djinn/config.toml, data in
# /var/lib/djinn, music in /srv/music, the systemd service (enabled), and
# the hostname `djinn` (so it's http://djinn.local:8066 on the network)
# unless DJINN_KEEP_HOSTNAME=1 (the PC installer asks for a name).
#
# It only writes files, so a Pi's file system can be prepared from a PC
# without running anything built for the Pi.
#
# The user guide and language files (guide/ and lang/, from
# packaging/content.sh) go beside the program when CONTENT holds them; by
# default it's the folder the binary is in.
#
#   install-files.sh ROOT DJINN_BINARY [CONTENT]
set -eu

root=${1:?root folder}
binary=${2:?djinn binary}
content=${3:-$(dirname "$binary")}
here=$(cd "$(dirname "$0")" && pwd)

install -d -m 755 "$root/opt/djinn" "$root/etc/djinn" "$root/srv/music" "$root/etc/systemd/system/multi-user.target.wants"
install -m 755 "$binary" "$root/opt/djinn/djinn"
for part in guide lang; do
    if [ -f "$content/$part/VERSION" ]; then
        rm -rf "$root/opt/djinn/$part"
        cp -r "$content/$part" "$root/opt/djinn/$part"
    fi
done
install -m 644 "$here/config.toml" "$root/etc/djinn/config.toml"
install -m 644 "$here/djinn.service" "$root/etc/systemd/system/djinn.service"
ln -sf /etc/systemd/system/djinn.service "$root/etc/systemd/system/multi-user.target.wants/djinn.service"
# Restart computer on a node's page (a sound card or driver that hung):
# DJINN's user may run exactly this one command as root, nothing else.
install -d -m 750 "$root/etc/sudoers.d"
printf 'djinn ALL=(root) NOPASSWD: /usr/bin/systemctl reboot\n' > "$root/etc/sudoers.d/djinn-reboot"
chmod 440 "$root/etc/sudoers.d/djinn-reboot"

# The account, written straight into the files (no useradd inside the image).
uid=990
if ! grep -q '^djinn:' "$root/etc/passwd"; then
    while grep -q ":x:$uid:" "$root/etc/passwd" || grep -q ":x:$uid:" "$root/etc/group"; do uid=$((uid - 1)); done
    echo "djinn:x:$uid:$uid:DJINN:/var/lib/djinn:/usr/sbin/nologin" >> "$root/etc/passwd"
    echo "djinn:x:$uid:" >> "$root/etc/group"
    echo "djinn:!*:20000::::::" >> "$root/etc/shadow"
    [ -f "$root/etc/gshadow" ] && echo "djinn:!::" >> "$root/etc/gshadow"
fi
uid=$(grep '^djinn:' "$root/etc/passwd" | cut -d: -f3)
# In the audio group, for the speakers.
if grep -q '^audio:' "$root/etc/group"; then
    sed -i -E '/^audio:/{/[:,]djinn(,|$)/!{s/:$/:djinn/;t;s/$/,djinn/}}' "$root/etc/group"
fi
# DJINN updates itself, so it owns its program folder; and its data.
install -d -m 750 "$root/var/lib/djinn"
chown -R "$uid:$uid" "$root/opt/djinn" "$root/var/lib/djinn" "$root/srv/music"

if [ "${DJINN_KEEP_HOSTNAME:-}" != 1 ]; then
    echo djinn > "$root/etc/hostname"
    if grep -q '^127.0.1.1' "$root/etc/hosts" 2>/dev/null; then
        sed -i 's/^127\.0\.1\.1.*/127.0.1.1\tdjinn/' "$root/etc/hosts"
    else
        printf '127.0.1.1\tdjinn\n' >> "$root/etc/hosts"
    fi
fi

# The address on a plugged-in screen until DJINN writes its own.
install -d -m 755 "$root/etc/issue.d"
# \n is the box's own name to the login screen.
printf 'DJINN: open http://\\n.local:8066 on a phone or computer on this network\n\n' > "$root/etc/issue.d/djinn.issue"
# DJINN (not root) rewrites the banner at each start, with the address it
# found; this makes the file its own.
install -d -m 755 "$root/etc/tmpfiles.d"
# Debian's automatic security updates, daily. The PC disc installs them; a
# Raspberry Pi image gets them on its first start with a network (the image
# is put together on a PC, where its packages can't be installed).
install -d -m 755 "$root/etc/apt/apt.conf.d"
cat > "$root/etc/apt/apt.conf.d/20auto-upgrades" <<'APT'
APT::Periodic::Update-Package-Lists "1";
APT::Periodic::Unattended-Upgrade "1";
APT
cat > "$root/etc/systemd/system/djinn-auto-updates.service" <<'UNIT'
[Unit]
Description=Install automatic security updates (once)
Wants=network-online.target
After=network-online.target
ConditionPathExists=!/usr/bin/unattended-upgrade

[Service]
Type=oneshot
Environment=DEBIAN_FRONTEND=noninteractive
ExecStart=/bin/sh -c 'apt-get update && apt-get install -y --no-install-recommends unattended-upgrades'

[Install]
WantedBy=multi-user.target
UNIT
ln -sf /etc/systemd/system/djinn-auto-updates.service "$root/etc/systemd/system/multi-user.target.wants/djinn-auto-updates.service"

# Wi-Fi power saving off: a card that naps between packets answers seconds
# late, too late for a node's sound. The rule covers every Wi-Fi card as it
# appears (iw comes with the PC disc and Raspberry Pi OS); NetworkManager,
# on a Pi, sets it again on each connection, so it's told too.
install -d -m 755 "$root/etc/udev/rules.d" "$root/etc/NetworkManager/conf.d"
cat > "$root/etc/udev/rules.d/99-djinn-wifi.rules" <<'RULE'
ACTION=="add", SUBSYSTEM=="net", ENV{DEVTYPE}=="wlan", RUN+="/usr/sbin/iw dev $name set power_save off"
RULE
cat > "$root/etc/NetworkManager/conf.d/djinn-wifi.conf" <<'NM'
[connection]
wifi.powersave = 2
NM

cat > "$root/etc/tmpfiles.d/djinn.conf" <<'TMP'
d /run/issue.d 0755 root root -
f /run/issue.d/djinn.issue 0644 djinn djinn -
TMP
