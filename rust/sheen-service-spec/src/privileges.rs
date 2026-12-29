//! What a service may do beyond an ordinary program (decision 46): the root privileges,
//! modem access and folders that its file lists. Whatever isn't listed is taken away.

use std::path::{Component, PathBuf};

use crate::spec::SpecError;

/// The kernel's names for the parts that root's power is split into, in its order.
const CAPABILITIES: [&str; 41] = [
    "chown",
    "dac_override",
    "dac_read_search",
    "fowner",
    "fsetid",
    "kill",
    "setgid",
    "setuid",
    "setpcap",
    "linux_immutable",
    "net_bind_service",
    "net_broadcast",
    "net_admin",
    "net_raw",
    "ipc_lock",
    "ipc_owner",
    "sys_module",
    "sys_rawio",
    "sys_chroot",
    "sys_ptrace",
    "sys_pacct",
    "sys_admin",
    "sys_boot",
    "sys_nice",
    "sys_resource",
    "sys_time",
    "sys_tty_config",
    "mknod",
    "lease",
    "audit_write",
    "audit_control",
    "setfcap",
    "mac_override",
    "mac_admin",
    "syslog",
    "wake_alarm",
    "block_suspend",
    "audit_read",
    "perfmon",
    "bpf",
    "checkpoint_restore",
];

/// Stands for every capability. Only developer services may use it.
const ALL: &str = "all";

/// Most folders in `write_paths`.
const MAX_WRITE_PATHS: usize = 16;

/// Longest folder in `write_paths`, in bytes.
const MAX_PATH_LEN: usize = 256;

/// Services that parse data from radio or network. One that runs as root must list the
/// folders it may write to, because it could otherwise change service files and be full
/// root after the next start. A NEW SERVICE THAT PARSES SUCH DATA HAS TO BE ADDED HERE.
const NETWORK_SERVICES: [&str; 6] = [
    "modemmanager",
    "network-time",
    "networkmanager",
    "rmtfs",
    "tqftpserv",
    "wpa-supplicant",
];

/// Services whose limits apply to programs that the owner starts, such as apps and the
/// developer's shell. None of those may talk to the modem directly.
const PASS_LIMITS_ON: [&str; 2] = ["launcher", "sshd"];

/// What a service may do beyond an ordinary program.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Privileges {
    /// The capabilities it keeps, one bit for each, as the kernel counts them.
    pub capabilities: u64,
    /// Whether it may open QRTR sockets, which lead to the modem.
    pub modem_socket: bool,
    /// The only folders it may write to. Without a list, file permissions decide alone.
    pub write_paths: Option<Vec<PathBuf>>,
}

impl Privileges {
    /// Checks the privileges in a service file.
    ///
    /// # Arguments
    ///
    /// * `service` - The service's name.
    /// * `user` - The account it runs as.
    /// * `capabilities` - Names from the kernel in lower case, or only `all`.
    /// * `modem_socket` - Whether it may open QRTR sockets.
    /// * `write_paths` - The folders it may write to.
    ///
    /// # Returns
    ///
    /// The privileges.
    ///
    /// # Errors
    ///
    /// Returns `SpecError::InvalidPrivileges` that names the first problem.
    pub(crate) fn new(
        service: &str,
        user: &str,
        capabilities: &[String],
        modem_socket: bool,
        write_paths: Option<Vec<String>>,
    ) -> Result<Self, SpecError> {
        let refuse = |reason: &str| Err(SpecError::InvalidPrivileges(reason.to_owned()));

        if modem_socket && PASS_LIMITS_ON.contains(&service) {
            return refuse("this service passes its rights on, so it can't have modem_socket");
        }

        if user == "root" && write_paths.is_none() && NETWORK_SERVICES.contains(&service) {
            return refuse("this service parses network data as root, so it needs write_paths");
        }

        Ok(Self {
            capabilities: capability_bits(capabilities)?,
            modem_socket,
            write_paths: write_paths.map(folders).transpose()?,
        })
    }

    /// Tells whether the service keeps all of root's power.
    ///
    /// # Returns
    ///
    /// True if its file says `capabilities = ["all"]`.
    pub fn has_all_capabilities(&self) -> bool {
        self.capabilities == all_capabilities()
    }
}

/// Sets the bit of every capability.
///
/// # Returns
///
/// The bits.
const fn all_capabilities() -> u64 {
    (1 << CAPABILITIES.len()) - 1
}

/// Turns names of capabilities into bits.
///
/// # Arguments
///
/// * `names` - The names.
///
/// # Returns
///
/// One bit for each capability.
///
/// # Errors
///
/// Returns `SpecError::InvalidPrivileges` if a name is unknown or listed twice, or if
/// `all` isn't alone.
fn capability_bits(names: &[String]) -> Result<u64, SpecError> {
    if names == [ALL] {
        return Ok(all_capabilities());
    }

    let mut bits = 0;

    for name in names {
        let index = CAPABILITIES
            .iter()
            .position(|known| known == name)
            .ok_or_else(|| SpecError::InvalidPrivileges(format!("unknown capability {name:?}")))?;

        if bits & (1 << index) != 0 {
            return Err(SpecError::InvalidPrivileges(format!("{name:?} is listed twice")));
        }

        bits |= 1 << index;
    }

    Ok(bits)
}

