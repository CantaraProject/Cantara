use super::element_menu::ElementMenu;
use crate::components::bible_components::{
    BibleName, BiblePicker, NoBibleHint, take_in, use_modules,
};
use crate::components::icons::{FaCloud, FaLaptop, Icon, TrebleClef};
use crate::components::shared_components::{SourceTypeIcon, VideoIcon, element_type_name};
use crate::components::unsaved_text::may_leave;
use crate::logic::contexts::{use_library_copies, use_library_loading, use_library_progress};
use crate::logic::library::{Place, is_same_element};
use crate::logic::library_progress::Stage;
use crate::logic::settings::{SelectionSidebarType, use_settings};
use crate::logic::sourcefiles::{SourceFile, SourceFileType};
use crate::logic::states::SelectedItemRepresentation;
use dioxus::html::HasFileData;
use dioxus::prelude::*;
use rust_i18n::t;
use std::path::PathBuf;

/// What a click on an element in the list means.
///
/// The same list serves two views with opposite intents: the selection view
/// collects elements for a presentation, the detail view opens one to look at.
/// Making that explicit keeps the lists shared instead of duplicated — and the
/// detail view used to do nothing on a click because the behaviour was wired
/// straight into the item.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum ItemClickAction {
    /// Add the element to the presentation selection.
    #[default]
    AddToSelection,
    /// Open the element in the detail view.
    OpenDetail,
}

/// The mark at the right of an element that says where it lies.
#[component]
pub(crate) fn SourceMark(file: SourceFile) -> Element {
    let library_copies = use_library_copies();
    let place = library_copies.read().place_of(&file);
    let has_notes = library_copies.read().has_notes(&file);
    let meaning = match place {
        Place::Both => t!("selection.local_and_cloud"),
        Place::Local => t!("selection.only_local"),
        Place::Cloud => t!("selection.only_cloud"),
    }
    .to_string();

    rsx! {
        span {
            class: "source-mark",
            role: "img",
            title: "{meaning}",
            aria_label: "{meaning}",
            if place != Place::Cloud {
                Icon { icon: FaLaptop, width: 16, height: 16 }
            }
            if place != Place::Local {
                Icon { icon: FaCloud, width: 16, height: 16 }
            }
        }
        // After the other one, and so to the left of it: both float.
        if has_notes {
            span {
                class: "notes-mark",
                role: "img",
                title: t!("selection.has_notes").to_string(),
                aria_label: t!("selection.has_notes").to_string(),
                Icon { icon: TrebleClef, width: 8, height: 20 }
            }
        }
    }
}

/// How far reading the library is. Moves without saying how far until it is
/// known how much there is to read.
#[component]
pub(crate) fn LibraryProgressBar() -> Element {
    let progress = use_library_progress();
    let known = progress().filter(|now| now.total > 0);
    let label = match progress().map(|now| now.stage) {
        Some(Stage::Indexing) => t!("selection.library_indexing"),
        _ => t!("selection.library_loading"),
    }
    .to_string();

    rsx! {
        if let Some(now) = known {
            progress {
                class: "library-progress",
                aria_label: "{label}",
                value: now.done as f64,
                max: now.total as f64,
            }
        } else {
            progress { class: "library-progress", aria_label: "{label}" }
        }
    }
}

/// Says that the library is still being read, above what is known of it, and
/// after that the texts for the search.
#[component]
pub(crate) fn LibraryLoadingNotice() -> Element {
    let loading = use_library_loading();
    let progress = use_library_progress();
    // Not with every step, or the words would be read out as often.
    let indexing = use_memo(move || progress().is_some_and(|now| now.stage == Stage::Indexing));
    // Always there, so that a screen reader is told when it gets its words.
    rsx! {
        div { class: "library-loading", role: "status",
            if loading() {
                div { class: "library-loading-notice",
                    span { aria_busy: "true", {t!("selection.library_loading").to_string()} }
                    LibraryProgressBar {}
                }
            } else if indexing() {
                div { class: "library-loading-notice",
                    span { {t!("selection.library_indexing").to_string()} }
                    LibraryProgressBar {}
                }
            }
        }
    }
}

