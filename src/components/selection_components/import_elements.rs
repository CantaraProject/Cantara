//! Taking files that are elements themselves — a song, a picture, a PDF — into
//! the running order, for this time only or into a repository as well.

use super::source_items::add_file;
use crate::components::element_creation::{Target, TargetSelect, folders, store_picked};
use crate::logic::contexts::use_source_files;
use crate::logic::library_target::server_libraries;
use crate::logic::settings::use_settings;
use crate::logic::sourcefiles::SourceFileType;
use crate::logic::states::{LibraryRefresh, SelectedItemRepresentation};
use dioxus::html::FileData;
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// Whether what was opened is meant for the running order as it is, rather
/// than being a file that holds a selection or a design. More than one file is:
/// of those, only one can be opened at a time.
pub(super) fn are_elements(names: &[String]) -> bool {
    match names {
        [] => false,
        [name] => SourceFileType::of(name).is_some(),
        _ => true,
    }
}

/// What the files are, whether to keep them, and the button that adds them.
#[component]
pub(super) fn ElementImport(
    files: Vec<FileData>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    onclose: EventHandler<()>,
) -> Element {
    let settings = use_settings();
    let source_files = use_source_files();
    let mut library_refresh = use_context::<LibraryRefresh>();
    let mut left = use_signal(|| files);
    let mut keep = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut error: Signal<Option<String>> = use_signal(|| None);

    let on_servers =
        use_resource(move || async move { server_libraries(&settings.peek().clone()).await });
    let targets = use_memo(move || {
        let mut targets = folders(&settings.read());
        if let Some(libraries) = on_servers.read().as_ref() {
            targets.extend(libraries.iter().cloned().map(Target::Server));
        }
        targets
    });
    // The one that was used last, if it is still there.
    let chosen = use_signal(|| {
        let settings = settings.peek();
        folders(&settings)
            .iter()
            .position(|target| {
                matches!(target, Target::Folder(index, _) if *index == settings.import_repository_index)
            })
            .unwrap_or(0)
    });

    let add = move |_| async move {
        if busy() {
            return;
        }
        busy.set(true);
        error.set(None);

        let target = keep()
            .then(|| targets.peek().get(chosen()).cloned())
            .flatten();
        let files = left.peek().clone();
        let mut problems = Vec::new();
        let mut not_added = Vec::new();
        for file in files {
            let kept = match &target {
                Some(target) => store_picked(target, &file, settings).await,
                None => Ok(None),
            };
            let added = match kept {
                Ok(kept) => add_file(&file, kept, source_files, selected_items).await,
                Err(problem) => Err(problem),
            };
            if let Err(problem) = added {
                problems.push(format!("{}: {problem}", file.name()));
                not_added.push(file);
            }
        }
        busy.set(false);
        if target.is_some() {
            library_refresh.request();
        }
        if problems.is_empty() {
            onclose.call(());
        } else {
            // What has arrived is not added again by another try.
            left.set(not_added);
            error.set(Some(problems.join("\n")));
        }
    };

    rsx! {
        ul { class: "import-summary",
            for (index , file) in left.read().iter().enumerate() {
                li { key: "{index}", "{file.name()}" }
            }
        }
        if !targets.read().is_empty() {
            fieldset {
                label {
                    input {
                        id: "import-keep",
                        r#type: "checkbox",
                        role: "switch",
                        checked: keep(),
                        onchange: move |event: Event<FormData>| keep.set(event.checked()),
                    }
                    {t!("selection.import_keep").to_string()}
                }
                if keep() {
                    TargetSelect { targets: targets(), chosen }
                }
            }
        }
        if !keep() {
            small { {t!("selection.import_not_kept").to_string()} }
        }
        if let Some(message) = error() {
            p { class: "export-save-error", role: "alert", {message} }
        }
        div { class: "export-menu-actions",
            button {
                class: "outline secondary",
                disabled: busy(),
                onclick: move |_| onclose.call(()),
                {t!("general.cancel").to_string()}
            }
            button {
                id: "import-elements",
                class: "primary",
                disabled: busy() || left.read().is_empty(),
                aria_busy: busy(),
                onclick: add,
                {t!("selection.import_add").to_string()}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::are_elements;

    #[test]
    fn a_selection_file_is_no_element_and_a_song_is() {
        let are = |names: &[&str]| {
            are_elements(&names.iter().map(|it| it.to_string()).collect::<Vec<_>>())
        };
        assert!(are(&["Lob.song"]));
        assert!(are(&["Bild.PNG"]));
        assert!(are(&["Lob.song", "Bild.png"]));
        for selection in ["Sonntag.cantara.zip", "alt.songtex", "Design.json"] {
            assert!(!are(&[selection]), "{selection}");
        }
        assert!(!are(&[]));
    }
}
