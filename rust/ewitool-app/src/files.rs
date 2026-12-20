//! File dialogs (rfd).

use std::path::{Path, PathBuf};

/// Ask for a folder.
pub fn pick_folder(title: &str, start: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title(title);
    if let Some(dir) = start {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder()
}

/// Ask for a file to open, showing only `extensions` (described by `filter`).
pub fn pick_file(
    title: &str,
    filter: &str,
    extensions: &[&str],
    start: Option<&Path>,
) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title(title)
        .add_filter(filter, extensions);
    if let Some(dir) = start {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_file()
}
