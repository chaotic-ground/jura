use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use std::path::Path;

use jura::edit::{self, Section};
use jura::install::{self, Options};
use jura::link::Mode;
use jura::manifest::{GitRef, Name};
use jura::resolve::Update;
use jura::source::GitSource;

/// A dependency manager for Amber.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Add the paths Jura creates to `.gitignore`.
    Init {
        /// The project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Fetch, lock and link the dependencies in `Jura.toml`.
    Install {
        /// A directory in the project.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Fail if `Jura.lock` is missing or would change.
        #[arg(long)]
        locked: bool,
        /// Fail if a package is needed at more than one revision.
        #[arg(long)]
        strict: bool,
        /// Copy packages instead of linking them.
        #[arg(long)]
        copy: bool,
    },
    /// Add a dependency to `Jura.toml` and install.
    Add {
        /// The package and ref, such as github.com/lens0021/amber-snippets@main.
        spec: String,
        /// The ref is a branch.
        #[arg(long, group = "kind")]
        branch: bool,
        /// The ref is a tag.
        #[arg(long, group = "kind")]
        tag: bool,
        /// The ref is a commit.
        #[arg(long, group = "kind")]
        rev: bool,
        /// Add it to [dev-dependencies].
        #[arg(long)]
        dev: bool,
    },
    /// Remove a dependency from `Jura.toml` and install.
    Remove {
        /// The package, such as github.com/lens0021/amber-snippets.
        name: String,
    },
    /// Move packages to the newest commit of their refs and install.
    Update {
        /// The packages to update; all of them if none are named.
        names: Vec<String>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Init { path } => jura::init::run(&path).map_err(miette::Report::new),
        Command::Install {
            path,
            locked,
            strict,
            copy,
        } => {
            let options = Options {
                locked,
                strict,
                mode: if copy { Mode::Copy } else { Mode::Link },
                ..Options::default()
            };
            install(&path, &options)
        }
        Command::Add {
            spec,
            branch,
            tag,
            rev,
            dev,
        } => add(&spec, [branch, tag, rev], dev),
        Command::Remove { name } => remove(&name),
        Command::Update { names } => update(&names),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(report) => {
            eprintln!("{report:?}");
            ExitCode::FAILURE
        }
    }
}

fn install(path: &Path, options: &Options) -> miette::Result<()> {
    let cache = GitSource::default_cache()
        .ok_or_else(|| miette::miette!("cannot find a cache directory for git clones"))?;
    let report = install::run(path, options, &mut GitSource::new(cache))?;
    for (name, revs) in &report.duplicates {
        let revs: Vec<&str> = revs
            .iter()
            .map(|rev| rev.get(..12).unwrap_or(rev))
            .collect();
        eprintln!(
            "warning: {name} is used at {} revisions ({}); each keeps its own state",
            revs.len(),
            revs.join(", ")
        );
    }
    for (name, (from, to)) in &report.converted {
        eprintln!("converted {name} from Amber {from} to {to}");
    }
    for name in &report.unknown_amber {
        eprintln!(
            "warning: {name} does not say which Amber it is written for, so it is not converted; \
             name it in [abway.from] if it is an older one"
        );
    }
    let lock = if report.lockfile_written {
        "wrote Jura.lock"
    } else {
        "Jura.lock unchanged"
    };
    eprintln!(
        "{} packages, {} links, {lock}",
        report.packages, report.links
    );
    Ok(())
}

/// Runs `change` on the manifest, then installs; restores the manifest and lockfile on failure.
fn edit_and_install(change: impl FnOnce(&Path) -> Result<(), edit::Error>) -> miette::Result<()> {
    let manifest = edit::manifest_path(Path::new("."));
    let lockfile = manifest.with_file_name(jura::lock::FILE_NAME);
    let saved: Vec<_> = [&manifest, &lockfile]
        .into_iter()
        .map(|path| (path.clone(), std::fs::read(path).ok()))
        .collect();
    let result = change(&manifest)
        .map_err(miette::Report::new)
        .and_then(|()| install(Path::new("."), &Options::default()));
    if result.is_err() {
        for (path, bytes) in saved {
            let _ = match bytes {
                Some(bytes) => std::fs::write(&path, bytes),
                None => std::fs::remove_file(&path),
            };
        }
    }
    result
}

fn add(spec: &str, [branch, tag, rev]: [bool; 3], dev: bool) -> miette::Result<()> {
    let kind: Option<fn(String) -> GitRef> = if branch {
        Some(GitRef::Branch)
    } else if tag {
        Some(GitRef::Tag)
    } else if rev {
        Some(GitRef::Rev)
    } else {
        None
    };
    let (name, git_ref) = edit::parse_spec(spec, kind)?;
    let section = if dev {
        Section::DevDependencies
    } else {
        Section::Dependencies
    };
    edit_and_install(|path| edit::add(path, section, &name, &git_ref))
}

fn remove(name: &str) -> miette::Result<()> {
    let name = parse_name(name)?;
    edit_and_install(|path| edit::remove(path, &name))
}

fn update(names: &[String]) -> miette::Result<()> {
    let update = if names.is_empty() {
        Update::Everything
    } else {
        Update::Only(
            names
                .iter()
                .map(|n| parse_name(n))
                .collect::<miette::Result<_>>()?,
        )
    };
    let options = Options {
        update,
        ..Options::default()
    };
    install(Path::new("."), &options)
}

fn parse_name(text: &str) -> miette::Result<Name> {
    Name::parse(text).ok_or_else(|| miette::Report::new(edit::Error::Name(text.to_owned())))
}
