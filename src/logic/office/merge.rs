//! Putting slides of one PowerPoint file into another, as they are.
//!
//! For the export: the slides Cantara draws itself are written by PptxGenJS,
//! and those that came from a presentation are to be in the result with their
//! text, their design and their animations rather than as pictures of them.
//!
//! A slide is not one part of the archive but the top of a tree of them — the
//! layout it is made from, the master and the theme behind that, its pictures
//! and charts. All of it is followed and copied under new names; the numbers
//! PowerPoint wants to be unique in a presentation are given anew.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::OfficeError;
use super::ooxml::{
    main_part, relationship_id, relationships, relationships_of, slide_size, visible_slides,
};
use super::package::{Edits, Package, attribute, child, escape, insert_first, parse, prefix};

/// Slides of a presentation, and where they go.
pub struct Insert<'a> {
    /// The presentation they are from.
    pub from: &'a [u8],
    /// Which slide of the presentation stands where they belong, counted from
    /// zero, and which of its own it is, counted from one among those that are
    /// shown. The slide that stood there is taken out.
    pub slides: Vec<(usize, usize)>,
}

const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CONTENT_TYPES: &str = "[Content_Types].xml";
/// PowerPoint counts masters and layouts from here, and slides from 256 up to
/// here.
const FIRST_MASTER: u64 = 2_147_483_648;

/// Whether slides of this presentation can be put into another as they are:
/// its size if so, in EMU.
///
/// The strict variant of the format has other names for everything. A part of
/// one kind among parts of the other is something PowerPoint repairs, and that
/// is not what anyone wants to see at the beginning of a service.
pub fn size_if_insertable(bytes: &[u8]) -> Option<(f64, f64)> {
    let mut package = Package::open(bytes).ok()?;
    let main = main_part(&mut package).ok()?;
    let text = package.text(&main).ok()?;
    let document = parse(&main, &text).ok()?;
    let root = document.root_element();
    let transitional = root
        .tag_name()
        .namespace()
        .is_some_and(|name| name.starts_with("http://schemas.openxmlformats.org/"));
    transitional.then(|| slide_size(root))
}

/// What the parts of an archive are, as `[Content_Types].xml` says.
struct Types {
    by_ending: HashMap<String, String>,
    by_name: HashMap<String, String>,
}

impl Types {
    fn of(package: &mut Package) -> Result<Types, OfficeError> {
        let text = package.text(CONTENT_TYPES)?;
        let document = parse(CONTENT_TYPES, &text)?;
        let mut types = Types {
            by_ending: HashMap::new(),
            by_name: HashMap::new(),
        };
        for entry in document.root_element().children() {
            let Some(kind) = attribute(entry, "ContentType") else {
                continue;
            };
            if let Some(ending) = attribute(entry, "Extension") {
                types
                    .by_ending
                    .insert(ending.to_lowercase(), kind.to_string());
            } else if let Some(name) = attribute(entry, "PartName") {
                types
                    .by_name
                    .insert(name.trim_start_matches('/').to_string(), kind.to_string());
            }
        }
        Ok(types)
    }

    fn of_part(&self, part: &str) -> Option<&String> {
        self.by_name.get(part).or_else(|| {
            let (_, ending) = part.rsplit_once('.')?;
            self.by_ending.get(&ending.to_lowercase())
        })
    }
}

/// The address of `to` as it is written in `from`.
fn relative(from: &str, to: &str) -> String {
    let mut here: Vec<&str> = from.split('/').collect();
    here.pop();
    let there: Vec<&str> = to.split('/').collect();
    let shared = here
        .iter()
        .zip(&there)
        .take_while(|(here, there)| here == there)
        .count()
        .min(there.len() - 1);
    let mut steps = vec![".."; here.len() - shared];
    steps.extend(&there[shared..]);
    steps.join("/")
}

/// A name in the same folder that is not taken: `slide3.xml` for the slide that
/// comes after the second.
fn free_name(part: &str, taken: &mut BTreeSet<String>) -> String {
    let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, "bin"));
    let stem = stem.trim_end_matches(|character: char| character.is_ascii_digit());
    let mut number = 1;
    loop {
        let candidate = format!("{folder}/{stem}{number}.{ending}");
        let candidate = candidate.trim_start_matches('/').to_string();
        // Names are compared without regard to case.
        if taken.insert(candidate.to_lowercase()) {
            return candidate;
        }
        number += 1;
    }
}

/// What a slide refers to that is not taken along. Comments name their authors
/// in a list of the whole presentation, and are not for the audience.
fn stays_behind(kind: &str) -> bool {
    matches!(kind, "comments" | "commentAuthors" | "authors")
}

