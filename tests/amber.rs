//! Installs a project and runs it with a real Amber compiler, named by `AMBER`. Ignored by
//! default; CI runs it with each supported Amber.

mod common;

use std::fs;
use std::process::Command;

use common::{Fixture, commit};
use jura::install::{self, Options};
use jura::link::Mode;

fn run_with_amber(mode: Mode) {
    let amber = std::env::var("AMBER").expect("AMBER names an Amber binary");
    let f = Fixture::new();
    commit(
        &f.remotes,
        "example.com/x/c",
        &[("c.ab", "pub fun c(): Text {\n    return \"from c\"\n}\n")],
    );
    commit(
        &f.remotes,
        "example.com/x/b",
        &[
            (
                "Jura.toml",
                "[package]\nversion = \"2.0.0\"\n[dependencies]\n\"example.com/x/c\" = \"main\"\n",
            ),
            (
                "src/b.ab",
                "import { c } from \"example.com/x/c/c.ab\"\nimport { version } from \"../.jurassic_park/package.ab\"\npub fun b(): Text {\n    return \"b {version()} {c()}\"\n}\n",
            ),
        ],
    );
    let project = f.dir.path().join("project");
    fs::create_dir_all(project.join("src")).unwrap();
    fs::write(
        project.join("Jura.toml"),
        "[package]\nversion = \"0.1.0\"\n[dependencies]\n\"example.com/x/b\" = \"main\"\n",
    )
    .unwrap();
    fs::write(
        project.join("src/main.ab"),
        "import { b } from \"example.com/x/b/src/b.ab\"\nimport { version } from \"../.jurassic_park/package.ab\"\necho(\"{version()} {b()}\")\n",
    )
    .unwrap();
    let options = Options {
        mode,
        ..Options::default()
    };
    install::run(&project, &options, &mut f.source()).unwrap();

    let output = Command::new(&amber)
        .args(["run", "src/main.ab"])
        .current_dir(&project)
        .output()
        .expect("Amber runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    assert_eq!(stdout.trim(), "0.1.0 b 2.0.0 from c", "{stderr}");
}

#[test]
#[ignore = "needs an Amber compiler in AMBER"]
fn amber_runs_a_linked_project() {
    run_with_amber(Mode::Link);
}

#[test]
#[ignore = "needs an Amber compiler in AMBER"]
fn amber_runs_a_copied_project() {
    run_with_amber(Mode::Copy);
}

/// Runs a project that imports `b` from a package written for Amber `from`, as converted.
fn run_converted(from: &str, package: &str) -> String {
    let amber = std::env::var("AMBER").expect("AMBER names an Amber binary");
    let output = Command::new(&amber).arg("--version").output().unwrap();
    let version = String::from_utf8(output.stdout).unwrap();
    let version = version.trim().trim_start_matches("amber ");
    let f = Fixture::new();
    let tools = format!("amber {from}\n");
    commit(
        &f.remotes,
        "example.com/x/b",
        &[(".tool-versions", &tools), ("b.ab", package)],
    );
    let project = f.dir.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let manifest = format!(
        "[package]\namber = \"{version}\"\n[abway]\nenabled = true\n[dependencies]\n\"example.com/x/b\" = \"main\"\n"
    );
    fs::write(project.join("Jura.toml"), manifest).unwrap();
    let main = "import { b } from \"example.com/x/b/b.ab\"\necho(\"result {b()}\")\n";
    fs::write(project.join("main.ab"), main).unwrap();
    install::run(&project, &Options::default(), &mut f.source()).unwrap();

    let output = Command::new(&amber)
        .args(["run", "main.ab"])
        .current_dir(&project)
        .output()
        .expect("Amber runs");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    // Amber 0.6 draws a line on standard output after its warnings.
    let last = stdout.lines().last().unwrap_or_default();
    last.trim_start_matches("result ").to_owned()
}

/// Amber 0.6 removed `bash_version`.
#[test]
#[ignore = "needs an Amber compiler in AMBER"]
fn amber_runs_a_package_for_0_5() {
    let package = "import { bash_version } from \"std/env\"\npub fun b(): Text {\n    const version = bash_version()\n    if version[0] > 2 {\n        return \"modern\"\n    }\n    return \"old\"\n}\n";
    assert_eq!(run_converted("0.5.1-alpha", package), "modern");
}

/// Up to Amber 0.4, dividing whole numbers gives a fraction.
#[test]
#[ignore = "needs an Amber compiler in AMBER"]
fn amber_runs_a_package_for_0_4() {
    let package = "pub fun b(): Num {\n    return 7 / 2\n}\n";
    assert_eq!(run_converted("0.4.0-alpha", package), "3.5");
}

/// Amber 0.3 spells `for` as `loop` and `trust` as `unsafe`.
#[test]
#[ignore = "needs an Amber compiler in AMBER"]
fn amber_runs_a_package_for_0_3() {
    let package = "pub fun b(): Text {\n    let out = \"\"\n    loop word in [\"a\", \"b\"] {\n        out += unsafe $ echo {word} $\n    }\n    return out\n}\n";
    assert_eq!(run_converted("0.3.5-alpha", package), "ab");
}
