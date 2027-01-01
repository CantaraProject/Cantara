//! The detail view: looking at one element, and changing it.
//!
//! The selection view answers "what goes into the presentation"; this one
//! answers "what is in this element". The left-hand side — the search and the
//! list of source files — is the *same* set of components the selection view
//! uses, so the two stay in step; only the right-hand side differs.
//!
//! Which element types exist, what they can be looked at through and whether
//! they can be edited is decided in [`crate::logic::detail`], not here. This
//! module only draws what that model describes.

mod editing;
mod history;
mod inline_editable;
mod song_view;
mod taking_along;
mod text_editor;
mod unite;
mod viewers;

// Asked for by the dialog that creates an element.
pub use song_view::tag_label;
// A song to read from is the same in the team view.
pub(crate) use song_view::{NotesLayoutChoice, SongStaff, SongText, Staff, SungStaffs};

use crate::components::dialogs::message_box;
use crate::components::icons::{FaCircleInfo, FaGear, FaList, FaTrashCan, Icon};
use crate::components::selection_components::search_ui::{SearchInput, SearchResults};
use crate::components::selection_components::sidebar::SelectionFilterSideBar;
use crate::components::selection_components::source_items::{
    ItemClickAction, LibraryLoadingNotice, SourceItems,
};
use crate::components::splitter::{self, Splitter};
use crate::components::unsaved_text::may_leave;
use crate::logic::contexts::use_library_copies;
use crate::logic::contexts::use_selected_items;
use crate::logic::contexts::use_source_files;
use crate::logic::detail::{DetailMode, DetailSubject, DetailTab};
use crate::logic::library::{self, LibraryCopy};
use crate::logic::settings::{SelectionSidebarType, use_settings};
use crate::logic::sourcefiles::SourceFile;
use crate::logic::states::SelectedItemRepresentation;
use crate::logic::unsaved::UNSAVED;
use dioxus::prelude::*;
use editing::{OpenElement, said};
use history::HistoryButton;
use inline_editable::InlineEditable;
use rust_i18n::t;
use song_view::SongViewer;
use taking_along::{AddToSelectionButton, ExportButton};
use text_editor::{EditorKind, TextEditor};
use unite::UniteButtons;
use viewers::{ImageViewer, MarkdownViewer, PdfViewer, VideoViewer};

/// Puts the identifier of the open element into the address bar.
///
/// Deliberately not a navigation, which is what this used to be. The whole
/// route tree hangs in an animated outlet, and that outlet cross-fades on any
/// change of the route *value* — not only between one view and another. Going
/// from `/detail` to `/detail/a3f9c2b1` is such a change, so opening an element
/// mounted the detail view a second time next to the one already on screen and
/// faded between them: every element visibly loaded twice.
///
/// A link still *opens* an element through the route, which is the direction
/// that matters; only the write-back goes around the router. Nothing is pushed
/// onto the history either way, so the back button still leaves the view rather
/// than stepping through everything that was looked at in it.
///
/// The desktop has no address bar to keep in step, so there this does nothing.
fn show_element_in_address(id: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        // The address is built from the one in the bar, so that a deployment
        // under a base path — `/Cantara/` on GitHub Pages — is carried over
        // without having to be known here.
        let js = format!(
            "var base = location.pathname.split('/detail')[0].replace(/\\/$/, '');\
             history.replaceState(null, '', base + '/detail/' + {} + location.search + location.hash);",
            serde_json::to_string(id).unwrap_or_else(|_| "''".to_string())
        );
        let _ = document::eval(&js);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = id;
    }
}

