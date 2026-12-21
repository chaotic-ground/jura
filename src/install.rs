//! `jura install`: resolve, lock, vendor and link.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::imports::VENDOR_DIR;
use crate::link::{self, Mode};
use crate::lock::{self, Lockfile};
use crate::manifest::{self, Manifest, Name};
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
    #[error("{} is missing or out of date", lock::FILE_NAME)]
    #[diagnostic(help("run `jura install` without --locked and commit the lockfile"))]
    Locked,
    #[error("more than one revision of {}", .0.join(", "))]
    #[diagnostic(help("align the refs these packages are required at, or drop --strict"))]
    Duplicates(Vec<String>),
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

    let plan = link::plan(
        &root,
        &vendor,
        &resolution.roots,
        &resolution.lockfile,
        &skip,
    )?;
    link::apply(&root, &vendor, &plan, options.mode)?;
    prune_vendor(&vendor, &resolution.lockfile)?;
    Ok(Report {
        root,
        lockfile_written: changed,
        packages: resolution.lockfile.packages.len(),
        links: plan.len(),
        duplicates: resolution.duplicates,
    })
}

/// Removes package revisions the lockfile no longer has from the vendor directory.
fn prune_vendor(vendor: &Path, lockfile: &Lockfile) -> Result<(), Error> {
    if !vendor.is_dir() {
        return Ok(());
    }
    let keep: BTreeSet<PathBuf> = lockfile
        .packages
        .iter()
        .filter_map(|p| Name::parse(&p.name).map(|n| resolve::package_dir(vendor, &n, &p.rev)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::Package;

    #[test]
    fn prunes_revisions_the_lockfile_lacks() {
        let dir = tempfile::tempdir().unwrap();
        let vendor = dir.path().join(VENDOR_DIR);
        let kept = vendor.join("github.com/a/a/1111");
        let stale = vendor.join("github.com/a/a/2222");
        let gone = vendor.join("example.org/b/b/3333");
        for path in [&kept, &stale, &gone] {
            fs::create_dir_all(path).unwrap();
            fs::write(path.join("main.ab"), "").unwrap();
        }
        let lockfile = Lockfile {
            packages: vec![Package {
                name: "github.com/a/a".into(),
                rev: "1111".into(),
                requested: "main".into(),
                checksum: None,
                dependencies: Vec::new(),
            }],
            ..Lockfile::default()
        };
        prune_vendor(&vendor, &lockfile).unwrap();
        assert!(kept.join("main.ab").is_file());
        assert!(!stale.exists());
        assert!(!vendor.join("example.org").exists());
    }

    #[test]
    fn pruning_without_a_vendor_directory_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        prune_vendor(&dir.path().join(VENDOR_DIR), &Lockfile::default()).unwrap();
    }
}
