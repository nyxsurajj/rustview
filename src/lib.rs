//! A fast image viewer for Windows. Parts are derived from WinRust's photoview and from rustyfiles: see THIRD-PARTY-NOTICES.md.
pub mod ai;
pub mod album;
pub mod anim;
pub mod bars;
pub mod color;
pub mod decode;
pub mod early;
pub mod edit;
pub mod gpu;
pub mod loader;
pub mod modern;
pub mod preview;
pub mod thumbs;
pub mod tools;
pub mod trace;
pub mod ui;
pub mod video;
pub mod view;

/// The only place the program's name is defined (besides Cargo.toml, which names the exe).
pub const APP_NAME: &str = "rustview";

pub(crate) fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}
