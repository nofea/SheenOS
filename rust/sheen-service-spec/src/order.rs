//! Start ordering for a set of services.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::{ServiceName, ServiceSpec};

/// Why a set of services cannot be ordered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderError {
    /// Two services share a name.
    Duplicate(ServiceName),
    /// A service lists a dependency that does not exist.
    UnknownDependency {
        /// The service with the bad `after` entry.
        service: ServiceName,
        /// The missing dependency.
        missing: ServiceName,
    },
    /// The listed services depend on each other in a loop.
    Cycle(Vec<ServiceName>),
}

impl fmt::Display for OrderError {
    /// Writes a one-line, log-friendly description.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination formatter.
    ///
    /// # Returns
    ///
    /// The formatter's result.
    ///
    /// # Errors
    ///
    /// Propagates formatter errors.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(name) => write!(f, "service {name} is defined twice"),
            Self::UnknownDependency { service, missing } => {
                write!(f, "service {service} is after unknown service {missing}")
            }
            Self::Cycle(names) => {
                let names: Vec<&str> = names.iter().map(ServiceName::as_str).collect();
                write!(f, "dependency cycle among: {}", names.join(", "))
            }
        }
    }
}

impl std::error::Error for OrderError {}

/// Orders services so each starts after everything in its `after` list.
///
/// Ties are broken by name, so the same set of files always starts in the
/// same order and boot logs can be compared between builds.
///
/// # Arguments
///
/// * `specs` - Every service to start.
///
/// # Returns
///
/// The services in a valid start order.
///
/// # Errors
///
/// Returns `OrderError` for duplicate names, unknown dependencies or cycles.
pub fn start_order(specs: &[ServiceSpec]) -> Result<Vec<&ServiceSpec>, OrderError> {
    let by_name = index_by_name(specs)?;
    let mut waiting_on: BTreeMap<&ServiceName, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<&ServiceName, Vec<&ServiceName>> = BTreeMap::new();

    for spec in specs {
        waiting_on.insert(&spec.name, spec.after.len());

        for dep in &spec.after {
            if !by_name.contains_key(dep) {
                return Err(OrderError::UnknownDependency {
                    service: spec.name.clone(),
                    missing: dep.clone(),
                });
            }

            dependents.entry(dep).or_default().push(&spec.name);
        }
    }

    // Kahn's algorithm; a BTreeSet as the ready queue gives the name tie-break.
    let mut ready: BTreeSet<&ServiceName> = waiting_on
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(name, _)| *name)
        .collect();
    let mut ordered = Vec::with_capacity(specs.len());

    while let Some(name) = ready.pop_first() {
        ordered.push(by_name[name]);

        for dependent in dependents.get(name).into_iter().flatten() {
            let count = waiting_on.entry(dependent).or_default();
            *count -= 1;

            if *count == 0 {
                ready.insert(dependent);
            }
        }
    }

    if ordered.len() < specs.len() {
        let stuck = waiting_on
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(name, _)| name.clone());
        return Err(OrderError::Cycle(stuck.collect()));
    }

    Ok(ordered)
}

/// Builds a name lookup and rejects duplicate names.
///
/// # Arguments
///
/// * `specs` - Every service to index.
///
/// # Returns
///
/// A map from service name to its definition.
///
/// # Errors
///
/// Returns `OrderError::Duplicate` for the first repeated name.
fn index_by_name(specs: &[ServiceSpec]) -> Result<BTreeMap<&ServiceName, &ServiceSpec>, OrderError> {
    let mut by_name = BTreeMap::new();

    for spec in specs {
        if by_name.insert(&spec.name, spec).is_some() {
            return Err(OrderError::Duplicate(spec.name.clone()));
        }
    }

    Ok(by_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RestartPolicy, UserName};

    fn service(name: &str, after: &[&str]) -> ServiceSpec {
        ServiceSpec {
            name: ServiceName::new(name).unwrap(),
            exec: vec!["/bin/true".to_owned()],
            user: UserName::new("root").unwrap(),
            runtime_dir_group: None,
            privileges: Default::default(),
            after: after.iter().map(|dep| ServiceName::new(dep).unwrap()).collect(),
            restart: RestartPolicy::Never,
        }
    }

    fn names(ordered: &[&ServiceSpec]) -> Vec<String> {
        ordered.iter().map(|spec| spec.name.to_string()).collect()
    }

    #[test]
    fn dependencies_start_first() {
        let specs = [
            service("sshd", &["usb-gadget"]),
            service("udhcpd", &["usb-gadget"]),
            service("usb-gadget", &[]),
        ];

        let ordered = start_order(&specs).unwrap();

        assert_eq!(names(&ordered), ["usb-gadget", "sshd", "udhcpd"]);
    }

    #[test]
    fn order_is_deterministic_by_name() {
        let specs = [service("c", &[]), service("a", &[]), service("b", &[])];

        assert_eq!(names(&start_order(&specs).unwrap()), ["a", "b", "c"]);
    }

    #[test]
    fn rejects_unknown_dependency() {
        let specs = [service("sshd", &["network"])];

        assert!(matches!(start_order(&specs), Err(OrderError::UnknownDependency { .. })));
    }

    #[test]
    fn rejects_duplicates() {
        let specs = [service("a", &[]), service("a", &[])];

        assert!(matches!(start_order(&specs), Err(OrderError::Duplicate(_))));
    }

    #[test]
    fn reports_cycle_members() {
        let specs = [service("a", &["b"]), service("b", &["a"]), service("c", &[])];

        let Err(OrderError::Cycle(stuck)) = start_order(&specs) else {
            panic!("expected a cycle");
        };

        assert_eq!(stuck.iter().map(ServiceName::as_str).collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn empty_set_is_fine() {
        assert!(start_order(&[]).unwrap().is_empty());
    }
}