/// The elements of one kind in the library.
#[component]
pub(crate) fn SourceItems(
    kind: SelectionSidebarType,
    source_files: Signal<Vec<SourceFile>>,
    active_detailed_item_id: Signal<Option<usize>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    #[props(default)] click_action: ItemClickAction,
) -> Element {
    match kind {
        SelectionSidebarType::Pictures => {
            return rsx! {
                ImageSourceItems { source_files, active_detailed_item_id, selected_items, click_action }
            };
        }
        SelectionSidebarType::Markdown => {
            return rsx! {
                MarkdownSourceItems { source_files, active_detailed_item_id, selected_items, click_action }
            };
        }
        // A passage is chosen, and a translation is opened to read in it.
        SelectionSidebarType::Bible => {
            return match click_action {
                ItemClickAction::AddToSelection => rsx! {
                    BiblePicker { selected_items }
                },
                ItemClickAction::OpenDetail => rsx! {
                    BibleSourceItems { source_files, active_detailed_item_id, selected_items, click_action }
                },
            };
        }
        SelectionSidebarType::Songs
        | SelectionSidebarType::Videos
        | SelectionSidebarType::Presentations => {}
    }

    rsx! {
        // A list of another kind is another one, and starts at its top. A loop
        // over the one there is, because a key counts for nothing elsewhere.
        for kind in [kind] {
            PlainSourceItems {
                key: "{kind:?}",
                kind,
                source_files,
                active_detailed_item_id,
                selected_items,
                click_action,
            }
        }
    }
}

/// How many elements of a list are drawn in one go.
///
/// A library has thousands of them, and the window stands still for as long as
/// it takes to draw what it is given. So it is given more than fits on a
/// screen, and the rest piece by piece, with time to answer in between.
const DRAWN_AT_ONCE: usize = 200;

/// The elements of a list that shows their names and nothing below them.
#[component]
fn PlainSourceItems(
    kind: SelectionSidebarType,
    source_files: Signal<Vec<SourceFile>>,
    active_detailed_item_id: Signal<Option<usize>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    click_action: ItemClickAction,
) -> Element {
    let positions = use_memo(move || positions_of(&source_files.read(), kind));
    let mut drawn: Signal<usize> = use_signal(|| DRAWN_AT_ONCE);
    let mut drawing = use_signal(|| false);
    use_effect(move || {
        if *drawing.peek() || *drawn.peek() >= positions.read().len() {
            return;
        }
        drawing.set(true);
        spawn(async move {
            while *drawn.peek() < positions.peek().len() {
                // Waited for in the page, which is through with the last piece
                // when it answers: one that is slower than this thread would
                // otherwise be given more and more and get round to nothing.
                let _ = document::eval("await new Promise(r => setTimeout(r, 30))").await;
                drawn += DRAWN_AT_ONCE;
            }
            drawing.set(false);
        });
    });

    let positions = positions.read();
    // The open element is scrolled to, so it has to be there.
    let open = active_detailed_item_id()
        .and_then(|open| positions.iter().position(|id| *id == open))
        .map_or(0, |at| at + 1);

    rsx! {
        div {
            class: "scrollable-container",
            for (index, ids) in positions.chunks(DRAWN_AT_ONCE).enumerate()
                .take(drawn().max(open).div_ceil(DRAWN_AT_ONCE))
            {
                SourceItemsPiece {
                    key: "{index}",
                    ids: ids.to_vec(),
                    kind,
                    source_files,
                    active_detailed_item_id,
                    selected_items,
                    click_action,
                }
            }
        }
    }
}

