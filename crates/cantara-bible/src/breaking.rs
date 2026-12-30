//! Dividing a passage into slides.
//!
//! There is no measuring here: the slides have to be known before anything is
//! drawn, and are the same for every window. How much room a text takes is
//! estimated from the kinds of its characters. The estimate is on the safe
//! side, and what is still too long is made smaller where it is drawn.
//!
//! Slides are broken where a reader would pause. A verse is only divided if
//! it does not fit on a slide by itself, and then where a sentence ends, if
//! there is such a place.

use crate::passage::{Layout, Passage, PassageVerse};
use crate::slide::{Slide, SlideVerse, SlideVersion, empty_versions, slide_verse};

/// The room for the text on a slide, in the size of the main type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    /// How wide, in em.
    pub width: f64,
    /// How many lines high.
    pub lines: f64,
    /// The type of each translation. Where there is none, it is the main one.
    pub types: Vec<Type>,
    /// The type of the heading.
    pub heading: Type,
}

/// How large a type is, as a part of the main one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f64,
    /// The height of its lines.
    pub line: f64,
}

impl Default for Type {
    fn default() -> Self {
        Type {
            size: 1.0,
            line: 1.0,
        }
    }
}

/// The part of an em between two columns, and that of a line between two
/// translations that are stacked. The style sheet has the same.
const COLUMN_GAP: f64 = 1.6;
const STACK_GAP: f64 = 0.6;
/// How high a caption is with the space above it, in lines.
const CAPTION: f64 = 1.0;
/// How large the text is in one, two and more columns.
const SCALE: [f64; 3] = [1.0, 0.85, 0.72];

/// Columns are narrow, so their text is smaller than the design says. Below
/// each other, translations have the sizes that were chosen for them.
fn scale_of(passage: &Passage) -> f64 {
    match passage.display.layout {
        Layout::SideBySide => SCALE[passage.versions.len().clamp(1, SCALE.len()) - 1],
        Layout::Stacked => 1.0,
    }
}

/// The slides of a passage.
pub fn slides(passage: &Passage, stage: &Stage) -> Vec<Slide> {
    let scale = scale_of(passage);
    let room = Room::new(passage, stage, scale);
    let units: Vec<Unit> = rows(passage)
        .into_iter()
        .flat_map(|unit| room.divided(unit))
        .collect();
    let most = passage.display.max_verses.unwrap_or(usize::MAX).max(1);
    room.best_groups(&units, most)
        .into_iter()
        .map(|group| slide_of(passage, &units[group], scale))
        .collect()
}

/// The slides another view shows for the ones of the projection: whole ones
/// joined, as many as there is room for there. With them, for each slide of
/// the projection the one it is on.
pub fn joined(passage: &Passage, projection: &[Slide], stage: &Stage) -> (Vec<Slide>, Vec<usize>) {
    let scale = scale_of(passage);
    let room = Room::new(passage, stage, scale);
    let units: Vec<Unit> = projection
        .iter()
        .map(|slide| {
            slide
                .versions
                .iter()
                .map(|version| version.verses.clone())
                .collect()
        })
        .collect();
    let most = passage.display.max_verses.unwrap_or(usize::MAX).max(1);
    let mut map = Vec::with_capacity(projection.len());
    let mut slides = Vec::new();
    for group in room.best_groups(&units, most) {
        map.extend(group.clone().map(|_| slides.len()));
        slides.push(slide_of(passage, &units[group], scale));
    }
    (slides, map)
}

/// What is never divided any further: for each version its verses.
type Unit = Vec<Vec<SlideVerse>>;

fn rows(passage: &Passage) -> Vec<Unit> {
    let mut before: Vec<Option<&PassageVerse>> = vec![None; passage.versions.len()];
    passage
        .rows
        .iter()
        .map(|row| {
            (0..passage.versions.len())
                .map(|version| {
                    let mut verses = Vec::new();
                    for verse in row.0.get(version).into_iter().flatten() {
                        verses.push(slide_verse(passage, version, before[version], verse));
                        before[version] = Some(verse);
                    }
                    verses
                })
                .collect()
        })
        .collect()
}

