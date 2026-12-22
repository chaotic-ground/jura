//! Jura, a dependency manager for Amber. The binary is a thin layer over these modules.

#[cfg(target_os = "android")]
mod android;
pub mod convert;
pub mod edit;
pub mod imports;
pub mod init;
pub mod install;
pub mod link;
pub mod lock;
pub mod manifest;
pub mod package;
pub mod resolve;
pub mod source;
