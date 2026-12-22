//! Where packages come from: git repositories, cached as bare clones.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use gix::bstr::ByteSlice;

use crate::manifest::{GitRef, Name};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    #[error("cannot {action} {name}")]
    Git {
        name: Name,
        action: &'static str,
        #[source]
        source: BoxError,
    },
    #[error("{name} has no {git_ref}")]
    NoRef { name: Name, git_ref: GitRef },
    #[error("cannot write {}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Resolves the revisions of packages and writes out their files.
pub trait Source {
    /// The full commit hash `git_ref` points to in `name`.
    ///
    /// # Errors
    ///
    /// Fails when the repository cannot be fetched or has no such ref.
    fn resolve(&mut self, name: &Name, git_ref: &GitRef) -> Result<String, Error>;

    /// Writes the files of `name` at commit `rev` into `dest`, which must not exist.
    ///
    /// # Errors
    ///
    /// Fails when the commit cannot be fetched or the files cannot be written.
    fn export(&mut self, name: &Name, rev: &str, dest: &Path) -> Result<(), Error>;
}

/// A [`Source`] that fetches with gix into bare clones under a cache directory.
pub struct GitSource {
    cache: PathBuf,
    url: Box<dyn Fn(&Name) -> String>,
    fetched: HashSet<Name>,
}

impl GitSource {
    /// Fetches `https://` plus each package's name.
    #[must_use]
    pub fn new(cache: PathBuf) -> Self {
        Self::with_urls(cache, Name::url)
    }

    /// Fetches each package from the URL `url` gives for it.
    #[must_use]
    pub fn with_urls(cache: PathBuf, url: impl Fn(&Name) -> String + 'static) -> Self {
        Self {
            cache,
            url: Box::new(url),
            fetched: HashSet::new(),
        }
    }

    /// The default cache: `jura/git` in the user's cache directory.
    #[must_use]
    pub fn default_cache() -> Option<PathBuf> {
        dirs::cache_dir().map(|dir| dir.join("jura").join("git"))
    }

    fn open(&self, name: &Name) -> Result<gix::Repository, Error> {
        let path = self.cache.join(format!("{name}.git"));
        let git = |action, source: BoxError| Error::Git {
            name: name.clone(),
            action,
            source,
        };
        if path.exists() {
            gix::open(&path).map_err(|e| git("open the cached clone of", e.into()))
        } else {
            fs::create_dir_all(&path).map_err(|source| Error::Io {
                path: path.clone(),
                source,
            })?;
            gix::init_bare(&path).map_err(|e| git("create a cached clone of", e.into()))
        }
    }

    /// Opens the cached clone, fetching it first unless this source already did.
    fn fetched(&mut self, name: &Name) -> Result<gix::Repository, Error> {
        let repo = self.open(name)?;
        if self.fetched.contains(name) {
            return Ok(repo);
        }
        let git = |source: BoxError| Error::Git {
            name: name.clone(),
            action: "fetch",
            source,
        };
        let remote = repo
            .remote_at((self.url)(name).as_str())
            .map_err(|e| git(e.into()))?
            .with_refspecs(
                ["+refs/heads/*:refs/heads/*", "+refs/tags/*:refs/tags/*"],
                gix::remote::Direction::Fetch,
            )
            .map_err(|e| git(e.into()))?;
        let connection = remote
            .connect(gix::remote::Direction::Fetch)
            .map_err(|e| git(e.into()))?;
        #[cfg(target_os = "android")]
        let connection = match crate::android::transport_options(&repo, &(self.url)(name)) {
            Ok(Some(options)) => connection.with_transport_options(options),
            Ok(None) => connection,
            Err(e) => return Err(git(e)),
        };
        connection
            .prepare_fetch(
                gix::progress::Discard,
                gix::remote::ref_map::Options::default(),
            )
            .map_err(|e| git(e.into()))?
            .receive(gix::progress::Discard, &AtomicBool::new(false))
            .map_err(|e| git(e.into()))?;
        self.fetched.insert(name.clone());
        Ok(repo)
    }
}

