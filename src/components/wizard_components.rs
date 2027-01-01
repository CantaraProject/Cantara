use crate::logic::settings::use_settings;
use crate::logic::{settings::*, states::RuntimeInformation};

use dioxus::prelude::*;
use rust_i18n::t;

use super::directory_browser::DirectoryBrowserModal;
use super::public_repositories::PublicRepositoriesButton;
use crate::logic::file_dialogs;

use crate::{LOGO_SVG, Route};

const MAX_STEPS: u8 = 4;

/// This is a struct representing the step status of the wizard.
#[derive(Debug, Clone, Copy)]
struct WizardStatus {
    is_done: Signal<bool>,
}

#[component]
pub fn Wizard() -> Element {
    let step: Signal<u8> = use_signal(|| 1);
    let is_done = use_signal(|| false);

    use_context_provider(|| WizardStatus { is_done });

    let runtime_info: RuntimeInformation = use_context();
    let locale: Signal<String> = use_signal(|| runtime_info.language.clone());

    rsx!(
        div {
            class: "wrapper",
            header {
                lang: locale,
                class: "top-bar",
                h1 { { t!("wizard.title").to_string() } }
            }
            main {
                lang: locale,
                class: "container-fluid content height-100",
                WizardPage { step }
            }
            footer {
                lang: locale,
                class: "bottom-bar",
                div {
                    class: "grid",
                    div {
                        progress {
                            value: step,
                            max: MAX_STEPS,
                        }
                    }
                }
                WizardButtons { step }
            }
        }

    )
}

#[component]
fn WizardButtons(step: Signal<u8>) -> Element {
    let wizard_status: WizardStatus = use_context();

    let mut increase_step = move || {
        step.set(step + 1);
    };

    let mut decrease_step = move || {
        if step() > 1 {
            step.set(step - 1);
        }
    };

    rsx! {
        div {
            role: "group",
            button {
                class: "secondary",
                disabled: step() <= 1,
                onclick: move |_| decrease_step(),
                { t!("wizard.back").to_string() }
            }
            button {
                class: "primary",
                disabled: !*wizard_status.is_done.read(),
                onclick: move |_| increase_step(),
                { t!("wizard.next").to_string() }
            }
        }
    }
}

/// The WizardPage component routes to a wizard page based on the current step.
#[component]
fn WizardPage(step: Signal<u8>) -> Element {
    let nav = navigator();

    match step() {
        1 => rsx! { FirstStep {} },
        2 => rsx! { SecondStep {} },
        3 => rsx! { PublicRepositoriesStep {} },
        4 => rsx! { FinalStep {} },

        _ => {
            nav.replace(Route::Selection {});
            rsx! {}
        }
    }
}

/// The FirstStep component represents the first step of the wizard.
///
/// As the first step consists only of a brief intruduction, it is immediately marked as done.
#[component]
fn FirstStep() -> Element {
    let mut wizard_status: WizardStatus = use_context::<WizardStatus>();
    use_effect(move || {
        wizard_status.is_done.set(true);
    });

    let explanation_html: String = t!("wizard.first_step").to_string();

    rsx! {
        div {
            class: "wizard-step",
            div {
                class: "grid",
                div {
                    dangerous_inner_html: explanation_html
                }
                div {
                    img {
                        src: LOGO_SVG,
                        class: "logo center",
                        alt: "Cantara Logo"
                    }
                }
            }
        }
    }
}

