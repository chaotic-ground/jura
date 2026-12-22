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