fn slide_of(passage: &Passage, units: &[Unit], scale: f64) -> Slide {
    let mut versions: Vec<SlideVersion> = empty_versions(passage);
    for unit in units {
        for (version, verses) in versions.iter_mut().zip(unit) {
            for verse in verses {
                match version.verses.last_mut() {
                    // The parts of a verse put together again.
                    Some(before) if verse.continued => {
                        let between = if ends_without_space(&before.text) {
                            ""
                        } else {
                            " "
                        };
                        before.text.push_str(between);
                        before.text.push_str(&verse.text);
                    }
                    _ => version.verses.push(verse.clone()),
                }
            }
        }
    }
    // A translation that has none of these verses still keeps its place, so
    // that the others stay where they are.
    Slide {
        layout: passage.display.layout,
        heading: passage.heading.trim().to_string(),
        versions,
        scale,
    }
}

struct Room {
    /// How wide a line of each version is, in em of its own type, and how
    /// high it is, in lines of the main one.
    columns: Vec<(f64, f64)>,
    lines: f64,
    stacked: bool,
}

impl Room {
    fn new(passage: &Passage, stage: &Stage, scale: f64) -> Room {
        let count = passage.versions.len().max(1) as f64;
        let captions = passage.display.reference || passage.display.translation;
        let stacked = passage.display.layout == Layout::Stacked || count < 2.0;
        let (width, lines) = (stage.width / scale, stage.lines / scale);
        let caption = if captions { CAPTION } else { 0.0 };
        let heading = match passage.heading.trim() {
            "" => 0.0,
            heading => {
                let mut line = Line::new((width / stage.heading.size).max(4.0));
                line.text(heading);
                line.lines * stage.heading.line + STACK_GAP
            }
        };
        let (width, taken) = if stacked {
            (width, caption * count + STACK_GAP * (count - 1.0))
        } else {
            ((width - COLUMN_GAP * (count - 1.0)) / count, caption)
        };
        let columns: Vec<(f64, f64)> = (0..passage.versions.len())
            .map(|version| {
                let of = stage.types.get(version).copied().unwrap_or_default();
                ((width / of.size).max(4.0), of.line)
            })
            .collect();
        // A line has to be possible, however little room there is.
        let least: f64 = columns.iter().map(|(_, line)| line).sum();
        Room {
            columns,
            lines: (lines - taken - heading).max(least).max(1.0),
            stacked,
        }
    }

    /// How many lines units take together.
    fn lines_of(&self, units: &[Unit]) -> f64 {
        let versions = units.first().map_or(0, Vec::len);
        let lines = (0..versions).map(|version| {
            let (width, height) = self.columns.get(version).copied().unwrap_or((4.0, 1.0));
            let mut line = Line::new(width);
            for verse in units.iter().flat_map(|unit| &unit[version]) {
                // A number takes the width of small digits and a gap.
                line.word(verse.label.chars().count() as f64 * 0.34);
                line.text(&verse.text);
            }
            line.lines * height
        });
        if self.stacked {
            lines.sum()
        } else {
            lines.fold(0.0, f64::max)
        }
    }

    fn fits(&self, units: &[Unit]) -> bool {
        self.lines_of(units) <= self.lines
    }

    /// A unit in as many parts as it takes for each to fit.
    fn divided(&self, unit: Unit) -> Vec<Unit> {
        if self.fits(std::slice::from_ref(&unit)) {
            return vec![unit];
        }
        let mut best = vec![unit.clone()];
        for count in 2..=24 {
            let parts = divide(&unit, count);
            let fit = parts
                .iter()
                .all(|part| self.fits(std::slice::from_ref(part)));
            // No more places to divide it at.
            if parts.len() < best.len() {
                break;
            }
            best = parts;
            if fit {
                break;
            }
        }
        best
    }

