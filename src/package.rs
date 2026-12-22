//! The Amber module that tells a package's code what `Jura.toml` says about the package.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use semver::Version;

use crate::imports::VENDOR_DIR;

/// The module's name in the vendor directory.
pub const FILE_NAME: &str = "package.ab";

/// Where the module of the package at `root` is; its code imports `.jurassic_park/package.ab`.
#[must_use]
pub fn module_path(root: &Path) -> PathBuf {
    root.join(VENDOR_DIR).join(FILE_NAME)
}

/// Writes the module of the package at `root`, or removes it when there is no version.
///
/// # Errors
///
/// Fails when the module cannot be written or removed.
pub fn write_module(root: &Path, version: Option<&Version>) -> io::Result<()> {
    let path = module_path(root);
    // Removed first, so a link a package ships in its place is not written through.
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let Some(version) = version else {
        return Ok(());
    };
    fs::create_dir_all(root.join(VENDOR_DIR))?;
    // A function rather than a constant: Amber 0.5 has no `pub const`.
    let text = format!(
        "// Written by Jura from Jura.toml; do not edit by hand.\n\
         pub fun version(): Text {{\n    return \"{version}\"\n}}\n"
    );
    fs::write(path, text)
}
