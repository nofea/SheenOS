#!/bin/sh
# Boots the built image in QEMU and runs the on-device checks that need no phone
# hardware (decision 31; the numbers are from testing.md, M1 unless they say M2). A pass
# doesn't replace the check on the phone. Needs the devenv profile "vm".
# Usage: vm-test.sh DEPLOY_DIR
#
# Three VMs run at once, because the checks disturb each other: one is left alone
# to be marked as a good boot, one gets its services killed, one boots from RAM. Two
# more follow, for the firewall.
set -eu

DEPLOY=${1:?usage: vm-test.sh DEPLOY_DIR}
ROOTFS=$DEPLOY/sheenos-image-dev-sargo.rootfs.ext4
RAMDISK=$DEPLOY/sheenos-image-dev-sargo.rootfs.cpio.gz
KERNEL=$DEPLOY/Image.gz
VM_GADGET=$(dirname "$0")/vm/usb-gadget.sh
GADGET=usr/libexec/sheen/usb-gadget.sh
VM_SERVICE=$(dirname "$0")/vm/runtime-dir.toml
SERVICE=etc/sheen/services/vm-runtime-dir.toml
VM_APP=$(dirname "$0")/vm/app.toml
APP=etc/sheen/apps/vm-app.toml
VM=$(dirname "$0")/vm
BOOT_GOOD=etc/sheen/services/boot-good.toml

# A boot takes about 7 s; this leaves room for a busy PC.
BOOT_SECONDS=90
SECTOR=512
SYSTEM_B_START=8192
# Enough for the encrypted data partition, whose header alone takes 16 MiB.
USERDATA_SECTORS=262144
# At least 12 characters, with some that a shell would change.
PASSPHRASE="correct ho\$se 'battery' ~"

for file in "$ROOTFS" "$RAMDISK" "$KERNEL"; do
    if [ ! -f "$file" ]; then
        echo "$file not found: run 'make build' first" >&2
        exit 1
    fi
done

WORK=$(mktemp -d)
VMS=""

# Stops the VMs and removes their disks. Each QEMU dies with the shell that
# started it (see start_vm), so only those shells need to be stopped.
cleanup() {
    for pid in $VMS; do
        kill "$pid" 2>/dev/null || true
    done

    wait
    rm -rf "${WORK:?}"
}

trap cleanup EXIT
trap 'exit 130' INT TERM

# --- Virtual machine ---------------------------------------------------------

# Creates a VM's disk: the partitions boot-good looks for, with the flags that a
# phone has after a flash (byte 0x17), and one more slot B partition to show that
# nothing else is changed. The table is saved for unchanged_table.
# Arguments: VM name.
make_disk() {
    sectors=$(($(stat -L -c %s "$ROOTFS") / SECTOR))
    # Partitions start at whole MiB.
    userdata_start=$(((SYSTEM_B_START + sectors + 2047) / 2048 * 2048))
    # 2048 sectors at the end hold the backup partition table.
    truncate -s $(((userdata_start + USERDATA_SECTORS + 2048) * SECTOR)) "$WORK/$1.img"
    sfdisk --quiet "$WORK/$1.img" <<TABLE
label: gpt
start=2048, size=2048, name=boot_a
start=4096, size=2048, name=boot_b, attrs="GUID:48,49,50,52"
start=6144, size=2048, name=modem_b, attrs="GUID:48,49,50,52"
start=$SYSTEM_B_START, size=$sectors, name=system_b
start=$userdata_start, size=$USERDATA_SECTORS, name=userdata
TABLE
    # What was on the partition before must be gone after the setup.
    echo OLD-PLAIN-TEXT | dd of="$WORK/$1.img" bs=$SECTOR seek=$((userdata_start + 200000)) conv=notrunc status=none
    sfdisk --dump "$WORK/$1.img" > "$WORK/$1.table"
}

# Writes a file into the VM's copy of the rootfs, replacing any old one.
# Arguments: VM name, file on the PC, path in the rootfs.
add_file() {
    debugfs -w -R "rm /$3" "$WORK/$1.ext4" >/dev/null 2>&1
    debugfs -w -R "write $2 /$3" "$WORK/$1.ext4" >/dev/null 2>&1

    # debugfs exits with success even when a command fails.
    debugfs -R "cat /$3" "$WORK/$1.ext4" 2>/dev/null | cmp - "$2"
}

# Puts a copy of the rootfs, with the VM's own files, on a VM's system_b.
# Arguments: VM name.
install_rootfs() {
    cp -L "$ROOTFS" "$WORK/$1.ext4"
    chmod u+w "$WORK/$1.ext4"
    add_file "$1" "$VM_GADGET" "$GADGET"
    add_file "$1" "$VM_SERVICE" "$SERVICE"
    add_file "$1" "$VM_APP" "$APP"
    add_file "$1" "$VM/probe.toml" etc/sheen/services/vm-probe.toml
    add_file "$1" "$VM/probe-modem.toml" etc/sheen/services/vm-probe-modem.toml
    add_file "$1" "$VM/network.toml" etc/sheen/services/vm-network.toml
    add_file "$1" "$VM/probe-app.toml" etc/sheen/apps/vm-probe.toml

    # The compositor can't run without a display, so no boot here would count as
    # good. One VM watches the other services, one keeps the file as it is.
    if [ "$1" = installed ]; then
        debugfs -R "cat /$BOOT_GOOD" "$WORK/$1.ext4" 2>/dev/null | sed 's/"compositor", //' > "$WORK/boot-good.toml"
        grep -q '.sh", "--dev", "dhcpd", "sshd"' "$WORK/boot-good.toml"
        add_file "$1" "$WORK/boot-good.toml" "$BOOT_GOOD"
    fi

    dd if="$WORK/$1.ext4" of="$WORK/$1.img" bs=$SECTOR seek=$SYSTEM_B_START conv=notrunc,sparse status=none
}

# Prints the ramdisk with the VM's network script added. The kernel unpacks
# archives in order, so the last copy of a file wins.
make_ramdisk() {
    mkdir -p "$WORK/overlay/$(dirname "$GADGET")"
    cp "$VM_GADGET" "$WORK/overlay/$GADGET"
    cat "$RAMDISK"
    (cd "$WORK/overlay" && echo "$GADGET" | cpio --quiet -o -H newc -R 0:0 | gzip)
}

