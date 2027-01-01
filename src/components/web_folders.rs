//! Folders of this computer in the browser build: adding one, and asking for
//! access to those that are known once the browser wants to be asked again.
//! What a folder is to a browser is described in
//! [`crate::logic::web_folder`].

use dioxus::prelude::*;
use rust_i18n::t;
use uuid::Uuid;

use crate::logic::settings::{Repository, RepositoryType, use_settings};
use crate::logic::states::LibraryRefresh;
use crate::logic::web_folder;

/// The button that adds a folder. Calls `on_added` with its name.
///
/// Disabled where the browser has no folders to offer, with the reason beside
/// it: somebody who read that Cantara can do this should learn why theirs
/// cannot.
#[component]
pub fn AddWebFolderButton(
    label: String,
    #[props(default)] class: String,
    #[props(default)] on_added: EventHandler<String>,
) -> Element {
    let mut settings = use_settings();
    let supported = use_hook(web_folder::is_supported);

    rsx! {
        button {
            id: "add-web-folder",
            class: "{class}",
            disabled: !supported,
            title: if supported { String::new() } else { t!("settings.folder_not_supported").to_string() },
            onclick: move |_| async move {
                if let Some((folder, name)) = web_folder::pick().await {
                    let mut settings = settings.write();
                    settings
                        .repositories
                        .push(Repository::new_web_folder(folder, name.clone()));
                    // A tab may be closed without leaving the settings first.
                    settings.save();
                    drop(settings);
                    on_added.call(name);
                }
            },
            {label}
        }
    }
}

/// A folder the browser wants to be asked about, and its name.
type Waiting = Vec<(Uuid, String)>;

/// Asks for access to the folders of the library that the browser does not let
/// this page read without a click.
///
/// "Later" closes it for this visit. It comes back with the next, because the
/// folder stays empty until then.
#[component]
pub fn FolderAccessNotice() -> Element {
    let settings = use_settings();
    let mut library_refresh = use_context::<LibraryRefresh>();
    let mut waiting: Signal<Waiting> = use_signal(Vec::new);
    let mut open = use_signal(|| true);
    // Whoever watches a presentation is not the one to ask, and the wall is no
    // place for it.
    let shows_a_presentation = use_hook(|| {
        web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .is_some_and(|path| path.contains("/s/") || path.ends_with("/presentation"))
    });

    let folders = use_memo(move || {
        settings
            .read()
            .repositories
            .iter()
            .filter_map(|repository| match &repository.repository_type {
                RepositoryType::WebFolder { folder, .. } => {
                    Some((*folder, repository.name.clone()))
                }
                _ => None,
            })
            .collect::<Waiting>()
    });
    use_effect(move || {
        let folders = folders();
        spawn(async move {
            waiting.set(still_waiting(folders).await);
        });
    });

    if shows_a_presentation || !open() || waiting.read().is_empty() {
        return rsx! {};
    }

    rsx! {
        dialog {
            id: "folder-access",
            open: true,
            class: "cantara-dialog",
            role: "dialog",
            aria_modal: "true",
            article {
                header {
                    h3 { { t!("storage_access.title").to_string() } }
                }
                p { { t!("storage_access.browser_explanation").to_string() } }
                ul {
                    for (folder, name) in waiting() {
                        li { key: "{folder}", "{name}" }
                    }
                }
                footer { class: "cantara-dialog-actions",
                    button {
                        class: "secondary",
                        onclick: move |_| open.set(false),
                        { t!("storage_access.later").to_string() }
                    }
                    button {
                        class: "primary",
                        onclick: move |_| async move {
                            let asked: Vec<Uuid> =
                                waiting.peek().iter().map(|(folder, _)| *folder).collect();
                            web_folder::request_access(&asked).await;
                            let left = still_waiting(waiting()).await;
                            if left.len() < asked.len() {
                                // The library was read without them.
                                library_refresh.request();
                            }
                            waiting.set(left);
                        },
                        { t!("storage_access.grant").to_string() }
                    }
                }
            }
        }
    }
}

async fn still_waiting(folders: Waiting) -> Waiting {
    let ids: Vec<Uuid> = folders.iter().map(|(folder, _)| *folder).collect();
    let waiting = web_folder::waiting(&ids).await;
    folders
        .into_iter()
        .filter(|(folder, _)| waiting.contains(folder))
        .collect()
}