impl Source for GitSource {
    fn resolve(&mut self, name: &Name, git_ref: &GitRef) -> Result<String, Error> {
        let repo = self.fetched(name)?;
        let candidates: Vec<String> = match git_ref {
            GitRef::Named(n) => vec![format!("refs/heads/{n}"), format!("refs/tags/{n}")],
            GitRef::Branch(n) => vec![format!("refs/heads/{n}")],
            GitRef::Tag(n) => vec![format!("refs/tags/{n}")],
            GitRef::Rev(rev) => vec![rev.clone()],
        };
        let no_ref = || Error::NoRef {
            name: name.clone(),
            git_ref: git_ref.clone(),
        };
        for spec in candidates {
            if let Ok(id) = repo.rev_parse_single(spec.as_bytes().as_bstr()) {
                let commit = id
                    .object()
                    .and_then(gix::Object::peel_to_commit)
                    .map_err(|_| no_ref())?;
                return Ok(commit.id.to_string());
            }
        }
        Err(no_ref())
    }

    fn export(&mut self, name: &Name, rev: &str, dest: &Path) -> Result<(), Error> {
        let mut repo = self.open(name)?;
        let has_commit = |repo: &gix::Repository| {
            gix::ObjectId::from_hex(rev.as_bytes()).is_ok_and(|id| repo.has_object(id))
        };
        if !has_commit(&repo) {
            repo = self.fetched(name)?;
        }
        let git = |action, source: BoxError| Error::Git {
            name: name.clone(),
            action,
            source,
        };
        let id = gix::ObjectId::from_hex(rev.as_bytes())
            .map_err(|e| git("read the revision of", e.into()))?;
        let tree = repo
            .find_object(id)
            .map_err(|e| git("find the commit of", e.into()))?
            .peel_to_tree()
            .map_err(|e| git("read the files of", e.into()))?;
        let partial = dest.with_extension("partial");
        let _ = fs::remove_dir_all(&partial);
        write_tree(&repo, &tree, &partial).map_err(|e| match e {
            WriteError::Io(path, source) => Error::Io { path, source },
            WriteError::Git(source) => git("read the files of", source),
        })?;
        fs::rename(&partial, dest).map_err(|source| Error::Io {
            path: dest.to_owned(),
            source,
        })
    }
}

enum WriteError {
    Io(PathBuf, io::Error),
    Git(BoxError),
}

fn write_tree(repo: &gix::Repository, tree: &gix::Tree<'_>, dir: &Path) -> Result<(), WriteError> {
    let io = |path: &Path| {
        let path = path.to_owned();
        move |source| WriteError::Io(path, source)
    };
    fs::create_dir_all(dir).map_err(io(dir))?;
    for entry in tree.iter() {
        let entry = entry.map_err(|e| WriteError::Git(e.into()))?;
        let path = dir.join(entry.filename().to_str_lossy().as_ref());
        let mode = entry.mode();
        if mode.is_tree() {
            let subtree = repo
                .find_tree(entry.oid())
                .map_err(|e| WriteError::Git(e.into()))?;
            write_tree(repo, &subtree, &path)?;
        } else if mode.is_blob() || mode.is_link() {
            let blob = repo
                .find_blob(entry.oid())
                .map_err(|e| WriteError::Git(e.into()))?;
            if mode.is_link() {
                write_link(&blob.data, &path).map_err(io(&path))?;
            } else {
                fs::write(&path, &blob.data).map_err(io(&path))?;
                if mode.is_executable() {
                    make_executable(&path).map_err(io(&path))?;
                }
            }
        }
        // Submodules (commit entries) are not fetched.
    }
    Ok(())
}

#[cfg(unix)]
fn write_link(target: &[u8], path: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target.to_str_lossy().as_ref(), path)
}

#[cfg(not(unix))]
fn write_link(target: &[u8], path: &Path) -> io::Result<()> {
    fs::write(path, target)
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> io::Result<()> {
    Ok(())
}
