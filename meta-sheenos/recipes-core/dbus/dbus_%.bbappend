# One system bus and nothing else (decision 38): no bus for a session, and not the setuid
# helper with which the bus would start programs by itself. Its rules are in sheen-network.
PACKAGECONFIG:class-target = "message-bus"

# Only for developers and the VM test, and named by the developer image.
RDEPENDS:${PN}:remove:class-target = "${PN}-tools"