/// The detail view: the same element list as the selection view, with one
/// element opened beside it.
///
/// `element` is what the URL carries after `/detail`: the identifier of the
/// element to open, or nothing. The view and the address bar are kept in step
/// in both directions — a link opens an element, and opening an element makes
/// the link, so it can be copied out of the address bar. See
/// [`crate::logic::element_id`] for what the identifier is.
#[component]
pub fn Detail(element: Vec<String>) -> Element {
    let source_files: Signal<Vec<SourceFile>> = use_source_files();
    let selected_items: Signal<Vec<SelectedItemRepresentation>> = use_selected_items();
    let library_copies = use_library_copies();
    let mut active_detailed_item_id: Signal<Option<usize>> = use_signal(|| None);
    let mut open_copy: Signal<Option<LibraryCopy>> = use_signal(|| None);
    // The identifier last written to the address from here. As long as that is
    // what is asked for, nobody has asked for anything else.
    let mut written_id: Signal<Option<String>> = use_signal(|| None);
    use_context_provider(|| OpenElement {
        source_files,
        library_copies,
        active: active_detailed_item_id,
        copy: open_copy,
        selected_items,
    });
    // Not a signal of this view's own: opening an element replaces the address,
    // which re-mounts this component, and a fresh signal would send the list
    // back to the songs every time a picture or a PDF was opened. See
    // [`crate::logic::states::LibraryFilterState`].
    let mut active_selection_filter: Signal<SelectionSidebarType> =
        use_context::<crate::logic::states::LibraryFilterState>().active;

    // What the URL asks for. Only the first segment means anything, so
    // `/detail/a3f9c2b1/whatever` opens the same element rather than nothing.
    // Held in a signal because the two effects below have to react to it, and a
    // value captured from the props would stay at whatever it was on the first
    // render.
    let mut requested_id: Signal<Option<String>> = use_signal(|| element.first().cloned());
    use_effect(use_reactive!(|element| {
        let from_url = element.first().cloned();
        if *requested_id.peek() != from_url {
            requested_id.set(from_url);
        }
    }));

    // The URL decides which element is open — on arrival, and whenever it
    // changes from outside (the back button, an edited address).
    //
    // The library is read here, so this runs again once the scan has finished:
    // a link that is opened cold arrives long before there is anything to
    // resolve it against. An identifier that names nothing is left alone; the
    // view then shows no element, which is what a link to a song that has since
    // been removed should do.
    //
    // Whoever asks for an element wants to see it. Where the list and the
    // element do not fit beside each other, that is the panel to begin with.
    let mut asked_for = use_signal(|| false);
    let mut element_panel: Signal<Option<std::rc::Rc<MountedData>>> = use_signal(|| None);
    use_effect(move || {
        if asked_for()
            && let Some(panel) = element_panel()
        {
            asked_for.set(false);
            spawn(async move {
                let _ = panel.scroll_to(ScrollBehavior::Instant).await;
            });
        }
    });
    use_effect(move || {
        let library = source_files.read();
        let copies = library_copies.read();

        // What is open stays open when the library changes around it. It is
        // looked for by where it lies and not by its identifier, which two
        // copies of a song have in common: once they differ, it would lead to
        // whichever comes first.
        if let Some(open) = open_copy.peek().as_ref()
            && *written_id.peek() == requested_id()
        {
            let now = library::find_again(&library, &copies, open).or_else(|| {
                requested_id().and_then(|id| crate::logic::element_id::resolve(&library, &id))
            });
            if now != *active_detailed_item_id.peek() {
                active_detailed_item_id.set(now);
            }
            return;
        }

        let resolved = requested_id().and_then(|id| {
            crate::logic::element_id::resolve(&library, &id).or_else(|| {
                // A link made where another copy stood for the element.
                let everywhere: Vec<LibraryCopy> = copies.all_of(&library);
                let files: Vec<SourceFile> =
                    everywhere.iter().map(|copy| copy.file.clone()).collect();
                crate::logic::element_id::resolve(&files, &id)
                    .and_then(|index| library::find_again(&library, &copies, &everywhere[index]))
            })
        });

        if resolved.is_none() || resolved == *active_detailed_item_id.peek() {
            return;
        }
        if active_detailed_item_id.peek().is_none() {
            active_detailed_item_id.set(resolved);
            // The list beside it would otherwise show another kind.
            if let Some(file) = resolved.and_then(|index| library.get(index)) {
                active_selection_filter.set(SelectionSidebarType::of(file.file_type));
            }
            asked_for.set(true);
            return;
        }
        // The address has changed under an open element, which nobody could be
        // asked about beforehand.
        spawn(async move {
            if may_leave().await {
                active_detailed_item_id.set(resolved);
            } else if let Some(id) = written_id.peek().clone() {
                requested_id.set(Some(id.clone()));
                show_element_in_address(&id);
            }
        });
    });

    // ... and the other way round: opening an element writes the address, so
    // that it always shows a link to what is on screen and can be copied out.
    //
    // Reading the identifier from the URL with `peek` keeps this effect out of
    // the other direction: it reacts to the element that is open, not to the
    // address that it writes itself.
    use_effect(move || {
        let library = source_files.read();
        let open_file = active_detailed_item_id().and_then(|index| library.get(index));
        let open_id = open_file.map(|file| crate::logic::element_id::of(file, &library));

        if let Some(file) = open_file {
            // Of an element in several places, the copy that is open already
            // stays the one that is followed.
            let copies = library_copies.read().of(file);
            let followed = open_copy
                .peek()
                .as_ref()
                .and_then(|open| copies.iter().find(|copy| copy.is_same_place(open)).cloned());
            open_copy.set(followed.or_else(|| copies.into_iter().next()));
            written_id.set(open_id.clone());
        }

        // While the library is still being scanned there is nothing to derive
        // an identifier from; writing the address then would throw away the
        // one the user arrived with before it could be resolved.
        if let Some(id) = open_id
            && Some(&id) != requested_id.peek().as_ref()
        {
            requested_id.set(Some(id.clone()));
            show_element_in_address(&id);
        }
    });

    // The search is the selection view's, so a library is searched the same way
    // whichever view the user is in.
    let filter_string: Signal<String> = use_signal(String::new);
    let mut search_results: Signal<Vec<crate::logic::search::SearchResult>> = use_signal(Vec::new);
    let remote = crate::components::remote_offers::use_remote_search(filter_string);
    let input_element_signal: Signal<Option<std::rc::Rc<MountedData>>> = use_signal(|| None);
    // Which hit the keyboard is on, so that Enter opens one without a click.
    let mut active_result: Signal<usize> = use_signal(|| 0);

    // The one way a hit is taken, whether it was clicked or pressed Enter on.
    // Here a hit is opened rather than collected — the search itself is the
    // selection view's, only what a hit means differs.
    let picker = crate::components::selection_components::search_ui::ResultPicker {
        results: search_results,
        remote,
        query: filter_string,
        action: ItemClickAction::OpenDetail,
        selected_items,
        source_files,
        active_detailed_item_id,
    };

    use_effect(move || {
        let query = filter_string.read().clone();
        // A changed query is a different list, so the keyboard starts at its
        // best hit again.
        active_result.set(0);
        if query.is_empty() {
            search_results.set(Vec::new());
        } else {
            search_results.set(crate::logic::search::search_source_files(
                &source_files.read(),
                &query,
            ));
        }
    });

    // Bring the open element into view. Opening a song from the search would
    // otherwise leave the list wherever it happened to be scrolled to. Done
    // from here rather than in the item, because an item only learns about a
    // change if it happens to re-mount — the presenter console scrolls its
    // active slide the same way.
    //
    // Only the list is scrolled. `scrollIntoView` would scroll everything
    // around it as well, and on a narrow screen take the reader back from the
    // element to the list.
    use_effect(move || {
        if active_detailed_item_id().is_some() {
            let _ = document::eval(
                "requestAnimationFrame(function () {
                     var el = document.querySelector('.selection_item-active');
                     var list = el && el.closest('.scrollable-container');
                     if (!list) return;
                     var item = el.getBoundingClientRect(), box = list.getBoundingClientRect();
                     if (item.top >= box.top && item.bottom <= box.bottom) return;
                     list.scrollBy({
                         top: (item.top + item.bottom - box.top - box.bottom) / 2,
                         behavior: 'smooth',
                     });
                 });",
            );
        }
    });

    // Kept beside the settings while the bar is being dragged: writing there
    // would redraw everything that reads them, with every pixel.
    let mut settings = use_settings();
    let list_percent: Signal<f64> =
        use_signal(|| splitter::within_limits(settings.peek().detail_list_percent));
    let mut columns: Signal<Option<std::rc::Rc<MountedData>>> = use_signal(|| None);

    // The element currently open, derived from the list selection so that the
    // two can never disagree.
    let subject = use_memo(move || {
        active_detailed_item_id()
            .and_then(|index| source_files.read().get(index).cloned())
            .and_then(|file| DetailSubject::of(&file))
    });

    rsx! {
        // The PDF viewer, for the scrolling document below. Registered here
        // rather than in the viewer component, which is mounted and unmounted
        // as elements are opened.
        document::Script { src: crate::logic::pdf::PDF_VIEWER_JS }
        document::Script { src: crate::logic::office::viewer::OFFICE_VIEWER_JS }
        div { class: "wrapper",
            header { class: "top-bar no-padding",
                SearchInput {
                    input_signal: filter_string,
                    element_signal: input_element_signal,
                    picker,
                    active_result,
                }

                // Inside the bar, so that the list can be hung off its bottom
                // edge rather than off a guess at how tall it is.
                if picker.is_open() {
                    SearchResults { picker, active_result }
                }
            }

            // The same shell the selection view uses: the floating icon bar and
            // the list rely on its layout, and building a grid of my own here
            // pushed them apart.
            main {
                id: "selection-content",
                class: "content content-background height-100",
                div {
                    class: "grid swipe-container height-100 detail-columns",
                    style: "--detail-list-width: {list_percent}%;",
                    onmounted: move |event: Event<MountedData>| columns.set(Some(event.data())),
                    div { class: "height-100 swipe-panel",
                        SelectionFilterSideBar { active_selection: active_selection_filter }
                        LibraryLoadingNotice {}
                        SourceItems {
                            kind: active_selection_filter(),
                            source_files,
                            active_detailed_item_id,
                            selected_items,
                            click_action: ItemClickAction::OpenDetail,
                        }
                    }

                    Splitter {
                        percent: list_percent,
                        columns,
                        label: t!("detail.column_width").to_string(),
                        onsettled: move |percent| {
                            settings.write().detail_list_percent = percent;
                            settings.peek().save();
                        },
                    }

                    // The panel and the scrolling area are two elements: the
                    // panel is what the swipe snaps to and is as tall as the
                    // row, and the pane inside it is what scrolls. (They had to
                    // be two for a different reason once — `adjustDivHeight` in
                    // the old `positioning.js` sized every scrolling box and
                    // then cleared the height of every panel, so one element
                    // carrying both classes came out unsized.)
                    div { class: "swipe-panel",
                        onmounted: move |event: Event<MountedData>| element_panel.set(Some(event.data())),
                        div { class: "detail-pane scrollable-container",
                            match subject() {
                                Some(subject) => rsx! { DetailPane { subject } },
                                None => rsx! {
                                    p { class: "detail-empty", {t!("detail.nothing_open").to_string()} }
                                },
                            }
                        }
                    }
                }
            }

            DetailFooter {}
        }
    }
}

