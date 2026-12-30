//! Windows side of Lineout: Core Audio, the tray icon and the Direct2D flyout.
//! On other platforms this crate is empty so the workspace still builds and tests.

#[cfg(windows)]
pub mod win;