/// Checks the folders of `write_paths`.
///
/// # Arguments
///
/// * `paths` - The folders.
///
/// # Returns
///
/// The same as paths.
///
/// # Errors
///
/// Returns `SpecError::InvalidPrivileges` if there are too many, or one isn't a plain
/// absolute path below `/`.
fn folders(paths: Vec<String>) -> Result<Vec<PathBuf>, SpecError> {
    if paths.len() > MAX_WRITE_PATHS {
        return Err(SpecError::InvalidPrivileges(format!(
            "more than {MAX_WRITE_PATHS} write_paths"
        )));
    }

    for path in &paths {
        let mut parts = std::path::Path::new(path).components();
        let is_plain = parts.next() == Some(Component::RootDir)
            && parts.clone().next().is_some()
            && parts.all(|part| matches!(part, Component::Normal(_)));

        if !is_plain || path.len() > MAX_PATH_LEN || path.contains('\0') {
            return Err(SpecError::InvalidPrivileges(format!(
                "{path:?} isn't a folder for write_paths"
            )));
        }
    }

    Ok(paths.into_iter().map(PathBuf::from).collect())
}

#[cfg(test)]
mod tests {
    use crate::spec::{parse_service, ServiceSpec, SpecError};

    use super::*;

    /// Parses a service that runs as root.
    ///
    /// # Arguments
    ///
    /// * `name` - The service's name.
    /// * `privileges` - Further lines of its file.
    ///
    /// # Returns
    ///
    /// The service, or why it was rejected.
    fn service(name: &str, privileges: &str) -> Result<ServiceSpec, SpecError> {
        let text = format!("exec = [\"/bin/true\", \"-r\"]\nuser = \"root\"\nrestart = \"never\"\n{privileges}");
        parse_service(name, &text)
    }

    #[test]
    fn t4_a_service_has_no_privileges_unless_it_lists_them() {
        let privileges = service("example", "").unwrap().privileges;
        assert_eq!(privileges, Privileges::default());
        assert_eq!(privileges.capabilities, 0);
        assert!(!privileges.modem_socket && privileges.write_paths.is_none());
    }

    /// The numbers are from the kernel's `linux/capability.h`.
    #[test]
    fn t4_capabilities_have_the_kernels_numbers() {
        let bits = |names: &str| {
            let privileges = service("example", &format!("capabilities = [{names}]"));
            privileges.unwrap().privileges.capabilities
        };
        assert_eq!(bits("\"chown\""), 1);
        assert_eq!(bits("\"net_admin\", \"net_raw\""), 1 << 12 | 1 << 13);
        assert_eq!(bits("\"sys_module\""), 1 << 16);
        assert_eq!(bits("\"sys_admin\""), 1 << 21);
        assert_eq!(bits("\"sys_time\""), 1 << 25);
        assert_eq!(bits("\"checkpoint_restore\""), 1 << 40);
        assert_eq!(bits("\"all\""), (1 << 41) - 1);
        assert_eq!(bits(""), 0);
    }

    #[test]
    fn t4_all_capabilities_are_recognised() {
        let has_all = |names: &str| {
            let privileges = service("example", &format!("capabilities = [{names}]"));
            privileges.unwrap().privileges.has_all_capabilities()
        };
        assert!(has_all("\"all\""));
        assert!(!has_all("\"sys_admin\""));

        // Listing them one by one is the same thing.
        let every = CAPABILITIES.map(|name| format!("{name:?}")).join(", ");
        assert!(has_all(&every));
    }

    #[test]
    fn t4_bad_privileges_are_rejected() {
        for bad in [
            "capabilities = [\"CAP_SYS_ADMIN\"]",
            "capabilities = [\"root\"]",
            "capabilities = [\"all\", \"chown\"]",
            "capabilities = [\"chown\", \"chown\"]",
            "write_paths = [\"run\"]",
            "write_paths = [\"/\"]",
            "write_paths = [\"/run/../etc\"]",
            "write_paths = [\"\"]",
        ] {
            assert!(
                matches!(service("example", bad), Err(SpecError::InvalidPrivileges(_))),
                "{bad} should be rejected"
            );
        }

        let many = format!("write_paths = [{}]", "\"/run\", ".repeat(17));
        assert!(service("example", &many).is_err());
        assert!(matches!(
            service("example", "modem_socket = 1"),
            Err(SpecError::Syntax(_))
        ));
    }

    /// Apps have the launcher's limits, and an SSH session has sshd's.
    #[test]
    fn t17_apps_and_shells_can_not_get_a_modem_socket() {
        assert!(
            service("example", "modem_socket = true")
                .unwrap()
                .privileges
                .modem_socket
        );

        for name in ["launcher", "sshd"] {
            assert!(service(name, "modem_socket = true").is_err());
            assert!(service(name, "").is_ok());
        }
    }

    #[test]
    fn t4_a_network_service_with_root_must_list_its_folders() {
        for name in NETWORK_SERVICES {
            assert!(service(name, "").is_err(), "{name}");
            assert!(service(name, "write_paths = [\"/run/example\"]").is_ok(), "{name}");
            // An empty list means that it may write nowhere.
            assert!(service(name, "write_paths = []").is_ok(), "{name}");

            let own_user = "exec = [\"/bin/true\", \"-r\"]\nuser = \"example\"\nrestart = \"never\"";
            assert!(parse_service(name, own_user).is_ok(), "{name}");
        }
    }
}
