//! `jura init`: keep what Jura creates out of git.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Lines `jura init` makes sure `.gitignore` has: the vendor directory and the links into it.
pub const IGNORED: [&str; 2] = ["/.jurassic_park/", "**/github.com"];

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
#[error("cannot update {}", path.display())]
pub struct Error {
    path: PathBuf,
    #[source]
    source: io::Error,
}

/// Appends each line of [`IGNORED`] that `.gitignore` in `dir` lacks, creating the file if needed.
///
/// # Errors
///
/// Fails when `.gitignore` cannot be read or written.
pub fn run(dir: &Path) -> Result<(), Error> {
    let path = dir.join(".gitignore");
    let wrap = |source| Error {
        path: path.clone(),
        source,
    };
    let current = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(wrap(error)),
    };
    let missing: Vec<&str> = IGNORED
        .into_iter()
        .filter(|line| !current.lines().any(|existing| existing.trim() == *line))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let mut text = current;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for line in missing {
        text.push_str(line);
        text.push('\n');
    }
    fs::write(&path, text).map_err(wrap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_gitignore() {
        let dir = tempfile::tempdir().unwrap();
        run(dir.path()).unwrap();
        let text = fs::read_to_string(dir.path().join(".gitignore")).unwrap();
        assert_eq!(text, "/.jurassic_park/\n**/github.com\n");
    }

    #[test]
    fn appends_only_missing_lines() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(".gitignore"), "/target\n**/github.com").unwrap();
        run(dir.path()).unwrap();
        run(dir.path()).unwrap();
        let text = fs::read_to_string(dir.path().join(".gitignore")).unwrap();
        assert_eq!(text, "/target\n**/github.com\n/.jurassic_park/\n");
    }
}