/// The SecondStep component represents the second step of the wizard.
///
/// The second step lets the user choose a song repository folder.
/// It will be marked as done once the user has chosen a valid folder.
#[component]
fn SecondStep() -> Element {
    let mut wizard_status: WizardStatus = use_context::<WizardStatus>();
    let mut settings_signal: Signal<Settings> = use_settings();
    use_effect(move || {
        // A browser may have no folders to offer, and everybody who uses it
        // may have their songs elsewhere.
        wizard_status.is_done.set(cfg!(target_arch = "wasm32"));
    });
    let mut chosen_directory = use_signal(|| "".to_string());
    let mut show_dir_browser: Signal<bool> = use_signal(|| false);

    let mut choose_directory = move || {
        if let Some(path) = file_dialogs::pick_folder()
            && path.is_dir()
        {
            chosen_directory.set(path.to_str().unwrap_or_default().to_string());
            let mut settings = settings_signal.write();
            settings.add_repository_folder(chosen_directory.read().to_string());
            settings.save();
            wizard_status.is_done.set(true);
        }
    };

    rsx! {
        div {
            class: "wizard-step",
            h3 { { t!("wizard.second_step.title").to_string() } }
            div {
                class: "grid",
                div {
                    dangerous_inner_html: t!("wizard.second_step.explanation").to_string()
                }
                div {
                    if file_dialogs::has_file_dialog() {
                        div {
                            role: "group",
                            button {
                                class: "primary",
                                onclick: move |_| {
                                    choose_directory();
                                },
                                { t!("wizard.second_step.chose_directory").to_string() }
                            }
                        }
                    }
                    if cfg!(feature = "mobile") {
                        div {
                            role: "group",
                            button {
                                class: "primary",
                                onclick: move |_| show_dir_browser.set(true),
                                { t!("wizard.second_step.chose_directory").to_string() }
                            }
                        }
                        DirectoryBrowserModal {
                            show: show_dir_browser,
                            on_select: move |path: String| {
                                chosen_directory.set(path.clone());
                                let mut settings = settings_signal.write();
                                settings.add_repository_folder(path);
                                settings.save();
                                wizard_status.is_done.set(true);
                            },
                            on_cancel: move |_| {
                                // Allow the wizard to progress even if the user cancels.
                                // The user can add repositories later in Settings.
                                wizard_status.is_done.set(true);
                            }
                        }
                    }
                    {choose_web_folder(move |name| chosen_directory.set(name))}
                    if chosen_directory.read().is_empty().ne(&true) {
                        {
                            rsx! {
                                p { { t!("wizard.second_step.dir_selected", dir=chosen_directory.read()).to_string() } }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Choosing a folder in a browser, which has a way of its own to ask for one.
fn choose_web_folder(on_added: impl FnMut(String) + 'static) -> Element {
    #[cfg(target_arch = "wasm32")]
    return rsx! {
        div {
            role: "group",
            super::web_folders::AddWebFolderButton {
                class: "primary",
                label: t!("wizard.second_step.chose_directory").to_string(),
                on_added,
            }
        }
        if !crate::logic::web_folder::is_supported() {
            p { small { { t!("settings.folder_not_supported").to_string() } } }
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = on_added;
        rsx! {}
    }
}

/// Offers the public song repositories, besides the folder chosen before.
/// Nothing has to be added here.
#[component]
fn PublicRepositoriesStep() -> Element {
    let mut wizard_status: WizardStatus = use_context::<WizardStatus>();
    use_effect(move || {
        wizard_status.is_done.set(true);
    });
    let settings = use_settings();
    let added = settings
        .read()
        .repositories
        .iter()
        // What cannot be removed came with this build.
        .filter(|repository| {
            repository.removable
                && matches!(repository.repository_type, RepositoryType::GitHub { .. })
        })
        .map(|repository| repository.name.clone())
        .collect::<Vec<String>>()
        .join(", ");

    rsx! {
        div {
            class: "wizard-step",
            h3 { { t!("wizard.public_step.title").to_string() } }
            div {
                class: "grid",
                p { { t!("public_repositories.explanation").to_string() } }
                div {
                    PublicRepositoriesButton {}
                    if !added.is_empty() {
                        p { { t!("public_repositories.added", names = added).to_string() } }
                    }
                }
            }
        }
    }
}

#[component]
fn FinalStep() -> Element {
    let mut wizard_status: WizardStatus = use_context::<WizardStatus>();
    use_effect(move || {
        wizard_status.is_done.set(true);
    });

    let mut settings_signal: Signal<Settings> = use_settings();
    use_effect(move || {
        let mut settings = settings_signal.write();
        settings.wizard_completed = true;
        settings.save();
    });

    rsx! {
        div {
            class: "wizard-step",
            dangerous_inner_html: t!("wizard.third_step.explanation").to_string()
        }
    }
}
