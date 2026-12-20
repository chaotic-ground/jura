//! Git repositories on disk for the integration tests.
#![allow(dead_code, reason = "each test binary uses part of it")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use jura::manifest::Name;
use jura::source::GitSource;

pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Commits `files` to the repository at `root/name`, creating it, and returns the commit.
pub fn commit(root: &Path, name: &str, files: &[(&str, &str)]) -> String {
    let dir = root.join(name);
    if !dir.exists() {
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
    }
    for (path, content) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "c"]);
    git(&dir, &["rev-parse", "HEAD"])
}

pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub remotes: PathBuf,
    pub cache: PathBuf,
    pub vendor: PathBuf,
}

impl Fixture {
    #[must_use]
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let remotes = dir.path().join("remotes");
        Self {
            cache: dir.path().join("cache"),
            vendor: dir.path().join("project/.jurassic_park"),
            remotes,
            dir,
        }
    }

    #[must_use]
    pub fn source(&self) -> GitSource {
        let remotes = self.remotes.clone();
        GitSource::with_urls(self.cache.clone(), move |name: &Name| {
            format!("file://{}", remotes.join(name.as_str()).display())
        })
    }
}
