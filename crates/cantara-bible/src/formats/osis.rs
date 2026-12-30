//! OSIS, the XML format of many Bible programs.
//!
//! Verses are elements (`<verse osisID="Gen.1.1">text</verse>`) or marked
//! where they begin and end (`<verse sID="…"/>text<verse eID="…"/>`).

use super::FormatError;
use crate::{
    Translation,
    builder::{Builder, Into},
};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// Elements whose content is not read out.
const LEFT_OUT: &[&str] = &["note", "reference", "figure"];

/// What the header is being read for.
#[derive(Clone, Copy)]
enum Header {
    Title,
    Language,
    Rights,
}

pub(super) fn read(text: &str) -> Result<(Translation, Builder), FormatError> {
    let mut reader = Reader::from_str(text);
    let mut builder = Builder::default();
    let mut translation = Translation::default();
    let mut left_out = 0usize;
    let mut own_work = String::new();
    let mut in_own_work = false;
    let mut in_header = false;
    let mut header: Option<Header> = None;

    loop {
        let event = reader.read_event()?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(e) | Event::Empty(e) => {
                let name = e.local_name().as_ref().to_string();
                if LEFT_OUT.contains(&name.as_str()) {
                    left_out += usize::from(!empty);
                    continue;
                }
                match name.as_str() {
                    "osisText" => own_work = attribute(&e, "osisIDWork").unwrap_or_default(),
                    "header" => in_header = !empty,
                    "work" => {
                        // Others say which numbering is meant, for instance.
                        let work = attribute(&e, "osisWork").unwrap_or_default();
                        in_own_work =
                            translation.id.is_empty() && (own_work.is_empty() || work == own_work);
                        if in_own_work {
                            translation.id = work;
                        }
                    }
                    "title" if in_header => header = in_own_work.then_some(Header::Title),
                    "language" if in_header => header = in_own_work.then_some(Header::Language),
                    "rights" if in_header => header = in_own_work.then_some(Header::Rights),
                    "title" if !empty => {
                        let psalm = attribute(&e, "type").as_deref() == Some("psalm")
                            || attribute(&e, "canonical").as_deref() == Some("true");
                        let main = attribute(&e, "type").as_deref() == Some("main");
                        if main {
                            left_out += 1;
                        } else {
                            builder.direct(if psalm { Into::Title } else { Into::Heading });
                        }
                    }
                    "div" if attribute(&e, "type").as_deref() == Some("book") => {
                        let id = attribute(&e, "osisID").unwrap_or_default();
                        builder.start_book(book_of_id(&id));
                    }
                    "chapter" => {
                        let id = attribute(&e, "osisID").or_else(|| attribute(&e, "sID"));
                        if let Some(id) = id
                            && attribute(&e, "eID").is_none()
                        {
                            let mut parts = without_work(&id).split('.');
                            let book = parts.next().map_or(0, book_of_id);
                            if builder.book != book {
                                builder.start_book(book);
                            }
                            builder.start_chapter(
                                parts.next().and_then(|c| c.parse().ok()).unwrap_or(0),
                            );
                        }
                    }
                    "verse" if attribute(&e, "eID").is_some() => builder.close_verse(),
                    "verse" => {
                        let id = attribute(&e, "osisID").or_else(|| attribute(&e, "sID"));
                        let numbers: Vec<u8> = id
                            .iter()
                            .flat_map(|id| id.split_whitespace())
                            .filter_map(|id| without_work(id).split('.').nth(2)?.parse().ok())
                            .collect();
                        builder.start_verse(
                            numbers.first().copied().unwrap_or(0),
                            numbers.last().copied(),
                        );
                    }
                    "p" => builder.start_paragraph(),
                    "milestone" if attribute(&e, "type").as_deref() == Some("x-p") => {
                        builder.start_paragraph();
                    }
                    "l" | "lb" => builder.start_line(),
                    _ => {}
                }
            }
            Event::End(e) => {
                let name = e.local_name().as_ref().to_string();
                if LEFT_OUT.contains(&name.as_str()) {
                    left_out = left_out.saturating_sub(1);
                    continue;
                }
                match name.as_str() {
                    "header" => in_header = false,
                    "work" => in_own_work = false,
                    "language" | "rights" => header = None,
                    "title" if in_header => header = None,
                    "title" if left_out > 0 => left_out -= 1,
                    "title" => builder.direct(Into::Verse),
                    "verse" => builder.close_verse(),
                    _ => {}
                }
            }
            Event::Text(e) => {
                let text = e.to_string();
                take(
                    &text,
                    in_header,
                    header,
                    &mut translation,
                    left_out,
                    &mut builder,
                );
            }
            Event::GeneralRef(e) => {
                let text = match e.resolve_char_ref()? {
                    Some(c) => c.to_string(),
                    None => quick_xml::escape::resolve_predefined_entity(&e)
                        .unwrap_or_default()
                        .to_string(),
                };
                take(
                    &text,
                    in_header,
                    header,
                    &mut translation,
                    left_out,
                    &mut builder,
                );
            }
            Event::Eof => break,
            _ => {}
        }
    }
    builder.finish();
    translation.name = translation.name.trim().to_string();
    translation.language = translation.language.trim().to_string();
    translation.license = translation
        .license
        .map(|license| license.trim().to_string())
        .filter(|license| !license.is_empty());
    Ok((translation, builder))
}

