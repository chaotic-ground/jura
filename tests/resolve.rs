//! Resolution against real git repositories on disk.

use std::fs;
use std::path::Path;
use std::process::Command;

use jura::manifest::{Manifest, Name};
use jura::resolve::{self, Update};
use jura::source::GitSource;

fn git(dir: &Path, args: &[&str]) -> String {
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
fn commit(root: &Path, name: &str, files: &[(&str, &str)]) -> String {
    let dir = root.join(name);
    if !dir.exists() {
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
    }
    for (path, content) in files {
        fs::write(dir.join(path), content).unwrap();
    }
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "c"]);
    git(&dir, &["rev-parse", "HEAD"])
}

struct Fixture {
    _dir: tempfile::TempDir,
    remotes: std::path::PathBuf,
    cache: std::path::PathBuf,
    vendor: std::path::PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let remotes = dir.path().join("remotes");
        Self {
            cache: dir.path().join("cache"),
            vendor: dir.path().join("project/.jurassic_park"),
            remotes,
            _dir: dir,
        }
    }

    fn source(&self) -> GitSource {
        let remotes = self.remotes.clone();
        GitSource::with_urls(self.cache.clone(), move |name: &Name| {
            format!("file://{}", remotes.join(name.as_str()).display())
        })
    }
}

fn manifest(text: &str) -> Manifest {
    Manifest::parse(text, Path::new("Jura.toml")).unwrap()
}

#[test]
fn resolves_transitive_dependencies_and_keeps_locked_revisions() {
    let f = Fixture::new();
    let c_v1 = commit(
        &f.remotes,
        "example.com/x/c",
        &[("c.ab", "pub fun c() {}\n")],
    );
    git(&f.remotes.join("example.com/x/c"), &["tag", "v1"]);
    let c_main = commit(
        &f.remotes,
        "example.com/x/c",
        &[("c.ab", "pub fun c() { echo 2 }\n")],
    );
    let b1 = commit(
        &f.remotes,
        "example.com/x/b",
        &[
            ("b.ab", "import { c } from \"example.com/x/c/c.ab\"\n"),
            (
                "Jura.toml",
                "[dependencies]\n\"example.com/x/c\" = { tag = \"v1\" }\n",
            ),
        ],
    );
    let root = manifest(
        "[dependencies]\n\"example.com/x/b\" = \"main\"\n\"example.com/x/c\" = \"main\"\n",
    );

    let resolution = resolve::resolve(
        &root,
        false,
        None,
        &Update::Nothing,
        &mut f.source(),
        &f.vendor,
    )
    .unwrap();
    let got: Vec<(&str, &str, &str)> = resolution
        .lockfile
        .packages
        .iter()
        .map(|p| (p.name.as_str(), p.rev.as_str(), p.requested.as_str()))
        .collect();
    let mut want = vec![
        ("example.com/x/b", b1.as_str(), "main"),
        ("example.com/x/c", c_v1.as_str(), "tag v1"),
        ("example.com/x/c", c_main.as_str(), "main"),
    ];
    want.sort_unstable();
    assert_eq!(got, want);
    let b = &resolution.lockfile.packages[0];
    assert_eq!(b.dependencies, [format!("example.com/x/c@{c_v1}")]);
    assert_eq!(resolution.duplicates.len(), 1);
    assert!(
        f.vendor
            .join("example.com/x/c")
            .join(&c_v1)
            .join("c.ab")
            .is_file()
    );

    // A new commit upstream does not move a locked package unless asked to.
    let b2 = commit(&f.remotes, "example.com/x/b", &[("b.ab", "// 2\n")]);
    let previous = resolution.lockfile;
    let again = resolve::resolve(
        &root,
        false,
        Some(&previous),
        &Update::Nothing,
        &mut f.source(),
        &f.vendor,
    )
    .unwrap();
    assert_eq!(again.lockfile, previous);
    let updated = resolve::resolve(
        &root,
        false,
        Some(&previous),
        &Update::Everything,
        &mut f.source(),
        &f.vendor,
    )
    .unwrap();
    assert!(updated.lockfile.packages.iter().any(|p| p.rev == b2));
}

#[test]
fn pins_abbreviated_revisions_and_notices_edits() {
    let f = Fixture::new();
    let first = commit(&f.remotes, "example.com/x/a", &[("a.ab", "1\n")]);
    commit(&f.remotes, "example.com/x/a", &[("a.ab", "2\n")]);
    let root = manifest(&format!(
        "[dependencies]\n\"example.com/x/a\" = {{ rev = \"{}\" }}\n",
        &first[..7]
    ));
    let resolution = resolve::resolve(
        &root,
        false,
        None,
        &Update::Nothing,
        &mut f.source(),
        &f.vendor,
    )
    .unwrap();
    assert_eq!(resolution.lockfile.packages[0].rev, first);

    let file = f.vendor.join("example.com/x/a").join(&first).join("a.ab");
    fs::write(&file, "edited\n").unwrap();
    let error = resolve::resolve(
        &root,
        false,
        Some(&resolution.lockfile),
        &Update::Nothing,
        &mut f.source(),
        &f.vendor,
    )
    .unwrap_err();
    assert!(matches!(error, resolve::Error::Modified { .. }));
}

#[test]
fn reports_a_missing_ref() {
    let f = Fixture::new();
    commit(&f.remotes, "example.com/x/a", &[("a.ab", "1\n")]);
    let root = manifest("[dependencies]\n\"example.com/x/a\" = \"nope\"\n");
    let error = resolve::resolve(
        &root,
        false,
        None,
        &Update::Nothing,
        &mut f.source(),
        &f.vendor,
    )
    .unwrap_err();
    assert!(error.to_string().contains("has no nope"), "{error}");
}
