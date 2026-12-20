//! Finding the imports in Amber sources that name a package.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser};

use crate::manifest::Name;

/// A directory Jura keeps the packages' sources in, at the project root.
pub const VENDOR_DIR: &str = ".jurassic_park";

#[derive(Debug, thiserror::Error, miette::Diagnostic)]
pub enum Error {
    #[error("cannot read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot list the Amber files under {}", path.display())]
    Walk {
        path: PathBuf,
        #[source]
        source: ignore::Error,
    },
}

/// An import of a file in another package, such as
/// `import { f } from "github.com/owner/repo/src/f.ab"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageImport {
    pub package: Name,
    /// The file's path inside the package, such as `src/f.ab`.
    pub file: String,
    /// The 1-based line of the import statement.
    pub line: usize,
}

/// Splits an import path into a package and a file in it, if it names a package.
///
/// Relative paths (`./x.ab`, `lib/x.ab`) and `std/...` do not name one: the first segment
/// must look like a host, with a dot in it.
#[must_use]
pub fn split_package_path(path: &str) -> Option<(Name, String)> {
    let mut parts = path.splitn(4, '/');
    let (host, owner, repo, file) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if file.is_empty() {
        return None;
    }
    let name = Name::parse(&format!("{host}/{owner}/{repo}"))?;
    Some((name, file.to_owned()))
}

/// The paths of every import statement in `source`, with their 1-based lines.
///
/// A file with syntax errors still yields the imports tree-sitter could recover.
///
/// # Panics
///
/// Never: the grammar is built in and parsing is not cancelled.
#[must_use]
pub fn import_paths(source: &str) -> Vec<(String, usize)> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_amber::language())
        .expect("the bundled Amber grammar is compatible with tree-sitter");
    let tree = parser
        .parse(source, None)
        .expect("parsing is not cancelled");
    let mut paths = Vec::new();
    collect(tree.root_node(), source, &mut paths);
    paths
}

fn collect(node: Node, source: &str, paths: &mut Vec<(String, usize)>) {
    if node.kind() == "import_statement" {
        if let Some(path) = node.child_by_field_name("path") {
            let text = &source[path.byte_range()];
            let unquoted = text.trim_start_matches('"').trim_end_matches('"');
            paths.push((unquoted.to_owned(), node.start_position().row + 1));
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect(child, source, paths);
    }
}

/// The imports in `source` that name a package.
#[must_use]
pub fn package_imports(source: &str) -> Vec<PackageImport> {
    import_paths(source)
        .into_iter()
        .filter_map(|(path, line)| {
            let (package, file) = split_package_path(&path)?;
            Some(PackageImport {
                package,
                file,
                line,
            })
        })
        .collect()
}

/// Every `.ab` file under `root`, skipping what git ignores, hidden directories and the vendor
/// directory.
///
/// # Errors
///
/// Fails when a directory cannot be listed.
pub fn amber_files(root: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut files = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != VENDOR_DIR)
        .build();
    for entry in walker {
        let entry = entry.map_err(|source| Error::Walk {
            path: root.to_owned(),
            source,
        })?;
        let is_file = entry.file_type().is_some_and(|kind| kind.is_file());
        if is_file && entry.path().extension().is_some_and(|ext| ext == "ab") {
            files.push(entry.into_path());
        }
    }
    files.sort();
    Ok(files)
}

/// Reads `path` and returns its package imports.
///
/// # Errors
///
/// Fails when the file cannot be read.
pub fn package_imports_in(path: &Path) -> Result<Vec<PackageImport>, Error> {
    let source = fs::read_to_string(path).map_err(|source| Error::Read {
        path: path.to_owned(),
        source,
    })?;
    Ok(package_imports(&source))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_imports_of_every_form() {
        let source = r#"
import { file_glob } from "github.com/lens0021/amber-snippets/main.ab"
import * from "std/text"
pub import {
    a,
    b as c,
} from "github.com/a/b/src/lib.ab"
import { x } from "./local.ab"

// import { no } from "github.com/not/an/import.ab"
echo "import {} from \"github.com/in/a/string.ab\""
"#;
        let imports = package_imports(source);
        let found: Vec<(&str, &str, usize)> = imports
            .iter()
            .map(|i| (i.package.as_str(), i.file.as_str(), i.line))
            .collect();
        assert_eq!(
            found,
            [
                ("github.com/lens0021/amber-snippets", "main.ab", 2),
                ("github.com/a/b", "src/lib.ab", 4),
            ]
        );
    }

    #[test]
    fn splits_package_paths() {
        let (name, file) = split_package_path("github.com/a/b/c/d.ab").unwrap();
        assert_eq!((name.as_str(), file.as_str()), ("github.com/a/b", "c/d.ab"));
        for path in [
            "std/text",
            "lib/a/b.ab",
            "./a/b/c.ab",
            "github.com/a/b",
            "github.com/a/b/",
        ] {
            assert_eq!(split_package_path(path), None, "{path}");
        }
    }

    #[test]
    fn lists_amber_files_outside_ignored_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for path in [
            "main.ab",
            "src/lib.ab",
            "src/notes.md",
            ".jurassic_park/github.com/a/b/x.ab",
            "ignored/y.ab",
            ".hidden/z.ab",
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        fs::write(root.join(".gitignore"), "/ignored/\n").unwrap();
        let files = amber_files(root).unwrap();
        assert_eq!(files, [root.join("main.ab"), root.join("src/lib.ab")]);
    }
}
