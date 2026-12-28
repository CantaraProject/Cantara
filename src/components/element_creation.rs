//! Adding elements to the library, and putting one into another repository.
//!
//! Both belong to the detail view, and both are the same kind of thing: a
//! change to the files of the library rather than to what is on screen. The
//! rules they follow live in [`crate::logic::repository_files`] and
//! [`crate::logic::library_target`] — nothing is ever overwritten, and only a
//! local folder or a library on a server can be written to. What is here is the
//! asking: which repository, what name, which files, and for a song the chance
//! to paste the text in and have its verses found.
//!
//! A browser has no folders to write into. There, both appear only where a
//! server is logged in to: a button that can only report that there is nowhere
//! to put anything is worse than no button.

use crate::components::file_input::FileInput;
use crate::components::icons::{FaPlus, Icon};
use crate::components::shared_components::translate;
use crate::logic::contexts::use_library_copies;
use crate::logic::library_target::{
    ServerLibrary, has_server, server_libraries, upload, upload_element,
};
use crate::logic::repository_files::{NewFileKind, file_name_for};
use crate::logic::server::item_of;
use crate::logic::settings::{Settings, use_settings};
use crate::logic::song_text::{Guess, guess};
use crate::logic::sourcefiles::{SourceFile, SourceFileType};
use crate::logic::states::LibraryRefresh;
use dioxus::html::FileData;
use dioxus::prelude::*;
use rust_i18n::t;
use std::path::PathBuf;

rust_i18n::i18n!("locales", fallback = "en");

/// Somewhere a file can be put.
#[derive(Clone, PartialEq)]
pub(crate) enum Target {
    /// A repository that is a folder, by its position in the settings.
    Folder(usize, String),
    Server(ServerLibrary),
}

impl Target {
    fn label(&self) -> &str {
        match self {
            Target::Folder(_, name) => name,
            Target::Server(library) => &library.label,
        }
    }
}

/// The repositories on this computer a file can be written into.
///
/// A repository that is not a local folder, or one the user has marked
/// read-only, cannot be a target — see
/// [`Settings::writable_repositories`](crate::logic::settings::Settings::writable_repositories).
pub(crate) fn folders(settings: &Settings) -> Vec<Target> {
    if cfg!(target_arch = "wasm32") {
        return Vec::new();
    }
    settings
        .writable_repositories()
        .into_iter()
        .map(|(index, repository)| Target::Folder(index, repository.name.clone()))
        .collect()
}

/// Puts new content under `name` where it belongs. Gives back where that is,
/// if it is a folder.
async fn store(
    target: &Target,
    name: &str,
    content: Vec<u8>,
    settings: Signal<Settings>,
) -> Result<Option<PathBuf>, String> {
    match target {
        #[cfg(not(target_arch = "wasm32"))]
        Target::Folder(index, _) => {
            let folder = settings
                .peek()
                .repository_folder(*index)
                .ok_or_else(|| t!("detail.new_needs_writable_repository").to_string())?;
            crate::logic::repository_files::create(&folder, name, &content)
                .map(Some)
                .map_err(|problem| said(problem.message_key()))
        }
        #[cfg(target_arch = "wasm32")]
        Target::Folder(..) => {
            let _ = settings;
            Err(t!("detail.no_write_on_web").to_string())
        }
        Target::Server(library) => upload(library, name, content)
            .await
            .map(|_| None)
            .map_err(|problem| said(problem.message_key())),
    }
}

/// Puts a file the user has picked where it belongs. Gives back where that is,
/// if it is a folder.
pub(crate) async fn store_picked(
    target: &Target,
    file: &FileData,
    settings: Signal<Settings>,
) -> Result<Option<PathBuf>, String> {
    let name = file.name();
    if SourceFileType::of(&name).is_none() {
        return Err(t!("detail.add_unknown_kind").to_string());
    }
    // From disk to disk without passing through memory: a video may be larger
    // than that.
    #[cfg(not(target_arch = "wasm32"))]
    if let Target::Folder(index, _) = target
        && file.path().is_file()
        && let Some(folder) = settings.peek().repository_folder(*index)
    {
        return crate::logic::repository_files::copy_into(&file.path(), &folder)
            .map(Some)
            .map_err(|problem| said(problem.message_key()));
    }
    let content = file.read_bytes().await.map_err(|error| error.to_string())?;
    store(target, &name, content.to_vec(), settings).await
}