    /// Which units go on a slide together: as few slides as possible, broken
    /// where it reads best, and about equally full.
    fn best_groups(&self, units: &[Unit], most: usize) -> Vec<std::ops::Range<usize>> {
        const SLIDE: f64 = 1000.0;
        // The best way to divide everything from here on.
        let mut best: Vec<(f64, usize)> = vec![(f64::INFINITY, 0); units.len() + 1];
        best[units.len()] = (0.0, units.len());
        for start in (0..units.len()).rev() {
            for end in start + 1..=units.len() {
                let group = &units[start..end];
                let alone = end == start + 1;
                if !alone && (!self.fits(group) || verses_in(group) > most) {
                    break;
                }
                let left = 1.0 - (self.lines_of(group) / self.lines).min(1.0);
                let break_cost = units
                    .get(end)
                    .map_or(0.0, |next| cost_of_break(&units[end - 1], next));
                let cost = SLIDE + 100.0 * left * left + break_cost + best[end].0;
                if cost < best[start].0 {
                    best[start] = (cost, end);
                }
            }
        }
        let mut groups = Vec::new();
        let mut start = 0;
        while start < units.len() {
            let end = best[start].1;
            groups.push(start..end);
            start = end;
        }
        groups
    }
}

/// How many verses begin in these units: of the version that has most.
fn verses_in(units: &[Unit]) -> usize {
    let versions = units.first().map_or(0, Vec::len);
    (0..versions)
        .map(|version| {
            units
                .iter()
                .flat_map(|unit| &unit[version])
                .filter(|verse| !verse.continued && !verse.title)
                .count()
        })
        .max()
        .unwrap_or(0)
}

/// How much it disturbs to turn to another slide between two units.
fn cost_of_break(before: &Unit, next: &Unit) -> f64 {
    let first = next.iter().find_map(|verses| verses.first());
    if first.is_some_and(|verse| verse.paragraph) {
        return 0.0;
    }
    let last = before
        .iter()
        .find_map(|verses| verses.last())
        .and_then(|verse| pause_at_end(&verse.text));
    match last {
        Some(Pause::Sentence) => 12.0,
        Some(Pause::Clause) => 25.0,
        Some(Pause::Comma) => 35.0,
        None => 50.0,
    }
}

// ── Dividing a verse ─────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pause {
    Sentence,
    Clause,
    Comma,
}

fn pause(c: char) -> Option<Pause> {
    match c {
        '.' | '!' | '?' | '。' | '！' | '？' | '।' | '؟' | '۔' | '…' => {
            Some(Pause::Sentence)
        }
        ';' | ':' | '；' | '：' | '؛' => Some(Pause::Clause),
        ',' | '，' | '、' | '،' | '–' | '—' => Some(Pause::Comma),
        _ => None,
    }
}

/// Signs that close what the pause belongs to.
fn closes(c: char) -> bool {
    matches!(
        c,
        '"' | '\''
            | '”'
            | '“'
            | '’'
            | '‘'
            | '»'
            | '«'
            | '›'
            | '‹'
            | ')'
            | ']'
            | '」'
            | '』'
            | '）'
    )
}

fn pause_at_end(text: &str) -> Option<Pause> {
    text.trim_end()
        .chars()
        .rev()
        .find(|c| !closes(*c))
        .and_then(pause)
}

/// Characters a line may be broken after without a space.
fn is_wide(c: char) -> bool {
    matches!(u32::from(c), 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x20000..=0x3FFFF)
}

fn ends_without_space(text: &str) -> bool {
    text.chars().next_back().is_some_and(is_wide)
}

/// The places a text can be divided at, in characters, with how bad each is.
fn places(characters: &[char]) -> Vec<(usize, f64)> {
    let mut places = Vec::new();
    for index in 1..characters.len() {
        let (before, after) = (characters[index - 1], characters[index]);
        let at_space = after.is_whitespace() && after != '\u{a0}';
        // Not before a sign that belongs to what is before it.
        let at_wide = is_wide(before) && !closes(after) && pause(after).is_none();
        if !at_space && !at_wide {
            continue;
        }
        let read: String = characters[index.saturating_sub(4)..index].iter().collect();
        let cost = match pause_at_end(&read) {
            Some(Pause::Sentence) => 0.0,
            Some(Pause::Clause) => 0.06,
            Some(Pause::Comma) => 0.14,
            None => 0.35,
        };
        places.push((index, cost));
    }
    places
}

