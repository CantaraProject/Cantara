//! What the team view shows, and where in the presentation it is.
//!
//! The view for those who play and sing: every element of the presentation, to
//! page through at one's own pace or in step with the room. It reads the
//! presentation and never changes it — what is here is the state of one
//! reader. See [`crate::components::team_view`] for how it is drawn.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::chord_text;
use super::sourcefiles::SourceFileType;
use super::states::SlideChapter;

/// What an element is shown as.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamMode {
    /// The melody with the words of every verse under it.
    #[default]
    Notes,
    /// The words with the chords over them.
    Chords,
    Text,
    /// What the room sees.
    Slides,
    /// The slides of all elements at once, as small pictures.
    Overview,
}

impl TeamMode {
    pub fn label_key(self) -> &'static str {
        match self {
            TeamMode::Notes => "detail.tab_notation",
            TeamMode::Chords => "detail.tab_chords",
            TeamMode::Text => "detail.tab_text",
            TeamMode::Slides => "team.slides",
            TeamMode::Overview => "presenter.view_grid",
        }
    }

    /// How an element can be shown, the most useful for playing first.
    pub fn available_for(chapter: &SlideChapter) -> Vec<TeamMode> {
        let mut available = Vec::new();
        if let Some(song) = &chapter.song {
            if song.has_voice_content() {
                available.push(TeamMode::Notes);
            }
            if chord_text::has_chords(song) {
                available.push(TeamMode::Chords);
            }
            available.push(TeamMode::Text);
        }
        available.extend([TeamMode::Slides, TeamMode::Overview]);
        available
    }

    /// This one where the element has it, and the nearest thing where it has
    /// not. The choice itself stays, for the next element that has it.
    pub fn for_chapter(self, chapter: &SlideChapter) -> TeamMode {
        let available = Self::available_for(chapter);
        if available.contains(&self) {
            return self;
        }
        // Who plays from the chords reads the words where there are none.
        if self == TeamMode::Chords && available.contains(&TeamMode::Text) {
            return TeamMode::Text;
        }
        available.first().copied().unwrap_or(TeamMode::Slides)
    }
}

/// How the notes of a song are written.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotesLayout {
    /// Every melody once, with all verses under it.
    #[default]
    Whole,
    /// Part after part as it is sung, with every repetition.
    AsSung,
}

impl NotesLayout {
    pub const ALL: [NotesLayout; 2] = [NotesLayout::Whole, NotesLayout::AsSung];

    pub fn label_key(self) -> &'static str {
        match self {
            NotesLayout::Whole => "team.notes_whole",
            NotesLayout::AsSung => "team.notes_as_sung",
        }
    }

    pub fn help_key(self) -> &'static str {
        match self {
            NotesLayout::Whole => "team.notes_whole_help",
            NotesLayout::AsSung => "team.notes_as_sung_help",
        }
    }
}

/// How large things are drawn, in percent. One size for each mode: notes that
/// are readable on a music stand say nothing about the size of the slides.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamSizes {
    pub notes: u16,
    pub chords: u16,
    pub text: u16,
    pub slides: u16,
    pub overview: u16,
}

impl Default for TeamSizes {
    fn default() -> Self {
        TeamSizes {
            notes: 100,
            chords: 100,
            text: 100,
            slides: 100,
            overview: 100,
        }
    }
}

impl TeamSizes {
    pub const SMALLEST: u16 = 50;
    pub const LARGEST: u16 = 300;
    pub const STEP: u16 = 10;

    pub fn of(self, mode: TeamMode) -> u16 {
        let size = match mode {
            TeamMode::Notes => self.notes,
            TeamMode::Chords => self.chords,
            TeamMode::Text => self.text,
            TeamMode::Slides => self.slides,
            TeamMode::Overview => self.overview,
        };
        // What a browser has kept may be anything.
        size.clamp(Self::SMALLEST, Self::LARGEST)
    }

    pub fn set(&mut self, mode: TeamMode, size: u16) {
        let size = size.clamp(Self::SMALLEST, Self::LARGEST);
        match mode {
            TeamMode::Notes => self.notes = size,
            TeamMode::Chords => self.chords = size,
            TeamMode::Text => self.text = size,
            TeamMode::Slides => self.slides = size,
            TeamMode::Overview => self.overview = size,
        }
    }
}

/// How wide a verse or a line of notes is drawn, in percent of the page. What is
/// narrow enough stands beside each other, in as many columns as there is room
/// for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamWidths {
    pub notes: u16,
    pub chords: u16,
    pub text: u16,
}

