//! Converting packages written for an older Amber with abway, into copies beside the originals.
//!
//! The originals stay as fetched, so the checksums in `Jura.lock` keep their meaning.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use abway::Version;

use crate::lock::Lockfile;
use crate::manifest::{self, Manifest, Name};
use crate::resolve::package_dir;

/// The asdf and mise file that names the tools a repository is developed with.
const TOOL_VERSIONS: &str = ".tool-versions";

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    #[error("[abway] is enabled, but the project does not say which Amber it uses")]
    #[diagnostic(help(
        "set `amber` in the [package] table of {}, or add an amber line to {TOOL_VERSIONS}",
        manifest::FILE_NAME
    ))]
    NoTarget,
    #[error("{}: {message}", path.display())]
    Version { path: PathBuf, message: String },
    #[error(transparent)]
    #[diagnostic(transparent)]
    Manifest(#[from] manifest::Error),
    #[error("cannot convert {}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Where each locked package's files are, once those written for an older Amber are converted.
#[derive(Debug, Default)]
pub struct Packages {
    dirs: HashMap<(Name, String), PathBuf>,
    /// The Amber files abway could not convert, by path in the converted copy, with the reasons.
    pub failures: HashMap<PathBuf, String>,
    /// The packages that were converted, with the versions converted from and to.
    pub converted: BTreeMap<Name, (String, String)>,
    /// The packages whose Amber version is not known; they are used as they are.
    pub unknown: BTreeSet<Name>,
}

impl Packages {
    /// Every package of `lockfile` as it was fetched.
    #[must_use]
    pub fn fetched(vendor: &Path, lockfile: &Lockfile) -> Self {
        let dirs = lockfile
            .packages
            .iter()
            .filter_map(|package| {
                let name = Name::parse(&package.name)?;
                let dir = package_dir(vendor, &name, &package.rev);
                Some(((name, package.rev.clone()), dir))
            })
            .collect();
        Self {
            dirs,
            ..Self::default()
        }
    }

    /// The directory imports of `name` at `rev` are to be linked to.
    #[must_use]
    pub fn dir(&self, name: &Name, rev: &str) -> Option<&Path> {
        self.dirs
            .get(&(name.clone(), rev.to_owned()))
            .map(PathBuf::as_path)
    }

    /// Every directory imports are linked to.
    pub fn dirs(&self) -> impl Iterator<Item = &Path> {
        self.dirs.values().map(PathBuf::as_path)
    }

    /// Converts the packages written for an older Amber than the project at `root`; the copies
    /// leave out the paths in `skip`.
    ///
    /// # Errors
    ///
    /// Fails when the project's Amber version is not known, a version `Jura.toml` gives is not
    /// one abway knows, or a file cannot be read or written.
    pub fn convert(
        &mut self,
        root: &Path,
        manifest: &Manifest,
        skip: &BTreeSet<PathBuf>,
    ) -> Result<(), Error> {
        let to = match &manifest.amber {
            Some(text) => Some(parse(text, &root.join(manifest::FILE_NAME))?),
            None => tools_version(root)?,
        }
        .ok_or(Error::NoTarget)?;
        for ((name, _), dir) in &mut self.dirs {
            let from = match manifest.abway.from.get(name) {
                Some(text) => Some(parse(text, &root.join(manifest::FILE_NAME))?),
                None => package_version(dir)?,
            };
            let Some(from) = from else {
                self.unknown.insert(name.clone());
                continue;
            };
            if from >= to {
                continue;
            }
            let copy = converted_dir(dir, to);
            let io = |path: &Path| {
                let path = path.to_owned();
                move |source| Error::Io { path, source }
            };
            // Always written anew: another Jura may convert the same files differently.
            if copy.exists() {
                fs::remove_dir_all(&copy).map_err(io(&copy))?;
            }
            copy_dir(dir, &copy, skip).map_err(io(&copy))?;
            for file in amber_files(&copy).map_err(io(&copy))? {
                let bytes = fs::read(&file).map_err(io(&file))?;
                let raised = match str::from_utf8(&bytes) {
                    Ok(source) => abway::raise(source, from, to).map_err(|errors| {
                        let reasons: Vec<_> = errors.iter().map(ToString::to_string).collect();
                        reasons.join("\n")
                    }),
                    Err(error) => Err(error.to_string()),
                };
                // Reported only if the project reaches the file; a package's tests may not matter.
                match raised {
                    Ok(text) => fs::write(&file, text).map_err(io(&file))?,
                    Err(reasons) => {
                        self.failures.insert(file, reasons);
                    }
                }
            }
            *dir = copy;
            self.converted
                .insert(name.clone(), (from.to_string(), to.to_string()));
        }
        Ok(())
    }
}

/// Beside the original, so a relative path out of the package means the same in both.
fn converted_dir(dir: &Path, to: Version) -> PathBuf {
    let mut name = dir.file_name().unwrap_or_default().to_owned();
    name.push(format!("-amber-{to}"));
    dir.with_file_name(name)
}

/// The Amber version the package at `dir` is written for, from its manifest or `.tool-versions`.
/// One abway does not know is no reason to refuse a package, so it counts as not given.
fn package_version(dir: &Path) -> Result<Option<Version>, Error> {
    let path = dir.join(manifest::FILE_NAME);
    if path.is_file()
        && let Some(text) = Manifest::read(&path)?.amber
    {
        return Ok(text.parse().ok());
    }
    tools_version(dir)
}

/// The Amber version in the `.tool-versions` in `dir`.
fn tools_version(dir: &Path) -> Result<Option<Version>, Error> {
    let path = dir.join(TOOL_VERSIONS);
    match fs::read_to_string(&path) {
        // It may also name `latest` or a path, which say nothing about the version.
        Ok(text) => Ok(amber_line(&text).and_then(|version| version.parse().ok())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Io { path, source }),
    }
}

fn parse(text: &str, path: &Path) -> Result<Version, Error> {
    text.parse().map_err(|message| Error::Version {
        path: path.to_owned(),
        message,
    })
}

/// The version on the `amber` line of a `.tool-versions` file.
fn amber_line(text: &str) -> Option<&str> {
    text.lines().find_map(|line| {
        let mut words = line.split('#').next()?.split_whitespace();
        (words.next()? == "amber").then(|| words.next())?
    })
}

/// Copies the files under `from` but those in `skip`, keeping symlinks as they are.
fn copy_dir(from: &Path, to: &Path, skip: &BTreeSet<PathBuf>) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        if skip.contains(&path) {
            continue;
        }
        let dest = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_dir(&path, &dest, skip)?;
        } else if kind.is_symlink() {
            copy_symlink(&path, &dest)?;
        } else {
            fs::copy(&path, &dest)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn copy_symlink(from: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

/// Elsewhere a package's symlinks are written as plain files, so there is none to keep.
#[cfg(not(unix))]
fn copy_symlink(_: &Path, _: &Path) -> io::Result<()> {
    Ok(())
}

/// Every `.ab` file under `dir`, but not through symlinks.
fn amber_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            files.extend(amber_files(&path)?);
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "ab") {
            files.push(path);
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tool_versions() {
        let text = "# tools\nnodejs 24\namber 0.4.0-alpha 0.3.5-alpha # old\n";
        assert_eq!(amber_line(text), Some("0.4.0-alpha"));
        assert_eq!(amber_line("amber-lsp 0.1.0\n#amber 0.4\namber\n"), None);
    }
}
