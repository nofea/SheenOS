#!/bin/sh
# Makes the folder for the bus's socket, which only the bus's own account may write to.
# Runs again after a supervisor crash: a folder that is there already stays, and the bus
# replaces a socket that was left in it.
set -eu

[ -d /run/dbus ] || mkdir -m 0755 /run/dbus
chown messagebus:messagebus /run/dbus