fn said((key, parameters): (&'static str, Vec<(&'static str, String)>)) -> String {
    translate(key, &parameters)
}

/// Where to put it, out of `targets`.
#[component]
pub(crate) fn TargetSelect(targets: Vec<Target>, chosen: Signal<usize>) -> Element {
    rsx! {
        select {
            onchange: move |event| {
                if let Ok(index) = event.value().parse::<usize>() {
                    chosen.set(index);
                }
            },
            for (index, target) in targets.iter().enumerate() {
                option {
                    key: "{index}",
                    value: "{index}",
                    selected: chosen() == index,
                    "{target.label()}"
                }
            }
        }
    }
}

/// The button that starts a new element, and the dialog behind it.
#[component]
pub fn NewElementButton() -> Element {
    let mut open = use_signal(|| false);
    let settings = use_settings();
    let possible = use_memo(move || {
        let settings = settings.read();
        !folders(&settings).is_empty() || has_server(&settings)
    });

    if cfg!(target_arch = "wasm32") && !possible() {
        return rsx! {};
    }

    rsx! {
        button {
            id: "new-element",
            // The same classes as the buttons beside it in the footer group.
            // Without `smaller-buttons` this one keeps Pico's full height and
            // stands taller than the row it is in.
            class: "outline secondary smaller-buttons",
            // Without a place to write to there is nothing this could do.
            // Disabled rather than hidden, with the reason on hover: a user
            // who has only remote libraries should learn why, not wonder
            // where the button went.
            disabled: !possible(),
            title: match possible() {
                true => t!("detail.new_element").to_string(),
                false => t!("detail.new_needs_writable_repository").to_string(),
            },
            onclick: move |_| open.set(true),
            // Icon where the bar is narrow, words where there is room — the
            // settings button next to it says it the same way.
            span { class: "mobile-only",
                Icon { icon: FaPlus }
            }
            span { class: "desktop-only", { t!("detail.new_element").to_string() } }
        }

        if open() {
            NewElementDialog { open }
        }
    }
}

/// What the dialog adds.
#[derive(Clone, Copy, PartialEq)]
enum Adding {
    New(NewFileKind),
    /// Files there are already: pictures, PDFs, videos, songs …
    Files,
}

