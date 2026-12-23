//! What an element from a server was before, and the way back to it.
//!
//! The server keeps every version there has been. Going back makes the old one
//! the newest: nothing is lost by it, not even what is being gone back from.

use super::editing::OpenElement;
use crate::components::compare_dialog::{CompareDialog, Version};
use crate::components::dialogs::{confirm_box, message_box};
use crate::logic::server::{ServerItem, client_for, item_of, pending};
use crate::logic::sourcefiles::{SourceFile, SourceFileType};
use crate::logic::states::LibraryRefresh;
use cantara_api::VersionInfo;
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// A server the element lies on.
#[derive(Clone, PartialEq)]
struct Place {
    repository: String,
    path: String,
    item: ServerItem,
    writable: bool,
}

/// The button that opens the history, where there is one to open.
#[component]
pub(super) fn HistoryButton(file: SourceFile) -> Element {
    let open_element: OpenElement = use_context();
    let mut open = use_signal(|| false);

    let places: Vec<Place> = open_element
        .library_copies
        .read()
        .of(&file)
        .into_iter()
        .filter_map(|copy| {
            let path = copy.file.path.to_string_lossy().to_string();
            Some(Place {
                item: item_of(&path)?,
                path,
                repository: copy.origin.repository,
                writable: copy.origin.writable,
            })
        })
        .collect();
    if places.is_empty() {
        return rsx! {};
    }

    rsx! {
        button {
            class: "outline secondary smaller-buttons",
            onclick: move |_| open.set(true),
            {t!("detail.history").to_string()}
        }
        if open() {
            HistoryDialog { file, places, on_close: move |()| open.set(false) }
        }
    }
}

#[component]
fn HistoryDialog(file: SourceFile, places: Vec<Place>, on_close: EventHandler<()>) -> Element {
    let mut library_refresh: LibraryRefresh = use_context();
    let mut chosen = use_signal(|| 0usize);
    let mut compared: Signal<Option<(Version, Version)>> = use_signal(|| None);
    let mut busy = use_signal(|| false);

    let index = chosen().min(places.len() - 1);
    let place = places[index].clone();
    let item = place.item;
    let versions = use_resource(use_reactive!(|item| async move {
        let client = client_for(item.instance)
            .ok_or_else(|| t!("detail.history_unreachable").to_string())?;
        client
            .versions(item.tenant, item.library, item.lineage)
            .await
            .map_err(|error| error.to_string())
    }));
    // Pictures and documents have a history too, but nothing to lay side by
    // side.
    let readable = matches!(
        file.file_type,
        SourceFileType::Song | SourceFileType::Markdown
    );

    let compare = move |old: VersionInfo, current: VersionInfo| async move {
        let Some(client) = client_for(item.instance) else {
            return;
        };
        busy.set(true);
        let texts = async {
            Ok::<_, crate::logic::server::ClientError>((
                client.content_text(item.tenant, old.uuid).await?,
                client.content_text(item.tenant, current.uuid).await?,
            ))
        }
        .await;
        busy.set(false);
        match texts {
            Ok((before, now)) => compared.set(Some((
                Version {
                    label: written_at(&old),
                    text: before,
                },
                Version {
                    label: t!("detail.history_current").to_string(),
                    text: now,
                },
            ))),
            Err(error) => message_box(error.to_string()).await,
        }
    };

    let restore = move |path: String, old: VersionInfo| async move {
        // What is on its way there would come out as a conflict with the
        // version that is brought back.
        if pending::state_of(&path).is_some() {
            message_box(t!("detail.history_pending").to_string()).await;
            return;
        }
        let question = t!("detail.history_restore_question", when = written_at(&old));
        if !confirm_box(question.to_string()).await {
            return;
        }
        let Some(client) = client_for(item.instance) else {
            return;
        };
        busy.set(true);
        let restored = client
            .restore(item.tenant, item.library, item.lineage, old.uuid)
            .await;
        busy.set(false);
        match restored {
            Ok(_) => {
                library_refresh.request();
                on_close.call(());
            }
            Err(error) => message_box(error.to_string()).await,
        }
    };

    if let Some((left, right)) = compared() {
        return rsx! {
            CompareDialog {
                title: t!("detail.history_of", name = file.name).to_string(),
                file_name: file.file_name().to_string(),
                left,
                right,
                on_close: move |()| compared.set(None),
            }
        };
    }

    rsx! {
        div { class: "modal-overlay export-menu-overlay",
            div {
                class: "export-menu-modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: t!("detail.history_of", name = file.name).to_string(),
                h3 { {t!("detail.history_of", name = file.name).to_string()} }

                if places.len() > 1 {
                    select {
                        aria_label: t!("detail.history_place").to_string(),
                        onchange: move |event| {
                            if let Ok(index) = event.value().parse::<usize>() {
                                chosen.set(index);
                            }
                        },
                        for (position , offered) in places.iter().enumerate() {
                            option { value: "{position}", selected: position == index, "{offered.repository}" }
                        }
                    }
                }

                div { class: "new-element-body", aria_busy: busy(),
                    match &*versions.read() {
                        None => rsx! {
                            p { aria_busy: "true", {t!("detail.fetching").to_string()} }
                        },
                        Some(Err(error)) => rsx! {
                            p { class: "detail-error", role: "alert", "{error}" }
                        },
                        Some(Ok(versions)) => {
                            let current = versions.first().cloned();
                            rsx! {
                                ul { class: "history-versions",
                                    for (position , version) in versions.iter().cloned().enumerate() {
                                        li { key: "{version.uuid}",
                                            span {
                                                strong { {written_at(&version)} }
                                                if position == 0 {
                                                    " — "
                                                    {t!("detail.history_current").to_string()}
                                                }
                                                if let Some(author) = &version.created_by {
                                                    small { "{author.display_name}" }
                                                }
                                            }
                                            if position > 0 {
                                                div { class: "history-actions",
                                                    if let Some(current) = current.clone().filter(|_| readable) {
                                                        button {
                                                            class: "outline secondary smaller-buttons",
                                                            disabled: busy(),
                                                            onclick: {
                                                                let version = version.clone();
                                                                move |_| compare(version.clone(), current.clone())
                                                            },
                                                            {t!("detail.compare").to_string()}
                                                        }
                                                    }
                                                    if place.writable {
                                                        button {
                                                            class: "outline smaller-buttons",
                                                            disabled: busy(),
                                                            onclick: {
                                                                let path = place.path.clone();
                                                                move |_| restore(path.clone(), version.clone())
                                                            },
                                                            {t!("detail.history_restore").to_string()}
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                div { class: "export-menu-actions",
                    button { class: "outline secondary", onclick: move |_| on_close.call(()),
                        {t!("general.close").to_string()}
                    }
                }
            }
        }
    }
}

/// When a version was written, by the clock on the wall.
fn written_at(version: &VersionInfo) -> String {
    version
        .created_at
        .with_timezone(&chrono::Local)
        .format("%d.%m.%Y %H:%M")
        .to_string()
}
