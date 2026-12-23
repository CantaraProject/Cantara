//! Changing the open element: where the change goes, and what the library
//! looks like afterwards.
//!
//! What is done to the files is in [`crate::logic::element_files`]; here is
//! the asking, and the signals the list and the viewers are drawn from.

use crate::components::dialogs::{Choice, choose_box, message_box};
use crate::components::shared_components::translate;
use crate::logic::element_files::{self, ElementFileError, Written};
use crate::logic::library::{self, CopyIndex, LibraryCopy};
use crate::logic::sourcefiles::SourceFile;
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
        let copies = self.copies_of(file);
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
            .filter(|copy| copy.origin.writable)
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
            let path = copy
                .file
                .relative_path
                .clone()
                .unwrap_or_else(|| copy.file.path.to_string_lossy().to_string());
            let mut note = format!("{place} · {path}");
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

    let chosen = choose_box(question, choices, confirm).await;
    Ok(chosen.map(|chosen| {
        chosen
            .into_iter()
            .filter_map(|index| copies.get(index).cloned())
            .collect()
    }))
}
