# FR-08 needs `poweroff`; oe-core enables it only together with BusyBox init.
FILESEXTRAPATHS:prepend := "${THISDIR}/files:"
SRC_URI += "file://poweroff.cfg"
