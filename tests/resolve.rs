//! Resolution against real git repositories on disk.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use common::{Fixture, commit, git};
use jura::manifest::Manifest;
use jura::resolve::{self, Update};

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
        &BTreeSet::new(),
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
        &BTreeSet::new(),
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
        &BTreeSet::new(),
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
        &BTreeSet::new(),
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
        &BTreeSet::new(),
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
        &BTreeSet::new(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("has no nope"), "{error}");
}