/// Some of the elements of a list. A component of its own, so that those that
/// are there are left alone when more are added.
#[component]
fn SourceItemsPiece(
    ids: Vec<usize>,
    kind: SelectionSidebarType,
    source_files: Signal<Vec<SourceFile>>,
    active_detailed_item_id: Signal<Option<usize>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    click_action: ItemClickAction,
) -> Element {
    rsx! {
        for id in ids {
            SourceItem {
                key: "{id}",
                id,
                source_files,
                active_detailed_item_id,
                selected_items,
                click_action,
                // A plain list of names rather than a strip of preview
                // frames, as the pictures have. Making a still from a
                // video means decoding it, and Cantara decodes no video
                // itself — the web view does that, and only for the one
                // that is playing.
                leading: match kind {
                    SelectionSidebarType::Videos => Some(rsx! {
                        span { class: "selected-item-type", VideoIcon {} }
                    }),
                    SelectionSidebarType::Presentations => Some(rsx! {
                        FormatMark { source_files, id }
                    }),
                    _ => None,
                },
            }
        }
    }
}

/// Which format a presentation file has, before its name: the same service is
/// often there as a PDF and as the presentation it was made from.
#[component]
fn FormatMark(source_files: Signal<Vec<SourceFile>>, id: usize) -> Element {
    let source_files = source_files.read();
    let Some(file) = source_files.get(id) else {
        return rsx! {};
    };
    let name = element_type_name(file);

    rsx! {
        span {
            class: "selected-item-type",
            role: "img",
            title: "{name}",
            aria_label: "{name}",
            SourceTypeIcon { file_type: file.file_type }
        }
    }
}

/// The translations of the Bible in the library.
#[component]
fn BibleSourceItems(
    source_files: Signal<Vec<SourceFile>>,
    active_detailed_item_id: Signal<Option<usize>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    click_action: ItemClickAction,
) -> Element {
    let modules = use_modules();
    let mut settings = use_settings();
    let positions = positions_of(&source_files.read(), SelectionSidebarType::Bible);
    // The translations read beside the open one are chosen with it — as long
    // as it is a translation that is open.
    let compared: Vec<SourceFile> =
        if active_detailed_item_id().is_some_and(|open| positions.contains(&open)) {
            let beside = settings.read().bible.beside.clone();
            modules()
                .unwrap_or_default()
                .into_iter()
                .filter(|module| beside.iter().any(|id| id == module.id()))
                .map(|module| module.file)
                .collect()
        } else {
            Vec::new()
        };

    rsx! {
        div { class: "scrollable-container",
            NoBibleHint {}
            for id in positions {
                SourceItem {
                    key: "{id}",
                    id,
                    source_files,
                    active_detailed_item_id,
                    selected_items,
                    click_action,
                    also_active: source_files.read().get(id).is_some_and(|file| compared.contains(file)),
                    // A translation clicked on is read on its own again.
                    on_open: move |_| {
                        if !settings.peek().bible.beside.is_empty() {
                            settings.write().bible.beside.clear();
                            settings.peek().save();
                        }
                    },
                    if let Some(file) = source_files.read().get(id).cloned() {
                        BibleName { file }
                    }
                }
            }
        }
    }
}

/// Opens another element in the detail view, unless there is something in the
/// editor the user does not want to lose.
pub(crate) fn open_in_detail(mut active_detailed_item_id: Signal<Option<usize>>, id: usize) {
    if *active_detailed_item_id.peek() == Some(id) {
        return;
    }
    spawn(async move {
        // With nothing open, what is unsaved is not in the way: it was left
        // behind earlier, and may be what is being come back to.
        if active_detailed_item_id.peek().is_none() || may_leave().await {
            active_detailed_item_id.set(Some(id));
        }
    });
}

/// Where the elements of one list are in the library.
fn positions_of(source_files: &[SourceFile], list: SelectionSidebarType) -> Vec<usize> {
    source_files
        .iter()
        .enumerate()
        .filter(|(_, file)| SelectionSidebarType::of(file.file_type) == list)
        .map(|(id, _)| id)
        .collect()
}

/// Keeps the keys that press a control with that control.
///
/// The view sends every key that can be typed to the search field, the space
/// bar included, which would take the focus away before the press counted.
pub(crate) fn keep_key_press(event: Event<KeyboardData>) {
    if presses(&event.key()) {
        event.stop_propagation();
    }
}

