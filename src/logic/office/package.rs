//! The archive a presentation is, and making another one out of it.
//!
//! Only the parts that are asked for are unpacked. What does not change — the
//! pictures, above all — is carried over as it lies in the archive, still
//! compressed.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};

use roxmltree::{Document, Node};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::OfficeError;

/// The largest part that is read into memory. Text and markup only; no slide
/// anybody has made by hand comes near it.
const LARGEST_PART: u64 = 64 * 1024 * 1024;
/// How many files an archive may hold.
const MOST_PARTS: usize = 50_000;

pub struct Package<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    names: BTreeSet<String>,
}

impl<'a> Package<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Package<'a>, OfficeError> {
        let archive = ZipArchive::new(Cursor::new(bytes))?;
        if archive.len() > MOST_PARTS {
            return Err(OfficeError::TooLarge);
        }
        let names = archive
            .file_names()
            .filter_map(|name| Some(name.ok()?.into_owned()))
            .collect();
        Ok(Package { archive, names })
    }

    pub fn contains(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    pub fn bytes(&mut self, name: &str) -> Result<Vec<u8>, OfficeError> {
        let part = self
            .archive
            .by_name(name)
            .map_err(|_| OfficeError::Missing(name.to_string()))?;
        let mut bytes = Vec::new();
        part.take(LARGEST_PART + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LARGEST_PART {
            return Err(OfficeError::TooLarge);
        }
        Ok(bytes)
    }

    /// A part as text. Everything either format writes is UTF-8.
    pub fn text(&mut self, name: &str) -> Result<String, OfficeError> {
        let text = String::from_utf8(self.bytes(name)?)
            .map_err(|_| OfficeError::Unreadable(name.to_string()))?;
        Ok(match text.strip_prefix('\u{feff}') {
            Some(rest) => rest.to_string(),
            None => text,
        })
    }

    /// The same archive with `parts` in it: each replaces the one of its name,
    /// or is added. `without` says which are left out.
    pub fn with(
        &mut self,
        parts: &BTreeMap<String, Vec<u8>>,
        without: impl Fn(&str) -> bool,
    ) -> Result<Vec<u8>, OfficeError> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for index in 0..self.archive.len() {
            let part = self.archive.by_index_raw(index)?;
            // One whose name cannot be read is one nothing refers to.
            let Ok(name) = part.name().map(|name| name.into_owned()) else {
                continue;
            };
            if part.is_dir() || parts.contains_key(&name) || without(&name) {
                continue;
            }
            writer.raw_copy_file(part)?;
        }
        for (name, bytes) in parts {
            writer.start_file(
                name.as_str(),
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
            )?;
            writer.write_all(bytes)?;
        }
        Ok(writer.finish()?.into_inner())
    }
}

/// How deeply the elements of a part may be nested. The walks over them are
/// recursive, and a file may hold anything.
pub const DEEPEST: usize = 128;

pub fn parse<'t>(name: &str, text: &'t str) -> Result<Document<'t>, OfficeError> {
    let document = Document::parse(text).map_err(|why| OfficeError::Xml {
        part: name.to_string(),
        why: why.to_string(),
    })?;
    // `ancestors` of every node would be quadratic; the nodes come in document
    // order, so a stack of where the open elements end is enough.
    let mut open: Vec<usize> = Vec::new();
    for node in document.descendants().filter(Node::is_element) {
        let range = node.range();
        while open.last().is_some_and(|end| *end <= range.start) {
            open.pop();
        }
        open.push(range.end);
        if open.len() > DEEPEST {
            return Err(OfficeError::Unreadable(name.to_string()));
        }
    }
    Ok(document)
}

/// The value of the attribute `name` that has no prefix.
pub fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|attribute| attribute.namespace().is_none() && attribute.name() == name)
        .map(|attribute| attribute.value())
}

/// The first child element called `name`, whatever its namespace: both
/// formats have been published under more than one.
pub fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
}

/// The first element called `name` anywhere below `node`.
pub fn below<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.descendants()
        .skip(1)
        .find(|child| child.is_element() && child.tag_name().name() == name)
}

/// The prefix an element is written with, with its colon — what an element
/// put beside it has to be written with too.
pub fn prefix<'t>(source: &'t str, node: Node) -> &'t str {
    let tag = source.get(node.range().start + 1..).unwrap_or_default();
    let end = tag
        .find(|character: char| character.is_whitespace() || matches!(character, '/' | '>'))
        .unwrap_or(tag.len());
    match tag[..end].find(':') {
        Some(colon) => &tag[..=colon],
        None => "",
    }
}

