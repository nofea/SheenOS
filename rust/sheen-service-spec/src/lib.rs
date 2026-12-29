//! Definitions of the services and apps that SheenOS runs.
//!
//! Each one is described by one TOML file. The file stem is the service's name
//! or the app's ID, so it is written in exactly one place. A service:
//!
//! ```toml
//! exec = ["/usr/sbin/dropbear", "-F", "-E", "-s"]
//! user = "root"
//! after = ["usb-gadget"]
//! restart = "always"
//! ```
//!
//! An app on the home screen (decision 36):
//!
//! ```toml
//! name = "Touch test"
//! exec = ["/usr/bin/sheen-test-app"]
//! ```

mod app;
mod load;
mod order;
mod privileges;
mod spec;

pub use app::{parse_app, AppSpec, APPS_DIR};
pub use load::{load_dir, Loaded};
pub use order::{start_order, OrderError};
pub use privileges::Privileges;
pub use spec::{parse_service, GroupName, RestartPolicy, ServiceName, ServiceSpec, SpecError, UserName};
