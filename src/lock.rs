//! `Jura.lock`: the exact commit of every package in the dependency graph.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The lockfile's file name, kept beside `Jura.toml`.
pub const FILE_NAME: &str = "Jura.lock";

/// The format version this build reads and writes.
pub const VERSION: u32 = 1;

const HEADER: &str = "# Written by Jura; do not edit by hand.\n";

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    #[error("cannot read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot write {}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot parse {}", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("{} has format version {found}; this Jura reads version {VERSION}", path.display())]
    #[diagnostic(help(
        "update Jura, or delete the lockfile and run `jura install` to write it again"
    ))]
    Version { path: PathBuf, found: u32 },
}

/// A parsed `Jura.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lockfile {
    pub version: u32,
    #[serde(default, rename = "package")]
    pub packages: Vec<Package>,
}

impl Default for Lockfile {
    fn default() -> Self {
        Self {
            version: VERSION,
            packages: Vec::new(),
        }
    }
}

/// One revision of one package. A package can appear once per revision in use.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Package {
    /// `host/owner/repository`.
    pub name: String,
    /// The full commit hash.
    pub rev: String,
    /// What a manifest asked for, as written there, so a changed manifest entry is noticed.
    pub requested: String,
    /// `sha256:` and the hex digest of the package's files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
    /// The packages this one depends on, as `name@rev`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
}

impl Lockfile {
    /// Reads the lockfile at `path`, or returns `None` when there is none.
    ///
    /// # Errors
    ///
    /// Fails when the file exists but cannot be read or parsed, or has another format version.
    pub fn read(path: &Path) -> Result<Option<Self>, Error> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(Error::Read {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        let lockfile: Self = toml::from_str(&text).map_err(|source| Error::Parse {
            path: path.to_owned(),
            source,
        })?;
        if lockfile.version != VERSION {
            return Err(Error::Version {
                path: path.to_owned(),
                found: lockfile.version,
            });
        }
        Ok(Some(lockfile))
    }

    /// Serializes the lockfile with its packages and their dependencies sorted, so the same
    /// graph always gives the same text.
    ///
    /// # Panics
    ///
    /// Never: every field is a string, an integer or an array of them.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut sorted = self.clone();
        for package in &mut sorted.packages {
            package.dependencies.sort();
            package.dependencies.dedup();
        }
        sorted.packages.sort();
        sorted.packages.dedup();
        let body = toml::to_string(&sorted).expect("a lockfile always serializes");
        format!("{HEADER}{body}")
    }

    /// Writes the lockfile to `path`.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written.
    pub fn write(&self, path: &Path) -> Result<(), Error> {
        fs::write(path, self.to_text()).map_err(|source| Error::Write {
            path: path.to_owned(),
            source,
        })
    }

    /// Finds the locked revision of `name` that was resolved from `requested`.
    #[must_use]
    pub fn find(&self, name: &str, requested: &str) -> Option<&Package> {
        self.packages
            .iter()
            .find(|package| package.name == name && package.requested == requested)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, rev: &str, dependencies: &[&str]) -> Package {
        Package {
            name: name.into(),
            rev: rev.into(),
            requested: "main".into(),
            checksum: Some("sha256:00".into()),
            dependencies: dependencies.iter().map(ToString::to_string).collect(),
        }
    }

    #[test]
    fn round_trips_in_a_stable_order() {
        let lockfile = Lockfile {
            version: VERSION,
            packages: vec![
                package("github.com/b/b", "2222", &[]),
                package(
                    "github.com/a/a",
                    "1111",
                    &["github.com/b/b@2222", "github.com/b/b@2222"],
                ),
            ],
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        lockfile.write(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            r#"# Written by Jura; do not edit by hand.
version = 1

[[package]]
name = "github.com/a/a"
rev = "1111"
requested = "main"
checksum = "sha256:00"
dependencies = ["github.com/b/b@2222"]

[[package]]
name = "github.com/b/b"
rev = "2222"
requested = "main"
checksum = "sha256:00"
"#
        );
        let read = Lockfile::read(&path).unwrap().unwrap();
        assert_eq!(read.packages.len(), 2);
        assert_eq!(read.find("github.com/b/b", "main").unwrap().rev, "2222");
    }

    #[test]
    fn missing_lockfile_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Lockfile::read(&dir.path().join(FILE_NAME)).unwrap(), None);
    }

    #[test]
    fn rejects_other_versions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        fs::write(&path, "version = 2\n").unwrap();
        assert!(matches!(
            Lockfile::read(&path),
            Err(Error::Version { found: 2, .. })
        ));
    }
}
