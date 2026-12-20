use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use jura::install::{self, Options};
use jura::link::Mode;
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
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(report) => {
            eprintln!("{report:?}");
            ExitCode::FAILURE
        }
    }
}

fn install(path: &std::path::Path, options: &Options) -> miette::Result<()> {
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