fn take(
    text: &str,
    in_header: bool,
    header: Option<Header>,
    translation: &mut Translation,
    left_out: usize,
    builder: &mut Builder,
) {
    match header {
        Some(Header::Title) => translation.name.push_str(text),
        Some(Header::Language) => translation.language.push_str(text),
        Some(Header::Rights) => translation
            .license
            .get_or_insert_with(String::new)
            .push_str(text),
        None if in_header || left_out > 0 => {}
        None => builder.text(text),
    }
}

fn attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.as_ref() == name)
        .map(|attribute| attribute.value.into_owned())
}

/// `Bible.KJV:Gen.1.1` is `Gen.1.1`.
fn without_work(id: &str) -> &str {
    id.rsplit(':').next().unwrap_or(id)
}

fn book_of_id(id: &str) -> u8 {
    const IDS: [&str; 66] = [
        "Gen", "Exod", "Lev", "Num", "Deut", "Josh", "Judg", "Ruth", "1Sam", "2Sam", "1Kgs",
        "2Kgs", "1Chr", "2Chr", "Ezra", "Neh", "Esth", "Job", "Ps", "Prov", "Eccl", "Song", "Isa",
        "Jer", "Lam", "Ezek", "Dan", "Hos", "Joel", "Amos", "Obad", "Jonah", "Mic", "Nah", "Hab",
        "Zeph", "Hag", "Zech", "Mal", "Matt", "Mark", "Luke", "John", "Acts", "Rom", "1Cor",
        "2Cor", "Gal", "Eph", "Phil", "Col", "1Thess", "2Thess", "1Tim", "2Tim", "Titus", "Phlm",
        "Heb", "Jas", "1Pet", "2Pet", "1John", "2John", "3John", "Jude", "Rev",
    ];
    IDS.iter()
        .position(|known| *known == without_work(id))
        .map_or(0, |index| index as u8 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verses_as_elements() {
        let (translation, builder) = read(
            r#"<?xml version="1.0"?><osis><osisText osisIDWork="KJV"><header>
            <work osisWork="KJV"><title>King James &amp; Co</title><language type="IETF">en</language></work>
            <work osisWork="defaultReferenceScheme"><title>Other</title></work></header>
            <div type="book" osisID="John"><title type="main">JOHN</title><chapter osisID="John.3">
            <title>Nicodemus</title>
            <verse osisID="John.3.16">For God so <w lemma="strong:G25">loved</w> the world<note>Or: x</note>,
               &#8220;he&#8221;.</verse>
            <verse osisID="John.3.17 John.3.18">For God sent</verse></chapter></div></osisText></osis>"#,
        )
        .unwrap();
        assert_eq!(translation.id, "KJV");
        assert_eq!(translation.name, "King James & Co");
        assert_eq!(translation.language, "en");
        let verses = &builder.verses;
        assert_eq!(verses[0].text, "For God so loved the world, “he”.");
        assert_eq!(verses[0].heading.as_deref(), Some("Nicodemus"));
        assert_eq!((verses[1].verse, verses[1].end), (17, Some(18)));
    }

    #[test]
    fn verses_between_milestones_and_the_title_of_a_psalm() {
        let (_, builder) = read(
            r#"<osis><osisText><div type="book" osisID="Ps"><chapter sID="Ps.3" osisID="Ps.3"/>
            <title type="psalm" canonical="true">A Psalm</title>
            <p><verse sID="Ps.3.1" osisID="Ps.3.1"/>LORD,<l>how many</l><verse eID="Ps.3.1"/></p>
            <verse sID="Ps.3.2" osisID="Ps.3.2"/>Many<verse eID="Ps.3.2"/><chapter eID="Ps.3"/></div></osisText></osis>"#,
        )
        .unwrap();
        let texts: Vec<(u8, &str)> = builder
            .verses
            .iter()
            .map(|verse| (verse.verse, verse.text.as_str()))
            .collect();
        assert_eq!(texts, [(0, "A Psalm"), (1, "LORD, how many"), (2, "Many")]);
    }
}
