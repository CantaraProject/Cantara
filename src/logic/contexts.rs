//! The signals the whole program shares, each under a type of its own.
//!
//! Dioxus finds a context by its type. A bare `Signal<u64>` or
//! `Signal<Vec<SourceFile>>` is a type anybody can provide for any purpose,
//! and a second one provided further down silently takes the place of the
//! first for everything beneath it. Each signal here is therefore wrapped in a
//! type that says what it is, and read through a hook of the same name, so
//! that the type is written in exactly two places: where it is provided at
//! the top of the program, and here.
//!
//! The settings have their own wrapper beside them, in
//! [`crate::logic::settings::SettingsContext`].

use dioxus::prelude::*;

use super::library::CopyIndex;
use super::library_progress::Snapshot;
use super::sourcefiles::SourceFile;
use super::states::{RunningPresentation, SelectedItemRepresentation};

/// The presentations that are running, shared by the main window, the
/// presentation windows and the presenter consoles.
///
/// A remote console provides one of its own: there it is that connection's
/// copy of the presentation.
#[derive(Clone, Copy)]
pub struct SharedPresentations(pub Signal<Vec<RunningPresentation>>);

/// The running presentations. Panics, as `use_context` does, when nothing
/// above the component provided them.
pub fn use_shared_presentations() -> Signal<Vec<RunningPresentation>> {
    use_context::<SharedPresentations>().0
}

/// Every element of every repository, as the last scan found it. An element
/// that lies in several is in here once — see [`crate::logic::library`].
#[derive(Clone, Copy)]
pub struct SourceFiles(pub Signal<Vec<SourceFile>>);

/// The library. Kept at the top of the program so that it survives a change
/// of route.
pub fn use_source_files() -> Signal<Vec<SourceFile>> {
    use_context::<SourceFiles>().0
}

/// Where each element of [`SourceFiles`] lies.
#[derive(Clone, Copy)]
pub struct LibraryCopies(pub Signal<CopyIndex>);

/// The copies behind the entries of the library.
pub fn use_library_copies() -> Signal<CopyIndex> {
    use_context::<LibraryCopies>().0
}

/// Whether the library is being read. Its elements come all at once when that
/// is done, so until then the list may be empty without the library being so.
#[derive(Clone, Copy)]
pub struct LibraryLoading(pub Signal<bool>);

/// Whether the library is being read.
pub fn use_library_loading() -> Signal<bool> {
    use_context::<LibraryLoading>().0
}

/// How far reading the library is, for a view to show: first the library, then
/// its texts for the search. `None` while nothing is being read.
#[derive(Clone, Copy)]
pub struct LibraryProgress(pub Signal<Option<Snapshot>>);

/// How far reading the library is.
pub fn use_library_progress() -> Signal<Option<Snapshot>> {
    use_context::<LibraryProgress>().0
}

/// The running order: what has been chosen for the next presentation.
#[derive(Clone, Copy)]
pub struct SelectedItems(pub Signal<Vec<SelectedItemRepresentation>>);

/// The running order. Kept at the top of the program so that it survives a
/// change of route.
pub fn use_selected_items() -> Signal<Vec<SelectedItemRepresentation>> {
    use_context::<SelectedItems>().0
}

/// The running order of a server that the one on screen was opened from or
/// saved to. A presentation shared from here is one of it, and whether another
/// one is running already is worth knowing.
#[derive(Clone, PartialEq, Debug)]
pub struct OpenedOrder {
    /// The server, as the settings name it.
    pub instance: uuid::Uuid,
    pub tenant: uuid::Uuid,
    pub selection: uuid::Uuid,
    pub name: String,
}

/// The [`OpenedOrder`], if there is one.
#[derive(Clone, Copy)]
pub struct OpenedFromServer(pub Signal<Option<OpenedOrder>>);

/// See [`OpenedOrder`].
pub fn use_opened_order() -> Signal<Option<OpenedOrder>> {
    use_context::<OpenedFromServer>().0
}

/// Counts up when streaming is switched on or off.
///
/// Turning the switch is not a change to the presentation, so the publisher of
/// the stream watches this as well; without it, enabling streaming in the
/// middle of a service would publish nothing until the next slide change.
#[cfg(feature = "network")]
#[derive(Clone, Copy)]
pub struct StreamGeneration(pub Signal<u64>);

/// The counter of [`StreamGeneration`].
#[cfg(feature = "network")]
pub fn use_stream_generation() -> Signal<u64> {
    use_context::<StreamGeneration>().0
}

/// Present where pictures are named instead of put into the page.
///
/// A picture in Cantara's own windows is a `data:` address that carries its
/// bytes, because a web view cannot open a file. In what is sent to the
/// network's viewers that meant sending the picture again with every slide: a
/// photo behind the words made each change several megabytes, for each viewer,
/// and it showed seconds later. There the page is given a name to fetch the
/// picture by, once — see [`crate::logic::stream::protocol::media_id`].
#[cfg(feature = "network")]
#[derive(Clone, Copy)]
pub struct PicturesByName;

/// The address of a picture for the page being drawn, or `None` if the file
/// cannot be read.
pub fn picture_address(path: &str) -> Option<String> {
    #[cfg(feature = "network")]
    if try_consume_context::<PicturesByName>().is_some() && std::path::Path::new(path).is_file() {
        return Some(format!(
            "media/{}",
            crate::logic::stream::protocol::media_id(path)
        ));
    }
    crate::logic::images::image_data_url_str(path)
}
