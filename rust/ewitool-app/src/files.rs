//! File dialogs. Desktop: rfd. iOS has none yet (the library lives in the
//! app's Documents folder, which the Files app shows), so they return None.

use std::path::{Path, PathBuf};

/// Ask for a folder.
pub fn pick_folder(title: &str, start: Option<&Path>) -> Option<PathBuf> {
    #[cfg(not(target_os = "ios"))]
    {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        dialog.pick_folder()
    }
    #[cfg(target_os = "ios")]
    {
        let _ = (title, start);
        None
    }
}

/// Ask for a file to open, showing only `extensions` (described by `filter`).
pub fn pick_file(
    title: &str,
    filter: &str,
    extensions: &[&str],
    start: Option<&Path>,
) -> Option<PathBuf> {
    #[cfg(not(target_os = "ios"))]
    {
        let mut dialog = rfd::FileDialog::new()
            .set_title(title)
            .add_filter(filter, extensions);
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        dialog.pick_file()
    }
    #[cfg(target_os = "ios")]
    {
        let _ = (title, filter, extensions, start);
        None
    }
}