/// Whether a key does to a focused element what a click does.
pub(crate) fn presses(key: &Key) -> bool {
    match key {
        Key::Named(NamedKey::Enter) => true,
        Key::Character(character) => character == " ",
        _ => false,
    }
}

/// Which way an arrow key goes in the list: the property of the focused element
/// that holds the next one.
fn neighbour(key: &Key) -> Option<&'static str> {
    match key {
        Key::Named(NamedKey::ArrowDown) => Some("nextElementSibling"),
        Key::Named(NamedKey::ArrowUp) => Some("previousElementSibling"),
        _ => None,
    }
}

/// Moves the focus to the element beside the focused one, if there is one. A
/// library has hundreds of them, too many to reach one by one with the tab key
/// alone.
fn focus_neighbour(neighbour: &str) {
    let _ = document::eval(&format!(
        "var next = document.activeElement && document.activeElement.{neighbour};
         if (next && next.matches('.selection_item')) {{ next.focus(); }}"
    ));
}

/// One element of the list.
///
/// What is drawn beside or below its name differs by kind and is handed in;
/// everything it *does* is the same for all of them.
#[component]
fn SourceItem(
    source_files: Signal<Vec<SourceFile>>,
    id: usize,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    active_detailed_item_id: Signal<Option<usize>>,
    click_action: ItemClickAction,
    /// What stands before the name.
    leading: Option<Element>,
    /// What stands below the name.
    children: Element,
    /// Shown as chosen although another element is the one that is open.
    #[props(default)]
    also_active: bool,
    /// Called when it is clicked to be opened.
    on_open: Option<EventHandler<()>>,
) -> Element {
    let menu = use_hook(try_consume_context::<ElementMenu>);

    let source_file = source_files.read().get(id).cloned();
    let Some(source_file) = source_file else {
        return rsx! {};
    };

    let mut take = move || match click_action {
        ItemClickAction::AddToSelection => {
            if let Some(file) = source_files.peek().get(id).cloned() {
                selected_items
                    .write()
                    .push(SelectedItemRepresentation::new_with_sourcefile(file));
            }
        }
        ItemClickAction::OpenDetail => {
            if let Some(on_open) = on_open {
                on_open.call(());
            }
            open_in_detail(active_detailed_item_id, id);
        }
    };

    rsx! {
        div {
            role: "button",
            class: if also_active || active_detailed_item_id() == Some(id) {
                "outline secondary selection_item selection_item-active"
            } else {
                "outline secondary selection_item"
            },
            tabindex: 0,
            onclick: move |_| take(),
            // A `div` is not a button to the browser, whatever its role says:
            // it takes the focus, and no key presses it.
            onkeydown: move |event: Event<KeyboardData>| {
                if let Some(neighbour) = neighbour(&event.key()) {
                    event.prevent_default();
                    event.stop_propagation();
                    focus_neighbour(neighbour);
                } else if presses(&event.key()) && event.modifiers().is_empty() && !event.is_auto_repeating() {
                    // The space bar would scroll the list as well.
                    event.prevent_default();
                    event.stop_propagation();
                    take();
                }
            },
            oncontextmenu: move |event: Event<MouseData>| match click_action {
                ItemClickAction::AddToSelection => {
                    if let Some(menu) = menu {
                        menu.open(&event, source_files.peek().get(id).cloned());
                    }
                }
                ItemClickAction::OpenDetail => take(),
            },
            {leading}
            SourceMark { file: source_file.clone() }
            {source_file.name.clone()}
            {children}
        }
    }
}

/// A scaled-down copy of a picture, inlined into the page — a file system path
/// in `src` is nothing a web view can fetch, and the picture itself is far more
/// than a list needs.
#[component]
fn Thumbnail(
    name: String,
    /// `None` until it has been made; see [`crate::logic::images`].
    thumbnail: Option<String>,
) -> Element {
    rsx! {
        br {}
        // The box keeps its size while the thumbnail is being made, so the
        // list does not jump about as the pictures come in.
        if let Some(thumbnail) = thumbnail {
            // The web view decodes a picture before it can draw it, and a
            // library's worth of them decoded at once is a stall of its own —
            // after all the work of not reading them on the render. `lazy`
            // leaves the ones that are scrolled out of sight alone, `async`
            // keeps the decoding of the rest off the thread that draws.
            img {
                height: "300px",
                src: "{thumbnail}",
                alt: "{name}",
                loading: "lazy",
                decoding: "async",
            }
        } else {
            div { class: "picture-placeholder", aria_busy: true }
        }
    }
}

