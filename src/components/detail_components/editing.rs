//! Changing the open element: where the change goes, and what the library
//! looks like afterwards.
//!
//! What is done to the files is in [`crate::logic::element_files`]; here is
//! the asking, and the signals the list and the viewers are drawn from.

use crate::components::dialogs::{Choice, choose_box, confirm_box, message_box};
use crate::components::shared_components::translate;
use crate::logic::element_files::{self, ElementFileError, Written};
use crate::logic::library::{self, CopyIndex, LibraryCopy};
use crate::logic::settings::Settings;
use crate::logic::sourcefiles::{SourceFile, SourceFileType};
use crate::logic::states::SelectedItemRepresentation;
use crate::logic::unsaved::UNSAVED;
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// What is open in the detail view, and the library it is from.
///
/// Whatever changes an element goes through here, so that the library is
/// brought up to date with it at once: whether two files are the same element
/// depends on what is in them.
#[derive(Clone, Copy)]
pub(super) struct OpenElement {
    pub(super) source_files: Signal<Vec<SourceFile>>,
    pub(super) library_copies: Signal<CopyIndex>,
    pub(super) active: Signal<Option<usize>>,
    /// The copy that is open, which is how it is found again once the library
    /// has changed.
    pub(super) copy: Signal<Option<LibraryCopy>>,
    /// The running order, which may hold the element as well.
    pub(super) selected_items: Signal<Vec<SelectedItemRepresentation>>,
}

impl OpenElement {
    /// The copies of an element, the one that represents it first.
    pub(super) fn copies_of(&self, file: &SourceFile) -> Vec<LibraryCopy> {
        self.library_copies.peek().of(file)
    }

    /// Changes the library as `change` says, and keeps the copy at `open`
    /// open, in whichever entry it ends up.
    pub(super) fn change_library(
        mut self,
        open: &std::path::Path,
        change: impl FnOnce(Vec<LibraryCopy>) -> Vec<LibraryCopy>,
    ) {
        let mut copies = change(self.library_copies.peek().all_of(&self.source_files.peek()));
        library::identify(&mut copies);
        let still_open = copies.iter().find(|copy| copy.file.path == open).cloned();
        let (files, mut index) = library::group(copies);
        index.edits = self.library_copies.peek().edits + 1;

        if let Some(copy) = still_open {
            self.active.set(library::find_again(&files, &index, &copy));
            self.copy.set(Some(copy));
        }
        self.library_copies.set(index);
        self.source_files.set(files);
    }

    /// Writes `content` to an element, asking where if it lies in several
    /// places. `Ok(false)` if the user thought better of it.
    pub(super) async fn write(
        self,
        file: &SourceFile,
        content: &str,
    ) -> Result<bool, ElementFileError> {
        let copies = up_to_date(self.copies_of(file));
        let Some(chosen) = ask_where(
            &copies,
            t!("detail.where_to_save").to_string(),
            t!("detail.save").to_string(),
            |copy| copy.origin.writable,
        )
        .await?
        else {
            return Ok(false);
        };

        let written = element_files::write_to_copies(chosen.into_iter().map(|copy| {
            let content = library::content_for(&copy, file, content);
            (copy, content)
        }));
        self.settle(&written).await
    }

    /// Writes the text made out of two entries of the same name to every place
    /// either of them lies in, which makes them one again.
    pub(super) async fn unite(
        self,
        file: &SourceFile,
        other: &SourceFile,
        content: &str,
    ) -> Result<bool, ElementFileError> {
        let writable: Vec<(LibraryCopy, String)> = [self.copies_of(file), self.copies_of(other)]
            .concat()
            .into_iter()
            .filter(|copy| copy.origin.writable && !copy.is_outdated())
            .map(|copy| {
                let content = library::content_with_own_uuid(&copy, content);
                (copy, content)
            })
            .collect();
        if writable.is_empty() {
            return Err(ElementFileError::NoWritableCopy);
        }
        self.settle(&element_files::write_to_copies(writable)).await
    }

    /// Writes one copy, as settling a conflict with its server does.
    pub(super) async fn write_copy(
        self,
        copy: LibraryCopy,
        content: String,
    ) -> Result<bool, ElementFileError> {
        self.settle(&element_files::write_to_copies([(copy, content)]))
            .await
    }

