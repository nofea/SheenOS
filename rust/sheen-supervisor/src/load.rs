//! Reading service files from disk.

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use sheen_service_spec::{parse_service, ServiceSpec};

/// Largest service file read, in bytes. Real files are a few hundred bytes.
const MAX_FILE_SIZE: u64 = 64 * 1024;

/// Extension a file must have to be loaded.
const EXTENSION: &str = "toml";

/// The outcome of loading a services directory.
pub struct Loaded {
    /// Services that parsed and validated.
    pub specs: Vec<ServiceSpec>,
    /// One message per file that was rejected.
    pub problems: Vec<String>,
}

/// Loads every `*.toml` file in a directory. A bad file is reported and
/// skipped, so one typo does not hide every other problem.
///
/// # Arguments
///
/// * `dir` - Directory holding the service files.
///
/// # Returns
///
/// The valid services and a list of problems.
///
/// # Errors
///
/// Returns the I/O error if the directory itself cannot be read.
pub fn load_dir(dir: &Path) -> io::Result<Loaded> {
    let mut loaded = Loaded {
        specs: Vec::new(),
        problems: Vec::new(),
    };
    let mut paths: Vec<_> = fs::read_dir(dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    paths.sort();

    for path in paths {
        if path.extension().and_then(|ext| ext.to_str()) != Some(EXTENSION) {
            continue;
        }

        match load_file(&path) {
            Ok(spec) => loaded.specs.push(spec),
            Err(problem) => loaded.problems.push(format!("{}: {problem}", path.display())),
        }
    }

    Ok(loaded)
}

/// Reads and parses one service file, using its stem as the service name.
///
/// # Arguments
///
/// * `path` - The service file.
///
/// # Returns
///
/// The validated service.
///
/// # Errors
///
/// Returns a message if the file is unreadable, too large, not UTF-8, or
/// fails validation.
fn load_file(path: &Path) -> Result<ServiceSpec, String> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("file name is not UTF-8")?;
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut text = String::new();

    // Read one byte past the limit to detect oversized files without
    // trusting the size reported by metadata.
    file.take(MAX_FILE_SIZE + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;

    if text.len() as u64 > MAX_FILE_SIZE {
        return Err(format!("larger than {MAX_FILE_SIZE} bytes"));
    }

    parse_service(stem, &text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sheen-load-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn loads_good_files_and_reports_bad_ones() {
        let dir = temp_dir("mixed");
        fs::write(
            dir.join("good.toml"),
            "exec = [\"/bin/true\"]\nuser = \"root\"\nrestart = \"never\"",
        )
        .unwrap();
        fs::write(dir.join("bad.toml"), "exec = \"oops\"").unwrap();
        fs::write(dir.join("README.md"), "ignored").unwrap();

        let loaded = load_dir(&dir).unwrap();

        assert_eq!(loaded.specs.len(), 1);
        assert_eq!(loaded.specs[0].name.as_str(), "good");
        assert_eq!(loaded.problems.len(), 1);
        assert!(loaded.problems[0].contains("bad.toml"));
    }

    #[test]
    fn rejects_oversized_file() {
        let dir = temp_dir("big");
        fs::write(dir.join("big.toml"), "#".repeat(MAX_FILE_SIZE as usize + 1)).unwrap();

        let loaded = load_dir(&dir).unwrap();

        assert!(loaded.specs.is_empty());
        assert!(loaded.problems[0].contains("larger than"));
    }
}