#[component]
fn ImageSourceItems(
    source_files: Signal<Vec<SourceFile>>,
    active_detailed_item_id: Signal<Option<usize>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    click_action: ItemClickAction,
) -> Element {
    // Counts up as thumbnails arrive; reading it here is what makes the list
    // draw them. See [`crate::logic::images`] for why they are not simply read
    // while this renders — doing that froze the window for as long as it took
    // to encode every photograph in the library.
    let mut thumbnails_ready: Signal<u64> = use_signal(crate::logic::images::thumbnail_generation);

    use_effect(move || {
        let paths: Vec<std::path::PathBuf> = source_files
            .read()
            .iter()
            .filter(|file| file.file_type == SourceFileType::Image)
            .map(|file| file.path.clone())
            .collect();
        crate::logic::images::prepare_thumbnails(paths);

        // The pictures are made on threads, which cannot write to a signal, so
        // the list looks for new ones instead. It stops as soon as they are
        // all in; a scan that brings more starts this effect again.
        spawn(async move {
            loop {
                let generation = crate::logic::images::thumbnail_generation();
                if generation != *thumbnails_ready.peek() {
                    thumbnails_ready.set(generation);
                }
                if !crate::logic::images::thumbnails_in_progress() {
                    return;
                }
                let _ = document::eval("await new Promise(r => setTimeout(r, 150))").await;
            }
        });
    });

    // Read here, while rendering, because that is the only thing that
    // subscribes this list to it. The task above sets it as pictures arrive,
    // but a signal written that nobody read during a render notifies nobody —
    // the thumbnails would then appear only when something *else* happened to
    // redraw the list.
    let _ = thumbnails_ready();

    rsx! {
        div {
            class: "scrollable-container",
            // The thumbnail is looked up here and handed down, rather than
            // each item reading the counter for itself. Reading it there made
            // every picture in the library re-render each time any one of them
            // arrived; this way an item is redrawn when *its* thumbnail turns
            // up and not before.
            for (id , name , thumbnail) in source_files
                .read()
                .iter()
                .enumerate()
                .filter(|(_, sf)| sf.file_type == SourceFileType::Image)
                .map(|(id, sf)| (id, sf.name.clone(), crate::logic::images::thumbnail(&sf.path)))
            {
                SourceItem {
                    key: "{id}",
                    id,
                    source_files,
                    active_detailed_item_id,
                    selected_items,
                    click_action,
                    Thumbnail { name, thumbnail }
                }
            }
        }
    }
}

#[component]
fn MarkdownSourceItems(
    source_files: Signal<Vec<SourceFile>>,
    active_detailed_item_id: Signal<Option<usize>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    click_action: ItemClickAction,
) -> Element {
    let mut spontaneous_text: Signal<String> = use_signal(String::new);

    rsx! {
        div {
            class: "scrollable-container",
            for id in positions_of(&source_files.read(), SelectionSidebarType::Markdown) {
                SourceItem {
                    key: "{id}",
                    id,
                    source_files,
                    active_detailed_item_id,
                    selected_items,
                    click_action,
                }
            }
            details {
                summary { {t!("selection.markdown.add_text").to_string()} }
                textarea {
                    rows: "8",
                    placeholder: t!("selection.markdown.placeholder").to_string(),
                    value: spontaneous_text,
                    // What is typed here is not a search.
                    onkeydown: move |event: Event<KeyboardData>| event.stop_propagation(),
                    oninput: move |event| {
                        spontaneous_text.set(event.value());
                    },
                }
                button {
                    class: "outline",
                    disabled: spontaneous_text.read().trim().is_empty(),
                    onclick: move |_| {
                        let text = spontaneous_text.read().clone();
                        if !text.trim().is_empty() {
                            let source_file = SourceFile {
                                name: t!("selection.markdown.spontaneous_name").to_string(),
                                path: std::path::PathBuf::new(),
                                file_type: SourceFileType::Markdown,
                                md5_hash: None,
                                relative_path: None,
                            };
                            let mut item = SelectedItemRepresentation::new_with_sourcefile(source_file);
                            item.inline_markdown = Some(text);
                            selected_items.write().push(item);
                            spontaneous_text.set(String::new());
                        }
                    },
                    {t!("selection.markdown.add_button").to_string()}
                }
            }
        }
    }
}

