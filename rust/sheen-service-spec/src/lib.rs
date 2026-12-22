//! Service definitions for the SheenOS supervisor.
//!
//! A service is described by one TOML file in the services directory. The
//! file stem is the service name, so a name is written in exactly one place.
//!
//! ```toml
//! exec = ["/usr/sbin/dropbear", "-F", "-E", "-s"]
//! user = "root"
//! after = ["usb-gadget"]
//! restart = "always"
//! ```

mod order;
mod spec;

pub use order::{start_order, OrderError};
pub use spec::{parse_service, GroupName, RestartPolicy, ServiceName, ServiceSpec, SpecError, UserName};
