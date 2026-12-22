//! Asking the user for a file or a folder to open.
//!
//! Only the desktop has a file dialog (`rfd` is a desktop-only dependency).
//! The web and Android take a file through an `<input type="file">` in the
//! page and have no folders to offer, so there every question here answers
//! `None`, and [`has_file_dialog`] tells a component to offer its own way
//! instead. Keeping the `cfg` here keeps it out of the components.

use std::path::PathBuf;

/// Whether this build can ask with a native dialog.
pub const fn has_file_dialog() -> bool {
    cfg!(feature = "desktop")
}

/// Asks for a folder. `None` when the user closed the dialog, or when there
/// is no dialog to ask with.
pub fn pick_folder() -> Option<PathBuf> {
    #[cfg(feature = "desktop")]
    {
        rfd::FileDialog::new().pick_folder()
    }
    #[cfg(not(feature = "desktop"))]
    {
        None
    }
}

/// Asks for a file with one of `extensions`, listed under `filter_name`.
/// `None` when the user closed the dialog, or when there is no dialog.
pub fn pick_file(filter_name: &str, extensions: &[&str]) -> Option<PathBuf> {
    #[cfg(feature = "desktop")]
    {
        rfd::FileDialog::new()
            .add_filter(filter_name, extensions)
            .pick_file()
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = (filter_name, extensions);
        None
    }
}
