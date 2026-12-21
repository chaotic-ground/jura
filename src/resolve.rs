//! Building the dependency graph: from `Jura.toml` through every package's own manifest.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::lock::{self, Lockfile};
use crate::manifest::{self, GitRef, Manifest, Name};
use crate::package;
use crate::source::{self, Source};

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    #[error(transparent)]
    #[diagnostic(transparent)]
    Source(#[from] source::Error),
    #[error(transparent)]
    #[diagnostic(transparent)]
    Manifest(#[from] manifest::Error),
    #[error("cannot read {}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} differs from the files {name} has at {rev}", path.display())]
    #[diagnostic(help("delete the directory and run `jura install` again"))]
    Modified {
        name: Name,
        rev: String,
        path: PathBuf,
    },
}

/// Which packages may move to a newer revision than the lockfile has.
#[derive(Debug, Clone, Default)]
pub enum Update {
    /// Keep every locked revision; resolve only what the lockfile lacks.
    #[default]
    Nothing,
    Everything,
    Only(BTreeSet<Name>),
}

impl Update {
    fn covers(&self, name: &Name) -> bool {
        match self {
            Self::Nothing => false,
            Self::Everything => true,
            Self::Only(names) => names.contains(name),
        }
    }
}

/// The resolved graph.
#[derive(Debug)]
pub struct Resolution {
    pub lockfile: Lockfile,
    /// The revision each of the manifest's own dependencies resolved to.
    pub roots: BTreeMap<Name, String>,
    /// The packages that resolved to more than one revision, with those revisions.
    pub duplicates: BTreeMap<Name, BTreeSet<String>>,
}

/// Where the files of `name` at `rev` are kept under the vendor directory.
#[must_use]
pub fn package_dir(vendor: &Path, name: &Name, rev: &str) -> PathBuf {
    vendor.join(name.as_str()).join(rev)
}

/// `sha256:` and a digest of the path, kind and content of every file under `dir` but `skip` and
/// the module Jura writes.
///
/// # Errors
///
/// Fails when a file cannot be read.
pub fn checksum(dir: &Path, skip: &BTreeSet<PathBuf>) -> io::Result<String> {
    let mut files = Vec::new();
    list(dir, dir, skip, &mut files)?;
    let module = package::module_path(dir);
    files.retain(|file| dir.join(file) != module);
    files.sort();
    let mut hasher = Sha256::new();
    for relative in files {
        let path = dir.join(&relative);
        let meta = fs::symlink_metadata(&path)?;
        let (kind, content) = if meta.file_type().is_symlink() {
            (
                b'l',
                fs::read_link(&path)?
                    .to_string_lossy()
                    .into_owned()
                    .into_bytes(),
            )
        } else {
            (b'f', fs::read(&path)?)
        };
        hasher.update(relative.as_bytes());
        hasher.update([0, kind]);
        hasher.update((content.len() as u64).to_le_bytes());
        hasher.update(&content);
    }
    Ok(format!("sha256:{}", hex::encode(hasher.finalize())))
}

fn list(
    root: &Path,
    dir: &Path,
    skip: &BTreeSet<PathBuf>,
    files: &mut Vec<String>,
) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if skip.contains(&entry.path()) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            list(root, &entry.path(), skip, files)?;
        } else {
            let relative = entry.path().strip_prefix(root).map_or_else(
                |_| entry.path().to_string_lossy().into_owned(),
                |p| p.to_string_lossy().replace('\\', "/"),
            );
            files.push(relative);
        }
    }
    Ok(())
}

struct Resolver<'a> {
    previous: Option<&'a Lockfile>,
    update: &'a Update,
    source: &'a mut dyn Source,
    vendor: &'a Path,
    skip: &'a BTreeSet<PathBuf>,
    revs: HashMap<(Name, String), String>,
    packages: BTreeMap<(Name, String), lock::Package>,
}