impl Default for TeamWidths {
    fn default() -> Self {
        TeamWidths {
            notes: Self::WIDEST,
            chords: Self::WIDEST,
            text: Self::WIDEST,
        }
    }
}

impl TeamWidths {
    /// Five columns.
    pub const NARROWEST: u16 = 20;
    pub const WIDEST: u16 = 100;

    /// [`None`] where there is nothing to be put beside each other: a slide is
    /// alone on its page, and the size of the overview is its width already.
    pub fn of(self, mode: TeamMode) -> Option<u16> {
        let width = match mode {
            TeamMode::Notes => self.notes,
            TeamMode::Chords => self.chords,
            TeamMode::Text => self.text,
            TeamMode::Slides | TeamMode::Overview => return None,
        };
        // What a browser has kept may be anything.
        Some(width.clamp(Self::NARROWEST, Self::WIDEST))
    }

    pub fn set(&mut self, mode: TeamMode, width: u16) {
        let width = width.clamp(Self::NARROWEST, Self::WIDEST);
        match mode {
            TeamMode::Notes => self.notes = width,
            TeamMode::Chords => self.chords = width,
            TeamMode::Text => self.text = width,
            TeamMode::Slides | TeamMode::Overview => {}
        }
    }
}

/// What a device remembers for the next time the view is opened on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamPreferences {
    pub mode: TeamMode,
    pub notes: NotesLayout,
    pub sizes: TeamSizes,
    pub widths: TeamWidths,
}

/// A slide of an element, both counted from nought.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Place {
    pub chapter: usize,
    pub slide: usize,
}

/// Which way to page, and how far.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    NextSlide,
    PreviousSlide,
    NextElement,
    PreviousElement,
}

impl Place {
    /// The place one step from here, or `None` at the end.
    pub fn after(self, step: Step, chapters: &[SlideChapter]) -> Option<Place> {
        let slides = |chapter: usize| chapters.get(chapter).map_or(0, |found| found.slides.len());
        match step {
            Step::NextSlide if self.slide + 1 < slides(self.chapter) => Some(Place {
                slide: self.slide + 1,
                ..self
            }),
            Step::NextSlide | Step::NextElement => {
                (self.chapter + 1 < chapters.len()).then_some(Place {
                    chapter: self.chapter + 1,
                    slide: 0,
                })
            }
            Step::PreviousSlide if self.slide > 0 => Some(Place {
                slide: self.slide - 1,
                ..self
            }),
            Step::PreviousSlide => {
                let chapter = self.chapter.checked_sub(1)?;
                Some(Place {
                    chapter,
                    slide: slides(chapter).saturating_sub(1),
                })
            }
            Step::PreviousElement => Some(Place {
                chapter: self.chapter.checked_sub(1)?,
                slide: 0,
            }),
        }
    }

    /// The nearest place there is.
    fn within(self, chapters: &[SlideChapter]) -> Place {
        let chapter = self.chapter.min(chapters.len().saturating_sub(1));
        let slides = chapters.get(chapter).map_or(0, |found| found.slides.len());
        Place {
            chapter,
            slide: self.slide.min(slides.saturating_sub(1)),
        }
    }
}

/// What an element is recognised by after the presentation was updated, which
/// gives every chapter a new id: its file, and the text of one that has none, or
/// the passage it is.
type ElementKey = (PathBuf, Option<String>);

fn key_of(chapter: &SlideChapter) -> ElementKey {
    (
        chapter.source_file.path.clone(),
        chapter.inline_markdown.clone().or_else(|| {
            (chapter.source_file.file_type == SourceFileType::Bible)
                .then(|| chapter.source_file.name.clone())
        }),
    )
}

/// Which part of `shown`'s song is being sung, as its position in the order
/// sung. [`None`] while the room is at another element, or at a slide without
/// words such as the title.
pub fn part_being_sung(
    chapters: &[SlideChapter],
    shown: usize,
    live: Option<Place>,
) -> Option<usize> {
    let live = live.filter(|live| live.chapter == shown)?;
    *chapters.get(shown)?.sung_parts.get(live.slide)?
}

/// Where one reader is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TeamReader {
    /// Whether the view goes where the presentation goes.
    pub synced: bool,
    place: Place,
    element: Option<ElementKey>,
}

impl Default for TeamReader {
    fn default() -> Self {
        TeamReader {
            synced: true,
            place: Place::default(),
            element: None,
        }
    }
}

impl TeamReader {
    pub fn place(&self) -> Place {
        self.place
    }

    /// Takes in where the presentation is now, `None` while none is running,
    /// and what is in it.
    pub fn settled(mut self, chapters: &[SlideChapter], live: Option<Place>) -> TeamReader {
        let wanted = match live.filter(|_| self.synced) {
            Some(live) => live,
            None => self.found_again(chapters),
        };
        self.put(wanted, chapters);
        self
    }

