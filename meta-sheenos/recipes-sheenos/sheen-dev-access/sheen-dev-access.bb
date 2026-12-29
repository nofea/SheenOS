SUMMARY = "Developer access for SheenOS dev images: USB networking and key-only SSH"
DESCRIPTION = "Dev images only. Release images must never include this package."
LICENSE = "CLOSED"

SRC_URI = " \
    file://usb-gadget.sh \
    file://usb.nft \
    file://udhcpd-usb0.conf \
"
S = "${UNPACKDIR}"

RDEPENDS:${PN} = "busybox busybox-udhcpd dropbear sheen-core sheen-verify"

# Public key file for root's authorized_keys, from the builder's environment.
SHEEN_DEV_AUTHORIZED_KEYS ??= ""

# Service files live at the repo root, shared with `make check`; track them
# and the key file so edits trigger a rebuild.
SHEEN_DEV_SERVICES = "${SHEEN_REPO_DIR}/services/dev"
do_install[file-checksums] += "${SHEEN_DEV_SERVICES}/*.toml:True"
do_install[file-checksums] += "${@d.getVar('SHEEN_DEV_AUTHORIZED_KEYS') + ':True' if d.getVar('SHEEN_DEV_AUTHORIZED_KEYS') else ''}"

do_install() {
    if [ -z "${SHEEN_DEV_AUTHORIZED_KEYS}" ] || [ ! -f "${SHEEN_DEV_AUTHORIZED_KEYS}" ]; then
        bbfatal "Set SHEEN_DEV_AUTHORIZED_KEYS to your SSH public key file (e.g. ~/.ssh/id_ed25519.pub)"
    fi

    if grep -q "PRIVATE KEY" "${SHEEN_DEV_AUTHORIZED_KEYS}"; then
        bbfatal "SHEEN_DEV_AUTHORIZED_KEYS points at a private key; use the .pub file"
    fi

    install -D -m 0755 ${S}/usb-gadget.sh ${D}${libexecdir}/sheen/usb-gadget.sh
    install -D -m 0644 ${S}/udhcpd-usb0.conf ${D}${sysconfdir}/sheen/udhcpd-usb0.conf
    install -D -m 0644 ${S}/usb.nft ${D}${sysconfdir}/sheen/firewall.d/usb.nft
    install -d ${D}${sysconfdir}/sheen/services
    install -m 0644 ${SHEEN_DEV_SERVICES}/*.toml ${D}${sysconfdir}/sheen/services/
    install -D -m 0600 "${SHEEN_DEV_AUTHORIZED_KEYS}" ${D}${ROOT_HOME}/.ssh/authorized_keys
    chmod 0700 ${D}${ROOT_HOME}/.ssh

    # Visible marker so a dev image can never be mistaken for a release.
    echo "SheenOS DEVELOPER IMAGE: SSH enabled over USB" > ${D}${sysconfdir}/sheen/dev-image
}

FILES:${PN} = "${libexecdir}/sheen ${sysconfdir}/sheen ${ROOT_HOME}/.ssh"
