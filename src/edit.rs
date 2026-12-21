//! `jura add` and `jura remove`: changing `Jura.toml` without disturbing its formatting.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use toml_edit::{DocumentMut, InlineTable, Item, Table, value};

use crate::manifest::{self, GitRef, Name};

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
        source: toml_edit::TomlError,
    },
    #[error("{} has a `{table}` that is not a table", path.display())]
    NotATable { path: PathBuf, table: &'static str },
    #[error("`{0}` is not a package name")]
    #[diagnostic(help(
        "name a package as host/owner/repository@ref, such as github.com/lens0021/amber-snippets@main"
    ))]
    Name(String),
    #[error("`{0}` names no ref")]
    #[diagnostic(help("add @ and a branch, tag or commit, such as {0}@main"))]
    NoRef(String),
    #[error("{name} is not in {}", path.display())]
    NotFound { name: Name, path: PathBuf },
}

/// Which table of the manifest an entry goes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Dependencies,
    DevDependencies,
}

impl Section {
    fn key(self) -> &'static str {
        match self {
            Self::Dependencies => "dependencies",
            Self::DevDependencies => "dev-dependencies",
        }
    }
}

/// Parses `host/owner/repo@ref`; `kind` marks the ref as a branch, tag or commit.
///
/// # Errors
///
/// Fails when the name is invalid or no ref is given.
pub fn parse_spec(spec: &str, kind: Option<fn(String) -> GitRef>) -> Result<(Name, GitRef), Error> {
    let (name, git_ref) = spec
        .rsplit_once('@')
        .ok_or_else(|| Error::NoRef(spec.to_owned()))?;
    let name = Name::parse(name).ok_or_else(|| Error::Name(spec.to_owned()))?;
    if git_ref.is_empty() {
        return Err(Error::NoRef(name.to_string()));
    }
    let git_ref = kind.unwrap_or(GitRef::Named)(git_ref.to_owned());
    Ok((name, git_ref))
}

fn read(path: &Path) -> Result<DocumentMut, Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(Error::Read {
                path: path.to_owned(),
                source,
            });
        }
    };
    text.parse().map_err(|source| Error::Parse {
        path: path.to_owned(),
        source,
    })
}

fn write(path: &Path, document: &DocumentMut) -> Result<(), Error> {
    fs::write(path, document.to_string()).map_err(|source| Error::Write {
        path: path.to_owned(),
        source,
    })
}

/// Adds or replaces `name` in `table` of the manifest at `path`, creating the file if needed.
///
/// # Errors
///
/// Fails when the manifest cannot be read, parsed or written.
pub fn add(path: &Path, table: Section, name: &Name, git_ref: &GitRef) -> Result<(), Error> {
    let mut document = read(path)?;
    let entry = document
        .entry(table.key())
        .or_insert_with(|| Item::Table(Table::new()));
    let Some(deps) = entry.as_table_like_mut() else {
        return Err(Error::NotATable {
            path: path.to_owned(),
            table: table.key(),
        });
    };
    let item = match git_ref {
        GitRef::Named(text) => value(text.as_str()),
        GitRef::Branch(text) => detailed("branch", text),
        GitRef::Tag(text) => detailed("tag", text),
        GitRef::Rev(text) => detailed("rev", text),
    };
    deps.insert(name.as_str(), item);
    write(path, &document)
}

/// An inline table with one key, such as `{ tag = "v1" }`.
fn detailed(key: &str, text: &str) -> Item {
    let mut inline = InlineTable::new();
    inline.insert(key, text.into());
    value(inline)
}

/// Removes `name` from every dependency table of the manifest at `path`.
///
/// # Errors
///
/// Fails when the manifest cannot be read or written, or has no such entry.
pub fn remove(path: &Path, name: &Name) -> Result<(), Error> {
    let mut document = read(path)?;
    let mut found = false;
    for table in [Section::Dependencies, Section::DevDependencies] {
        if let Some(deps) = document
            .get_mut(table.key())
            .and_then(Item::as_table_like_mut)
        {
            found |= deps.remove(name.as_str()).is_some();
        }
    }
    if !found {
        return Err(Error::NotFound {
            name: name.clone(),
            path: path.to_owned(),
        });
    }
    write(path, &document)
}

/// The manifest `jura add` edits: the nearest one at or above `start`, or a new one in `start`.
#[must_use]
pub fn manifest_path(start: &Path) -> PathBuf {
    manifest::find(start).unwrap_or_else(|| start.join(manifest::FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    #[test]
    fn parses_specs() {
        let (name, git_ref) = parse_spec("github.com/a/b@v1.0.0", None).unwrap();
        assert_eq!(name.as_str(), "github.com/a/b");
        assert_eq!(git_ref, GitRef::Named("v1.0.0".into()));
        let (_, git_ref) = parse_spec("github.com/a/b@abc", Some(GitRef::Rev)).unwrap();
        assert_eq!(git_ref, GitRef::Rev("abc".into()));
        assert!(matches!(
            parse_spec("github.com/a/b", None),
            Err(Error::NoRef(_))
        ));
        assert!(matches!(
            parse_spec("github.com/a/b@", None),
            Err(Error::NoRef(_))
        ));
        assert!(matches!(parse_spec("a/b@main", None), Err(Error::Name(_))));
    }

    #[test]
    fn adds_and_removes_keeping_formatting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(manifest::FILE_NAME);
        fs::write(
            &path,
            "# My project\n[dependencies]\n\"github.com/a/a\" = \"main\" # pinned later\n",
        )
        .unwrap();
        let b = Name::parse("github.com/a/b").unwrap();
        add(&path, Section::Dependencies, &b, &GitRef::Tag("v1".into())).unwrap();
        let c = Name::parse("github.com/a/c").unwrap();
        add(
            &path,
            Section::DevDependencies,
            &c,
            &GitRef::Named("dev".into()),
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "# My project\n[dependencies]\n\"github.com/a/a\" = \"main\" # pinned later\n\
             \"github.com/a/b\" = { tag = \"v1\" }\n\n[dev-dependencies]\n\"github.com/a/c\" = \"dev\"\n"
        );
        let manifest = Manifest::read(&path).unwrap();
        assert_eq!(manifest.dependencies[&b], GitRef::Tag("v1".into()));

        remove(&path, &c).unwrap();
        assert!(Manifest::read(&path).unwrap().dev_dependencies.is_empty());
        assert!(matches!(remove(&path, &c), Err(Error::NotFound { .. })));
    }

    #[test]
    fn writes_branches_and_revs_as_inline_tables() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(manifest::FILE_NAME);
        let a = Name::parse("github.com/a/a").unwrap();
        let b = Name::parse("github.com/a/b").unwrap();
        add(
            &path,
            Section::Dependencies,
            &a,
            &GitRef::Branch("dev".into()),
        )
        .unwrap();
        add(&path, Section::Dependencies, &b, &GitRef::Rev("abc".into())).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "[dependencies]\n\"github.com/a/a\" = { branch = \"dev\" }\n\
             \"github.com/a/b\" = { rev = \"abc\" }\n"
        );
        let manifest = Manifest::read(&path).unwrap();
        assert_eq!(manifest.dependencies[&a], GitRef::Branch("dev".into()));
        assert_eq!(manifest.dependencies[&b], GitRef::Rev("abc".into()));
    }

    #[test]
    fn creates_a_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let path = manifest_path(dir.path());
        let a = Name::parse("github.com/a/a").unwrap();
        add(
            &path,
            Section::Dependencies,
            &a,
            &GitRef::Named("main".into()),
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, "[dependencies]\n\"github.com/a/a\" = \"main\"\n");
    }
}
