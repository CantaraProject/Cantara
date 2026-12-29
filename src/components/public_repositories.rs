//! Choosing from the public song repositories.
//!
//! Which there are is known to [`crate::logic::song_directory`]. What is
//! chosen here becomes an ordinary GitHub repository in the settings.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use rust_i18n::t;

use crate::logic::language::name_of;
use crate::logic::settings::use_settings;
use crate::logic::song_directory::{self, PublicRepository};

rust_i18n::i18n!("locales", fallback = "en");

/// The button that opens the dialog, and the dialog.
#[component]
pub fn PublicRepositoriesButton(#[props(default)] class: String) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        button {
            r#type: "button",
            class: "{class}",
            onclick: move |_| open.set(true),
            { t!("public_repositories.add").to_string() }
        }
        if open() {
            PublicRepositoriesDialog { on_close: move |()| open.set(false) }
        }
    }
}

#[component]
fn PublicRepositoriesDialog(on_close: EventHandler<()>) -> Element {
    let mut settings = use_settings();
    let mut directory = use_signal(song_directory::current);
    let mut query = use_signal(String::new);
    let mut language: Signal<Option<String>> = use_signal(|| None);
    // By address, so that a choice outlasts the search it was made in and a
    // list that arrives meanwhile.
    let mut chosen: Signal<BTreeSet<String>> = use_signal(BTreeSet::new);

    // The program may have been started without a network.
    use_future(move || async move {
        song_directory::refresh().await;
        directory.set(song_directory::current());
    });

    let languages = use_memo(move || song_directory::languages_of(&directory.read().repositories));

    let add = move |_| {
        let picked: Vec<PublicRepository> = directory
            .read()
            .repositories
            .iter()
            .filter(|repository| chosen.read().contains(&repository.url))
            .cloned()
            .collect();
        let mut settings = settings.write();
        settings.add_public_repositories(&picked);
        settings.save();
        on_close.call(());
    };

    let known = directory.read();
    let found = song_directory::find(
        &known.repositories,
        &query.read(),
        language.read().as_deref(),
    );

    rsx! {
        div {
            class: "modal-overlay export-menu-overlay",
            onkeydown: move |event: Event<KeyboardData>| {
                if event.key() == Key::Named(NamedKey::Escape) {
                    on_close.call(());
                }
            },
            div {
                class: "export-menu-modal public-repositories-dialog",
                role: "dialog",
                aria_modal: "true",
                aria_label: t!("public_repositories.title").to_string(),
                h3 { { t!("public_repositories.title").to_string() } }

                div { class: "public-repositories-filter",
                    input {
                        r#type: "search",
                        placeholder: t!("public_repositories.search").to_string(),
                        aria_label: t!("public_repositories.search").to_string(),
                        onmounted: move |element| async move {
                            let _ = element.set_focus(true).await;
                        },
                        // Not `value`: a letter typed before the last one was
                        // drawn would be lost, see `search_ui`.
                        initial_value: "",
                        oninput: move |event| query.set(event.value()),
                    }
                    select {
                        aria_label: t!("public_repositories.language").to_string(),
                        onchange: move |event| {
                            language.set(Some(event.value()).filter(|code| !code.is_empty()));
                        },
                        option { value: "", { t!("public_repositories.all_languages").to_string() } }
                        for (code , count) in languages() {
                            option { key: "{code}", value: "{code}", "{name_of(&code)} ({count})" }
                        }
                    }
                }

                p { class: "public-repositories-count", role: "status",
                    {
                        t!(
                            "public_repositories.shown",
                            shown = found.len(),
                            count = known.repositories.len(),
                            chosen = chosen.read().len()
                        ).to_string()
                    }
                }

                ul { class: "public-repositories-list",
                    if found.is_empty() {
                        li { { t!("public_repositories.nothing_found").to_string() } }
                    }
                    for repository in found {
                        li { key: "{repository.url}",
                            RepositoryChoice {
                                repository: repository.clone(),
                                added: repository
                                    .github()
                                    .is_some_and(|(owner, repo)| {
                                        settings.read().has_github_repository(&owner, &repo)
                                    }),
                                chosen: chosen.read().contains(&repository.url),
                                on_change: {
                                    let url = repository.url.clone();
                                    move |wanted: bool| {
                                        if wanted {
                                            chosen.write().insert(url.clone());
                                        } else {
                                            chosen.write().remove(&url);
                                        }
                                    }
                                },
                            }
                        }
                    }
                }

                div { class: "export-menu-actions",
                    button {
                        r#type: "button",
                        class: "outline secondary",
                        onclick: move |_| on_close.call(()),
                        { t!("general.cancel").to_string() }
                    }
                    button {
                        r#type: "button",
                        disabled: chosen.read().is_empty(),
                        onclick: add,
                        { t!("public_repositories.add_chosen").to_string() }
                    }
                }
            }
        }
    }
}

/// One repository of the list. The whole of it can be clicked.
#[component]
fn RepositoryChoice(
    repository: PublicRepository,
    /// Whether the user has it already.
    added: bool,
    chosen: bool,
    on_change: EventHandler<bool>,
) -> Element {
    rsx! {
        label { class: "public-repository",
            input {
                r#type: "checkbox",
                checked: added || chosen,
                disabled: added,
                onchange: move |event| on_change.call(event.checked()),
            }
            span { class: "public-repository-text",
                strong { "{repository.name}" }
                span { class: "public-repository-description", "{repository.description}" }
                span { class: "public-repository-languages",
                    for code in &repository.languages {
                        span { key: "{code}", "{name_of(code)}" }
                    }
                }
                if added {
                    em { { t!("public_repositories.already_added").to_string() } }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::settings::{Settings, SettingsContext};

    fn drawn(settings: Settings) -> String {
        #[component]
        fn Root(settings: Settings) -> Element {
            use_context_provider(|| SettingsContext(Signal::new(settings)));
            rsx! { PublicRepositoriesDialog { on_close: |()| {} } }
        }
        rust_i18n::set_locale("en");
        let mut dom = VirtualDom::new_with_props(Root, RootProps { settings });
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    #[test]
    fn every_repository_is_shown_with_what_it_is() {
        let html = drawn(Settings::default());
        for expected in [
            "Geistliches Liedgut",
            "Gemeinfreie Lieder",
            "Hymns",
            "<span>German</span>",
            "<span>Welsh</span>",
            "All languages",
            "2 of 2 repositories, 0 selected",
        ] {
            assert!(html.contains(expected), "no {expected} in {html}");
        }
        assert!(!html.contains("Already added"));
    }

    #[test]
    fn what_the_user_has_cannot_be_chosen_again() {
        let mut settings = Settings::default();
        settings.add_github_repository("example".into(), "hymns-de".into(), None);
        assert_eq!(drawn(settings).matches("Already added").count(), 1);
    }
}
