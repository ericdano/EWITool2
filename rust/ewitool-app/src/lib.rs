//! EWITool2 GUI. `main.rs` only starts the window; everything else lives here
//! so UI tests can drive the app headless.

pub mod app;
mod audio;
mod bluetooth;
pub mod editor;
mod files;
pub mod midi;
#[cfg(target_os = "macos")]
mod native_menu;
mod prefs;
pub mod theme;
pub mod update;

pub use app::App;
