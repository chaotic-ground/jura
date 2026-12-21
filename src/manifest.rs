//! `Jura.toml`: a package's version and the dependencies it asks for.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use semver::Version;
use serde::Deserialize;

/// The manifest's file name.
pub const FILE_NAME: &str = "Jura.toml";

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    #[error("cannot read {}", path.display())]
    Read {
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
    #[error("{}: `{name}` is not a package name", path.display())]
    #[diagnostic(help(
        "name a package as host/owner/repository, such as github.com/lens0021/amber-snippets"
    ))]
    Name { path: PathBuf, name: String },
    #[error("{}: `{name}` names more than one of branch, tag and rev", path.display())]
    Ref { path: PathBuf, name: String },
}

/// A package's name: the host, owner and repository its source is fetched from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(String);

impl Name {
    /// Parses `host/owner/repository`, the form imports use.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('/').collect();
        let valid = parts.len() == 3
            && parts[0].contains('.')
            && parts
                .iter()
                .all(|part| !part.is_empty() && *part != "." && *part != "..");
        valid.then(|| Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The URL git fetches the package from.
    #[must_use]
    pub fn url(&self) -> String {
        format!("https://{}", self.0)
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Which revision of a package is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitRef {
    /// A bare string: a branch or a tag, whichever the repository has.
    Named(String),
    Branch(String),
    Tag(String),
    /// A commit, in full or abbreviated.
    Rev(String),
}

impl fmt::Display for GitRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => f.write_str(name),
            Self::Branch(name) => write!(f, "branch {name}"),
            Self::Tag(name) => write!(f, "tag {name}"),
            Self::Rev(rev) => write!(f, "rev {rev}"),
        }
    }
}

