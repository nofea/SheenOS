//! Parsing and validation of a single app definition.

use serde::Deserialize;

use crate::spec::{is_valid_identifier, validate_exec, SpecError};

/// Directory holding the app files on the phone.
pub const APPS_DIR: &str = "/etc/sheen/apps";

/// Longest displayed name, in characters.
const MAX_LABEL_CHARS: usize = 64;

/// A fully validated app definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSpec {
    /// Unique ID, taken from the file stem. Follows the rule for service names, so
    /// it is safe as a cgroup directory and in log lines.
    pub id: String,
    /// Name shown on the home screen.
    pub name: String,
    /// Program and arguments, run directly without a shell. There is no way to
    /// choose the user: every app runs as the app user (decision 29).
    pub exec: Vec<String>,
}

/// The file's raw shape, before validation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawApp {
    name: String,
    exec: Vec<String>,
}

/// Parses and validates one app file.
///
/// # Arguments
///
/// * `id` - The app's ID, normally the file stem.
/// * `text` - The file's contents.
///
/// # Returns
///
/// The validated app definition.
///
/// # Errors
///
/// Returns a `SpecError` describing the first problem found.
pub fn parse_app(id: &str, text: &str) -> Result<AppSpec, SpecError> {
    if !is_valid_identifier(id) {
        return Err(SpecError::InvalidName(id.to_owned()));
    }

    let raw: RawApp = toml::from_str(text).map_err(|e| SpecError::Syntax(e.message().to_owned()))?;
    validate_exec(&raw.exec)?;

    let blank = raw.name.trim().is_empty();

    if blank || raw.name.chars().count() > MAX_LABEL_CHARS || raw.name.chars().any(char::is_control) {
        return Err(SpecError::InvalidLabel(raw.name));
    }

    Ok(AppSpec {
        id: id.to_owned(),
        name: raw.name,
        exec: raw.exec,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOUCH_TEST: &str = r#"
        name = "Touch test"
        exec = ["/usr/bin/sheen-test-app"]
    "#;

    #[test]
    fn fr22_parses_a_valid_app() {
        let app = parse_app("touch-test", TOUCH_TEST).unwrap();

        assert_eq!(app.id, "touch-test");
        assert_eq!(app.name, "Touch test");
        assert_eq!(app.exec, ["/usr/bin/sheen-test-app"]);
    }

    /// An app file can't ask for another user, or for anything else that isn't supported.
    #[test]
    fn t13_rejects_unknown_and_missing_keys() {
        for bad in [
            &format!("{TOUCH_TEST}\nuser = \"root\""),
            "name = \"x\"",
            "exec = [\"/bin/true\"]",
            "name = 1\nexec = [\"/bin/true\"]",
            "name = \"x\"\nexec = \"/bin/true\"",
        ] {
            assert!(matches!(parse_app("x", bad), Err(SpecError::Syntax(_))), "{bad}");
        }
    }

    #[test]
    fn t13_rejects_a_program_without_a_full_path() {
        for bad in ["[]", "[\"sheen-test-app\"]", "[\"../bin/true\"]"] {
            let text = format!("name = \"x\"\nexec = {bad}");
            assert!(matches!(parse_app("x", &text), Err(SpecError::InvalidExec(_))), "{bad}");
        }
    }

    #[test]
    fn t13_rejects_bad_ids() {
        for bad in ["", "../x", "a/b", "Test", "cgroup.kill", &"a".repeat(33)] {
            assert!(
                matches!(parse_app(bad, TOUCH_TEST), Err(SpecError::InvalidName(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn t11_rejects_bad_displayed_names() {
        for bad in ["", "  ", "a\\nb", &"x".repeat(MAX_LABEL_CHARS + 1)] {
            let text = format!("name = \"{bad}\"\nexec = [\"/bin/true\"]");
            assert!(
                matches!(parse_app("x", &text), Err(SpecError::InvalidLabel(_))),
                "{bad:?}"
            );
        }
    }
}