#[component]
pub(crate) fn SourceDetailView(
    source_files: Signal<Vec<SourceFile>>,
    active_detailed_item_id: Signal<Option<usize>>,
) -> Element {
    let active_id = *active_detailed_item_id.read();
    let Some(active_id) = active_id else {
        return rsx! {};
    };
    let item = source_files.read().get(active_id).cloned();
    let Some(item) = item else {
        return rsx! {};
    };
    let path_string = item.path.to_string_lossy().to_string();

    rsx! {
        dialog { style: "position: fixed", open: true,
            article {
                header {
                    p { {t!("selection.detail_view").to_string()} }
                }
                table {
                    tbody {
                        tr {
                            td {
                                strong { {t!("general.type").to_string()} }
                            }
                            td {
                                { element_type_name(&item) }
                            }
                        }
                        tr {
                            td {
                                strong { {t!("general.title").to_string()} }
                            }
                            td { {item.name} }
                        }
                        tr {
                            td {
                                strong { {t!("general.file_path").to_string()} }
                            }
                            td { {path_string} }
                        }
                    }
                }
                footer {
                    button { onclick: move |_| { active_detailed_item_id.set(None) },
                        {t!("general.close").to_string()}
                    }
                }
            }
        }
    }
}

pub(crate) async fn process_dropped_files(
    event: DragEvent,
    source_files: Signal<Vec<SourceFile>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
) {
    for file in event.data().files() {
        // Whatever cannot be shown is left out, and the rest is taken.
        if let Err(problem) = add_file(&file, None, source_files, selected_items).await {
            log::warn!("'{}' was not added: {problem}", file.name());
        }
    }
}

/// Adds a file the user has dropped or chosen to the selection. `kept` is where
/// it has been put, if it is to stay; otherwise it is there for as long as the
/// program runs.
pub(crate) async fn add_file(
    file: &dioxus::html::FileData,
    kept: Option<PathBuf>,
    source_files: Signal<Vec<SourceFile>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
) -> Result<(), String> {
    let file_name = file.name();
    // The same classifier the directory scan uses, so a file that can be
    // opened from a repository can also be dropped onto the window.
    let Some(file_type) = SourceFileType::of(&file_name) else {
        return Err(t!("detail.add_unknown_kind").to_string());
    };
    if file_type == SourceFileType::Bible {
        let bytes = file.read_bytes().await.map_err(|error| error.to_string())?;
        return take_in(&file_name, &bytes, source_files).await;
    }

    // Where there is a file system, the file is used where it lies …
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = file_type;
        let path = match kept {
            Some(path) => path,
            // … but for one the page has handed over, which goes with the
            // dialog it was chosen in.
            None if cfg!(target_os = "android") => {
                let folder = std::env::temp_dir().join(format!("cantara-{}", uuid::Uuid::new_v4()));
                let path = folder.join(&file_name);
                std::fs::create_dir_all(&folder)
                    .and_then(|()| std::fs::copy(file.path(), &path))
                    .map_err(|error| error.to_string())?;
                path
            }
            None => file.path(),
        };
        // A copy is named anew if there was one of its name already.
        let name = path
            .file_name()
            .map_or(file_name, |name| name.to_string_lossy().to_string());
        add_file_at_path(path, &name, source_files, selected_items);
        Ok(())
    }

    // A browser has none, so the bytes have to be carried into the VFS
    // whatever they weigh.
    #[cfg(target_arch = "wasm32")]
    {
        use crate::logic::settings::RepositoryType;
        let mut selected_items = selected_items;

        let _ = kept;
        let content = file.read_bytes().await.map_err(|error| error.to_string())?;
        let md5_hash = Some(format!("{:x}", md5::compute(&*content)));
        let vfs_path = format!("drop://{file_name}");
        RepositoryType::store_web_file(&vfs_path, content.to_vec());
        let sf = SourceFile {
            name: SourceFileType::display_name(&file_name),
            path: PathBuf::from(&vfs_path),
            file_type,
            md5_hash,
            relative_path: None,
        };
        selected_items
            .write()
            .push(SelectedItemRepresentation::new_with_sourcefile(sf.clone()));
        add_to_library(source_files, sf);
        Ok(())
    }
}

