//! Amber resolves `import … from "github.com/o/r/f.ab"` against the importing file's directory,
//! so Jura puts a `github.com/o/r` link there, pointing at the package in the vendor.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::imports::{self, PackageImport};
use crate::lock::Lockfile;
use crate::manifest::Name;
use crate::resolve::package_dir;

/// The file, in the vendor directory, that lists the links Jura made, one per line, relative to
/// the project root.
pub const REGISTRY: &str = "links";

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    #[error(transparent)]
    #[diagnostic(transparent)]
    Imports(#[from] imports::Error),
    #[error("{}:{line} imports {package}, which {owner} does not depend on", file.display())]
    #[diagnostic(help("add {package} to the [dependencies] of {owner}"))]
    Undeclared {
        file: PathBuf,
        line: usize,
        package: Name,
        owner: String,
    },
    #[error("{}:{line} imports {package}/{path}, which is not in {package} at {rev}", file.display())]
    MissingFile {
        file: PathBuf,
        line: usize,
        package: Name,
        path: String,
        rev: String,
    },
    #[error("cannot update {}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// How a link is made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// A relative symlink on Unix, a directory junction on Windows.
    #[default]
    Link,
    /// A copy of the package's files, for systems or tools that do not follow links.
    Copy,
}

/// Each link to make, from its path to the package directory it stands for.
pub type Plan = BTreeMap<PathBuf, PathBuf>;

/// The links the project and every locked package need; `previous` lists last run's links.
///
/// # Errors
///
/// Fails when an Amber file cannot be read or imports an undeclared package or a missing file.
pub fn plan(
    root: &Path,
    vendor: &Path,
    roots: &BTreeMap<Name, String>,
    lockfile: &Lockfile,
    previous: &BTreeSet<PathBuf>,
) -> Result<Plan, Error> {
    let mut plan = Plan::new();
    let ctx = Context { vendor, previous };
    ctx.add_files(&mut plan, root, roots, "Jura.toml")?;
    for package in &lockfile.packages {
        let Some(name) = Name::parse(&package.name) else {
            continue;
        };
        let deps: BTreeMap<Name, String> = package
            .dependencies
            .iter()
            .filter_map(|dep| {
                let (dep_name, rev) = dep.rsplit_once('@')?;
                Some((Name::parse(dep_name)?, rev.to_owned()))
            })
            .collect();
        let dir = package_dir(vendor, &name, &package.rev);
        let owner = format!("{name} at {}", short(&package.rev));
        ctx.add_files(&mut plan, &dir, &deps, &owner)?;
    }
    Ok(plan)
}

fn short(rev: &str) -> &str {
    rev.get(..12).unwrap_or(rev)
}

/// What every directory's links are worked out against.
struct Context<'a> {
    vendor: &'a Path,
    /// Links from the previous run, whose files (copies) are not the project's own.
    previous: &'a BTreeSet<PathBuf>,
}

impl Context<'_> {
    fn add_files(
        &self,
        plan: &mut Plan,
        dir: &Path,
        deps: &BTreeMap<Name, String>,
        owner: &str,
    ) -> Result<(), Error> {
        let vendor = self.vendor;
        let files = imports::amber_files(dir)?
            .into_iter()
            .filter(|file| !self.previous.iter().any(|link| file.starts_with(link)));
        for file in files {
            for PackageImport {
                package,
                file: path,
                line,
            } in imports::package_imports_in(&file)?
            {
                let Some(rev) = deps.get(&package) else {
                    return Err(Error::Undeclared {
                        file,
                        line,
                        package,
                        owner: owner.to_owned(),
                    });
                };
                let target = package_dir(vendor, &package, rev);
                if !target.join(&path).is_file() {
                    return Err(Error::MissingFile {
                        file,
                        line,
                        package,
                        path,
                        rev: short(rev).to_owned(),
                    });
                }
                let parent = file.parent().unwrap_or(dir);
                plan.insert(parent.join(package.as_str()), target);
            }
        }
        Ok(())
    }
}

/// Reads the links a previous run made, as absolute paths.
///
/// # Errors
///
/// Fails when the registry exists but cannot be read.
pub fn read_registry(root: &Path, vendor: &Path) -> Result<BTreeSet<PathBuf>, Error> {
    let path = vendor.join(REGISTRY);
    match fs::read_to_string(&path) {
        Ok(text) => Ok(text
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| root.join(line))
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(source) => Err(Error::Io { path, source }),
    }
}

/// Makes the links in `plan`, removes earlier ones it no longer has, and records the new set.
///
/// # Errors
///
/// Fails when a link cannot be made or removed.
pub fn apply(root: &Path, vendor: &Path, plan: &Plan, mode: Mode) -> Result<(), Error> {
    let previous = read_registry(root, vendor)?;
    for stale in previous.iter().filter(|link| !plan.contains_key(*link)) {
        remove(stale).map_err(|source| Error::Io {
            path: stale.clone(),
            source,
        })?;
        prune_empty_parents(stale, root);
    }
    // Links inside packages first, so a copy of a package carries its own links.
    let (inner, outer): (Vec<_>, Vec<_>) =
        plan.iter().partition(|(link, _)| link.starts_with(vendor));
    for (link, target) in inner.into_iter().chain(outer) {
        make(link, target, mode).map_err(|source| Error::Io {
            path: link.clone(),
            source,
        })?;
    }
    let mut text = String::new();
    for link in plan.keys() {
        let relative = link.strip_prefix(root).unwrap_or(link);
        text.push_str(&relative.to_string_lossy().replace('\\', "/"));
        text.push('\n');
    }
    let path = vendor.join(REGISTRY);
    fs::create_dir_all(vendor)
        .and_then(|()| fs::write(&path, text))
        .map_err(|source| Error::Io { path, source })
}

fn make(link: &Path, target: &Path, mode: Mode) -> io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(link) {
        let current = fs::read_link(link).ok();
        let wanted = relative_target(link, target);
        if mode == Mode::Link && meta.file_type().is_symlink() && current == Some(wanted) {
            return Ok(());
        }
        remove(link)?;
    }
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent)?;
    }
    match mode {
        Mode::Link => make_link(link, target),
        Mode::Copy => copy_dir(target, link),
    }
}

fn relative_target(link: &Path, target: &Path) -> PathBuf {
    link.parent()
        .and_then(|parent| pathdiff::diff_paths(target, parent))
        .unwrap_or_else(|| target.to_owned())
}

#[cfg(unix)]
fn make_link(link: &Path, target: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(relative_target(link, target), link)
}

#[cfg(windows)]
fn make_link(link: &Path, target: &Path) -> io::Result<()> {
    junction::create(target, link)
}

#[cfg(not(any(unix, windows)))]
fn make_link(link: &Path, target: &Path) -> io::Result<()> {
    copy_dir(target, link)
}

/// Removes a link, junction or copied directory; anything else is left alone.
fn remove(path: &Path) -> io::Result<()> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        // A Windows junction or directory symlink is removed as a directory.
        fs::remove_file(path).or_else(|_| fs::remove_dir(path))
    } else if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        Ok(())
    }
}

fn prune_empty_parents(link: &Path, root: &Path) {
    let mut dir = link.parent();
    while let Some(current) = dir {
        if current == root || !current.starts_with(root) || fs::remove_dir(current).is_err() {
            break;
        }
        dir = current.parent();
    }
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}