/// Asking what to create, and creating it.
#[component]
fn NewElementDialog(open: Signal<bool>) -> Element {
    let settings = use_settings();
    let mut library_refresh = use_context::<LibraryRefresh>();
    // The folders are known; the servers have to be asked, and their
    // libraries are added behind the folders when they answer.
    let on_servers =
        use_resource(move || async move { server_libraries(&settings.peek().clone()).await });
    let targets = use_memo(move || {
        let mut targets = folders(&settings.read());
        if let Some(libraries) = on_servers.read().as_ref() {
            targets.extend(libraries.iter().cloned().map(Target::Server));
        }
        targets
    });

    let mut kind = use_signal(|| Adding::New(NewFileKind::Song));
    let mut picked: Signal<Vec<FileData>> = use_signal(Vec::new);
    let mut busy = use_signal(|| false);
    let mut title = use_signal(String::new);
    let mut pasted = use_signal(String::new);
    let mut error: Signal<Option<String>> = use_signal(|| None);

    // Where it goes. The first folder to begin with, which is the one most
    // installations have.
    let target = use_signal(|| 0usize);

    // What Cantara makes of the pasted text, recomputed as it is typed or
    // pasted. Shown before anything is written: the guess is a head start, and
    // the user is the one who decides whether it is a good one.
    let guessed: Memo<Guess> = use_memo(move || match kind() == Adding::New(NewFileKind::Song) {
        true => guess(&pasted()),
        false => Guess::default(),
    });

    // A pasted text that names the song saves typing the title twice.
    use_effect(move || {
        let found = guessed().title;
        if !found.is_empty() && title.peek().trim().is_empty() {
            title.set(found);
        }
    });

    // Not while something is on its way: the dialog is where it is said that
    // it did not arrive.
    let mut close = move || {
        if !busy() {
            open.set(false);
        }
    };

    let save = move || async move {
        if busy() {
            return;
        }
        let Some(target) = targets.peek().get(target()).cloned() else {
            error.set(Some(t!("detail.new_needs_writable_repository").to_string()));
            return;
        };
        error.set(None);
        busy.set(true);

        let mut problems: Vec<String> = Vec::new();
        match kind() {
            Adding::New(kind) => {
                let chosen_title = title().trim().to_string();
                let content = new_content(kind, &chosen_title, &guessed());
                let stored = match content {
                    Ok(content) => {
                        let name = file_name_for(&chosen_title, kind);
                        store(&target, &name, content.into_bytes(), settings).await
                    }
                    Err(problem) => Err(problem),
                };
                problems.extend(stored.err());
            }
            Adding::Files => {
                let mut left = Vec::new();
                for file in picked() {
                    if let Err(problem) = store_picked(&target, &file, settings).await {
                        problems.push(format!("{}: {problem}", file.name()));
                        left.push(file);
                    }
                }
                // What has arrived is not added again by another try.
                picked.set(left);
            }
        }

        busy.set(false);
        // The files are where they belong; the list has to be read again
        // before they can be seen.
        library_refresh.request();
        match problems.is_empty() {
            true => open.set(false),
            false => error.set(Some(problems.join("\n"))),
        }
    };

    let nothing_to_add =
        targets().is_empty() || (kind() == Adding::Files && picked.read().is_empty());

    rsx! {
        div { class: "modal-overlay export-menu-overlay", onclick: move |_| close(),
            div {
                class: "export-menu-modal new-element-modal",
                onclick: move |event: Event<MouseData>| event.stop_propagation(),

                h3 { { t!("detail.new_element").to_string() } }

                // Everything between the heading and the buttons scrolls, and
                // those two stay put. Without this the fields are direct
                // children of a box that is `overflow: hidden` at `90vh`, so a
                // long pasted text pushes the buttons out of the window and
                // there is no way to reach them — the export dialog had
                // exactly this fault and is built this way for the same reason.
                div { class: "new-element-body",
                    fieldset {
                        for offered in NewFileKind::ALL
                            .iter()
                            .copied()
                            .map(Adding::New)
                            .chain([Adding::Files])
                        {
                            label {
                                input {
                                    r#type: "radio",
                                    name: "new-element-kind",
                                    checked: kind() == offered,
                                    onchange: move |_| kind.set(offered),
                                }
                                {
                                    match offered {
                                        Adding::New(kind) => t!(kind.label_key()).to_string(),
                                        Adding::Files => t!("detail.add_files").to_string(),
                                    }
                                }
                            }
                        }
                    }

                    if kind() == Adding::Files {
                        label {
                            { t!("detail.add_files_label").to_string() }
                            // No `accept`: phones know nothing of `.song.yml`
                            // and would not let one be picked.
                            FileInput {
                                id: "new-element-files",
                                multiple: true,
                                onfiles: move |files| picked.set(files),
                            }
                            small { { t!("detail.add_files_hint").to_string() } }
                        }
                    } else {
                        label {
                            { t!("detail.new_title").to_string() }
                            input {
                                r#type: "text",
                                value: "{title}",
                                oninput: move |event| title.set(event.value()),
                            }
                        }
                    }

                    label {
                        { t!("detail.new_repository").to_string() }
                        TargetSelect { targets: targets(), chosen: target }
                        if on_servers.read().is_none() && has_server(&settings.read()) {
                            small { aria_busy: "true",
                                { t!("detail.asking_servers").to_string() }
                            }
                        }
                    }

                    // Only a song has a structure worth guessing at. A Markdown
                    // document is written in the editor, where it is already
                    // shown the way it will look.
                    if kind() == Adding::New(NewFileKind::Song) {
                        label {
                            { t!("detail.new_paste_label").to_string() }
                            textarea {
                                rows: "8",
                                placeholder: t!("detail.new_paste_placeholder").to_string(),
                                value: "{pasted}",
                                oninput: move |event| pasted.set(event.value()),
                            }
                        }

                        if !pasted().trim().is_empty() {
                            GuessPreview { guessed: guessed() }
                        }
                    }
                }

                // Outside the scrolling part, directly above the button that
                // caused it. Inside, a long pasted text scrolls the message out
                // of sight — so the click appears to have done nothing at all.
                // `role: "alert"` has a screen reader say it when it appears,
                // which the export dialog's message does too.
                if let Some(message) = error() {
                    p { class: "new-element-error", role: "alert", "{message}" }
                }

                div { class: "export-menu-actions",
                    button { class: "outline secondary", onclick: move |_| close(),
                        { t!("general.cancel").to_string() }
                    }
                    button {
                        class: "primary",
                        disabled: nothing_to_add || busy(),
                        aria_busy: "{busy()}",
                        onclick: move |_| save(),
                        if kind() == Adding::Files {
                            { t!("detail.add_files_button").to_string() }
                        } else {
                            { t!("detail.new_create").to_string() }
                        }
                    }
                }
            }
        }
    }
}