    /// Goes to a place because the reader asked for it. That ends the
    /// synchronisation: the next slide in the room would otherwise take the
    /// page away again. While nothing is running there is nothing to end.
    pub fn go_to(&mut self, place: Place, chapters: &[SlideChapter], live: Option<Place>) {
        if live.is_some_and(|live| live != place) {
            self.synced = false;
        }
        self.put(place, chapters);
    }

    fn put(&mut self, place: Place, chapters: &[SlideChapter]) {
        self.place = place.within(chapters);
        // Kept while there is nothing: the same presentation may come back.
        if let Some(chapter) = chapters.get(self.place.chapter) {
            self.element = Some(key_of(chapter));
        }
    }

    /// Where the element being read has gone, if elements were added, removed
    /// or moved.
    fn found_again(&self, chapters: &[SlideChapter]) -> Place {
        let Some(element) = &self.element else {
            return self.place;
        };
        let is_it = |chapter: &SlideChapter| key_of(chapter) == *element;
        if chapters.get(self.place.chapter).is_some_and(is_it) {
            return self.place;
        }
        chapters
            .iter()
            .position(is_it)
            .map_or(self.place, |chapter| Place {
                chapter,
                ..self.place
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::sourcefiles::{SourceFile, SourceFileType};
    use cantara_songlib::slides::Slide;
    use std::sync::Arc;

    fn chapter(name: &str, slides: usize) -> SlideChapter {
        SlideChapter::new(
            vec![Slide::new_empty_slide(false); slides],
            SourceFile {
                name: name.to_string(),
                path: name.into(),
                file_type: SourceFileType::Song,
                md5_hash: None,
                relative_path: None,
            },
            None,
            None,
        )
    }

    fn at(chapter: usize, slide: usize) -> Place {
        Place { chapter, slide }
    }

    fn service() -> Vec<SlideChapter> {
        vec![chapter("a", 2), chapter("b", 3), chapter("c", 1)]
    }

    #[test]
    fn it_goes_where_the_presentation_goes() {
        let service = service();
        let reader = TeamReader::default().settled(&service, Some(at(1, 2)));
        assert_eq!(reader.place(), at(1, 2));
        let reader = reader.settled(&service, Some(at(2, 0)));
        assert_eq!(reader.place(), at(2, 0));
    }

    #[test]
    fn paging_by_hand_ends_the_synchronisation() {
        let service = service();
        let mut reader = TeamReader::default().settled(&service, Some(at(0, 0)));
        reader.go_to(at(2, 0), &service, Some(at(0, 0)));
        assert!(!reader.synced);
        let mut reader = reader.settled(&service, Some(at(0, 1)));
        assert_eq!(reader.place(), at(2, 0));

        // Switched on again, it is where the room is at once.
        reader.synced = true;
        assert_eq!(reader.settled(&service, Some(at(0, 1))).place(), at(0, 1));
    }

    /// Before the service there is nothing to be in step with, and somebody
    /// who looks through the songs then still wants to follow when it starts.
    #[test]
    fn paging_before_the_presentation_leaves_the_synchronisation_on() {
        let service = service();
        let mut reader = TeamReader::default().settled(&service, None);
        reader.go_to(at(1, 0), &service, None);
        assert!(reader.synced);
        let reader = reader.settled(&service, None);
        assert_eq!(reader.place(), at(1, 0));
        assert_eq!(reader.settled(&service, Some(at(0, 0))).place(), at(0, 0));
    }

    #[test]
    fn the_element_being_read_is_found_after_an_update() {
        let mut service = service();
        let mut reader = TeamReader::default().settled(&service, Some(at(0, 0)));
        reader.go_to(at(1, 2), &service, Some(at(0, 0)));

        service.insert(0, chapter("new", 1));
        let reader = reader.settled(&service, Some(at(0, 0)));
        assert_eq!(reader.place(), at(2, 2));

        // Taken out: what stands in its place, and never beyond the end.
        service.truncate(1);
        assert_eq!(reader.settled(&service, None).place(), at(0, 0));
        assert_eq!(TeamReader::default().settled(&[], None).place(), at(0, 0));
    }

    #[test]
    fn paging_reaches_every_slide_and_stops_at_the_ends() {
        let service = service();
        let all = |step, mut place: Place| {
            let mut seen = vec![place];
            while let Some(next) = place.after(step, &service) {
                place = next;
                seen.push(place);
            }
            seen
        };
        let slides = [at(0, 0), at(0, 1), at(1, 0), at(1, 1), at(1, 2), at(2, 0)];
        assert_eq!(all(Step::NextSlide, at(0, 0)), slides);
        let mut backwards = all(Step::PreviousSlide, at(2, 0));
        backwards.reverse();
        assert_eq!(backwards, slides);
        assert_eq!(
            all(Step::NextElement, at(0, 1)),
            [at(0, 1), at(1, 0), at(2, 0)]
        );
        assert_eq!(all(Step::PreviousElement, at(1, 2)), [at(1, 2), at(0, 0)]);
    }

    #[test]
    fn an_element_without_notes_is_shown_as_what_it_has() {
        let mut song = chapter("song", 1);
        assert_eq!(TeamMode::Notes.for_chapter(&song), TeamMode::Slides);

        let mut words = cantara_songlib::song::Song::new("Words");
        words.add_part_of_type(cantara_songlib::song::SongPartType::Verse, None);
        song.song = Some(Arc::new(words));
        assert_eq!(TeamMode::Notes.for_chapter(&song), TeamMode::Text);
        assert_eq!(TeamMode::Slides.for_chapter(&song), TeamMode::Slides);
    }

    #[test]
    fn chords_are_offered_where_there_are_some_and_words_where_not() {
        let with = |song| {
            let mut chapter = chapter("song", 1);
            chapter.song = Some(Arc::new(song));
            chapter
        };
        let chords = with(crate::logic::fixtures::song_with_chords());
        assert!(TeamMode::available_for(&chords).contains(&TeamMode::Chords));
        assert_eq!(TeamMode::Chords.for_chapter(&chords), TeamMode::Chords);

        let mut melody = crate::logic::fixtures::song_with_chords();
        for part in melody.parts_mut() {
            part.contents.retain(|content| {
                content.content_type != cantara_songlib::song::SongPartContentType::Chords
            });
        }
        let melody = with(melody);
        assert!(!TeamMode::available_for(&melody).contains(&TeamMode::Chords));
        assert_eq!(TeamMode::Chords.for_chapter(&melody), TeamMode::Text);
        assert_eq!(
            TeamMode::Chords.for_chapter(&chapter("picture", 1)),
            TeamMode::Slides
        );
    }

    #[test]
    fn sizes_stay_within_reason() {
        let kept: TeamPreferences =
            serde_json::from_str(r#"{"sizes": {"notes": 9000}, "mode": "text"}"#).unwrap();
        assert_eq!(kept.mode, TeamMode::Text);
        assert_eq!(kept.sizes.of(TeamMode::Notes), TeamSizes::LARGEST);
        assert_eq!(kept.sizes.of(TeamMode::Slides), 100);
        assert_eq!(kept.sizes.of(TeamMode::Overview), 100, "older than it");
    }

    #[test]
    fn widths_stay_within_the_page() {
        let older: TeamPreferences = serde_json::from_str(r#"{"mode": "text"}"#).unwrap();
        assert_eq!(older.widths.of(TeamMode::Notes), Some(100));
        let mut kept: TeamPreferences =
            serde_json::from_str(r#"{"widths": {"notes": 1, "text": 900}}"#).unwrap();
        assert_eq!(kept.widths.of(TeamMode::Notes), Some(TeamWidths::NARROWEST));
        assert_eq!(kept.widths.of(TeamMode::Text), Some(TeamWidths::WIDEST));
        kept.widths.set(TeamMode::Text, 50);
        assert_eq!(kept.widths.of(TeamMode::Text), Some(50));
        assert_eq!(kept.widths.of(TeamMode::Chords), Some(100));
        kept.widths.set(TeamMode::Chords, 30);
        assert_eq!(kept.widths.of(TeamMode::Chords), Some(30));
        assert_eq!(kept.widths.of(TeamMode::Text), Some(50));
        assert_eq!(kept.widths.of(TeamMode::Slides), None);
        assert_eq!(kept.widths.of(TeamMode::Overview), None);
    }

    #[test]
    fn the_part_being_sung_is_that_of_the_slide_in_the_room() {
        let mut song = chapter("song", 3);
        song.sung_parts = vec![None, Some(0), Some(1)];
        let service = [chapter("before", 1), song];
        assert_eq!(part_being_sung(&service, 1, Some(at(1, 2))), Some(1));
        assert_eq!(part_being_sung(&service, 1, Some(at(1, 0))), None);
        assert_eq!(part_being_sung(&service, 1, Some(at(0, 0))), None);
        assert_eq!(part_being_sung(&service, 1, None), None);
        // From a Cantara that does not say.
        assert_eq!(part_being_sung(&service, 0, Some(at(0, 0))), None);
    }
}
