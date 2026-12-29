#!/bin/sh
# Takes the place of the phone's usb-gadget.sh in the copy of the rootfs that
# vm-test.sh boots. QEMU has no USB device controller, so this gives the virtual
# network card the name and address that udhcpd and dropbear expect of usb0.
set -eu

# The VMs that test the firewall have a second card. This is QEMU's address for the first.
# After a supervisor restart it has its new name already.
for card in /sys/class/net/eth*; do
    if [ "$(cat "$card/address" 2>/dev/null)" = 52:54:00:12:34:56 ]; then
        ip link set "$(basename "$card")" name usb0
    fi
done

ip address add 172.16.42.1/24 dev usb0 2>/dev/null || true
ip link set usb0 up
