# Only what opens and creates the data partition (decision 44): LUKS2 with argon2id.
# meta-oe would add tools for other formats, and a plugin that gets keys over SSH.
PACKAGECONFIG:class-target = "blkid cryptsetup internal-argon2 kernel_crypto keyring luks-adjust-xts-keysize openssl udev"

# The kernel has these built in.
RRECOMMENDS:${PN}:class-target = ""