    /// Brings the library up to date with what was written, and says what
    /// was not.
    async fn settle(self, written: &Written) -> Result<bool, ElementFileError> {
        // Also when only some of them could be written: those have changed.
        if let Some((open, _)) = written.files.first() {
            self.change_library(open, |copies| {
                library::with_contents(copies, &written.files)
            });
        }
        match written.failed.first() {
            // Said in a dialog of its own: the entry has just been split, and
            // the view is about to show what was written of it.
            Some((repository, error)) if !written.files.is_empty() => {
                message_box(format!("{repository}: {}", said(error))).await;
                Ok(true)
            }
            Some((_, error)) => Err(error.clone()),
            None => Ok(true),
        }
    }

    /// Renames an element, asking where if it lies in several places.
    pub(super) async fn rename(
        self,
        file: &SourceFile,
        new_display_name: &str,
    ) -> Result<(), ElementFileError> {
        let copies = self.copies_of(file);
        let Some(chosen) = ask_where(
            &copies,
            t!("detail.where_to_rename").to_string(),
            t!("detail.rename").to_string(),
            // What lies on a server is named there.
            |copy| copy.origin.writable && !copy.origin.cloud,
        )
        .await?
        else {
            return Ok(());
        };

        let mut renamed = Vec::new();
        let mut failed = None;
        for copy in &chosen {
            match element_files::rename(&copy.file, new_display_name) {
                Ok(target) => renamed.push((copy.file.path.clone(), target)),
                Err(error) => failed = Some(error),
            }
        }
        if let Some((_, open)) = renamed.first().cloned() {
            self.change_library(&open, |copies| {
                renamed.iter().fold(copies, |copies, (from, to)| {
                    library::with_renamed(copies, from, to)
                })
            });
        }
        failed.map_or(Ok(()), Err)
    }

    /// Deletes an element for good, once the user has said so — and from
    /// where, if it lies in several places.
    pub(super) async fn delete(self, file: &SourceFile) -> Result<(), ElementFileError> {
        let copies = self.copies_of(file);
        let can_go = |copy: &LibraryCopy| {
            copy.origin.writable
                && (cfg!(not(target_arch = "wasm32"))
                    || crate::logic::server::item_of(&copy.file.path.to_string_lossy()).is_some())
        };
        let chosen = if let [only] = copies.as_slice() {
            if !can_go(only) {
                return Err(ElementFileError::NoWritableCopy);
            }
            let question = t!(
                "detail.confirm_delete",
                name = file.name,
                file = shown_path(only)
            );
            if !confirm_box(question.to_string()).await {
                return Ok(());
            }
            copies.clone()
        } else {
            let question = match file.file_type {
                SourceFileType::Song => t!("detail.where_to_delete_song"),
                _ => t!("detail.where_to_delete"),
            };
            let Some(chosen) = ask(
                &copies,
                question.to_string(),
                t!("detail.delete").to_string(),
                false,
                can_go,
            )
            .await?
            else {
                return Ok(());
            };
            chosen
        };

        let mut gone = Vec::new();
        let mut failed = None;
        for copy in &chosen {
            match element_files::delete(&copy.file).await {
                Ok(()) => gone.push(copy.file.path.clone()),
                Err(error) => failed = Some(error),
            }
        }
        if !gone.is_empty() {
            // What was typed into it is gone with it.
            *UNSAVED.write() = None;
            let left = copies.iter().find(|copy| !gone.contains(&copy.file.path));
            self.stand_in(&gone, left.map(|copy| &copy.file));
            self.let_go();
            let open = left.map(|copy| copy.file.path.clone()).unwrap_or_default();
            self.change_library(&open, |copies| library::without(copies, &gone));
        }
        failed.map_or(Ok(()), Err)
    }

