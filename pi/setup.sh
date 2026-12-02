#!/bin/sh
# Turns a fresh Raspberry Pi OS Lite (64-bit) into an OpenFROST signer. Run it on the Pi, from
# the folder that holds this script, the rest of pi/ and the signer-pi binary:
#
#   sudo ./setup.sh
#
# then reboot. Running it again is safe: it installs the files again and changes config.txt
# only once.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
BINARY=${1:-$HERE/signer-pi}
MARK="# OpenFROST signer"

fail() {
  echo "setup: $*" >&2
  exit 1
}

[ "$(id -u)" = 0 ] || fail "run it as root: sudo $0"
[ "$(uname -m)" = aarch64 ] || fail "this needs Raspberry Pi OS Lite (64-bit)"
[ -f "$BINARY" ] || fail "no signer-pi binary at $BINARY"

# Raspberry Pi OS 12 and later keep config.txt in /boot/firmware.
CONFIG=/boot/firmware/config.txt
[ -f "$CONFIG" ] || CONFIG=/boot/config.txt
[ -f "$CONFIG" ] || fail "can't find config.txt"

echo "Installing the signer and the USB gadget..."
install -m 0755 "$BINARY" /usr/local/bin/signer-pi
install -m 0755 "$HERE/usb-gadget.sh" /usr/local/sbin/openfrost-usb-gadget
install -m 0644 "$HERE/openfrost-usb-gadget.service" /etc/systemd/system/
install -m 0644 "$HERE/openfrost-signer.service" /etc/systemd/system/

# The signer runs as a system user of its own, with no login shell.
if ! id openfrost > /dev/null 2>&1; then
  useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin openfrost
fi

if ! grep -qxF "$MARK" "$CONFIG"; then
  echo "Adding the signer's settings to $CONFIG (the old one is kept as $CONFIG.before-openfrost)..."
  cp "$CONFIG" "$CONFIG.before-openfrost"
  { echo; cat "$HERE/config.txt"; } >> "$CONFIG"
fi

# Nothing else may use the signer's serial port, so it gets no login prompt.
systemctl mask serial-getty@ttyGS0.service
# Bluetooth's serial service is useless once Bluetooth is disabled.
if systemctl list-unit-files hciuart.service > /dev/null 2>&1; then
  systemctl disable hciuart.service || true
fi
systemctl daemon-reload
systemctl enable openfrost-usb-gadget.service openfrost-signer.service

echo "Done. Reboot to start the signer: sudo reboot"
