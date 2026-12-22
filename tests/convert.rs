//! Converting packages written for an older Amber.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Fixture, commit};
use jura::convert;
use jura::install::{self, Error, Options, Report};
use jura::link;
use jura::link::Mode;
use jura::manifest::Name;

/// Amber 0.6 has no `bash_version`.
const OLD: &str =
    "import { bash_version } from \"std/env\"\npub fun b() {\n    echo(bash_version()[0])\n}\n";
const MAIN: &str = "import { b } from \"example.com/x/b/b.ab\"\nb()\n";

fn setup(package: &[(&str, &str)]) -> (Fixture, PathBuf) {
    let f = Fixture::new();
    commit(&f.remotes, "example.com/x/b", package);
    let project = f.dir.path().join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("main.ab"), MAIN).unwrap();
    (f, project)
}

/// Writes a manifest that depends on b, with `rest` before the dependencies.
fn manifest(project: &Path, rest: &str) {
    let text = format!("{rest}\n[dependencies]\n\"example.com/x/b\" = \"main\"\n");
    fs::write(project.join("Jura.toml"), text).unwrap();
}

fn install(f: &Fixture, project: &Path) -> Result<Report, Error> {
    install::run(project, &Options::default(), &mut f.source())
}

fn linked(project: &Path) -> String {
    fs::read_to_string(project.join("example.com/x/b/b.ab")).unwrap()
}

fn revisions(project: &Path) -> usize {
    fs::read_dir(project.join(".jurassic_park/example.com/x/b"))
        .unwrap()
        .count()
}

const ENABLED: &str = "[package]\namber = \"0.6\"\n[abway]\nenabled = true\n";

#[test]
fn converts_only_when_enabled() {
    let (f, project) = setup(&[("b.ab", OLD), (".tool-versions", "amber 0.5.1-alpha\n")]);
    manifest(&project, "[package]\namber = \"0.6\"\n");
    let report = install(&f, &project).unwrap();
    assert!(report.converted.is_empty());
    assert_eq!(linked(&project), OLD);

    manifest(&project, ENABLED);
    let report = install(&f, &project).unwrap();
    // The lockfile holds the package as fetched, so the option does not change it.
    assert!(!report.lockfile_written);
    let name = Name::parse("example.com/x/b").unwrap();
    assert_eq!(report.converted[&name], ("0.5".into(), "0.6".into()));
    assert_ne!(linked(&project), OLD);
    assert_eq!(revisions(&project), 2);

    // Again, over the links and the copy of the last run.
    assert!(!install(&f, &project).unwrap().lockfile_written);

    manifest(&project, "");
    install(&f, &project).unwrap();
    assert_eq!(linked(&project), OLD);
    assert_eq!(revisions(&project), 1);
}

#[test]
fn finds_the_version_in_each_place() {
    let (f, project) = setup(&[("b.ab", OLD)]);
    manifest(&project, ENABLED);
    let report = install(&f, &project).unwrap();
    assert_eq!(report.unknown_amber.len(), 1);
    assert_eq!(linked(&project), OLD);

    let from = format!("{ENABLED}[abway.from]\n\"example.com/x/b\" = \"0.5\"\n");
    manifest(&project, &from);
    let report = install(&f, &project).unwrap();
    assert!(report.unknown_amber.is_empty());
    assert_eq!(report.converted.len(), 1);

    // The package's own manifest, and the project's version from .tool-versions.
    let (f, project) = setup(&[("b.ab", OLD), ("Jura.toml", "[package]\namber = \"0.5\"\n")]);
    manifest(&project, "[abway]\nenabled = true\n");
    assert!(matches!(
        install(&f, &project),
        Err(Error::Convert(convert::Error::NoTarget))
    ));
    fs::write(project.join(".tool-versions"), "amber 0.5.1-alpha\n").unwrap();
    assert!(install(&f, &project).unwrap().converted.is_empty());
    fs::write(project.join(".tool-versions"), "amber 0.6.0-alpha\n").unwrap();
    assert_eq!(install(&f, &project).unwrap().converted.len(), 1);
}

#[test]
fn fails_only_on_files_the_project_reaches() {
    let bad = "fun {\n";
    let (f, project) = setup(&[
        ("b.ab", OLD),
        ("test.ab", bad),
        (".tool-versions", "amber 0.5.1-alpha\n"),
    ]);
    manifest(&project, ENABLED);
    install(&f, &project).unwrap();

    let import = "import * from \"example.com/x/b/test.ab\"\n";
    fs::write(project.join("main.ab"), import).unwrap();
    let error = install(&f, &project).unwrap_err();
    let Error::Link(link::Error::Unconverted { file, reasons }) = error else {
        panic!("{error}");
    };
    assert!(file.ends_with("test.ab"));
    assert!(reasons.contains("line 1"), "{reasons}");
}

#[test]
fn converts_transitive_packages_and_copies() {
    let (f, project) = setup(&[
        (
            "Jura.toml",
            "[dependencies]\n\"example.com/x/c\" = \"main\"\n",
        ),
        (".tool-versions", "amber 0.5.1-alpha\n"),
        (
            "b.ab",
            "import { c } from \"example.com/x/c/c.ab\"\npub fun b() {\n    c()\n}\n",
        ),
    ]);
    commit(
        &f.remotes,
        "example.com/x/c",
        &[("c.ab", OLD), (".tool-versions", "amber 0.5.1-alpha\n")],
    );
    manifest(&project, ENABLED);
    let c = project.join("example.com/x/b/example.com/x/c/c.ab");
    for mode in [Mode::Link, Mode::Copy, Mode::Link] {
        let options = Options {
            mode,
            ..Options::default()
        };
        let report = install::run(&project, &options, &mut f.source()).unwrap();
        assert_eq!(report.converted.len(), 2);
        assert_ne!(fs::read_to_string(&c).unwrap(), OLD);
    }
}