/// A parsed `Jura.toml`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    /// The version in `[package]`, if the manifest has that table.
    pub version: Option<Version>,
    pub dependencies: BTreeMap<Name, GitRef>,
    pub dev_dependencies: BTreeMap<Name, GitRef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    package: Option<RawPackage>,
    #[serde(default)]
    dependencies: BTreeMap<String, RawRef>,
    #[serde(default, rename = "dev-dependencies")]
    dev_dependencies: BTreeMap<String, RawRef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPackage {
    version: Version,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawRef {
    Named(String),
    Detailed {
        branch: Option<String>,
        tag: Option<String>,
        rev: Option<String>,
    },
}

impl Manifest {
    /// Reads the manifest at `path`.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read or is not a valid manifest.
    pub fn read(path: &Path) -> Result<Self, Error> {
        let text = fs::read_to_string(path).map_err(|source| Error::Read {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text, path)
    }

    /// Parses manifest text; `path` is only used in errors.
    ///
    /// # Errors
    ///
    /// Fails when the text is not a valid manifest.
    pub fn parse(text: &str, path: &Path) -> Result<Self, Error> {
        let raw: Raw = toml::from_str(text).map_err(|source| Error::Parse {
            path: path.to_owned(),
            source,
        })?;
        Ok(Self {
            version: raw.package.map(|package| package.version),
            dependencies: convert(raw.dependencies, path)?,
            dev_dependencies: convert(raw.dev_dependencies, path)?,
        })
    }
}

fn convert(raw: BTreeMap<String, RawRef>, path: &Path) -> Result<BTreeMap<Name, GitRef>, Error> {
    raw.into_iter()
        .map(|(name, raw_ref)| {
            let parsed = Name::parse(&name).ok_or_else(|| Error::Name {
                path: path.to_owned(),
                name: name.clone(),
            })?;
            let git_ref = match raw_ref {
                RawRef::Named(text) => GitRef::Named(text),
                RawRef::Detailed {
                    branch: Some(branch),
                    tag: None,
                    rev: None,
                } => GitRef::Branch(branch),
                RawRef::Detailed {
                    branch: None,
                    tag: Some(tag),
                    rev: None,
                } => GitRef::Tag(tag),
                RawRef::Detailed {
                    branch: None,
                    tag: None,
                    rev: Some(rev),
                } => GitRef::Rev(rev),
                RawRef::Detailed { .. } => {
                    return Err(Error::Ref {
                        path: path.to_owned(),
                        name,
                    });
                }
            };
            Ok((parsed, git_ref))
        })
        .collect()
}

/// Finds the nearest `Jura.toml` in `dir` or one of its ancestors.
#[must_use]
pub fn find(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .map(|ancestor| ancestor.join(FILE_NAME))
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> Name {
        Name::parse(text).unwrap()
    }

    #[test]
    fn reads_every_form() {
        let manifest = Manifest::parse(
            r#"
[dependencies]
"github.com/lens0021/amber-snippets" = "main"
"github.com/a/b" = { tag = "v1.0.0" }
"github.com/a/c" = { branch = "dev" }
"github.com/a/d" = { rev = "3f2a1c9" }

[dev-dependencies]
"github.com/lens0021/testchamber" = "main"
"#,
            Path::new(FILE_NAME),
        )
        .unwrap();
        let deps = &manifest.dependencies;
        assert_eq!(
            deps[&name("github.com/lens0021/amber-snippets")],
            GitRef::Named("main".into())
        );
        assert_eq!(deps[&name("github.com/a/b")], GitRef::Tag("v1.0.0".into()));
        assert_eq!(deps[&name("github.com/a/c")], GitRef::Branch("dev".into()));
        assert_eq!(deps[&name("github.com/a/d")], GitRef::Rev("3f2a1c9".into()));
        assert_eq!(manifest.dev_dependencies.len(), 1);
    }

    #[test]
    fn empty_manifest() {
        let manifest = Manifest::parse("", Path::new(FILE_NAME)).unwrap();
        assert_eq!(manifest, Manifest::default());
    }

    #[test]
    fn reads_the_version() {
        let text = "[package]\nversion = \"1.2.3-rc.1\"\n";
        let manifest = Manifest::parse(text, Path::new(FILE_NAME)).unwrap();
        assert_eq!(manifest.version, Some("1.2.3-rc.1".parse().unwrap()));
    }

    #[test]
    fn rejects_bad_package_tables() {
        for bad in ["", "version = \"1.2\"", "version = \"1.2.3\"\nnmae = \"x\""] {
            let text = format!("[package]\n{bad}\n");
            let error = Manifest::parse(&text, Path::new(FILE_NAME)).unwrap_err();
            assert!(matches!(error, Error::Parse { .. }), "{bad}");
        }
    }

    #[test]
    fn rejects_bad_names() {
        for bad in [
            "lens0021/amber-snippets",
            "github.com/a",
            "github.com/a/../b",
            "x/y/z",
        ] {
            let text = format!("[dependencies]\n\"{bad}\" = \"main\"\n");
            let error = Manifest::parse(&text, Path::new(FILE_NAME)).unwrap_err();
            assert!(matches!(error, Error::Name { .. }), "{bad}");
        }
    }

    #[test]
    fn rejects_two_refs() {
        let text = "[dependencies]\n\"github.com/a/b\" = { tag = \"v1\", rev = \"abc\" }\n";
        let error = Manifest::parse(text, Path::new(FILE_NAME)).unwrap_err();
        assert!(matches!(error, Error::Ref { .. }));
    }

    #[test]
    fn finds_the_nearest_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("a/b");
        fs::create_dir_all(&nested).unwrap();
        assert_eq!(find(&nested), None);
        fs::write(dir.path().join(FILE_NAME), "").unwrap();
        assert_eq!(find(&nested), Some(dir.path().join(FILE_NAME)));
        fs::write(dir.path().join("a").join(FILE_NAME), "").unwrap();
        assert_eq!(find(&nested), Some(dir.path().join("a").join(FILE_NAME)));
    }
}