# Starts a VM in the background and sets QEMU_PID. The kernel has no PCI, hence
# the "-device" variants on the memory-mapped bus. Its command line is built in.
# That bus is in QEMU's old mode by default, which the touchscreen's driver refuses.
# Its clock chip starts in 1970 like the phone's, and starts again when QEMU does.
# Arguments: VM name, SSH port on the PC, further QEMU options.
start_vm() {
    vm=$1
    port=$2
    shift 2
    # pdeathsig: QEMU must not outlive this script, however it ends.
    setpriv --pdeathsig KILL qemu-system-aarch64 -machine virt -cpu cortex-a76 -smp 4 -m 1024 \
        -nodefaults -display none -serial "file:$WORK/$vm.console" -kernel "$KERNEL" \
        -drive "if=none,id=disk,format=raw,file=$WORK/$vm.img" -device virtio-blk-device,drive=disk \
        -netdev "user,id=net,net=172.16.42.0/24,host=172.16.42.2,hostfwd=tcp:127.0.0.1:$port-172.16.42.1:22" \
        -device virtio-net-device,netdev=net,mac=52:54:00:12:34:56 \
        -rtc base=1970-01-05T00:00:00 -global virtio-mmio.force-legacy=false -device virtio-multitouch-device "$@" &
    QEMU_PID=$!
}

# Runs a command in the current VM. Its host key is remembered and must not
# change, not even across a reboot (decision 22).
# Arguments: ssh options and the command.
vm_ssh() {
    ssh -p "$port" -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile="$WORK/$vm.hosts" \
        -o LogLevel=ERROR -o ConnectTimeout=5 -o BatchMode=yes "$@"
}

# Runs a shell script from standard input in the current VM.
in_vm() {
    vm_ssh root@127.0.0.1 'sh -eu -s'
}

# --- Checks ------------------------------------------------------------------

# Runs one check and reports it. A failure is counted, and its output shown.
# Arguments: checklist number, what is checked, command.
check() {
    number=$1
    what=$2
    shift 2

    if "$@" > "$WORK/$vm.output" 2>&1; then
        echo "ok    $vm: check $number: $what"
    else
        echo "FAIL  $vm: check $number: $what"
        sed 's/^/        /' "$WORK/$vm.output"
        failures=$((failures + 1))
    fi
}

# Tries a command once a second until it succeeds. Shows only the last try.
# Arguments: seconds, command.
within() {
    seconds=$1
    shift
    deadline=$(($(date +%s) + seconds))

    while ! "$@" > "$WORK/$vm.try" 2>&1; do
        if [ "$(date +%s)" -ge "$deadline" ]; then
            cat "$WORK/$vm.try"
            echo "not within $seconds s: $*"
            return 1
        fi

        sleep 1
    done
}

answers() {
    kill -0 "$QEMU_PID" && echo true | in_vm
}

boot_id() {
    echo 'cat /proc/sys/kernel/random/boot_id' | in_vm
}

# Succeeds if the boot ID differs from the one given, so it was a new boot.
# Arguments: old boot ID.
rebooted_since() {
    boot=$(boot_id) && [ "$boot" != "$1" ]
}

password_refused() {
    if message=$(vm_ssh -o PubkeyAuthentication=no root@127.0.0.1 true 2>&1); then
        echo "logged in without a key"
        return 1
    fi

    echo "$message"
    echo "$message" | grep -q 'Permission denied (publickey)'
}

init_is_pid_1() {
    in_vm <<'VM'
test "$(tr '\0' ' ' < /proc/1/cmdline)" = "/sbin/init "
readlink /proc/1/exe | grep -x /usr/sbin/sheen-init
VM
}

