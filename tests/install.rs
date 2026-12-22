//! `jura install` end to end, against git repositories on disk.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Fixture, commit};
use jura::install::{self, Error, Options};
use jura::link::Mode;

/// Two packages, b depending on c, and a project depending on b.
fn setup() -> (Fixture, PathBuf) {
    let f = Fixture::new();
    commit(
        &f.remotes,
        "example.com/x/c",
        &[("c.ab", "pub fun c() {\n    echo \"c\"\n}\n")],
    );
    commit(
        &f.remotes,
        "example.com/x/b",
        &[
            (
                "Jura.toml",
                "[dependencies]\n\"example.com/x/c\" = \"main\"\n",
            ),
            (
                "b.ab",
                "import { c } from \"example.com/x/c/c.ab\"\npub fun b() {\n    c()\n}\n",
            ),
        ],
    );
    let project = f.dir.path().join("project");
    write(
        &project,
        "Jura.toml",
        "[dependencies]\n\"example.com/x/b\" = \"main\"\n",
    );
    write(
        &project,
        "main.ab",
        "import { b } from \"example.com/x/b/b.ab\"\nb()\n",
    );
    write(
        &project,
        "src/deep/x.ab",
        "import { b } from \"example.com/x/b/b.ab\"\n",
    );
    (f, project)
}

fn write(dir: &Path, path: &str, content: &str) {
    let path = dir.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn install(f: &Fixture, project: &Path, options: &Options) -> Result<install::Report, Error> {
    install::run(project, options, &mut f.source())
}

#[test]
fn links_every_importing_directory_and_package() {
    let (f, project) = setup();
    let report = install(&f, &project.join("src"), &Options::default()).unwrap();
    assert_eq!(report.root, fs::canonicalize(&project).unwrap());
    assert!(report.lockfile_written);
    assert_eq!((report.packages, report.links), (2, 3));
    assert!(project.join("Jura.lock").is_file());

    // The import strings resolve from the project and from inside the vendored b.
    assert!(project.join("example.com/x/b/b.ab").is_file());
    assert!(project.join("src/deep/example.com/x/b/b.ab").is_file());
    assert!(
        project
            .join("example.com/x/b/example.com/x/c/c.ab")
            .is_file()
    );
    #[cfg(unix)]
    assert!(
        fs::read_link(project.join("example.com/x/b"))
            .unwrap()
            .starts_with("../../.jurassic_park")
    );

    // A second run changes nothing, even with links inside the vendored packages.
    let again = install(&f, &project, &Options::default()).unwrap();
    assert!(!again.lockfile_written);
    let locked = Options {
        locked: true,
        ..Options::default()
    };
    install(&f, &project, &locked).unwrap();
}

#[test]
fn removes_links_no_longer_needed() {
    let (f, project) = setup();
    install(&f, &project, &Options::default()).unwrap();
    fs::remove_file(project.join("src/deep/x.ab")).unwrap();
    install(&f, &project, &Options::default()).unwrap();
    assert!(!project.join("src/deep/example.com").exists());
}

#[test]
fn locked_fails_when_the_lockfile_would_change() {
    let (f, project) = setup();
    let locked = Options {
        locked: true,
        ..Options::default()
    };
    assert!(matches!(install(&f, &project, &locked), Err(Error::Locked)));
}

#[test]
fn rejects_undeclared_imports() {
    let (f, project) = setup();
    write(
        &project,
        "other.ab",
        "import { c } from \"example.com/x/c/c.ab\"\n",
    );
    let error = install(&f, &project, &Options::default()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("other.ab:1 imports example.com/x/c"),
        "{error}"
    );
}

#[test]
fn rejects_imports_of_missing_files() {
    let (f, project) = setup();
    write(
        &project,
        "other.ab",
        "import { z } from \"example.com/x/b/nope.ab\"\n",
    );
    let error = install(&f, &project, &Options::default()).unwrap_err();
    assert!(
        error.to_string().contains("nope.ab, which is not in"),
        "{error}"
    );
}

#[test]
fn copies_instead_of_linking() {
    let (f, project) = setup();
    let copy = Options {
        mode: Mode::Copy,
        ..Options::default()
    };
    install(&f, &project, &copy).unwrap();
    let link = project.join("example.com/x/b");
    assert!(
        !fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(link.join("example.com/x/c/c.ab").is_file());
    let again = install(&f, &project, &copy).unwrap();
    assert!(!again.lockfile_written);
}

#[test]
fn follows_imports_into_packages_and_skips_the_rest() {
    let (f, project) = setup();
    commit(
        &f.remotes,
        "example.com/x/b",
        &[
            (
                "b.ab",
                "import { inner } from \"lib/inner.ab\"\npub fun b() {\n    inner()\n}\n",
            ),
            (
                "lib/inner.ab",
                "import { c } from \"example.com/x/c/c.ab\"\npub fun inner() {\n    c()\n}\n",
            ),
            // A test importing a dev-dependency the project never installs.
            (
                "test.ab",
                "import { t } from \"example.com/x/testing/t.ab\"\n",
            ),
        ],
    );
    install(&f, &project, &Options::default()).unwrap();
    assert!(
        project
            .join("example.com/x/b/lib/example.com/x/c/c.ab")
            .is_file()
    );
    assert!(!project.join("example.com/x/b/example.com").exists());
}

#[test]
fn links_relative_imports_from_their_real_directory() {
    let (f, project) = setup();
    write(
        &project,
        "lib.ab",
        "import { b } from \"example.com/x/b/b.ab\"\n",
    );
    write(
        &project,
        "tests/lib.ab",
        "import { b } from \"../lib.ab\"\n",
    );
    fs::remove_file(project.join("main.ab")).unwrap();
    fs::remove_dir_all(project.join("src")).unwrap();
    install(&f, &project, &Options::default()).unwrap();
    assert!(project.join("example.com/x/b/b.ab").is_file());
    assert!(!project.join("tests/example.com").exists());
}

#[test]
fn writes_the_version_of_the_project_and_its_packages() {
    let (f, project) = setup();
    commit(
        &f.remotes,
        "example.com/x/b",
        &[(
            "Jura.toml",
            "[package]\nversion = \"2.0.0\"\n[dependencies]\n\"example.com/x/c\" = \"main\"\n",
        )],
    );
    let dependencies = fs::read_to_string(project.join("Jura.toml")).unwrap();
    let module = project.join(".jurassic_park/package.ab");
    let versioned = |version: &str| format!("[package]\nversion = \"{version}\"\n{dependencies}");

    write(&project, "Jura.toml", &versioned("0.1.0"));
    install(&f, &project, &Options::default()).unwrap();
    assert!(
        fs::read_to_string(&module)
            .unwrap()
            .contains("return \"0.1.0\"")
    );
    let inner = project.join("example.com/x/b/.jurassic_park/package.ab");
    assert!(
        fs::read_to_string(inner)
            .unwrap()
            .contains("return \"2.0.0\"")
    );
    assert!(
        !project
            .join("example.com/x/b/example.com/x/c/.jurassic_park")
            .exists()
    );

    // The version is not locked, and the written modules do not count as edits to a package.
    let locked = Options {
        locked: true,
        ..Options::default()
    };
    write(&project, "Jura.toml", &versioned("0.2.0"));
    install(&f, &project, &locked).unwrap();
    assert!(
        fs::read_to_string(&module)
            .unwrap()
            .contains("return \"0.2.0\"")
    );

    write(&project, "Jura.toml", &dependencies);
    install(&f, &project, &locked).unwrap();
    assert!(!module.exists());
}