/// Changes to a text, collected and then made in one go.
#[derive(Default)]
pub struct Edits(Vec<(std::ops::Range<usize>, String)>);

impl Edits {
    pub fn replace(&mut self, range: std::ops::Range<usize>, with: impl Into<String>) {
        self.0.push((range, with.into()));
    }

    pub fn remove(&mut self, range: std::ops::Range<usize>) {
        self.replace(range, "");
    }

    pub fn insert(&mut self, at: usize, text: impl Into<String>) {
        self.replace(at..at, text);
    }

    /// `text`, which begins at `offset` of what the ranges count in, with the
    /// changes made. A change inside a part that is replaced altogether is
    /// lost with it.
    pub fn apply(mut self, text: &str, offset: usize) -> String {
        // An insertion at the start of a stretch that is replaced comes before
        // it, and of two stretches starting together the longer one counts.
        self.0.sort_by_key(|(range, _)| {
            (range.start, !range.is_empty(), std::cmp::Reverse(range.end))
        });
        let mut result = String::with_capacity(text.len());
        let mut at = offset;
        for (range, with) in self.0 {
            if range.start < at || range.end > offset + text.len() {
                continue;
            }
            result.push_str(&text[at - offset..range.start - offset]);
            result.push_str(&with);
            at = range.end;
        }
        result.push_str(&text[at - offset..]);
        result
    }
}

/// Where the content of an element begins: after its start tag. `None` for an
/// element written as `<this/>`.
pub fn content_start(source: &str, node: Node) -> Option<usize> {
    let range = node.range();
    let element = &source[range.clone()];
    if let Some(first) = node.first_child() {
        return Some(first.range().start);
    }
    // No children: `<a …></a>` or `<a …/>`. An attribute may hold a `>`, so
    // the end is found from behind.
    if element.ends_with("/>") {
        return None;
    }
    element.rfind("</").map(|at| range.start + at)
}

/// Puts `text` at the start of an element, opening one written as `<this/>`.
pub fn insert_first(edits: &mut Edits, source: &str, node: Node, text: &str) {
    match content_start(source, node) {
        Some(at) => edits.insert(at, text),
        None => {
            let range = node.range();
            edits.replace(
                range.end - 2..range.end,
                format!(">{text}</{}>", tag(source, node)),
            );
        }
    }
}

/// The name of an element as it is written, prefix and all.
pub fn tag<'t>(source: &'t str, node: Node) -> &'t str {
    let tag = source.get(node.range().start + 1..).unwrap_or_default();
    let end = tag
        .find(|character: char| character.is_whitespace() || matches!(character, '/' | '>'))
        .unwrap_or(tag.len());
    &tag[..end]
}

/// `text` as it may stand in an attribute.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_are_made_in_one_go_and_the_outer_one_wins() {
        let mut edits = Edits::default();
        edits.replace(12..14, "X");
        edits.insert(16, "!");
        edits.replace(11..15, "Y");
        assert_eq!(edits.apply("abcdefgh", 10), "aYf!gh");
    }

    #[test]
    fn an_empty_element_is_opened_to_put_something_in() {
        for (source, expected) in [
            (r#"<a:x b=">"/>"#, r#"<a:x b=">"><n/></a:x>"#),
            (r#"<a:x b=">"></a:x>"#, r#"<a:x b=">"><n/></a:x>"#),
            (r#"<a:x>t</a:x>"#, r#"<a:x><n/>t</a:x>"#),
        ] {
            let whole = format!(r#"<r xmlns:a="a">{source}</r>"#);
            let document = parse("test", &whole).expect("parses");
            let node = document.root_element().first_child().expect("a child");
            let mut edits = Edits::default();
            insert_first(&mut edits, &whole, node, "<n/>");
            assert_eq!(edits.apply(source, node.range().start), expected);
        }
    }

    #[test]
    fn elements_without_end_are_turned_away() {
        let deep = format!("{}{}", "<a>".repeat(1000), "</a>".repeat(1000));
        assert!(matches!(
            parse("deep", &deep),
            Err(OfficeError::Unreadable(_))
        ));
        assert!(parse("wide", &format!("<a>{}</a>", "<b/>".repeat(1000))).is_ok());
    }
}
