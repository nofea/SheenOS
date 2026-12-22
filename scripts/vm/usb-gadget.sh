#!/bin/sh
# Takes the place of the phone's usb-gadget.sh in the copy of the rootfs that
# vm-test.sh boots. QEMU has no USB device controller, so this gives the virtual
# network card the name and address that udhcpd and dropbear expect of usb0.
set -eu

# Runs again after a supervisor restart, when the card has its new name already.
if [ -e /sys/class/net/eth0 ]; then
    ip link set eth0 name usb0
fi

ip address add 172.16.42.1/24 dev usb0 2>/dev/null || true
ip link set usb0 up