/// `into` with the slides of `inserts` in it.
pub fn merge(into: &[u8], inserts: &[Insert]) -> Result<Vec<u8>, OfficeError> {
    let mut target = Package::open(into)?;
    let main = main_part(&mut target)?;
    let main_text = target.text(&main)?;
    let main_links = relationships(&mut target, &main)?;
    let main_types = Types::of(&mut target)?;

    // The parts that are made, or made anew, and those that go.
    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut gone: BTreeSet<String> = BTreeSet::new();
    let mut taken: BTreeSet<String> = target.names().map(str::to_lowercase).collect();
    let mut types = String::new();
    let mut links = String::new();
    let mut masters = String::new();
    let mut styles: Vec<(String, String)> = Vec::new();
    // By the place of the slide that stood there.
    let mut slides: HashMap<usize, String> = HashMap::new();
    let mut link_count = 0;

    let document = parse(&main, &main_text)?;
    let root = document.root_element();
    let relation = root
        .namespaces()
        .find(|namespace| namespace.uri() == OFFICE)
        .and_then(|namespace| namespace.name())
        .unwrap_or("r");
    let entries: Vec<_> = child(root, "sldIdLst")
        .into_iter()
        .flat_map(|list| list.children())
        .filter(|entry| entry.is_element())
        .collect();
    let part_of = |id: Option<&str>| {
        main_links
            .iter()
            .find(|link| Some(link.id.as_str()) == id)
            .map(|link| link.target.clone())
    };
    let mut next_slide = entries
        .iter()
        .filter_map(|entry| attribute(*entry, "id")?.parse::<u64>().ok())
        .max()
        .unwrap_or(255)
        .max(255)
        + 1;
    let mut next_master = highest_master(&mut target, &main_links, root)?.max(FIRST_MASTER) + 1;
    let notes_master = main_links
        .iter()
        .find(|link| link.kind == "notesMaster")
        .map(|link| link.target.clone());

    for insert in inserts {
        let mut source = Package::open(insert.from)?;
        let source_main = main_part(&mut source)?;
        let source_text = source.text(&source_main)?;
        let source_types = Types::of(&mut source)?;
        let source_slides = visible_slides(&mut source, &source_main, &source_text)?;

        // One and the same slide may be wanted twice; each is a copy of its
        // own, while everything behind them is copied once.
        let mut names: HashMap<String, String> = HashMap::new();
        let mut waiting: Vec<(String, String)> = Vec::new();
        for (place, page) in &insert.slides {
            let part = page
                .checked_sub(1)
                .and_then(|index| source_slides.get(index))
                .map(|(_, part)| part.clone())
                .ok_or_else(|| OfficeError::Missing(format!("slide {page}")))?;
            let name = free_name(&part, &mut taken);
            names.entry(part.clone()).or_insert_with(|| name.clone());
            waiting.push((part, name.clone()));

            link_count += 1;
            let id = format!("cantara{link_count}");
            links.push_str(&format!(
                r#"<Relationship Id="{id}" Type="{OFFICE}/slide" Target="{}"/>"#,
                escape(&relative(&main, &name))
            ));
            slides.insert(
                *place,
                format!(
                    r#"<{}sldId id="{next_slide}" {relation}:id="{id}"/>"#,
                    prefix(&main_text, root)
                ),
            );
            next_slide += 1;
        }

        while let Some((part, name)) = waiting.pop() {
            let mut rules = String::new();
            for link in relationships(&mut source, &part)? {
                if stays_behind(&link.kind) {
                    continue;
                }
                let (address, mode) = if link.external {
                    (link.target.clone(), r#" TargetMode="External""#)
                } else {
                    let copy = if let ("notesMaster", Some(master)) = (&*link.kind, &notes_master) {
                        // There can only be one, and there is one already.
                        master.clone()
                    } else if link.kind == "slide" && part.contains("/notesSlides/") {
                        // Back to the slide the notes are for: this copy of it.
                        slide_of_notes(&parts, &name).unwrap_or_else(|| name.clone())
                    } else if link.kind == "slide" && !names.contains_key(&link.target) {
                        // A jump to a slide that is not in the service. It has
                        // to lead somewhere, and leads to where it is.
                        name.clone()
                    } else if !source.contains(&link.target) {
                        continue;
                    } else if link.kind == "notesSlide" {
                        let copy = free_name(&link.target, &mut taken);
                        waiting.push((link.target.clone(), copy.clone()));
                        copy
                    } else if let Some(copy) = names.get(&link.target) {
                        copy.clone()
                    } else {
                        let copy = free_name(&link.target, &mut taken);
                        names.insert(link.target.clone(), copy.clone());
                        waiting.push((link.target.clone(), copy.clone()));
                        copy
                    };
                    (relative(&name, &copy), "")
                };
                rules.push_str(&format!(
                    r#"<Relationship Id="{}" Type="{}" Target="{}"{mode}/>"#,
                    escape(&link.id),
                    escape(&link.full_kind),
                    escape(&address)
                ));
            }
            if !rules.is_empty() {
                parts.insert(
                    relationships_of(&name),
                    format!(
                        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{RELATIONSHIPS}">{rules}</Relationships>"#
                    )
                    .into_bytes(),
                );
            }

            let kind = source_types.of_part(&part);
            if let Some(kind) = kind
                && main_types.of_part(&name) != Some(kind)
            {
                types.push_str(&format!(
                    r#"<Override PartName="/{}" ContentType="{}"/>"#,
                    escape(&name),
                    escape(kind)
                ));
            }

            let is_master = kind.is_some_and(|kind| kind.ends_with(".slideMaster+xml"));
            if is_master {
                link_count += 1;
                let id = format!("cantara{link_count}");
                links.push_str(&format!(
                    r#"<Relationship Id="{id}" Type="{OFFICE}/slideMaster" Target="{}"/>"#,
                    escape(&relative(&main, &name))
                ));
                masters.push_str(&format!(
                    r#"<{}sldMasterId id="{next_master}" {relation}:id="{id}"/>"#,
                    prefix(&main_text, root)
                ));
                next_master += 1;
                let text = source.text(&part)?;
                parts.insert(
                    name,
                    renumber_layouts(&part, &text, &mut next_master)?.into_bytes(),
                );
            } else {
                parts.insert(name, source.bytes(&part)?);
            }
        }
        styles.extend(table_styles(&mut source, &source_main)?);
    }

    // The presentation itself: its slides, in order, and its masters.
    let mut edits = Edits::default();
    for (place, entry) in entries.iter().enumerate() {
        let Some(slide) = slides.get(&place) else {
            continue;
        };
        edits.replace(entry.range(), slide.clone());
        // What stood there goes, with the notes PptxGenJS gives every slide.
        if let Some(part) = part_of(relationship_id(*entry)) {
            for link in relationships(&mut target, &part)? {
                if link.kind == "notesSlide" {
                    gone.insert(relationships_of(&link.target));
                    gone.insert(link.target);
                }
            }
            gone.insert(relationships_of(&part));
            gone.insert(part);
        }
    }
    if let Some(list) = child(root, "sldMasterIdLst") {
        match list.last_element_child() {
            Some(last) => edits.insert(last.range().end, masters),
            None => insert_first(&mut edits, &main_text, list, &masters),
        }
    }
    parts.insert(main.clone(), edits.apply(&main_text, 0).into_bytes());

    add_table_styles(&mut target, &main_links, styles, &mut parts)?;

    // Which parts there are, and what they are.
    let name = relationships_of(&main);
    let text = target.text(&name)?;
    let document = parse(&name, &text)?;
    let mut edits = Edits::default();
    for (entry, link) in document
        .root_element()
        .children()
        .filter(|entry| entry.is_element())
        .zip(&main_links)
    {
        if gone.contains(&link.target) {
            edits.remove(entry.range());
        }
    }
    insert_first(&mut edits, &text, document.root_element(), &links);
    parts.insert(name, edits.apply(&text, 0).into_bytes());

    let text = target.text(CONTENT_TYPES)?;
    let document = parse(CONTENT_TYPES, &text)?;
    let mut edits = Edits::default();
    for entry in document.root_element().children() {
        if attribute(entry, "PartName")
            .is_some_and(|name| gone.contains(name.trim_start_matches('/')))
        {
            edits.remove(entry.range());
        }
    }
    match document.root_element().last_element_child() {
        Some(last) => edits.insert(last.range().end, types),
        None => insert_first(&mut edits, &text, document.root_element(), &types),
    }
    parts.insert(
        CONTENT_TYPES.to_string(),
        edits.apply(&text, 0).into_bytes(),
    );

    target.with(&parts, |name| gone.contains(name))
}

/// The slide whose notes are `notes`, among what has been copied: the one that
/// refers to them.
fn slide_of_notes(parts: &BTreeMap<String, Vec<u8>>, notes: &str) -> Option<String> {
    let (_, file) = notes.rsplit_once('/')?;
    let wanted = format!("/{file}\"");
    parts.iter().find_map(|(name, bytes)| {
        let slide = name
            .contains("/slides/_rels/")
            .then(|| name.replace("/_rels/", "/"))?;
        std::str::from_utf8(bytes)
            .ok()?
            .contains(&wanted)
            .then(|| slide.trim_end_matches(".rels").to_string())
    })
}

/// The highest number a master or a layout of the presentation has.
fn highest_master(
    package: &mut Package,
    links: &[super::ooxml::Relationship],
    root: roxmltree::Node,
) -> Result<u64, OfficeError> {
    let number = |node: roxmltree::Node| attribute(node, "id")?.parse::<u64>().ok();
    let mut highest = child(root, "sldMasterIdLst")
        .into_iter()
        .flat_map(|list| list.children())
        .filter_map(number)
        .max()
        .unwrap_or_default();
    for link in links.iter().filter(|link| link.kind == "slideMaster") {
        let text = package.text(&link.target)?;
        let document = parse(&link.target, &text)?;
        let layouts = child(document.root_element(), "sldLayoutIdLst")
            .into_iter()
            .flat_map(|list| list.children())
            .filter_map(number)
            .max();
        highest = highest.max(layouts.unwrap_or_default());
    }
    Ok(highest)
}

/// A master with new numbers for its layouts, which have to be unique in the
/// whole presentation.
fn renumber_layouts(part: &str, text: &str, next: &mut u64) -> Result<String, OfficeError> {
    let document = parse(part, text)?;
    let mut edits = Edits::default();
    for entry in child(document.root_element(), "sldLayoutIdLst")
        .into_iter()
        .flat_map(|list| list.children())
        .filter(|entry| entry.is_element())
    {
        if let Some(id) = entry
            .attributes()
            .find(|attribute| attribute.namespace().is_none() && attribute.name() == "id")
        {
            edits.replace(id.range_value(), next.to_string());
            *next += 1;
        }
    }
    Ok(edits.apply(text, 0))
}

/// The styles tables are drawn in, by their id. A table names its style, and
/// the style itself is kept with the presentation.
fn table_styles(package: &mut Package, main: &str) -> Result<Vec<(String, String)>, OfficeError> {
    let Some(part) = relationships(package, main)?
        .into_iter()
        .find(|link| link.kind == "tableStyles")
        .map(|link| link.target)
        .filter(|part| package.contains(part))
    else {
        return Ok(Vec::new());
    };
    let text = package.text(&part)?;
    let document = parse(&part, &text)?;
    let root = document.root_element();
    // Taken out of its document, a style has to bring its own prefix along; the
    // usual one is declared where it goes.
    if prefix(&text, root) != "a:" {
        return Ok(Vec::new());
    }
    Ok(root
        .children()
        .filter_map(|style| {
            Some((
                attribute(style, "styleId")?.to_string(),
                text[style.range()].to_string(),
            ))
        })
        .collect())
}

fn add_table_styles(
    target: &mut Package,
    links: &[super::ooxml::Relationship],
    styles: Vec<(String, String)>,
    parts: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), OfficeError> {
    let Some(part) = links
        .iter()
        .find(|link| link.kind == "tableStyles")
        .map(|link| link.target.clone())
        .filter(|part| !styles.is_empty() && target.contains(part))
    else {
        return Ok(());
    };
    let text = target.text(&part)?;
    let document = parse(&part, &text)?;
    let root = document.root_element();
    if prefix(&text, root) != "a:" {
        return Ok(());
    }
    let mut known: BTreeSet<String> = root
        .children()
        .filter_map(|style| Some(attribute(style, "styleId")?.to_string()))
        .collect();
    let mut added = String::new();
    for (id, style) in styles {
        if known.insert(id) {
            added.push_str(&style);
        }
    }
    let mut edits = Edits::default();
    insert_first(&mut edits, &text, root, &added);
    parts.insert(part, edits.apply(&text, 0).into_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::office::{Deck, Format};

    const ANIMATED: &[u8] = include_bytes!("../../../testfiles/Animated.pptx");
    const PARAGRAPHS: &[u8] = include_bytes!("../../../testfiles/Paragraphs.pptx");

    #[test]
    fn an_address_is_written_from_where_it_is_used() {
        let from = "ppt/slides/slide1.xml";
        assert_eq!(
            relative(from, "ppt/slideLayouts/slideLayout2.xml"),
            "../slideLayouts/slideLayout2.xml"
        );
        assert_eq!(relative(from, "ppt/slides/slide2.xml"), "slide2.xml");
        assert_eq!(
            relative("ppt/presentation.xml", "ppt/slides/slide2.xml"),
            "slides/slide2.xml"
        );
        assert_eq!(
            relative("ppt/slides/a.xml", "media/b.png"),
            "../../media/b.png"
        );
    }

    /// Everything PowerPoint checks before it offers to repair a file: every
    /// address leads to a part, every part has a type, nothing is in the
    /// archive twice, and no number is used twice.
    fn check(bytes: &[u8]) {
        let mut package = Package::open(bytes).expect("an archive");
        let names: Vec<String> = package.names().map(String::from).collect();
        let types = Types::of(&mut package).expect("types");
        for name in &names {
            assert!(
                types.of_part(name).is_some() || name == CONTENT_TYPES,
                "{name} has no type"
            );
        }
        for name in types.by_name.keys() {
            assert!(names.contains(name), "{name} has a type and is not there");
        }
        for name in names.iter().filter(|name| !name.ends_with(".rels")) {
            let mut ids = BTreeSet::new();
            for link in relationships(&mut package, name).expect("relationships") {
                assert!(
                    link.external || names.contains(&link.target),
                    "{name} refers to {}, which is not there",
                    link.target
                );
                assert!(ids.insert(link.id.clone()), "{name} has {} twice", link.id);
            }
        }

        let main = main_part(&mut package).expect("a presentation");
        let text = package.text(&main).expect("a presentation");
        let document = parse(&main, &text).expect("a presentation");
        let links = relationships(&mut package, &main).expect("relationships");
        let mut numbers = BTreeSet::new();
        for list in ["sldIdLst", "sldMasterIdLst"] {
            for entry in child(document.root_element(), list)
                .expect("a list")
                .children()
                .filter(|entry| entry.is_element())
            {
                let id = attribute(entry, "id").expect("a number");
                assert!(numbers.insert(id.to_string()), "{id} is there twice");
                assert!(
                    links
                        .iter()
                        .any(|link| Some(link.id.as_str()) == relationship_id(entry)),
                    "an entry of {list} leads nowhere"
                );
            }
        }
        for link in links.iter().filter(|link| link.kind == "slideMaster") {
            let text = package.text(&link.target).expect("a master");
            let master = parse(&link.target, &text).expect("a master");
            for entry in child(master.root_element(), "sldLayoutIdLst")
                .into_iter()
                .flat_map(|list| list.children())
                .filter(|entry| entry.is_element())
            {
                let id = attribute(entry, "id").expect("a number");
                assert!(numbers.insert(id.to_string()), "{id} is there twice");
            }
        }
    }

    #[test]
    fn slides_are_put_where_they_belong_with_all_that_happens_on_them() {
        // The five slides of one file stand for a deck of Cantara's own; the
        // fourth is hidden.
        let merged = merge(
            ANIMATED,
            &[Insert {
                from: PARAGRAPHS,
                slides: vec![(1, 2), (4, 1)],
            }],
        )
        .expect("they can be merged");
        check(&merged);

        let own = Deck::read(ANIMATED, Format::Ooxml).expect("readable");
        let other = Deck::read(PARAGRAPHS, Format::Ooxml).expect("readable");
        let deck = Deck::read(&merged, Format::Ooxml).expect("readable");
        let texts: Vec<&str> = deck.pages.iter().map(|page| page.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                &own.pages[0].text,
                &other.pages[1].text,
                &own.pages[2].text,
                &other.pages[0].text
            ]
        );
        assert_eq!(deck.pages[1].last_step(), other.pages[1].last_step());
        assert_eq!(deck.pages[3].steps, other.pages[0].steps);
    }

    /// The same presentation twice in a service, and the same slide.
    #[test]
    fn a_slide_can_be_put_in_twice() {
        let merged = merge(
            ANIMATED,
            &[
                Insert {
                    from: PARAGRAPHS,
                    slides: vec![(0, 1), (1, 1)],
                },
                Insert {
                    from: ANIMATED,
                    slides: vec![(2, 2)],
                },
            ],
        )
        .expect("they can be merged");
        check(&merged);
        let deck = Deck::read(&merged, Format::Ooxml).expect("readable");
        assert_eq!(deck.pages[0].text, deck.pages[1].text);
        assert_eq!(deck.pages[2].last_step(), 3);
    }

    #[test]
    fn a_slide_that_is_not_there_is_an_error() {
        let wrong = merge(
            ANIMATED,
            &[Insert {
                from: PARAGRAPHS,
                slides: vec![(0, 9)],
            }],
        );
        assert!(matches!(wrong, Err(OfficeError::Missing(_))));
        assert_eq!(size_if_insertable(b"no archive"), None);
        assert!(size_if_insertable(PARAGRAPHS).is_some());
    }
}
