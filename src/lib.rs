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
pub mod look;
pub mod modern;
pub mod motion;
pub mod net;
pub mod preview;
pub mod setup;
pub mod thumbs;
pub mod tools;
pub mod trace;
pub mod ui;
pub mod video;
pub mod view;

/// The only place the program's name is defined (besides Cargo.toml, which names the exe).
pub const APP_NAME: &str = "rustview";

/// Where settings and models are kept. The installer uses another folder: that one is emptied with every version.
pub(crate) fn data_dir() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(APP_NAME))
}

pub(crate) fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}
