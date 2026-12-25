//! Telling the user that their settings could not be read as they were.
//!
//! Shown once, on the start on which it happened. Everything has been dealt
//! with by then, see [`crate::logic::settings::safety`]: this says what is not
//! as it was, and where the original is.

use crate::logic::settings::safety::{Recovery, Substitute, take_notice};
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// Mounted once, at the root of the app. Renders nothing on any other start.
#[component]
pub fn SettingsNotice() -> Element {
    let recovery = use_hook(take_notice);
    let mut open = use_signal(|| recovery.is_some());

    match recovery {
        Some(recovery) if open() => rsx! {
            Notice { recovery, on_close: move |()| open.set(false) }
        },
        _ => rsx! {},
    }
}

#[component]
fn Notice(recovery: Recovery, on_close: EventHandler<()>) -> Element {
    let explanation = match (&recovery.lost, recovery.substitute) {
        (Some(_), Substitute::Backup) => t!("settings_notice.partly_backup"),
        (Some(_), Substitute::Defaults) => t!("settings_notice.partly_defaults"),
        (None, Substitute::Backup) => t!("settings_notice.all_backup"),
        (None, Substitute::Defaults) => t!("settings_notice.all_defaults"),
    }
    .to_string();
    // Several of them may go by the same name.
    let mut lost: Vec<String> = Vec::new();
    for name in recovery.lost.iter().flatten() {
        let name = name_of(name);
        if !lost.contains(&name) {
            lost.push(name);
        }
    }

    rsx! {
        dialog {
            open: true,
            class: "cantara-dialog",
            role: "dialog",
            aria_modal: "true",
            onkeydown: move |event: Event<KeyboardData>| {
                if event.key() == Key::Named(NamedKey::Escape) {
                    event.prevent_default();
                    on_close.call(());
                }
            },
            article {
                header {
                    h3 { {t!("settings_notice.title").to_string()} }
                }
                p { class: "cantara-dialog-text", {explanation} }
                if !lost.is_empty() {
                    ul { class: "legacy-import-list",
                        for name in lost {
                            li { key: "{name}", {name.clone()} }
                        }
                    }
                }
                if let Some(path) = &recovery.kept_at {
                    p { class: "legacy-import-source",
                        {t!("settings_notice.kept_at", path = path).to_string()}
                    }
                }
                footer { class: "cantara-dialog-actions",
                    button {
                        class: "primary",
                        autofocus: true,
                        onclick: move |_| on_close.call(()),
                        {t!("settings_notice.close").to_string()}
                    }
                }
            }
        }
    }
}

/// What the interface calls a setting of the file.
fn name_of(setting: &str) -> String {
    match setting {
        "repositories" => t!("settings_notice.repositories"),
        "presentation_designs" => t!("settings_notice.presentation_designs"),
        "song_slide_settings" => t!("settings_notice.song_slide_settings"),
        "views" => t!("settings_notice.views"),
        "stream" => t!("settings_notice.stream"),
        "server_instances" => t!("settings_notice.server_instances"),
        "tag_mappings" => t!("settings_notice.tag_mappings"),
        _ => t!("settings_notice.others"),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(recovery: Recovery) -> String {
        #[component]
        fn Shown(recovery: Recovery) -> Element {
            rsx! { Notice { recovery, on_close: move |()| {} } }
        }
        let mut dom = VirtualDom::new_with_props(Shown, ShownProps { recovery });
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    #[test]
    fn it_says_what_is_lost_and_where_the_original_is() {
        let html = rendered(Recovery {
            substitute: Substitute::Defaults,
            lost: Some(vec![
                "views".to_string(),
                "sidebar_order".to_string(),
                "detail_list_percent".to_string(),
            ]),
            kept_at: Some("/home/me/settings-unreadable.json".to_string()),
        });
        assert_eq!(html.matches("<li").count(), 2, "{html}");
        assert!(html.contains(&*t!("settings_notice.views")));
        assert!(html.contains("settings-unreadable.json"));
    }

    #[test]
    fn without_anything_left_there_is_no_list() {
        let html = rendered(Recovery {
            substitute: Substitute::Backup,
            lost: None,
            kept_at: None,
        });
        assert!(!html.contains("<ul"), "{html}");
    }
}