/// A unit in `count` parts, or in fewer if there are not so many places. Each
/// version is divided at about the same part of its length, so that what
/// stands together says the same.
fn divide(unit: &Unit, count: usize) -> Vec<Unit> {
    let mut parts: Vec<Unit> = vec![vec![Vec::new(); unit.len()]; count];
    for (version, verses) in unit.iter().enumerate() {
        let lengths: Vec<usize> = verses.iter().map(|v| v.text.chars().count()).collect();
        let total: usize = lengths.iter().sum();
        if total == 0 {
            continue;
        }
        let mut start = 0;
        // Where the text can be divided, counted over all of its verses.
        let mut all: Vec<(usize, f64)> = Vec::new();
        for (verse, length) in verses.iter().zip(&lengths) {
            if start > 0 {
                all.push((start, 0.0));
            }
            let characters: Vec<char> = verse.text.chars().collect();
            all.extend(
                places(&characters)
                    .into_iter()
                    .map(|(at, cost)| (start + at, cost)),
            );
            start += length;
        }
        let mut cuts: Vec<usize> = Vec::new();
        for number in 1..count {
            let wanted = number as f64 / count as f64;
            let after = cuts.last().copied().unwrap_or(0);
            let best = all
                .iter()
                .filter(|(at, _)| *at > after)
                .map(|(at, cost)| {
                    let away = (*at as f64 / total as f64 - wanted).abs() * count as f64;
                    (*at, away + cost)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((at, _)) = best {
                cuts.push(at);
            }
        }
        let mut from = 0;
        for (verse, length) in verses.iter().zip(&lengths) {
            let characters: Vec<char> = verse.text.chars().collect();
            let mut begin = 0;
            while begin < *length {
                let part = cuts.partition_point(|cut| *cut <= from + begin);
                let end = cuts
                    .get(part)
                    .map_or(*length, |cut| (cut - from).min(*length));
                let text: String = characters[begin..end].iter().collect();
                let continued = begin > 0;
                parts[part][version].push(SlideVerse {
                    label: if continued {
                        String::new()
                    } else {
                        verse.label.clone()
                    },
                    text: text.trim().to_string(),
                    paragraph: verse.paragraph && !continued,
                    title: verse.title,
                    continued,
                });
                begin = end;
            }
            from += length;
        }
    }
    parts.retain(|part| part.iter().any(|verses| !verses.is_empty()));
    parts
}

// ── Estimating ───────────────────────────────────────────────────────────────

/// Fills lines with words, as whoever draws the text will.
struct Line {
    width: f64,
    filled: f64,
    lines: f64,
}

impl Line {
    fn new(width: f64) -> Line {
        Line {
            width,
            filled: 0.0,
            lines: 0.0,
        }
    }

    fn word(&mut self, width: f64) {
        if width == 0.0 {
            return;
        }
        if self.lines == 0.0 || self.filled + width > self.width {
            self.lines += 1.0;
            self.filled = 0.0;
        }
        self.filled += width;
        // A word longer than a line goes on in the next.
        while self.filled > self.width {
            self.lines += 1.0;
            self.filled -= self.width;
        }
    }

    fn text(&mut self, text: &str) {
        let mut word = 0.0;
        for c in text.chars() {
            if is_wide(c) {
                self.word(word);
                word = 0.0;
                self.word(1.0);
            } else if c.is_whitespace() && c != '\u{a0}' {
                self.word(word);
                word = 0.0;
                self.filled += 0.27;
            } else {
                word += width_of(c);
            }
        }
        self.word(word);
        self.filled += 0.27;
    }
}

/// The width of a character in em, as in a wide common typeface.
fn width_of(c: char) -> f64 {
    match c {
        'i' | 'j' | 'l' | 'I' | 'í' | 'ì' | 'î' | 'ï' | '.' | ',' | ':' | ';' | '!' | '\''
        | '|' | '’' | '‘' | '·' => 0.28,
        'f' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' | '"' | '“' | '”' | '„' | '«' | '»' => {
            0.38
        }
        'm' | 'w' | 'M' | 'W' | 'ш' | 'щ' | 'ю' | 'ж' | 'м' | 'ф' | 'ы' | '—' => 0.86,
        '\u{0300}'..='\u{036f}' | '\u{0591}'..='\u{05c7}' | '\u{064b}'..='\u{065f}' => 0.0,
        // Hangul.
        '\u{ac00}'..='\u{d7a3}' => 0.95,
        _ if c.is_uppercase() => 0.7,
        _ => 0.55,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passage::{Display, Row, Version};

    const STAGE: Stage = Stage {
        width: 26.0,
        lines: 9.0,
        types: Vec::new(),
        heading: Type {
            size: 1.0,
            line: 1.0,
        },
    };

    fn passage(versions: &[&[&str]]) -> Passage {
        let count = versions
            .iter()
            .map(|verses| verses.len())
            .max()
            .unwrap_or(0);
        Passage {
            versions: versions
                .iter()
                .map(|_| Version {
                    name: "Bible".into(),
                    language: "de".into(),
                    reference: "Johannes 3".into(),
                    ..Version::default()
                })
                .collect(),
            rows: (0..count)
                .map(|row| {
                    Row(versions
                        .iter()
                        .map(|verses| {
                            verses
                                .get(row)
                                .map(|text| PassageVerse {
                                    chapter: 3,
                                    verse: row as u8 + 1,
                                    text: (*text).to_string(),
                                    ..PassageVerse::default()
                                })
                                .into_iter()
                                .collect()
                        })
                        .collect())
                })
                .collect(),
            display: Display::default(),
            ..Passage::default()
        }
    }

    fn words(slides: &[Slide], version: usize) -> Vec<String> {
        slides
            .iter()
            .flat_map(|slide| &slide.versions[version].verses)
            .flat_map(|verse| verse.text.split_whitespace())
            .map(str::to_string)
            .collect()
    }

    const VERSE: &str = "Also hat Gott die Welt geliebt, daß er seinen eingeborenen Sohn gab, auf daß alle, die an ihn glauben, nicht verloren werden, sondern das ewige Leben haben.";

    #[test]
    fn what_fits_stays_together() {
        let slides = slides(&passage(&[&[VERSE]]), &STAGE);
        assert_eq!(slides.len(), 1);
        let version = &slides[0].versions[0];
        assert_eq!(version.verses[0].label, "1");
        assert_eq!(version.caption, "Johannes 3 · Bible");
    }

    #[test]
    fn nothing_is_lost_and_every_slide_has_room() {
        let verses = vec![VERSE; 14];
        for display in [Layout::SideBySide, Layout::Stacked] {
            let mut passage = passage(&[&verses, &verses]);
            passage.display.layout = display;
            let slides = slides(&passage, &STAGE);
            assert!(slides.len() > 1);
            let room = Room::new(&passage, &STAGE, scale_of(&passage));
            for version in 0..2 {
                assert_eq!(words(&slides, version), words_of(&verses));
            }
            for slide in &slides {
                let unit: Unit = slide.versions.iter().map(|v| v.verses.clone()).collect();
                assert!(room.fits(&[unit]));
            }
        }
    }

    fn words_of(verses: &[&str]) -> Vec<String> {
        verses
            .iter()
            .flat_map(|verse| verse.split_whitespace())
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn a_long_verse_is_divided_where_a_sentence_ends() {
        let long = "Der erste Satz ist hier zu Ende und hat einige Worte. ".repeat(12);
        let slides = slides(&passage(&[&[long.trim()]]), &STAGE);
        assert!(slides.len() > 1);
        for slide in &slides {
            let verses = &slide.versions[0].verses;
            assert!(verses[0].text.ends_with('.'), "{}", verses[0].text);
        }
        assert_eq!(slides[0].versions[0].verses[0].label, "1");
        assert!(slides[1].versions[0].verses[0].continued);
        assert_eq!(slides[1].versions[0].verses[0].label, "");
        assert_eq!(words(&slides, 0), words_of(&[&long]));
    }

    #[test]
    fn chinese_is_divided_without_spaces() {
        let long =
            "神爱世人，甚至将他的独生子赐给他们，叫一切信他的，不至灭亡，反得永生。".repeat(9);
        let slides = slides(&passage(&[&[&long]]), &STAGE);
        assert!(slides.len() > 1);
        let all: String = slides
            .iter()
            .map(|slide| slide.versions[0].verses[0].text.as_str())
            .collect();
        assert_eq!(all, long);
        for slide in &slides {
            assert!(slide.versions[0].verses[0].text.ends_with('。'));
        }
    }

    #[test]
    fn slides_are_about_equally_full() {
        // Five that take a third each: not four and one.
        let verses = vec!["Kurzer Vers mit wenigen Worten, der doch zwei Zeilen lang ist."; 5];
        let slides = slides(&passage(&[&verses]), &STAGE);
        let counts: Vec<usize> = slides.iter().map(|s| s.versions[0].verses.len()).collect();
        let (least, most) = (counts.iter().min().unwrap(), counts.iter().max().unwrap());
        assert!(most - least <= 1, "{counts:?}");
    }

    #[test]
    fn a_larger_type_and_a_heading_take_room() {
        let verses = vec![VERSE; 8];
        let mut passage = passage(&[&verses, &verses]);
        passage.display.layout = Layout::Stacked;
        let plain = slides(&passage, &STAGE);
        let large = Stage {
            types: vec![
                Type::default(),
                Type {
                    size: 1.6,
                    line: 1.6,
                },
            ],
            ..STAGE
        };
        assert!(slides(&passage, &large).len() > plain.len());

        passage.heading = " Gottes Liebe ".into();
        let headed = slides(&passage, &STAGE);
        assert!(headed.len() > plain.len());
        assert!(headed.iter().all(|slide| slide.heading == "Gottes Liebe"));
    }

    #[test]
    fn no_more_verses_than_wanted() {
        let mut passage = passage(&[&["A.", "B.", "C.", "D.", "E."]]);
        passage.display.max_verses = Some(2);
        assert_eq!(slides(&passage, &STAGE).len(), 3);
    }

    #[test]
    fn another_view_joins_whole_slides() {
        let long = "Der erste Satz ist hier zu Ende und hat einige Worte. ".repeat(12);
        let passage = passage(&[&[long.trim(), VERSE, VERSE]]);
        let projection = slides(&passage, &STAGE);
        let large = Stage {
            width: 60.0,
            lines: 60.0,
            ..Stage::default()
        };
        let (view, map) = joined(&passage, &projection, &large);
        assert_eq!(view.len(), 1);
        assert_eq!(map, vec![0; projection.len()]);
        assert_eq!(view[0].versions[0].verses.len(), 3);
        assert_eq!(view[0].versions[0].verses[0].text, long.trim());

        let (same, map) = joined(&passage, &projection, &STAGE);
        assert_eq!(map.len(), projection.len());
        assert_eq!(map.last().map(|last| last + 1), Some(same.len()));
    }

    #[test]
    fn however_little_room_there_is_there_is_an_end() {
        let tiny = Stage {
            width: 0.0,
            lines: 0.0,
            ..Stage::default()
        };
        let slides = slides(
            &passage(&[&[VERSE, "Donaudampfschifffahrtsgesellschaft"]]),
            &tiny,
        );
        assert_eq!(
            words(&slides, 0).len(),
            VERSE.split_whitespace().count() + 1
        );
    }
}
