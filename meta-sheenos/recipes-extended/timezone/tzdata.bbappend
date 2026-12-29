# The phone's time zone comes from DEFAULT_TIMEZONE in sheenos.conf. oe-core keeps
# most zones out of this small package, and /etc/localtime would point at nothing.
FILES:tzdata-core += "${datadir}/zoneinfo/${DEFAULT_TIMEZONE}"

# oe-core refuses a name that doesn't exist, but takes a directory such as "Asia" or
# an empty name, and the phone would silently show UTC.
do_install:append() {
    test -f "${D}${datadir}/zoneinfo/${DEFAULT_TIMEZONE}" || bbfatal "DEFAULT_TIMEZONE '${DEFAULT_TIMEZONE}' is not a time zone"
}
