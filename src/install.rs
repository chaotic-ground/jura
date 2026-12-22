//! `jura install`: resolve, lock, vendor and link.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::convert::{self, Packages};
use crate::imports::VENDOR_DIR;
use crate::link::{self, Mode};
use crate::lock::{self, Lockfile};
use crate::manifest::{self, Manifest, Name};
use crate::package;
use crate::resolve::{self, Update};
use crate::source::Source;

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    #[error("no {} in {} or above it", manifest::FILE_NAME, start.display())]
    #[diagnostic(help("create one with a [dependencies] table"))]
    NoManifest { start: PathBuf },
    #[error(transparent)]
    #[diagnostic(transparent)]
    Manifest(#[from] manifest::Error),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Lock(#[from] lock::Error),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Resolve(#[from] resolve::Error),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Link(#[from] link::Error),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Convert(#[from] convert::Error),
    #[error("{} is missing or out of date", lock::FILE_NAME)]
    #[diagnostic(help("run `jura install` without --locked and commit the lockfile"))]
    Locked,
    #[error("more than one revision of {}", .0.join(", "))]
    #[diagnostic(help("align the refs these packages are required at, or drop --strict"))]
    Duplicates(Vec<String>),
    #[error("cannot write {}", path.display())]
    Module {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot clean up {}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// How `jura install` behaves.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Fail instead of writing a lockfile that differs from the one on disk.
    pub locked: bool,
    /// Fail when a package resolves to more than one revision.
    pub strict: bool,
    pub mode: Mode,
    pub update: Update,
}

/// What an install did.
#[derive(Debug)]
pub struct Report {
    pub root: PathBuf,
    pub lockfile_written: bool,
    pub packages: usize,
    pub links: usize,
    pub duplicates: BTreeMap<Name, BTreeSet<String>>,
    /// The packages converted for the project's Amber, with the versions from and to.
    pub converted: BTreeMap<Name, (String, String)>,
    /// With `[abway]` enabled, the packages whose Amber version is not known.
    pub unknown_amber: BTreeSet<Name>,
}

/// Installs the dependencies of the project whose `Jura.toml` is at or above `start`.
///
/// # Errors
///
/// Fails when there is no manifest, or resolving, locking or linking fails.
pub fn run(start: &Path, options: &Options, source: &mut dyn Source) -> Result<Report, Error> {
    let start = fs::canonicalize(start).unwrap_or_else(|_| start.to_owned());
    let manifest_path = manifest::find(&start).ok_or(Error::NoManifest {
        start: start.clone(),
    })?;
    let root = manifest_path.parent().unwrap_or(&start).to_owned();
    let manifest = Manifest::read(&manifest_path)?;
    let lock_path = root.join(lock::FILE_NAME);
    let previous = Lockfile::read(&lock_path)?;
    let vendor = root.join(VENDOR_DIR);
    let skip = link::read_registry(&root, &vendor)?;

    let resolution = resolve::resolve(
        &manifest,
        true,
        previous.as_ref(),
        &options.update,
        source,
        &vendor,
        &skip,
    )?;
    if options.strict && !resolution.duplicates.is_empty() {
        let names = resolution
            .duplicates
            .keys()
            .map(ToString::to_string)
            .collect();
        return Err(Error::Duplicates(names));
    }
    let changed = previous
        .as_ref()
        .is_none_or(|old| old.to_text() != resolution.lockfile.to_text());
    if changed && options.locked {
        return Err(Error::Locked);
    }
    if changed {
        resolution.lockfile.write(&lock_path)?;
    }

    write_modules(&root, &manifest, &vendor, &resolution.lockfile)?;
    let mut packages = Packages::fetched(&vendor, &resolution.lockfile);
    if manifest.abway.enabled {
        packages.convert(&root, &manifest, &skip)?;
    }
    let plan = link::plan(
        &root,
        &packages,
        &resolution.roots,
        &resolution.lockfile,
        &skip,
    )?;
    link::apply(&root, &vendor, &plan, options.mode)?;
    prune_vendor(&vendor, &resolution.lockfile, &packages)?;
    Ok(Report {
        root,
        lockfile_written: changed,
        packages: resolution.lockfile.packages.len(),
        links: plan.len(),
        duplicates: resolution.duplicates,
        converted: packages.converted,
        unknown_amber: packages.unknown,
    })
}

/// Writes the module with the version of the project, and of every package, into each of them.
fn write_modules(
    root: &Path,
    manifest: &Manifest,
    vendor: &Path,
    lockfile: &Lockfile,
) -> Result<(), Error> {
    let write = |dir: &Path, manifest: &Manifest| {
        package::write_module(dir, manifest.version.as_ref()).map_err(|source| Error::Module {
            path: package::module_path(dir),
            source,
        })
    };
    write(root, manifest)?;
    for package in &lockfile.packages {
        let Some(name) = Name::parse(&package.name) else {
            continue;
        };
        let dir = resolve::package_dir(vendor, &name, &package.rev);
        let path = dir.join(manifest::FILE_NAME);
        let manifest = if path.is_file() {
            Manifest::read(&path)?
        } else {
            Manifest::default()
        };
        write(&dir, &manifest)?;
    }
    Ok(())
}

/// Removes package revisions the lockfile no longer has, and converted copies no longer used,
/// from the vendor directory.
fn prune_vendor(vendor: &Path, lockfile: &Lockfile, packages: &Packages) -> Result<(), Error> {
    if !vendor.is_dir() {
        return Ok(());
    }
    let keep: BTreeSet<PathBuf> = lockfile
        .packages
        .iter()
        .filter_map(|p| Name::parse(&p.name).map(|n| resolve::package_dir(vendor, &n, &p.rev)))
        .chain(packages.dirs().map(Path::to_owned))
        .collect();
    let io = |path: &Path| {
        let path = path.to_owned();
        move |source| Error::Io { path, source }
    };
    // host/owner/repository/revision
    for host in subdirs(vendor).map_err(io(vendor))? {
        for owner in subdirs(&host).map_err(io(&host))? {
            for repo in subdirs(&owner).map_err(io(&owner))? {
                for rev in subdirs(&repo).map_err(io(&repo))? {
                    if !keep.contains(&rev) {
                        fs::remove_dir_all(&rev).map_err(io(&rev))?;
                    }
                }
                let _ = fs::remove_dir(&repo);
            }
            let _ = fs::remove_dir(&owner);
        }
        let _ = fs::remove_dir(&host);
    }
    Ok(())
}

fn subdirs(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            dirs.push(entry.path());
        }
    }
    Ok(dirs)
}
