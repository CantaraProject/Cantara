//! What is on one slide of a passage.

use crate::passage::{Layout, Passage, PassageVerse};
use crate::reference;
use serde::{Deserialize, Serialize};

/// One slide of a passage. It says everything there is to know to draw it, so
/// that a slide can be handed to another window or another device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Slide {
    pub layout: Layout,
    /// What stands above the text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub heading: String,
    pub versions: Vec<SlideVersion>,
    /// How large the text is, as a part of the size the design gives it.
    pub scale: f64,
}

/// What one translation has on a slide.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlideVersion {
    pub language: String,
    /// The line below the text: the reference, the translation, or both.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption: String,
    pub verses: Vec<SlideVerse>,
}

/// A verse, or the part of it that is on this slide.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlideVerse {
    /// The number, with the chapter where a new one begins. Without, if the
    /// verse began on an earlier slide or no numbers are wanted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paragraph: bool,
    /// The title of a psalm that has no number.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub title: bool,
    /// Whether this goes on in the middle of a verse.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub continued: bool,
}

impl Slide {
    /// Everything on the slide as plain text: the heading, and a paragraph for
    /// each translation, its caption below.
    pub fn plain(&self) -> String {
        std::iter::once(self.heading.clone())
            .chain(self.versions.iter().map(|version| {
                let text = version.plain();
                [text.as_str(), version.caption.as_str()]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            }))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

impl SlideVersion {
    /// The verses as running text, the numbers raised.
    pub fn plain(&self) -> String {
        let between = between_verses(&self.language);
        let mut text = String::new();
        for verse in &self.verses {
            if !text.is_empty() {
                text.push_str(between);
            }
            text.push_str(&raised(&verse.label));
            text.push_str(&verse.text);
        }
        text
    }
}

/// What stands between two verses: nothing, where words are not separated
/// either.
pub fn between_verses(language: &str) -> &'static str {
    if ["zh", "ja"].iter().any(|code| language.starts_with(code)) {
        ""
    } else {
        " "
    }
}

/// The digits of a verse number as the raised ones there are characters of.
fn raised(label: &str) -> String {
    label
        .chars()
        .map(|c| match c {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            // No raised comma or colon; a raised dot reads the same.
            ',' | ':' | '：' => '·',
            '–' => '⁻',
            other => other,
        })
        .collect()
}

/// The slide versions of a passage without any verses: languages and
/// captions.
pub(crate) fn empty_versions(passage: &Passage) -> Vec<SlideVersion> {
    let display = passage.display;
    passage
        .versions
        .iter()
        .map(|version| {
            let parts = [
                display.reference.then_some(version.reference.as_str()),
                display.translation.then_some(version.name.as_str()),
            ];
            SlideVersion {
                language: version.language.clone(),
                caption: parts
                    .into_iter()
                    .flatten()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
                verses: Vec::new(),
            }
        })
        .collect()
}

/// The verses of a version as they are written on a slide.
pub(crate) fn slide_verse(
    passage: &Passage,
    version: usize,
    before: Option<&PassageVerse>,
    verse: &PassageVerse,
) -> SlideVerse {
    let new_chapter = before.is_none_or(|before| before.chapter != verse.chapter);
    let label = if !passage.display.numbers || verse.verse == 0 {
        String::new()
    } else {
        let number = match verse.end {
            Some(end) => format!("{}–{end}", verse.verse),
            None => verse.verse.to_string(),
        };
        if new_chapter && passage.crosses_chapters(version) {
            let language = passage
                .versions
                .get(version)
                .map_or("", |version| version.language.as_str());
            format!("{}{}{number}", verse.chapter, reference::sign(language))
        } else {
            number
        }
    };
    SlideVerse {
        label,
        text: passage.display.shown(&verse.text),
        paragraph: verse.paragraph,
        title: verse.verse == 0,
        continued: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_plain_text() {
        let verse = |label: &str, text: &str| SlideVerse {
            label: label.into(),
            text: text.into(),
            ..SlideVerse::default()
        };
        let slide = Slide {
            versions: vec![
                SlideVersion {
                    language: "de".into(),
                    caption: "Johannes 3,16".into(),
                    verses: vec![verse("3,16", "Also hat"), verse("17", "Denn Gott")],
                },
                SlideVersion {
                    language: "zh-Hans".into(),
                    caption: String::new(),
                    verses: vec![verse("16", "神爱世人"), verse("17", "因为")],
                },
            ],
            ..Slide::default()
        };
        assert_eq!(
            slide.plain(),
            "³·¹⁶Also hat ¹⁷Denn Gott\nJohannes 3,16\n\n¹⁶神爱世人¹⁷因为"
        );
    }
}