/// Resolves the dependency graph of `manifest` into `vendor`; checksums leave out `skip`.
///
/// # Errors
///
/// Fails when a package cannot be fetched or written, or a manifest is invalid.
pub fn resolve(
    manifest: &Manifest,
    dev: bool,
    previous: Option<&Lockfile>,
    update: &Update,
    source: &mut dyn Source,
    vendor: &Path,
    skip: &BTreeSet<PathBuf>,
) -> Result<Resolution, Error> {
    let mut resolver = Resolver {
        previous,
        update,
        source,
        vendor,
        skip,
        revs: HashMap::new(),
        packages: BTreeMap::new(),
    };
    let dev_deps = dev
        .then_some(&manifest.dev_dependencies)
        .into_iter()
        .flatten();
    let mut roots = BTreeMap::new();
    for (name, git_ref) in manifest.dependencies.iter().chain(dev_deps) {
        roots.insert(name.clone(), resolver.package(name, git_ref)?);
    }
    let mut duplicates: BTreeMap<Name, BTreeSet<String>> = BTreeMap::new();
    for (name, rev) in resolver.packages.keys() {
        duplicates
            .entry(name.clone())
            .or_default()
            .insert(rev.clone());
    }
    duplicates.retain(|_, revs| revs.len() > 1);
    Ok(Resolution {
        lockfile: Lockfile {
            version: lock::VERSION,
            packages: resolver.packages.into_values().collect(),
        },
        roots,
        duplicates,
    })
}

impl Resolver<'_> {
    /// Resolves one requested package and, the first time its revision is seen, its own
    /// dependencies. Returns the revision.
    fn package(&mut self, name: &Name, git_ref: &GitRef) -> Result<String, Error> {
        let requested = git_ref.to_string();
        let key = (name.clone(), requested.clone());
        if let Some(rev) = self.revs.get(&key) {
            return Ok(rev.clone());
        }
        let locked = self
            .previous
            .filter(|_| !self.update.covers(name))
            .and_then(|lockfile| lockfile.find(name.as_str(), &requested));
        let rev = match locked {
            Some(package) => package.rev.clone(),
            None => self.source.resolve(name, git_ref)?,
        };
        self.revs.insert(key, rev.clone());
        let id = (name.clone(), rev.clone());
        if self.packages.contains_key(&id) {
            return Ok(rev);
        }

        let dir = package_dir(self.vendor, name, &rev);
        if !dir.exists() {
            if let Some(parent) = dir.parent() {
                fs::create_dir_all(parent).map_err(|source| Error::Io {
                    path: parent.to_owned(),
                    source,
                })?;
            }
            self.source.export(name, &rev, &dir)?;
        }
        let io = |source| Error::Io {
            path: dir.clone(),
            source,
        };
        let sum = checksum(&dir, self.skip).map_err(io)?;
        let expected = locked.and_then(|package| package.checksum.as_ref());
        if expected.is_some_and(|expected| *expected != sum) {
            return Err(Error::Modified {
                name: name.clone(),
                rev,
                path: dir,
            });
        }
        // Inserted before the dependencies so a cycle stops here.
        self.packages.insert(
            id.clone(),
            lock::Package {
                name: name.to_string(),
                rev: rev.clone(),
                requested,
                checksum: Some(sum),
                dependencies: Vec::new(),
            },
        );

        let manifest_path = dir.join(manifest::FILE_NAME);
        let deps = if manifest_path.is_file() {
            Manifest::read(&manifest_path)?.dependencies
        } else {
            BTreeMap::new()
        };
        let mut edges = Vec::new();
        for (dep, dep_ref) in &deps {
            let dep_rev = self.package(dep, dep_ref)?;
            edges.push(format!("{dep}@{dep_rev}"));
        }
        if let Some(package) = self.packages.get_mut(&id) {
            package.dependencies = edges;
        }
        Ok(rev)
    }
}