/// The footer of the detail view. Mirrors the selection view's, minus the
/// controls that only make sense while assembling a presentation.
#[component]
fn DetailFooter() -> Element {
    let nav = navigator();

    rsx! {
        footer { class: "bottom-bar",
            div { class: "no-padding width-100", role: "group",
                button {
                    class: "outline secondary smaller-buttons",
                    title: t!("settings.settings_button").to_string(),
                    onclick: move |_| async move {
                        if may_leave().await {
                            nav.push(crate::Route::SettingsPage {});
                        }
                    },
                    // The selection view's footer says it this way too, and a
                    // button that keeps its words where the ones beside it
                    // have gone to icons looks like a different kind of thing.
                    span { class: "mobile-only",
                        Icon { icon: FaGear }
                    }
                    span { class: "desktop-only", {t!("settings.settings_button").to_string()} }
                }
                crate::components::element_creation::NewElementButton {}
                ViewModeToggle {}
            }
        }
    }
}

/// Switches between the two ways of working with a library.
///
/// Which one the program starts in is a setting, see
/// [`StartView`](crate::logic::settings::StartView).
#[component]
pub fn ViewModeToggle() -> Element {
    let nav = navigator();
    let route: crate::Route = use_route();
    let in_detail = matches!(route, crate::Route::Detail { .. });

    rsx! {
        button {
            // Named, so that the browser tests can reach the other view
            // without going through a tooltip that is translated — see
            // `tests/browser/library.js`.
            id: "view-mode-toggle",
            class: "outline secondary smaller-buttons",
            title: if in_detail { t!("detail.to_selection").to_string() } else { t!("detail.to_detail").to_string() },
            onclick: move |_| async move {
                if in_detail {
                    if may_leave().await {
                        nav.push(crate::Route::Selection {});
                    }
                } else {
                    nav.push(crate::Route::Detail { element: vec![] });
                }
            },
            // Like every other button of the bar: the icon where the bar is
            // narrow, the words where there is room. This one had only the
            // words, so on a narrow window it was the one control that still
            // said anything while the rest showed their icons.
            span { class: "mobile-only",
                if in_detail {
                    Icon { icon: FaList }
                } else {
                    Icon { icon: FaCircleInfo }
                }
            }
            span { class: "desktop-only",
                if in_detail {
                    {t!("detail.to_selection").to_string()}
                } else {
                    {t!("detail.to_detail").to_string()}
                }
            }
        }
    }
}

