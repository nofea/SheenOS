# SheenOS init: sheen-init (PID 1) + sheen-supervisor, from the sheen-core recipe.
# Selected with INIT_MANAGER = "sheen". Unlike oe-core's systemd default, it adds
# no DISTRO_FEATURES, so neither systemd nor sysvinit gets built.
VIRTUAL-RUNTIME_init_manager = "sheen-core"
VIRTUAL-RUNTIME_initscripts = ""
VIRTUAL-RUNTIME_login_manager = "busybox"
# Unused: eudev is a supervised service (decision 27), installed by sheen-services.
VIRTUAL-RUNTIME_dev_manager = ""