/// What a new file is to hold, made from the pasted text where there is some.
fn new_content(kind: NewFileKind, title: &str, guessed: &Guess) -> Result<String, String> {
    if kind != NewFileKind::Song || guessed.is_empty() {
        return Ok(kind.initial_content(title));
    }
    let mut song = guessed.to_song();
    if !title.is_empty() {
        song.title = title.to_string();
    }
    cantara_songlib::exporter::song_yml::song_yml_from_song(&song)
}

/// What Cantara made of the pasted text, before anything is written.
///
/// A list rather than an editor: this is here to be checked, not corrected.
/// Everything in it can be changed afterwards in the ordinary editor, and
/// saying so here would be less use than simply showing what was found.
#[component]
fn GuessPreview(guessed: crate::logic::song_text::Guess) -> Element {
    use crate::components::detail_components::tag_label;

    if guessed.is_empty() {
        return rsx! {
            p { class: "new-element-guess-empty",
                { t!("detail.new_paste_nothing_found").to_string() }
            }
        };
    }

    rsx! {
        div { class: "new-element-guess",
            h4 { { t!("detail.new_paste_found").to_string() } }

            if !guessed.tags.is_empty() {
                dl { class: "new-element-guess-tags",
                    for (name, value) in guessed.tags.iter() {
                        dt { { tag_label(name) } }
                        dd { "{value}" }
                    }
                }
            }

            ul {
                for part in guessed.parts.iter() {
                    li {
                        strong {
                            {
                                part.label.clone().unwrap_or_else(|| {
                                    format!("{} {}", part.part_type.as_str(), part.number)
                                })
                            }
                        }
                        // The first line is enough to recognise a verse by,
                        // and a dialog listing every line of every verse is a
                        // wall of text nobody reads.
                        span { class: "new-element-guess-line",
                            { part.lines.first().cloned().unwrap_or_default() }
                        }
                    }
                }
            }
        }
    }
}

/// What to do with an element and the repository chosen for it.
#[derive(Clone, Copy, PartialEq)]
enum Carry {
    Move,
    Copy,
}

/// Moves or copies one element, and answers with what to say about it.
async fn carry(
    how: Carry,
    file: &SourceFile,
    target: &Target,
    settings: Signal<Settings>,
) -> Result<String, String> {
    match target {
        Target::Server(library) => upload_element(library, file)
            .await
            .map(|()| t!("detail.repository_uploaded", library = library.label).to_string())
            .map_err(|problem| said(problem.message_key())),
        #[cfg(not(target_arch = "wasm32"))]
        Target::Folder(index, _) => {
            use crate::logic::repository_files::{copy_into, move_into};
            let folder = settings
                .peek()
                .repository_folder(*index)
                .ok_or_else(|| t!("detail.new_needs_writable_repository").to_string())?;
            match how {
                Carry::Move => move_into(&file.path, &folder)
                    .map(|_| t!("detail.repository_moved").to_string()),
                Carry::Copy => copy_into(&file.path, &folder)
                    .map(|_| t!("detail.repository_copied").to_string()),
            }
            .map_err(|problem| said(problem.message_key()))
        }
        #[cfg(target_arch = "wasm32")]
        Target::Folder(..) => {
            let _ = (how, settings);
            Err(t!("detail.no_write_on_web").to_string())
        }
    }
}