/// Lists a file that was dropped, unless the library has it already.
fn add_to_library(mut source_files: Signal<Vec<SourceFile>>, file: SourceFile) {
    let known = source_files
        .peek()
        .iter()
        .any(|entry| is_same_element(entry, &file));
    if !known {
        source_files.write().push(file);
    }
}

/// Adds a file that lies on this computer to the selection (and to the
/// library list, so that it can be found again), as a drop onto the window
/// does. A file of a kind Cantara cannot show is skipped; whether it was added
/// is returned.
///
/// Also where a dropped file ends up that the web view had already set out to
/// open instead — see [`crate::logic::file_drop`].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn add_file_at_path(
    file_path: std::path::PathBuf,
    file_name: &str,
    source_files: Signal<Vec<SourceFile>>,
    mut selected_items: Signal<Vec<SelectedItemRepresentation>>,
) -> bool {
    let Some(file_type) = SourceFileType::of(file_name) else {
        log::info!("Skipping dropped file with unsupported extension: {file_name}");
        return false;
    };
    if file_type == SourceFileType::Bible {
        let name = file_name.to_string();
        spawn(async move {
            let taken = match std::fs::read(&file_path) {
                Ok(bytes) => take_in(&name, &bytes, source_files).await,
                Err(error) => Err(error.to_string()),
            };
            if let Err(problem) = taken {
                log::warn!("'{name}' was not added: {problem}");
            }
        });
        return true;
    }
    let stem = SourceFileType::display_name(file_name);
    // Where the file already lies is where it stays, so nothing about
    // it has to be read to add it — and a dropped video is not read at
    // all. Dropping one used to pull the whole file through memory for
    // a hash that was thrown away with the bytes, which is why adding
    // a video took as long as it did. See
    // [`crate::logic::sourcefiles::fingerprint`].
    let md5_hash = crate::logic::sourcefiles::fingerprint(&file_path);

    let sf = SourceFile {
        name: stem,
        path: file_path,
        file_type,
        md5_hash,
        relative_path: None,
    };
    selected_items
        .write()
        .push(SelectedItemRepresentation::new_with_sourcefile(sf.clone()));
    add_to_library(source_files, sf);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The selection view does not pass the action, so the default decides what
    /// a click there does. It has to stay "collect for the presentation" —
    /// anything else would silently repurpose the main view.
    #[test]
    fn test_a_click_collects_by_default() {
        assert_eq!(ItemClickAction::default(), ItemClickAction::AddToSelection);
    }

    /// What a real button does: Enter and the space bar press it, and no other
    /// key does.
    #[test]
    fn test_enter_and_space_press_an_element() {
        assert!(presses(&Key::Named(NamedKey::Enter)));
        assert!(presses(&Key::Character(" ".to_string())));
        assert!(!presses(&Key::Named(NamedKey::Tab)));
        assert!(!presses(&Key::Character("a".to_string())));
    }

    /// The two intents must stay distinguishable; the detail view showed
    /// nothing at all while both lived in one hard-wired handler.
    #[test]
    fn test_the_two_intents_are_distinct() {
        assert_ne!(ItemClickAction::AddToSelection, ItemClickAction::OpenDetail);
    }
}
