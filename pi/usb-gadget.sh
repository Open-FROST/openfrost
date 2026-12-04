#!/bin/sh
# Makes the Pi a USB serial device for the Frostsnap app: one CDC-ACM port, which is
# /dev/ttyGS0 on the Pi, named "FROST Signer" by "OpenFROST". The app finds signers by that
# name. Run at boot by openfrost-usb-gadget.service.
set -eu

GADGET=/sys/kernel/config/usb_gadget/openfrost
# The firmware's device tree, which holds the USB port's mode and the board's serial number.
DEVICE_TREE=/proc/device-tree
# The vendor id is pid.codes', shared by open-source hardware, and the product id is its
# test id. 0x0001 is for private testing only and isn't unique to us. Register our own
# before any release.
VENDOR_ID=0x1209
PRODUCT_ID=0x0001
MANUFACTURER="OpenFROST"
PRODUCT="FROST Signer" # the app compares this string exactly
# The most current a USB 2 device may ask for, in mA. The Pi Zero 2 W with the bonnet draws
# less than 500 mA.
MAX_POWER=500
# How long to wait at boot for the USB controller's driver.
UDC_WAIT_SECONDS=10

fail() {
  echo "openfrost-usb-gadget: $*" >&2
  exit 1
}

# The USB port must only ever be a device port, so an "OTG" cable or adapter can't make the
# Pi a USB host. config.txt sets that (dtoverlay=dwc2,dr_mode=peripheral), and the script
# refuses to start without that setting.
check_peripheral_only() {
  [ -d "$DEVICE_TREE" ] || fail "no device tree at $DEVICE_TREE: this script runs on a Raspberry Pi"
  # A scan that missed a node could have missed a dr_mode that lets the port become a host.
  modes=$(find "$DEVICE_TREE/" -name dr_mode 2>/dev/null) ||
    fail "couldn't read the whole device tree at $DEVICE_TREE"
  [ -n "$modes" ] || fail "the USB controller has no dr_mode: add dtoverlay=dwc2,dr_mode=peripheral to config.txt"
  for mode in $modes; do
    [ "$(tr -d '\0' < "$mode")" = peripheral ] ||
      fail "USB isn't peripheral-only ($mode): use dtoverlay=dwc2,dr_mode=peripheral in config.txt"
  done
}

# The board's serial number, which binds the signer's state to the board.
board_serial() {
  serial=$(tr -d '\0' 2>/dev/null < "$DEVICE_TREE/serial-number" || true)
  [ -n "$serial" ] || serial=$(sed -n 's/^Serial[[:space:]]*: *//p' /proc/cpuinfo)
  [ -n "$serial" ] || fail "no board serial number"
  echo "$serial" | tr 'A-F' 'a-f'
}

# The USB device controller, once its driver has loaded.
udc() {
  waited=0
  while :; do
    for controller in /sys/class/udc/*; do
      if [ -e "$controller" ]; then
        basename "$controller"
        return
      fi
    done
    [ "$waited" -lt "$UDC_WAIT_SECONDS" ] || fail "no USB device controller: is dtoverlay=dwc2 in config.txt?"
    sleep 1
    waited=$((waited + 1))
  done
}

check_peripheral_only
modprobe libcomposite
mountpoint -q /sys/kernel/config || mount -t configfs none /sys/kernel/config
if [ -d "$GADGET" ]; then
  exit 0 # made already
fi
# Found first: a failure here stops the script before it makes half a gadget.
SERIAL=$(board_serial)
CONTROLLER=$(udc)

mkdir "$GADGET"
cd "$GADGET"
echo "$VENDOR_ID" > idVendor
echo "$PRODUCT_ID" > idProduct
echo 0x0100 > bcdDevice # release 1.0
echo 0x0200 > bcdUSB    # USB 2.0
# Miscellaneous class with an interface association: the serial port's two interfaces go
# together, as hosts expect of a CDC-ACM function.
echo 0xEF > bDeviceClass
echo 0x02 > bDeviceSubClass
echo 0x01 > bDeviceProtocol

mkdir strings/0x409
printf '%s' "$MANUFACTURER" > strings/0x409/manufacturer
printf '%s' "$PRODUCT" > strings/0x409/product
printf '%s' "$SERIAL" > strings/0x409/serialnumber

mkdir configs/c.1
mkdir configs/c.1/strings/0x409
printf '%s' "Serial port" > configs/c.1/strings/0x409/configuration
echo "$MAX_POWER" > configs/c.1/MaxPower

mkdir functions/acm.usb0
ln -s functions/acm.usb0 configs/c.1/
echo "$CONTROLLER" > UDC