/// Deletes the open element, after asking.
///
/// Not there for one that lies only where nothing can be deleted, such as a
/// downloaded repository.
#[component]
fn DeleteButton(file: SourceFile) -> Element {
    let open_element: OpenElement = use_context();
    let copies = open_element.library_copies.read().of(&file);
    if !copies.iter().any(|copy| copy.origin.writable) {
        return rsx! {};
    }

    rsx! {
        button {
            id: "delete-element",
            class: "outline secondary smaller-buttons detail-remove",
            title: t!("detail.delete").to_string(),
            aria_label: t!("detail.delete").to_string(),
            onclick: move |_| {
                let file = file.clone();
                async move {
                    if let Err(error) = open_element.delete(&file).await {
                        message_box(said(&error)).await;
                    }
                }
            },
            Icon { icon: FaTrashCan, width: 16, height: 16 }
        }
    }
}

/// One opened element: its heading, its tabs, and the viewer or editor.
#[component]
fn DetailPane(subject: DetailSubject) -> Element {
    // Only a song that has notes or chords can be looked at as such. What was
    // chosen is kept: the next song that has some is shown with them again.
    let has_notes = use_signal(|| false);
    let has_chords = use_signal(|| false);
    let tabs: Vec<DetailTab> = subject
        .tabs()
        .iter()
        .copied()
        .filter(|tab| match tab {
            DetailTab::Notation => has_notes(),
            DetailTab::Chords => has_chords(),
            DetailTab::Text | DetailTab::Preview => true,
        })
        .collect();
    let mut active_tab = use_signal(|| tabs[0]);
    // Text that was left behind unsaved is come back to where it can be seen.
    let mut mode = use_signal(|| {
        let file = subject.source_file();
        let left_behind = UNSAVED.peek().as_ref().is_some_and(|unsaved| {
            crate::logic::sourcefiles::read_source_file(file)
                .is_ok_and(|saved| unsaved.belongs_to(file, &saved))
        });
        if left_behind {
            DetailMode::Edit
        } else {
            DetailMode::default()
        }
    });

    // A different element may not have the tab the previous one was showing.
    let current_tab = if tabs.contains(&active_tab()) {
        active_tab()
    } else {
        tabs[0]
    };

    let file = subject.source_file().clone();
    let open_element: OpenElement = use_context();

    // A file from a server library that is not kept whole is fetched when it
    // is opened; until it is here, there is nothing to show of it.
    let path = file.path.to_string_lossy().to_string();
    let fetching = use_resource(use_reactive!(|path| async move {
        crate::logic::server::ensure_local(std::slice::from_ref(&path)).await
    }));
    if crate::logic::server::needs_fetch(&path) && fetching.read().is_none() {
        return rsx! {
            div { class: "detail-header", h3 { { file.name } } }
            p { aria_busy: "true", { t!("detail.fetching").to_string() } }
        };
    }

    rsx! {
        div { class: "detail-header",
            h3 {
                InlineEditable {
                    value: file.name.clone(),
                    // Renaming means moving the file, which the web build
                    // cannot do — and a file from a server is named on the
                    // server, not by where this program keeps a copy.
                    editable: cfg!(not(target_arch = "wasm32"))
                        && crate::logic::server::item_of(&file.path.to_string_lossy()).is_none(),
                    on_commit: {
                        let file = file.clone();
                        move |new_name: String| {
                            let file = file.clone();
                            async move {
                                if let Err(error) = open_element.rename(&file, &new_name).await {
                                    log::error!("could not rename {}: {error}", file.name);
                                    message_box(said(&error)).await;
                                }
                            }
                        }
                    },
                }
            }

            div { class: "detail-header-actions",
                UniteButtons { file: file.clone() }
                HistoryButton { file: file.clone() }
                if subject.is_editable() {
                    button {
                        class: if mode() == DetailMode::Edit { "smaller-buttons" } else { "outline secondary smaller-buttons" },
                        onclick: move |_| async move {
                            if mode() == DetailMode::View {
                                mode.set(DetailMode::Edit);
                            } else if may_leave().await {
                                mode.set(DetailMode::View);
                            }
                        },
                        if mode() == DetailMode::Edit {
                            {t!("detail.stop_editing").to_string()}
                        } else {
                            {t!("detail.edit").to_string()}
                        }
                    }
                }
                // Of a Bible it is a passage that is added, in the other view.
                if file.file_type != crate::logic::sourcefiles::SourceFileType::Bible {
                    AddToSelectionButton { file: file.clone() }
                }
                ExportButton { file: file.clone() }
                DeleteButton { file: file.clone() }
            }
        }

        // Which repository this element belongs to, and the way to change it.
        // Shown for every element and not only the editable ones: a picture and
        // a PDF live in a repository exactly as a song does, and moving one is
        // the same job. It folds itself away, so it costs a line to someone who
        // only opened the element to read it.
        crate::components::element_creation::RepositoryPicker { file: file }

        if tabs.len() > 1 && mode() == DetailMode::View {
            div { class: "detail-tabs", role: "group",
                for tab in tabs.iter().copied() {
                    button {
                        key: "{tab.id()}",
                        class: if tab == current_tab { "smaller-buttons" } else { "outline secondary smaller-buttons" },
                        onclick: move |_| active_tab.set(tab),
                        {t!(tab.label_key()).to_string()}
                    }
                }
            }
        }

        // Every element type decides here what it looks like. Adding a variant
        // to `DetailSubject` makes this match incomplete, so a new type cannot
        // silently fall through to a blank pane.
        // In an element of its own, which changes nothing about how it is laid
        // out; for the reason see `SongNotation`.
        div { style: "display: contents;",
        match (&subject, mode()) {
            (DetailSubject::Image(file), _) => rsx! { ImageViewer { file: file.clone() } },
            (DetailSubject::Pdf(file), _) => rsx! { PdfViewer { file: file.clone() } },
            (DetailSubject::Presentation(file), _) => rsx! {
                crate::components::presentation_components::OfficeScrollView {
                    path: file.path.to_string_lossy().to_string(),
                }
            },
            (DetailSubject::Bible(file), _) => rsx! {
                crate::components::bible_components::BibleReader { file: file.clone() }
            },
            (DetailSubject::Video(file), _) => rsx! { VideoViewer { file: file.clone() } },
            (DetailSubject::Markdown(file), DetailMode::View) => rsx! {
                MarkdownViewer { file: file.clone() }
            },
            (DetailSubject::Markdown(file), DetailMode::Edit) => rsx! {
                TextEditor { file: file.clone(), kind: EditorKind::Markdown }
            },
            (DetailSubject::Song(file), DetailMode::View) => rsx! {
                SongViewer { file: file.clone(), tab: active_tab(), has_notes, has_chords }
            },
            (DetailSubject::Song(file), DetailMode::Edit) => rsx! {
                TextEditor { file: file.clone(), kind: EditorKind::Song }
            },
        }
        }
    }
}
