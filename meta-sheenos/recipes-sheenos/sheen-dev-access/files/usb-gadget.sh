#!/bin/sh
# Configures a USB NCM network gadget through configfs, then brings up usb0
# as 172.16.42.1/24 (the address postmarketOS uses, so existing PC habits work).
set -eu

GADGET=/sys/kernel/config/usb_gadget/sheen
UDC_DIR=/sys/class/udc

mountpoint -q /sys/kernel/config || mount -t configfs -o nosuid,nodev,noexec configfs /sys/kernel/config

mkdir -p "$GADGET"

# A bound gadget is complete. An unbound one may be half configured, because a
# new supervisor kills this script if the old one crashed while it ran, so
# every step below can be repeated.
if [ -z "$(cat "$GADGET/UDC")" ]; then
    # 0x18d1 is Google's vendor ID, already trusted by udev rules on most PCs.
    echo 0x18d1 > "$GADGET/idVendor"
    echo 0xd001 > "$GADGET/idProduct"
    mkdir -p "$GADGET/strings/0x409"
    echo "SheenOS" > "$GADGET/strings/0x409/manufacturer"
    echo "SheenOS dev (sargo)" > "$GADGET/strings/0x409/product"
    mkdir -p "$GADGET/functions/ncm.usb0"
    mkdir -p "$GADGET/configs/c.1"
    [ -L "$GADGET/configs/c.1/ncm.usb0" ] || ln -s "$GADGET/functions/ncm.usb0" "$GADGET/configs/c.1/"
fi

# The phone has one USB device controller; take the first entry.
UDC=""

for entry in "$UDC_DIR"/*; do
    UDC=$(basename "$entry")
    break
done

if [ -z "$UDC" ] || [ "$UDC" = "*" ]; then
    echo "no USB device controller found in $UDC_DIR" >&2
    exit 1
fi

# After a supervisor restart the gadget is still bound, and binding it again
# fails with EBUSY, which would keep udhcpd and dropbear from starting.
if [ "$(cat "$GADGET/UDC")" != "$UDC" ]; then
    echo "$UDC" > "$GADGET/UDC"
fi

# usb0 is the first gadget network interface; udhcpd-usb0.conf uses the same name.
# Re-running after a supervisor restart finds the address already set.
ip address add 172.16.42.1/24 dev usb0 2>/dev/null || true
ip link set usb0 up
