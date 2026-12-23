//! What has been typed into the editor of the detail view and not saved.
//!
//! Kept outside the editor, for two reasons. Whatever would take the editor
//! away — another element, another view, the window closing — has to know that
//! there is something to lose, and asks first (see
//! [`crate::components::unsaved_text`]). And where nobody could be asked, as
//! when the browser's back button leaves the view, the text is still here when
//! the element is edited again.

use dioxus::prelude::*;

use super::sourcefiles::SourceFile;

/// Text that is not in any file yet.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Unsaved {
    /// What the element is called, for asking about it.
    pub name: String,
    file_name: String,
    /// What the file held when the typing began.
    basis: String,
    pub text: String,
}

impl Unsaved {
    /// What there is to lose when `text` stands in the editor of a file that
    /// held `basis`: nothing, if they say the same.
    pub fn of(file: &SourceFile, basis: &str, text: &str) -> Option<Self> {
        // A text field knows only one way to end a line, and turning the
        // file's into that is not a change the user made.
        if basis.lines().eq(text.lines()) && basis.ends_with('\n') == text.ends_with('\n') {
            return None;
        }
        Some(Self {
            name: file.name.clone(),
            file_name: file.file_name().to_string(),
            basis: basis.to_string(),
            text: text.to_string(),
        })
    }

    /// Whether this was typed into `file`, which holds `saved` now.
    pub fn belongs_to(&self, file: &SourceFile, saved: &str) -> bool {
        self.file_name == file.file_name() && self.basis == saved
    }

    /// Whether the file has changed since the typing began.
    pub fn is_overtaken_by(&self, saved: &str) -> bool {
        self.basis != saved
    }
}

/// The text that is not saved, if there is any. There is one editor.
pub static UNSAVED: GlobalSignal<Option<Unsaved>> = Global::new(|| None);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::sourcefiles::SourceFileType;

    fn song(path: &str) -> SourceFile {
        SourceFile {
            name: "Lied".to_string(),
            path: path.into(),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        }
    }

    #[test]
    fn test_only_a_change_is_something_to_lose() {
        let file = song("/a/Lied.song");

        assert_eq!(Unsaved::of(&file, "Text\n", "Text\n"), None);
        assert_eq!(Unsaved::of(&file, "Eins\r\nZwei\r\n", "Eins\nZwei\n"), None);
        assert!(Unsaved::of(&file, "Text\n", "Text\n\n").is_some());
        assert!(Unsaved::of(&file, "Text\n", "Anderer Text\n").is_some());
    }

    /// Two songs of the same name are not the same song, and the text of one
    /// must not turn up in the other.
    #[test]
    fn test_a_text_is_found_again_by_what_it_was_made_from() {
        let unsaved = Unsaved::of(&song("/a/Lied.song"), "Eins", "Zwei").expect("a change");

        assert!(unsaved.belongs_to(&song("/server/2/Lied.song"), "Eins"));
        assert!(!unsaved.belongs_to(&song("/b/Lied.song"), "Etwas anderes"));
        assert!(!unsaved.belongs_to(&song("/a/Anderes.song"), "Eins"));
    }
}
