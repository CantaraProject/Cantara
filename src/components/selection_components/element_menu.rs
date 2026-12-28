//! What a right-click on an element offers, in the library and in the running
//! order alike.

use crate::Route;
use crate::components::context_menu::{ContextMenu, ContextMenuItem, MenuPoint};
use crate::logic::contexts::use_source_files;
use crate::logic::sourcefiles::SourceFile;
use crate::logic::{element_id, library};
use dioxus::prelude::*;
use rust_i18n::t;

/// The menu that is open. The rows open it; the selection view draws it, once
/// and outside the lists, which scroll and would cut it off.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ElementMenu(Signal<Option<(MenuPoint, Option<SourceFile>)>>);

impl ElementMenu {
    /// Provides the menu to the lists below the calling component.
    pub(crate) fn provide() -> ElementMenu {
        use_context_provider(|| ElementMenu(Signal::new(None)))
    }

    /// Opens it for `file`, or for an element that has none.
    pub(crate) fn open(mut self, event: &Event<MouseData>, file: Option<SourceFile>) {
        // The web view has a menu of its own.
        event.prevent_default();
        event.stop_propagation();
        self.0.set(Some((MenuPoint::of(&event.data()), file)));
    }
}

#[component]
pub(crate) fn ElementMenuHost(
    menu: ElementMenu,
    /// The element whose file is described in a dialog.
    described: Signal<Option<usize>>,
) -> Element {
    let nav = navigator();
    let source_files = use_source_files();
    let mut open = menu.0;

    let Some((at, file)) = open() else {
        return rsx! {};
    };
    // An element that was typed in, or whose repository has gone since, is in
    // no library and cannot be opened there.
    let position = file.and_then(|file| library::position_of(&source_files.read(), &file));

    rsx! {
        ContextMenu { at, onclose: move |()| open.set(None),
            ContextMenuItem {
                label: t!("selection.open_in_detail").to_string(),
                disabled: position.is_none(),
                onselect: move |()| {
                    let target = {
                        let library = source_files.peek();
                        position
                            .and_then(|position| library.get(position))
                            .map(|file| element_id::of(file, &library))
                    };
                    if let Some(id) = target {
                        nav.push(Route::Detail { element: vec![id] });
                    }
                },
            }
            ContextMenuItem {
                label: t!("selection.file_information").to_string(),
                disabled: position.is_none(),
                onselect: move |()| described.set(position),
            }
        }
    }
}