/// Moving or copying the open element into another repository, or up to a
/// server.
///
/// Sits with the element rather than in the settings because that is where the
/// question comes up: this song belongs in the other collection. Moving is a
/// move on disk and copying leaves the original where it is — the two are
/// separate buttons rather than a mode, so neither can happen by accident.
#[component]
pub fn RepositoryPicker(file: SourceFile) -> Element {
    let settings = use_settings();
    let mut library_refresh = use_context::<LibraryRefresh>();
    let library_copies = use_library_copies();
    let mut message: Signal<Option<String>> = use_signal(|| None);
    let mut busy = use_signal(|| false);
    let chosen = use_signal(|| 0usize);

    // The servers are asked once somebody looks, and not for every element
    // that is opened.
    let mut looked = use_signal(|| false);
    let on_servers = use_resource(move || async move {
        match looked() {
            true => Some(server_libraries(&settings.peek().clone()).await),
            false => None,
        }
    });

    // This stays on screen when another element is opened, and has to move
    // that one then, and say nothing any more of the one before it.
    let current = use_memo(use_reactive!(|file| file));
    use_effect(move || {
        let _ = current.read();
        message.set(None);
    });

    // Where the file could go: everything that can be written to and does not
    // have it already.
    let targets = use_memo(move || {
        let settings = settings.read();
        let copies = library_copies.read().of(&current.read());
        let here: Vec<std::path::PathBuf> = copies
            .iter()
            .filter_map(|copy| copy.file.path.parent().map(std::path::Path::to_path_buf))
            .collect();
        let up_there: Vec<uuid::Uuid> = copies
            .iter()
            .filter_map(|copy| item_of(&copy.file.path.to_string_lossy()))
            .map(|item| item.library)
            .collect();
        let servers = on_servers.read().clone().flatten().unwrap_or_default();
        folders(&settings)
            .into_iter()
            .chain(servers.into_iter().map(Target::Server))
            .filter(|target| match target {
                Target::Folder(index, _) => settings
                    .repository_folder(*index)
                    .is_none_or(|folder| !here.contains(&folder)),
                Target::Server(library) => !up_there.contains(&library.library),
            })
            .collect::<Vec<Target>>()
    });

    let with_server = has_server(&settings.read());
    // A file that is only in one place, with nowhere else to put it.
    if targets().is_empty() && !with_server {
        return rsx! {};
    }

    // The list gets shorter by the place the element was just put into.
    let target = use_memo(move || {
        let targets = targets.read();
        targets.get(chosen()).or(targets.first()).cloned()
    });
    let mut start = move |how: Carry| {
        let Some(target) = target() else { return };
        if busy() {
            return;
        }
        busy.set(true);
        message.set(None);
        spawn(async move {
            let file = current.peek().clone();
            let outcome = carry(how, &file, &target, settings).await;
            busy.set(false);
            if outcome.is_ok() {
                // The list has to be read again to say where the element lies.
                library_refresh.request();
            }
            message.set(Some(outcome.unwrap_or_else(|problem| problem)));
        });
    };
    let to_server = matches!(target(), Some(Target::Server(_)));
    let asking = looked() && with_server && !matches!(&*on_servers.read(), Some(Some(_)));

    rsx! {
        details { class: "repository-picker",
            summary { onclick: move |_| looked.set(true),
                if with_server {
                    { t!("detail.repository_section_upload").to_string() }
                } else {
                    { t!("detail.repository_section").to_string() }
                }
            }
            if targets().is_empty() {
                p { aria_busy: "{asking}",
                    if asking {
                        { t!("detail.asking_servers").to_string() }
                    } else {
                        { t!("detail.repository_nowhere").to_string() }
                    }
                }
            } else {
                label {
                    { t!("detail.repository_target").to_string() }
                    TargetSelect { targets: targets(), chosen }
                }

                div { class: "repository-picker-actions",
                    if to_server {
                        button {
                            class: "outline",
                            disabled: busy(),
                            aria_busy: "{busy()}",
                            onclick: move |_| start(Carry::Copy),
                            { t!("detail.repository_upload").to_string() }
                        }
                    } else {
                        button {
                            class: "outline",
                            disabled: busy(),
                            onclick: move |_| start(Carry::Move),
                            { t!("detail.repository_move").to_string() }
                        }
                        button {
                            class: "outline secondary",
                            disabled: busy(),
                            onclick: move |_| start(Carry::Copy),
                            { t!("detail.repository_copy").to_string() }
                        }
                    }
                }
            }

            if let Some(text) = message() {
                p { class: "repository-picker-message", role: "status", "{text}" }
            }
        }
    }
}