# One supervisor, and exactly one of each daemon started by it, in its service's
# cgroup. A daemon that belongs to PID 1 is a leftover.
services_run() {
    in_vm <<'VM'
supervisor=$(pidof sheen-supervisor)
echo "supervisor: $supervisor"

started_by() {
    for pid in $(pidof "$2"); do
        if grep -qx "PPid:[[:space:]]*$1" "/proc/$pid/status" 2>/dev/null; then
            echo "$pid"
        fi
    done
}

for service in udevd:udevd launcher:sheen-launcher dhcpd:udhcpd sshd:dropbear; do
    pid=$(started_by "$supervisor" "${service#*:}")
    echo "$service: $pid"
    test "$(echo "$pid" | wc -w)" -eq 1
    grep -qx "$pid" "/sys/fs/cgroup/${service%:*}/cgroup.procs"
    test -z "$(started_by 1 "${service#*:}")"
done
VM
}

session_in_cgroup() {
    in_vm <<'VM'
cat /sys/fs/cgroup/sshd/cgroup.procs
grep -qx "$$" /sys/fs/cgroup/sshd/cgroup.procs
VM
}

log_is_complete() {
    in_vm <<'VM'
cat /run/sheen/log
grep -qE '^\[[0-9.]+\] sshd: started, pid [0-9]+$' /run/sheen/log
grep -qE '^\[[0-9.]+\] usb-gadget: exited: code 0$' /run/sheen/log
grep -qE '^\[[0-9.]+\] dhcpd: udhcpd: started' /run/sheen/log
VM
}

is_dev_image() {
    echo 'cat /etc/sheen/dev-image' | in_vm | grep -q 'DEVELOPER IMAGE'
}

devices_settled() {
    in_vm <<'VM'
grep ' devices: ' /run/sheen/log
grep -q ' devices: exited: code 0$' /run/sheen/log
VM
}

# The log's first line about the compositor has to come after the devices are ready.
compositor_waits_for_devices() {
    in_vm <<'VM'
grep -E ' (devices: exited|compositor: started)' /run/sheen/log
grep -E ' (devices: exited: code 0|compositor: started, pid [0-9]+)$' /run/sheen/log | head -n 1 | grep -q ' devices: '
VM
}

# The VM has none of the phone's devices, so this asks which driver the GPU, the
# panel and the touchscreen would get, and loads one compressed, signed module.
modules_usable() {
    in_vm <<'VM'
modprobe -R 'of:NgpuT(null)Cqcom,adreno' | grep -x msm
modprobe -R 'of:NpanelT(null)Csamsung,s6e3fa7-ams559nk06' | grep -x panel_samsung_s6e3fa7
modprobe -R 'of:NtouchT(null)Csyna,rmi4-i2c' | grep -x rmi_i2c
modprobe evdev
grep '^evdev ' /proc/modules
VM
}

# The VM has no display. The compositor has to say so and be tried again, without
# leaving a socket or taking anything else down.
missing_display_is_reported() {
    in_vm <<'VM'
grep ' compositor: ' /run/sheen/log
grep -q ' compositor: sheen-compositor: can.t open /dev/dri/card0: No such file' /run/sheen/log
test "$(grep -c ' compositor: started, pid ' /run/sheen/log)" -ge 2
test -z "$(ls /run/services/compositor)"
test "$(stat -c '%a %U %G' /run/services/compositor)" = "2750 compositor app"
VM
}

# Nobody touches the VM's screen, and the compositor has to name it all the same.
touchscreen_is_found() {
    in_vm <<'VM'
ls -l /dev/input
grep ' found input device ' /run/sheen/log
grep -q ' compositor: sheen-compositor: found input device .*[Tt]ouch' /run/sheen/log
VM
}

# There is nothing to connect to in the VM, but the app has to start as the app
# user and get as far as saying so.
test_app_starts() {
    in_vm <<'VM'
if su -s /bin/sh app -c 'WAYLAND_DISPLAY=/run/services/compositor/wayland-0 sheen-test-app' > /tmp/app 2>&1; then
    echo "it ended with success"
    exit 1
fi

cat /tmp/app
grep -q '^sheen-test-app: .*[Ww]ayland compositor' /tmp/app
VM
}

# Apps may use what a service shares with them, but not add, replace or delete it.
# Anyone else stays out.
runtime_dir_is_shared_safely() {
    in_vm <<'VM'
dir=/run/services/vm-runtime-dir
ls -ld /run/services "$dir" "$dir/socket"

as() {
    su -s /bin/sh "$1" -c "$2"
}

# "set -e" ignores a failure behind "!", so it has to be tested for.
refused() {
    if as "$1" "$2"; then
        echo "$1 was allowed to: $2"
        exit 1
    fi
}

as app "id; grep hello $dir/socket && echo hello >> $dir/socket"
refused app "rm -f $dir/socket"
refused app "mv $dir/socket $dir/other"
refused app "touch $dir/new"
refused app "ln -s /tmp $dir/link"
refused nobody "cat $dir/socket"
refused nobody "ls $dir"
test "$(ls "$dir")" = socket
VM
}

leave_stale_file() {
    echo 'touch /run/services/vm-runtime-dir/stale' | in_vm
}

# Succeeds if the service found its directory empty and made its file again.
runtime_dir_is_fresh() {
    echo 'ls /run/services/vm-runtime-dir' | in_vm | tee "$WORK/$vm.files"
    test "$(cat "$WORK/$vm.files")" = socket
}

# Kills the service itself.
runtime_dir_survives_a_crash() {
    leave_stale_file || return 1
    echo "kill -9 \$(sed -n 's/^.* vm-runtime-dir: started, pid //p' /run/sheen/log | tail -n 1)" | in_vm || return 1
    within 10 runtime_dir_is_fresh
}

# An app that can't start would only be noticed when it's tapped.
app_programs_exist() {
    in_vm <<'VM'
ls /etc/sheen/apps

for file in /etc/sheen/apps/*.toml; do
    program=$(sed -n 's/^exec = \["\([^"]*\)".*/\1/p' "$file")
    echo "$file: $program"
    test -x "$program"
done
VM
}

# Asks for apps as the compositor and stays connected. The answers go to a file.
# Arguments: app IDs.
ask_launcher() {
    echo "su -s /bin/sh compositor -c 'exec sheen-launch $*' > /tmp/launch 2>&1 & sleep 1; cat /tmp/launch" | in_vm
}

# The app has to run as the app user only, inside the launcher's cgroup, and once.
launcher_starts_apps() {
    ask_launcher vm-app no-such-app ../services/sshd vm-app || return 1
    in_vm <<'VM'
{ read -r first; read -r unknown; read -r path; read -r second; } < /tmp/launch
test "$first" -gt 1
test "$first" = "$second"
test "$unknown $path" = "0 0"
app=$(id -u app)
group=$(id -g app)
grep -E '^(Uid|Gid|Groups|NoNewPrivs):' "/proc/$first/status"
grep -qx "Uid:	$app	$app	$app	$app" "/proc/$first/status"
grep -qx "Gid:	$group	$group	$group	$group" "/proc/$first/status"
test -z "$(sed -n 's/^Groups:[[:space:]]*//p' "/proc/$first/status")"
grep -qx 0::/launcher/vm-app "/proc/$first/cgroup"
test "$(wc -l < /sys/fs/cgroup/launcher/vm-app/cgroup.procs)" -eq 2
grep ' launcher: vm-app: ' /run/sheen/log
grep -q ' launcher: vm-app: WAYLAND_DISPLAY=/run/services/compositor/wayland-0$' /run/sheen/log
VM
}

apps_are_gone() {
    in_vm <<'VM'
cat /sys/fs/cgroup/launcher/vm-app/cgroup.procs
grep -qx 'populated 0' /sys/fs/cgroup/launcher/vm-app/cgroup.events
VM
}

# Losing the connection is all that the launcher notices when the compositor dies.
apps_end_with_the_compositor() {
    echo "kill -9 \$(pidof sheen-launch)" | in_vm || return 1
    within 5 apps_are_gone
}

apps_end_with_the_launcher() {
    ask_launcher vm-app || return 1
    echo 'grep -qx "populated 1" /sys/fs/cgroup/launcher/vm-app/cgroup.events' | in_vm || return 1
    echo "kill -9 \$(pidof sheen-launcher)" | in_vm || return 1
    within 10 apps_are_gone
    # The new launcher works.
    ask_launcher vm-app | grep -E '^[1-9][0-9]*$'
}

launcher_refuses_others() {
    in_vm <<'VM'
ls -l /run/services/launcher
test "$(stat -c '%a %U %G' /run/services/launcher/socket)" = "660 root compositor"

for user in app nobody; do
    if su -s /bin/sh "$user" -c 'sheen-launch vm-app' > /tmp/refused 2>&1; then
        echo "$user could ask the launcher"
        exit 1
    fi

    cat /tmp/refused
    grep -q 'Permission denied' /tmp/refused
done

# Root gets past the file's permissions, but not past the launcher's own check.
if sheen-launch vm-app; then
    echo "root was answered"
    exit 1
fi

grep -q ' launcher: refused process [0-9]* of user 0$' /run/sheen/log
VM
}

# Kills the SSH listener. The session that does it survives, as it's a child.
kill_sshd() {
    in_vm <<'VM'
kill "$(sed -n 's/^.* sshd: started, pid //p' /run/sheen/log | tail -n 1)"
VM
}

sshd_restarted() {
    in_vm <<'VM'
grep ' sshd: ' /run/sheen/log
test "$(grep -c ' sshd: started, pid ' /run/sheen/log)" -eq 2
grep -q ' sshd: exited: ' /run/sheen/log
VM
}

supervisor_pid() {
    echo 'pidof sheen-supervisor' | in_vm
}

# Succeeds if a supervisor other than the given one runs.
# Arguments: old PID.
supervisor_replaced() {
    new=$(supervisor_pid) && [ "$new" != "$1" ]
}

# Kills the supervisor and expects a new one, with its services, within 10 s.
# Arguments: signal.
supervisor_recovers() {
    old=$(supervisor_pid) || return 1
    # The connection drops when the new supervisor kills the old SSH.
    echo "kill -$1 $old" | in_vm || true
    within 10 supervisor_replaced "$old" && within 10 services_run
}

no_zombies() {
    in_vm <<'VM'
! grep -l '^State:.*Z' /proc/[0-9]*/status 2>/dev/null
VM
}

# The compositor keeps restarting in the VM, and so does boot-good, so their starts
# don't count.
# The inner shell's parent exits first, so PID 1 is the second supervisor's parent.
second_supervisor_refused() {
    in_vm <<'VM'
state() {
    grep -E ' supervisor: |started, pid ' /run/sheen/log | grep -vE ' (compositor|boot-good): '
}

before=$(state)
(sh -c 'sleep 1; exec sheen-supervisor' > /tmp/second 2>&1 &)
sleep 3
cat /tmp/second
grep -q 'another supervisor is already running' /tmp/second
test "$before" = "$(state)"
VM
}

# Mounting an empty partition is an error that only the kernel reports. BusyBox
# asks the kernel to keep quiet about it unless told otherwise.
kernel_errors_are_logged() {
    in_vm <<'VM'
mount -t ext4 -o ro,loud /dev/vda1 /tmp 2>/dev/null || true
sleep 1
grep ' kernel: ' /run/sheen/log
grep -qE ' kernel: \[[0-9.]+\] EXT4-fs \(vda1\): ' /run/sheen/log
VM
}

# Arguments: a line that boot-good logs.
boot_good_says() {
    echo 'grep boot-good /run/sheen/log' | in_vm | grep "$1"
}

# The compositor keeps failing here, which is the only reason to refuse.
boot_good_refuses() {
    in_vm <<'VM'
grep ' boot-good: ' /run/sheen/log
grep -q ' boot-good: watching for 30 s: compositor dhcpd sshd$' /run/sheen/log
grep -qE ' boot-good: (a service stopped or restarted|compositor is not running): not marking this boot as good$' /run/sheen/log

if grep -q " boot-good: exited: code 0$" /run/sheen/log; then exit 1; fi
VM
}

unchanged_table() {
    echo sync | in_vm || return 1
    sfdisk --dump "$WORK/$vm.img" | diff "$WORK/$vm.table" -
}

# The only change allowed is bit 54, "successful", on boot_b.
only_boot_b_marked() {
    echo sync | in_vm || return 1
    sed '/name="boot_b"/s/50,52"/50,52,54"/' "$WORK/$vm.table" > "$WORK/$vm.expected"
    sfdisk --verify "$WORK/$vm.img" && sfdisk --dump "$WORK/$vm.img" | diff "$WORK/$vm.expected" -
}

# Arguments: the start of a line that the clock service logs.
clock_says() {
    echo 'date; grep " clock: " /run/sheen/log' | in_vm | grep " clock: $1"
}

clock_is_unset() {
    in_vm <<'VM'
date
test "$(date +%s)" -lt 1000000000
VM
}

# Succeeds if the VM's time is within 5 s of the PC's.
clock_is_right() {
    now=$(echo 'date +%s' | in_vm) || return 1
    difference=$((now - $(date +%s)))
    echo "off by $difference s"
    [ "$difference" -ge -5 ] && [ "$difference" -le 5 ]
}

sets_the_clock() {
    echo "sh /usr/libexec/sheen/clock.sh set $(date +%s)" | in_vm && clock_is_right
}

clock_is_restored() {
    clock_says 'the clock is restored' && clock_is_right
}

# QEMU started again, so the clock chip did too, as after an empty battery.
lost_time_is_not_guessed() {
    clock_says 'the RTC started again from zero' && clock_is_unset
}

# The home screen shows the time in the zone that the image was built for.
time_zone_is_set() {
    in_vm <<'VM'
ls -lL /etc/localtime
cat /etc/timezone
date '+%z %Z'
test -f /etc/localtime
VM
}

clean_filesystem() {
    in_vm <<'VM'
! dmesg | grep -iE 'EXT4-fs.*(recover|error)'
VM
}

reboots() {
    old=$(boot_id) || return 1
    echo reboot | in_vm || true
    within "$BOOT_SECONDS" rebooted_since "$old" && clean_filesystem
}

stopped() {
    ! kill -0 "$QEMU_PID" 2>/dev/null
}

powers_off() {
    echo poweroff | in_vm || true
    within 30 stopped
}

# --- Privileges --------------------------------------------------------------

# Compares what the kernel says about every service with its file. The names of the
# rights are looked up in the kernel's order.
services_keep_only_their_rights() {
    in_vm <<'VM'
names="chown dac_override dac_read_search fowner fsetid kill setgid setuid setpcap linux_immutable net_bind_service
    net_broadcast net_admin net_raw ipc_lock ipc_owner sys_module sys_rawio sys_chroot sys_ptrace sys_pacct sys_admin
    sys_boot sys_nice sys_resource sys_time"
checked=0

for file in /etc/sheen/services/*.toml; do
    service=$(basename "$file" .toml)
    listed=$(sed -n 's/^capabilities = \[\(.*\)\]$/\1/p' "$file" | tr -d '",')
    expected=0
    bit=1

    for name in $names; do
        case " $listed " in *" $name "*) expected=$((expected + bit)) ;; esac
        bit=$((bit * 2))
    done

    for pid in $(cat "/sys/fs/cgroup/$service/cgroup.procs" 2>/dev/null); do
        status=$(cat "/proc/$pid/status" 2>/dev/null) || continue
        field() { echo "$status" | sed -n "s/^$1:[[:space:]]*//p"; }
        echo "$service $pid: CapEff $(field CapEff) CapBnd $(field CapBnd) NoNewPrivs $(field NoNewPrivs) Seccomp $(field Seccomp)"
        test "$(field NoNewPrivs) $(field Seccomp)" = "1 2"
        test "$listed" != all || continue
        test "$((0x$(field CapEff)))" -eq "$expected"
        test "$((0x$(field CapBnd)))" -eq "$expected"
        checked=$((checked + 1))
    done
done

test "$checked" -ge 6
VM
}

# Arguments: service, and what the probe has to report, one line each.
probe_reports() {
    service=$1
    shift
    echo "grep ' $service: probe: ' /run/sheen/log || grep ' $service: ' /run/sheen/log" | in_vm > "$WORK/$vm.probe"
    cat "$WORK/$vm.probe"

    for line in "$@"; do
        grep -q ": probe: $line" "$WORK/$vm.probe" || { echo "missing: $line"; return 1; }
    done
}

service_without_rights_is_refused() {
    probe_reports vm-probe "modem socket: Permission denied" "disk: Permission denied" "file: Permission denied"
}

service_with_rights_is_allowed() {
    probe_reports vm-probe-modem "modem socket: allowed" "disk: allowed" "file: allowed"
}

app_is_refused() {
    ask_launcher vm-probe | grep -E '^[1-9][0-9]*$' || return 1
    probe_reports "launcher: vm-probe" "modem socket: Permission denied" "disk: Permission denied" \
        "file: Permission denied" || return 1
    echo "kill -9 \$(pidof sheen-launch)" | in_vm
}

# Nobody owns the disks, and the kernel has no way around the filter.
disks_and_kernel_are_closed() {
    in_vm <<'VM'
ls -l /dev/vda*
test "$(stat -c '%a %U %G' /dev/vda /dev/vda1 | sort -u)" = "600 disks disks"
test ! -e /proc/sys/kernel/io_uring_disabled
VM
}

# --- Data partition ----------------------------------------------------------

# Arguments: expected state of the data service.
data_state_is() {
    echo 'cat /run/sheen/data; mount | grep " /data " || true' | in_vm | tee "$WORK/$vm.data"
    grep -qx "$1" "$WORK/$vm.data"
}

# Sends passphrases as the shell does and expects the answers.
# Arguments: expected answers, passphrases.
unlock_answers() {
    wanted=$1
    shift
    answers=$(printf '%s\n' "$@" | vm_ssh root@127.0.0.1 "su -s /bin/sh compositor -c sheen-unlock" | tr '\n' ' ')
    echo "$answers"
    [ "$answers" = "$wanted " ]
}

# Everything that the setup must refuse. None of it may change the partition.
setup_refuses() {
    in_vm <<'VM'
before=$(sha256sum < /dev/vda5)
read -r device sectors state <<EOF
$(sheen-data show)
EOF
test "$device $state" = "vda5 not-set-up"

refused() {
    if printf '%s\n' "$1" | sheen-data setup "$2" "$3" 2> /tmp/refused; then
        echo "it set up $2 with $3 sectors"
        exit 1
    fi

    cat /tmp/refused
    grep -q "$4" /tmp/refused
}

long="long enough for this"
refused "$long" vda1 "$sectors" "isn't the data partition"
refused "$long" vda4 "$sectors" "isn't the data partition"
refused "$long" ../vda5 "$sectors" "isn't the data partition"
refused "$long" "$device" 2048 "isn't the data partition"
refused "too short" "$device" "$sectors" "at least 12 characters"
refused "" "$device" "$sectors" "at least 12 characters"
refused "not ascii: é, but long" "$device" "$sectors" "may only have"
test "$before" = "$(sha256sum < /dev/vda5)"
VM
}

sets_up_data() {
    printf '%s\n' "$PASSPHRASE" | vm_ssh root@127.0.0.1 "sheen-data setup \$(sheen-data show | cut -d ' ' -f 1,2)" || return 1
    in_vm <<'VM'
cat /run/sheen/data
grep -qx locked /run/sheen/data
cryptsetup luksDump /dev/vda5
cryptsetup luksDump /dev/vda5 | grep -qE 'PBKDF: +argon2id'
test "$(cryptsetup luksDump /dev/vda5 | sed -n 's/^.*Memory: *//p')" -ge 524288

if grep -c OLD-PLAIN-TEXT /dev/vda5; then
    echo "what was there before is still readable"
    exit 1
fi
VM
}

# The data has to be mounted where only root can write, and to end the service.
data_is_open() {
    data_state_is open || return 1
    in_vm <<'VM'
grep ' data: ' /run/sheen/log
grep -qE '^/dev/mapper/data /data ext4 rw,nosuid,nodev' /proc/mounts
test "$(stat -c '%a %U' /data /data/system | tr '\n' ' ')" = "755 root 700 root "
grep -q ' data: exited: code 0$' /run/sheen/log
test ! -e /run/services/data/socket || test -z "$(pidof sheen-data)"
VM
}

# Arguments: text.
save_text() {
    echo "echo '$1' > /data/system/test && sync" | in_vm
}

# Arguments: text.
text_is_saved() {
    echo 'cat /data/system/test' | in_vm | grep -qx "$1"
}

# The setup must not touch data that is in use.
setup_refuses_open_data() {
    in_vm <<'VM'
if printf 'long enough for this\n' | sheen-data setup vda5 262144 2> /tmp/refused; then exit 1; fi
cat /tmp/refused
grep -q 'the data is open' /tmp/refused
test -f /data/system/test
VM
}

# Neither the text nor the passphrase may be readable without unlocking, nor may the
# passphrase be anywhere in the running system.
nothing_leaks() {
    # shellcheck disable=SC2016 # the phone's shell has to expand it
    printf '%s\n' "$PASSPHRASE" | vm_ssh root@127.0.0.1 'cat > /tmp/secret
        ! grep -rlF -f /tmp/secret /run /var /etc 2>/dev/null &&
        ! grep -lF -f /tmp/secret /proc/[0-9]*/cmdline 2>/dev/null &&
        ! grep -c "saved before the reboot" /dev/vda5; result=$?; rm /tmp/secret; exit $result'
}

# Runs the phone's part of `make verify-phone` against the VM's system_b.
verify_system() {
    expected=$(sha256sum < "$ROOTFS")
    vm_ssh root@127.0.0.1 "sh -c '$(sed "s/'/'\\\\''/g" "$(dirname "$0")/verify-system.sh")' verify-system vda4 ${expected%% *}" < "$ROOTFS"
}

# The installed system has only the VM's own files on top, all of which have to be named.
verify_names_changes() {
    if verify_system > "$WORK/$vm.verify" 2>&1; then
        echo "no difference was found"
        return 1
    fi

    cat "$WORK/$vm.verify"
    sort "$WORK/$vm.verify" > "$WORK/$vm.found"
    sort > "$WORK/$vm.wanted" <<EOF
added: "$APP"
added: "$SERVICE"
added: "etc/sheen/apps/vm-probe.toml"
added: "etc/sheen/services/vm-network.toml"
added: "etc/sheen/services/vm-probe-modem.toml"
added: "etc/sheen/services/vm-probe.toml"
changed content: "$GADGET"
EOF
    grep -v '^changed mode: ' "$WORK/$vm.found" | diff "$WORK/$vm.wanted" -
}

# Puts the image itself on system_b, as `make install-b` does, and checks again.
verify_accepts_the_image() {
    vm_ssh root@127.0.0.1 "dd of=/dev/vda4 bs=4M 2>/dev/null; sync" < "$ROOTFS"
    before=$(echo 'sha256sum /dev/vda4' | in_vm)
    verify_system || return 1
    after=$(echo 'echo 3 > /proc/sys/vm/drop_caches; sha256sum /dev/vda4' | in_vm)
    [ "$before" = "$after" ]
}

ram_boot_refuses_setup() {
    in_vm <<'VM'
grep -q '^tmpfs /data tmpfs rw,nosuid,nodev' /proc/mounts
if sheen-data show 2> /tmp/refused; then exit 1; fi
cat /tmp/refused
grep -q "isn't the installed system" /tmp/refused
VM
}

# Only the compositor's user is answered.
data_refuses_others() {
    in_vm <<'VM'
ls -l /run/services/data
test "$(stat -c '%a %U %G' /run/services/data/socket)" = "660 root compositor"
echo "long enough for this" > /tmp/passphrase

for user in app nobody; do
    if su -s /bin/sh "$user" -c sheen-unlock < /tmp/passphrase > /tmp/refused 2>&1; then
        echo "$user could try a passphrase"
        exit 1
    fi

    grep -q 'Permission denied' /tmp/refused

    if su -s /bin/sh "$user" -c 'echo open > /run/sheen/data' 2>/dev/null; then
        echo "$user could change the state"
        exit 1
    fi
done

# Root gets past the file's permissions, but not past the service's own check.
if sheen-unlock < /tmp/passphrase; then
    echo "root was answered"
    exit 1
fi

grep -q ' data: refused process [0-9]* of user 0$' /run/sheen/log
VM
}

# --- Bus ---------------------------------------------------------------------

# The bus runs as its own account in its own cgroup, and after a kill it comes back.
bus_runs() {
    in_vm <<'VM'
grep -E ' (bus-dir|dbus|bus-ready): ' /run/sheen/log
pid=$(pidof dbus-daemon)
grep -qx "$pid" /sys/fs/cgroup/dbus/cgroup.procs
test "$(stat -c %U "/proc/$pid")" = messagebus
grep -q ' bus-ready: exited: code 0$' /run/sheen/log
dbus-send --system --print-reply --dest=org.freedesktop.DBus / org.freedesktop.DBus.ListNames
VM
}

# Root's dbus-monitor stands in for a service: it can be called, and it hears signals.
# What root can do shows that the others are refused by the rules.
bus_refuses_strangers() {
    in_vm <<'VM'
dbus-monitor --system > /tmp/heard-root 2>&1 &
monitor=$!
dbus-send --system --print-reply --dest=org.freedesktop.DBus / org.freedesktop.DBus.RequestName \
    string:org.sheenos.Test uint32:0 | grep -q 'uint32 1'

# Arguments: account, further arguments of dbus-send.
ask() {
    user=$1
    shift
    su -s /bin/sh "$user" -c "dbus-send --system --print-reply $*" 2>&1 || true
}

bus="--dest=org.freedesktop.DBus / org.freedesktop.DBus"

for user in app compositor nobody; do
    # A connection works, but no name, no call, no signal and no listening in.
    ask "$user" "$bus.GetId" | grep -q string
    ask "$user" "$bus.RequestName string:org.sheenos.Test uint32:0" | grep AccessDenied
    ask "$user" "$bus.BecomeMonitor array:string: uint32:0" | grep -E 'AccessDenied|not allowed|denied'
    target=$(ask root "$bus.ListNames" | grep -o ':1\.[0-9]*' | head -n 1)
    ask "$user" "--dest=$target / org.sheenos.Test.Call" | grep AccessDenied
    ask root "--dest=$target / org.sheenos.Test.Call" | grep -vq AccessDenied
    su -s /bin/sh "$user" -c "timeout=1; dbus-monitor --system \"type='signal'\"" > "/tmp/heard-$user" 2>&1 &
done

sleep 1
dbus-send --system --type=signal / org.sheenos.Test.Secret string:for-root-only
su -s /bin/sh app -c "dbus-send --system --type=signal / org.sheenos.Test.Forged" || true
sleep 1
kill "$monitor"
killall dbus-monitor 2>/dev/null || true
grep -q for-root-only /tmp/heard-root

if grep -q Forged /tmp/heard-root; then echo "an app sent a signal"; exit 1; fi

for user in app compositor nobody; do
    if grep for-root-only "/tmp/heard-$user"; then echo "$user heard a signal"; exit 1; fi
done
VM
}

kill_bus() {
    echo "kill -9 \$(pidof dbus-daemon)" | in_vm
}

# --- Firewall ----------------------------------------------------------------

# Two more VMs are connected by a cable of their own, like two devices on the same Wi-Fi:
# "phone" is attacked, "outside" attacks. Nothing else is on that network.

# Makes one of the two the current VM. Arguments: VM name.
use_vm() {
    vm=$1
    port=22424
    [ "$vm" = phone ] || port=22425
}

# Starts one of them from RAM and gives its second card an address.
# Arguments: VM name, the other one's name, last part of the address.
start_connected_vm() {
    use_vm "$1"
    make_disk "$1"
    start_vm "$1" "$port" -initrd "$WORK/ram.cpio.gz" \
        -netdev "dgram,id=lan,local.type=unix,local.path=$WORK/$1.lan,remote.type=unix,remote.path=$WORK/$2.lan" \
        -device "virtio-net-device,netdev=lan,mac=52:54:00:12:34:0$3"
    within "$BOOT_SECONDS" answers || return 1
    in_vm <<VM
card=\$(basename "\$(dirname "\$(grep -l 52:54:00:12:34:0$3 /sys/class/net/*/address)")")
ip address add 10.9.8.$3/24 dev "\$card"
ip -6 address add fd00::$3/64 dev "\$card"
ip link set "\$card" up
VM
}

# Arguments: "answer" or "nothing", which every address has to give from outside.
outside_gets() {
    use_vm outside
    echo "sheen-net try 7777 10.9.8.1 fd00::1 172.16.43.1; ping -c 1 -W 2 10.9.8.1; ping6 -c 1 -W 2 fd00::1; true" \
        | in_vm > "$WORK/outside.net"
    cat "$WORK/outside.net"
    use_vm phone
    # Three addresses, over TCP and UDP.
    [ "$(grep -c ": $1\$" "$WORK/outside.net")" -eq 6 ] || return 1

    if [ "$1" = nothing ]; then
        [ "$(grep -c ' 100% packet loss' "$WORK/outside.net")" -eq 2 ]
    else
        [ "$(grep -c ' 0% packet loss' "$WORK/outside.net")" -eq 2 ]
    fi
}

dropped() {
    echo 'nft list chain inet sheen input' | in_vm | sed -n 's/.*counter packets \([0-9]*\).*comment "dropped".*/\1/p'
}

# A service listens on every address. One address belongs to the USB network, and the
# attacker has a route to it.
prepare_attack() {
    use_vm outside
    echo 'ip route add 172.16.43.0/24 via 10.9.8.1' | in_vm || return 1
    use_vm phone
    in_vm <<'VM'
nft list ruleset
grep -q ' firewall: exited: code 0$' /run/sheen/log
ip address add 172.16.43.1/24 dev usb0
sheen-net listen 7777 > /tmp/net 2>&1 &
sleep 1
grep -q listening /tmp/net
VM
}

firewall_drops_everything() {
    before=$(dropped)
    outside_gets nothing || return 1
    after=$(dropped)
    echo "dropped: $before, then $after"
    [ "$after" -gt "$before" ]
}

# Shows that it is the firewall that refused.
without_rules_everything_answers() {
    echo 'nft delete table inet sheen' | in_vm
    outside_gets answer
}

firewall_can_be_loaded_twice() {
    in_vm <<'VM'
nft -f /etc/sheen/firewall.nft
nft -f /etc/sheen/firewall.nft
test "$(nft list tables | wc -l)" -eq 1
VM
}

# The phone's own connections get their answers through the firewall.
phone_reaches_outside() {
    use_vm outside
    echo 'nft delete table inet sheen; sheen-net listen 7777 > /tmp/net 2>&1 & sleep 1' | in_vm
    use_vm phone
    echo 'sheen-net try 7777 10.9.8.2 fd00::2' | in_vm > "$WORK/phone.net"
    cat "$WORK/phone.net"
    [ "$(grep -c ': answer$' "$WORK/phone.net")" -eq 4 ]
}

# A stand-in for Wi-Fi and mobile data must not start when the rules can't be loaded.
# The loaded rules stay, and it starts once the file is right again.
broken_rules_hold_the_network_back() {
    echo 'cp /etc/sheen/firewall.nft /tmp/rules; echo nonsense >> /etc/sheen/firewall.nft
        : > /tmp/before; grep -c " vm-network: started" /run/sheen/log > /tmp/before || true' | in_vm
    supervisor_recovers KILL || return 1
    sleep 3
    in_vm <<'VM' || return 1
grep ' firewall: ' /run/sheen/log | tail -n 3
test "$(grep -c ' vm-network: started' /run/sheen/log)" -eq "$(cat /tmp/before)"
nft list table inet sheen > /dev/null
cp /tmp/rules /etc/sheen/firewall.nft
VM
    within 40 network_started_again
}

network_started_again() {
    in_vm <<'VM'
test "$(grep -c ' vm-network: started' /run/sheen/log)" -gt "$(cat /tmp/before)"
VM
}

# --- What each VM does -------------------------------------------------------

# Each function runs in its own shell. If SSH never comes up, nothing else can be
# checked. Its exit status says whether every check passed.

installed_vm() {
    failures=0
    make_disk installed
    install_rootfs installed
    start_vm installed 22421
    check 4 "SSH with the key" within "$BOOT_SECONDS" answers
    test "$failures" -eq 0 || return 1

    check 5 "no password login" password_refused
    check 6 "sheen-init is PID 1" init_is_pid_1
    check 7 "supervisor and services run" services_run
    check 8 "an SSH session is in sshd's cgroup" session_in_cgroup
    check 11 "the log has starts, exits and service output" log_is_complete
    check 12 "developer image marker" is_dev_image
    check "M2 1" "devices are set up" within 60 devices_settled
    check FR-03 "the compositor waits for the devices" within 20 compositor_waits_for_devices
    check "M2 1" "modules match the phone's hardware and load" modules_usable
    check "M2 17" "a missing display is reported and retried" within 20 missing_display_is_reported
    check "M2 6" "the touchscreen is found without a touch" within 20 touchscreen_is_found
    check "M2 4" "the test app starts and misses the compositor" test_app_starts
    check 18 "boot-good marks the slot" within 60 boot_good_says 'exited: code 0'
    check 18 "only boot_b's flag changed" only_boot_b_marked
    check "M2 10" "the clock starts unset" clock_is_unset
    check "M2 10" "the time zone's file is there" time_zone_is_set
    check "M2 10" "the clock can be set" sets_the_clock
    check "M3 1" "the data partition isn't set up" within 20 data_state_is not-set-up
    check FR-51 "the setup refuses everything but userdata" setup_refuses
    check "M3 1" "the data partition is encrypted" sets_up_data
    check T19 "only the compositor may unlock" data_refuses_others
    check "M3 2" "a wrong passphrase, then the right one" unlock_answers "wrong wrong open" \
        "not the right one" "correct horse battery" "$PASSPHRASE"
    check "M3 2" "the data is mounted" within 10 data_is_open
    check FR-51 "the setup refuses open data" save_text "saved before the reboot"
    check FR-51 "the setup refuses open data" setup_refuses_open_data
    check "M3 3" "nothing leaks" nothing_leaks
    check 13 "reboots with a clean filesystem" reboots
    check FR-51 "the data is locked after a reboot" within 20 data_state_is locked
    check FR-51 "the data opens again" unlock_answers open "$PASSPHRASE"
    check FR-51 "the data survived the reboot" text_is_saved "saved before the reboot"
    check FR-08 "no journal recovery on /data" clean_filesystem
    check "M2 10" "the time is back after a reboot" within 20 clock_is_restored
    check 13 "powers off" powers_off

    if stopped; then
        start_vm installed 22421
        check 13 "starts again" within "$BOOT_SECONDS" answers
        check 13 "clean filesystem after power off" clean_filesystem
        check FR-51 "the data opens after a power off" unlock_answers open "$PASSPHRASE"
        check FR-08 "no journal recovery on /data" clean_filesystem
        check "M2 10" "no wrong time when the RTC lost its own" within 20 lost_time_is_not_guessed
    fi

    test "$failures" -eq 0
}

crash_vm() {
    failures=0
    make_disk crash
    install_rootfs crash
    start_vm crash 22422
    check 4 "SSH with the key" within "$BOOT_SECONDS" answers
    test "$failures" -eq 0 || return 1

    # First, before other services are killed.
    check 18 "boot-good refuses while the compositor fails" within 90 boot_good_refuses
    check 18 "no slot is marked" unchanged_table
    check NFR-07 "the kernel's errors are in the log" kernel_errors_are_logged
    check FR-05 "a runtime directory is safe to share" runtime_dir_is_shared_safely
    check FR-05 "a runtime directory is fresh after a crash" runtime_dir_survives_a_crash
    check FR-05 "every service keeps only the rights in its file" services_keep_only_their_rights
    check FR-05 "a root service without rights is refused" within 10 service_without_rights_is_refused
    check FR-05 "a service with rights gets them" within 10 service_with_rights_is_allowed
    check T17 "disks belong to nobody, and there is no io_uring" disks_and_kernel_are_closed
    check "M2 9" "every app's program is there" app_programs_exist
    check "M2 9" "the launcher starts listed apps as the app user" launcher_starts_apps
    check "M2 14" "apps end with the compositor" apps_end_with_the_compositor
    check T17 "an app reaches neither the modem nor a disk" app_is_refused
    check "M2 16" "the launcher refuses everyone else" launcher_refuses_others
    check FR-02 "apps end with the launcher" apps_end_with_the_launcher
    check T17 "the bus runs as its own account" within 10 bus_runs
    check T17 "the bus refuses everyone who isn't named" bus_refuses_strangers
    check T17 "kill the bus" kill_bus
    check T17 "the bus is back" within 10 bus_runs
    check FR-36 "without rules the network doesn't start" broken_rules_hold_the_network_back
    check "M3 4" "encrypt the data partition" sets_up_data
    check 9 "kill dropbear" kill_sshd
    check 9 "dropbear is restarted" within 10 sshd_restarted
    check 10 "supervisor recovers from SIGTERM" supervisor_recovers TERM
    check FR-05 "leave a stale file behind" leave_stale_file
    check "M3 4" "the data is still locked after a supervisor crash" within 20 data_state_is locked
    check "M3 4" "the data opens" unlock_answers open "$PASSPHRASE"
    check "M3 4" "leave text in the data" save_text "saved before the crash"
    check 10 "supervisor recovers from SIGKILL" supervisor_recovers KILL
    check "M3 4" "the data stays open after a supervisor crash" within 20 data_state_is open
    check "M3 4" "nothing in it is lost" text_is_saved "saved before the crash"
    check FR-05 "a runtime directory is fresh after a supervisor crash" within 10 runtime_dir_is_fresh
    check 15 "no zombies" no_zombies
    check 16 "a second supervisor is refused" second_supervisor_refused
    test "$failures" -eq 0
}

ram_vm() {
    failures=0
    make_disk ram
    install_rootfs ram
    make_ramdisk > "$WORK/ram.cpio.gz"
    start_vm ram 22423 -initrd "$WORK/ram.cpio.gz"
    check 4 "SSH with the key" within "$BOOT_SECONDS" answers
    test "$failures" -eq 0 || return 1

    check 17 "boot-good leaves a RAM boot alone" within 60 boot_good_says 'not running from system_b'
    check 17 "no slot is marked" unchanged_table
    check FR-51 "the data is in RAM" within 20 data_state_is ram
    check FR-51 "the setup refuses a RAM boot" ram_boot_refuses_setup
    check "M3 22" "verify-phone names what was changed" verify_names_changes
    check "M3 22" "verify-phone accepts the image and writes nothing" verify_accepts_the_image
    test "$failures" -eq 0
}

network_vms() {
    failures=0
    use_vm phone
    check FR-36 "the attacked VM starts" start_connected_vm phone outside 1
    check FR-36 "the attacking VM starts" start_connected_vm outside phone 2
    test "$failures" -eq 0 || return 1

    use_vm phone
    check FR-36 "the rules are loaded" prepare_attack
    check FR-36 "nothing answers from outside" firewall_drops_everything
    check FR-36 "without the rules everything would" without_rules_everything_answers
    check FR-36 "the rules can be loaded again" firewall_can_be_loaded_twice
    check FR-36 "nothing answers again" firewall_drops_everything
    check FR-36 "the phone reaches others" phone_reaches_outside
    test "$failures" -eq 0
}

started=$(date +%s)

for vm in installed crash ram; do
    "${vm}_vm" > "$WORK/$vm.report" 2>&1 &
    VMS="$VMS $!"
done

failed=0

for pid in $VMS; do
    wait "$pid" || failed=1
done

VMS=""

# After the others, which keep the PC busy, and with the ramdisk of the last one.
network_vms > "$WORK/network.report" 2>&1 &
VMS="$!"
wait "$VMS" || failed=1
VMS=""

for vm in installed crash ram network; do
    cat "$WORK/$vm.report"
done

if [ "$failed" -ne 0 ]; then
    # Empty unless the kernel has a serial console.
    tail -n 30 "$WORK"/*.console
    echo "vm-test: FAILED after $(($(date +%s) - started)) s" >&2
    exit 1
fi

echo "vm-test: passed in $(($(date +%s) - started)) s. The phone checks still have to be done."