    /// Puts a classic song with the text `content` into the `.song.yml` format,
    /// in every folder the user chooses. `Ok(false)` if they thought better of
    /// it.
    pub(super) async fn convert(
        self,
        file: &SourceFile,
        content: &str,
        mut settings: Signal<Settings>,
    ) -> Result<bool, ElementFileError> {
        let copies = self.copies_of(file);
        let Some(chosen) = ask_where(
            &copies,
            t!("detail.where_to_convert").to_string(),
            t!("detail.convert").to_string(),
            // What lies on a server is named there, and the name says the
            // format.
            |copy| copy.origin.writable && !copy.origin.cloud,
        )
        .await?
        else {
            return Ok(false);
        };

        let mut converted = Vec::new();
        let mut failed = None;
        for copy in &chosen {
            let own = library::content_for(copy, file, content);
            match element_files::convert_to_yml(&copy.file, &own) {
                Ok((target, yml)) => converted.push((copy.clone(), target, yml)),
                Err(error) => failed = Some(error),
            }
        }
        let Some((_, open, _)) = converted.first().cloned() else {
            return failed.map_or(Ok(false), Err);
        };

        *UNSAVED.write() = None;
        let mut keys_kept = false;
        for (copy, target, yml) in &converted {
            let mut new = library::with_renamed(vec![copy.clone()], &copy.file.path, target);
            new = library::with_contents(new, &[(target.clone(), yml.clone())]);
            if let Some(new) = new.first() {
                crate::logic::search::refresh_entry(&new.file);
                self.stand_in(std::slice::from_ref(&copy.file.path), Some(&new.file));
                // The key a song is always shown in is kept under its file.
                let semitones = crate::logic::transposition::saved(&settings.peek(), &copy.file);
                if semitones != 0 {
                    let mut settings = settings.write();
                    crate::logic::transposition::save(&mut settings, &copy.file, 0);
                    crate::logic::transposition::save(&mut settings, &new.file, semitones);
                    keys_kept = true;
                }
            }
        }
        if keys_kept {
            settings.peek().save();
        }
        self.change_library(&open, |copies| {
            converted
                .iter()
                .fold(copies, |copies, (copy, target, yml)| {
                    let copies = library::with_renamed(copies, &copy.file.path, target);
                    library::with_contents(copies, &[(target.clone(), yml.clone())])
                })
        });
        failed.map_or(Ok(true), Err)
    }

    /// Has the running order show `instead` where it held one of the files at
    /// `gone`, or nothing if there is nothing left of the element.
    fn stand_in(mut self, gone: &[std::path::PathBuf], instead: Option<&SourceFile>) {
        let holds_it = |item: &SelectedItemRepresentation| gone.contains(&item.source_file.path);
        if !self.selected_items.peek().iter().any(holds_it) {
            return;
        }
        let mut items = self.selected_items.write();
        match instead {
            Some(file) => items
                .iter_mut()
                .filter(|item| holds_it(item))
                .for_each(|item| item.source_file = file.clone()),
            None => items.retain(|item| !holds_it(item)),
        }
    }

    /// Closes the element, so that nothing looks for it in a library that has
    /// changed.
    fn let_go(mut self) {
        self.active.set(None);
        self.copy.set(None);
    }
}

/// The copies a change can be written to: a classic song that has been
/// replaced by its `.song.yml` is another format, and is left as it is.
fn up_to_date(mut copies: Vec<LibraryCopy>) -> Vec<LibraryCopy> {
    copies.retain(|copy| !copy.is_outdated());
    copies
}

/// Where a copy lies, as the user knows it.
fn shown_path(copy: &LibraryCopy) -> String {
    match &copy.file.relative_path {
        Some(path) => path.clone(),
        None => copy.file.path.to_string_lossy().to_string(),
    }
}

/// An error in the words the user reads.
pub(super) fn said(error: &ElementFileError) -> String {
    let (key, parameters) = error.message_key();
    translate(key, &parameters)
}

/// Which copies of an element a change is for. There is nothing to ask about
/// an element that lies in one place only. `Ok(None)` if the user thought
/// better of it.
async fn ask_where(
    copies: &[LibraryCopy],
    question: String,
    confirm: String,
    possible: impl Fn(&LibraryCopy) -> bool,
) -> Result<Option<Vec<LibraryCopy>>, ElementFileError> {
    if copies.len() < 2 {
        return Ok(Some(copies.to_vec()));
    }
    ask(copies, question, confirm, true, possible).await
}

/// The same, asked in any case. `ticked` says whether all of them are chosen
/// to begin with.
async fn ask(
    copies: &[LibraryCopy],
    question: String,
    confirm: String,
    ticked: bool,
    possible: impl Fn(&LibraryCopy) -> bool,
) -> Result<Option<Vec<LibraryCopy>>, ElementFileError> {
    if !copies.iter().any(&possible) {
        return Err(ElementFileError::NoWritableCopy);
    }

    let choices = copies
        .iter()
        .map(|copy| {
            let place = if copy.origin.cloud {
                t!("detail.place_cloud")
            } else {
                t!("detail.place_local")
            };
            let mut note = format!("{place} · {}", shown_path(copy));
            if !possible(copy) {
                note = format!("{note} · {}", t!("detail.place_read_only"));
            }
            Choice {
                label: if copy.origin.repository.is_empty() {
                    copy.file.file_name().to_string()
                } else {
                    copy.origin.repository.clone()
                },
                note,
                available: possible(copy),
            }
        })
        .collect();

    let chosen = choose_box(question, choices, ticked, confirm).await;
    Ok(chosen.map(|chosen| {
        chosen
            .into_iter()
            .filter_map(|index| copies.get(index).cloned())
            .collect()
    }))
}
