//! A PDF rearranged so that a page of it can be fetched without the rest.
//!
//! A viewer of a shared presentation reads a document in pieces, and what a
//! page needs decides how many of them have to arrive before it is drawn. The
//! programs that export slides do not make that easy. LibreOffice gives every
//! page the *same* list of resources, naming every picture of the document,
//! and a reader fetches what a page's list names: the first page of a deck of
//! photographs needed all of them. It also carries along the videos and
//! attachments of the original, which nobody watching will ever see — in one
//! deck of 39 MB that was more than half of the file.
//!
//! So what is handed to a server is a copy:
//!
//! * each page's resources name only the pictures its content mentions;
//! * the objects lie in the order the pages need them;
//! * what a slide does not show — attached videos and files, bookmarks, the structure for
//!   screen readers, metadata — is left out.
//!
//! **Nothing that is drawn is touched.** Every content stream, picture and
//! font is copied byte for byte and never decoded and encoded again, so a page
//! looks exactly as it does in the original. Wherever that cannot be told for
//! certain the document is left as it is: [`for_sharing`] answers `None`, and
//! the original is what travels.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

/// What a slide does not show of a page's own entries.
const PAGE_LEFTOVERS: [&[u8]; 7] = [
    b"StructParents",
    b"Metadata",
    b"Thumb",
    b"PieceInfo",
    b"AF",
    b"B",
    b"LastModified",
];

/// What an annotation *does* — where a link leads, the video a frame would
/// play, the file attached to it — as opposed to how it looks. Its appearance
/// is kept, and that is all a slide shows of it.
const ANNOTATION_LEFTOVERS: [&[u8]; 9] = [
    b"A",
    b"AA",
    b"Dest",
    b"FS",
    b"Movie",
    b"Sound",
    b"RichMediaContent",
    b"RichMediaSettings",
    b"StructParent",
];

/// What of the catalog decides how a page is drawn: the page tree, the layers
/// that are switched on or off, and the form fields.
const CATALOG_KEPT: [&[u8]; 5] = [b"Type", b"Pages", b"Version", b"OCProperties", b"AcroForm"];

/// How deep a chain of references is followed before the document is given up
/// on as broken.
const DEPTH_LIMIT: usize = 64;

/// The document as it is handed to a server, or `None` where the original has
/// to be.
pub fn for_sharing(original: &[u8]) -> Option<Vec<u8>> {
    let document = Document::load_mem(original).ok()?;
    if document.is_encrypted() || document.was_encrypted() {
        return None;
    }
    let pages: Vec<ObjectId> = document.page_iter().collect();
    // The same page named twice in the tree cannot be told apart by its id.
    if pages.is_empty() || pages.iter().collect::<HashSet<_>>().len() != pages.len() {
        return None;
    }

    let root = document.trailer.get(b"Root").ok()?.as_reference().ok()?;
    let mut changed: HashMap<ObjectId, Object> = HashMap::new();

    let mut catalog = Dictionary::new();
    for key in CATALOG_KEPT {
        if let Ok(value) = document.catalog().ok()?.get(key) {
            catalog.set(key.to_vec(), value.clone());
        }
    }
    changed.insert(root, Object::Dictionary(catalog));

    for page in &pages {
        let mut slim = document.get_dictionary(*page).ok()?.clone();
        for key in PAGE_LEFTOVERS {
            slim.remove(key);
        }
        if let Some(annotations) = document
            .get_dictionary(*page)
            .ok()?
            .get(b"Annots")
            .ok()
            .and_then(|annotations| resolved(&document, annotations)?.as_array().ok())
        {
            let mut kept = annotations.clone();
            for annotation in &mut kept {
                if let Object::Reference(id) = annotation {
                    if let Ok(found) = document.get_dictionary(*id) {
                        let slim = only_its_looks(found.clone());
                        changed.insert(*id, Object::Dictionary(slim));
                    }
                } else if let Object::Dictionary(found) = annotation {
                    *found = only_its_looks(std::mem::take(found));
                }
            }
            slim.set("Annots", Object::Array(kept));
        }
        if let Some(resources) = resources_of(&document, *page)? {
            let resources = only_what_is_used(&document, content_of(&document, *page), resources);
            slim.set("Resources", Object::Dictionary(resources));
        }
        changed.insert(*page, Object::Dictionary(slim));
    }

    // A form and a pattern are drawn like a page, with resources of their own
    // — which LibreOffice makes the same list of everything again. A page with
    // one transparent shape on it would need every picture of the document.
    for (id, object) in &document.objects {
        if let Object::Stream(stream) = object
            && is_content(&stream.dict)
            && let Ok(resources) = stream.dict.get(b"Resources")
        {
            let resources = resolved(&document, resources)?.as_dict().ok()?.clone();
            let resources =
                only_what_is_used(&document, stream.get_plain_content().ok(), resources);
            let mut slim = stream.clone();
            slim.dict.set("Resources", Object::Dictionary(resources));
            changed.insert(*id, Object::Stream(slim));
        }
    }

    let object = |id: &ObjectId| changed.get(id).or_else(|| document.objects.get(id));

    // The catalog, the tree and every page first: a reader looks at all of
    // them to find one page. Then what each page needs, page by page.
    let mut order = vec![root];
    let mut seen: HashSet<ObjectId> = HashSet::from([root]);
    for page in &pages {
        let mut above = Vec::new();
        let mut node = parent_of(&document, *page);
        while let Some(id) = node.filter(|id| !seen.contains(id)) {
            if above.len() > DEPTH_LIMIT {
                return None;
            }
            seen.insert(id);
            above.push(id);
            node = parent_of(&document, id);
        }
        order.extend(above.into_iter().rev());
    }
    for page in &pages {
        seen.insert(*page);
        order.push(*page);
    }
    for page in pages.iter().chain([&root]) {
        let mut waiting = Vec::new();
        references(object(page)?, &mut waiting);
        waiting.reverse();
        while let Some(id) = waiting.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(found) = object(&id) else { continue };
            order.push(id);
            let mut named = Vec::new();
            references(found, &mut named);
            waiting.extend(named.into_iter().rev());
        }
    }

    // Numbered in the order they are written, the catalog first.
    let numbers: HashMap<ObjectId, ObjectId> = order
        .iter()
        .zip(1u32..)
        .map(|(id, number)| (*id, (number, 0)))
        .collect();
    let mut bytes = Vec::with_capacity(original.len());
    bytes.extend(format!("%PDF-{}\n", document.version).bytes());
    // Bytes no text has, so that nothing takes the file for text.
    bytes.extend(b"%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(order.len());
    for id in &order {
        let mut moved = object(id)?.clone();
        renumber(&mut moved, &numbers);
        if let Object::Stream(Stream { dict, content, .. }) = &mut moved {
            dict.set(
                "Length",
                Object::Integer(i64::try_from(content.len()).ok()?),
            );
        }
        offsets.push(bytes.len());
        bytes.extend(format!("{} 0 obj\n", offsets.len()).bytes());
        write(&mut bytes, &moved);
        bytes.extend(b"\nendobj\n");
    }
    let table = bytes.len();
    let size = offsets.len() + 1;
    bytes.extend(format!("xref\n0 {size}\n0000000000 65535 f \n").bytes());
    for offset in offsets {
        bytes.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    bytes.extend(
        format!("trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n").bytes(),
    );

    // Read back before it is trusted.
    let check = Document::load_mem(&bytes).ok()?;
    (check.page_iter().count() == pages.len()).then_some(bytes)
}

fn only_its_looks(mut annotation: Dictionary) -> Dictionary {
    for key in ANNOTATION_LEFTOVERS {
        annotation.remove(key);
    }
    annotation
}

fn parent_of(document: &Document, id: ObjectId) -> Option<ObjectId> {
    document
        .get_dictionary(id)
        .ok()?
        .get(b"Parent")
        .ok()?
        .as_reference()
        .ok()
}

fn resolved<'a>(document: &'a Document, object: &'a Object) -> Option<&'a Object> {
    document.dereference(object).ok().map(|(_, found)| found)
}

/// The resources a page is drawn with: its own, or those of the nearest node
/// above it that has any. The outer `None` is a document that makes no sense.
fn resources_of(document: &Document, page: ObjectId) -> Option<Option<Dictionary>> {
    let mut node = page;
    for _ in 0..DEPTH_LIMIT {
        let dictionary = document.get_dictionary(node).ok()?;
        if let Ok(resources) = dictionary.get(b"Resources") {
            let found = resolved(document, resources)?.as_dict().ok()?;
            return Some(Some(found.clone()));
        }
        match parent_of(document, node) {
            Some(above) => node = above,
            None => return Some(None),
        }
    }
    None
}

/// The lists of a page's resources that can be cut down to what is named.
///
/// Not the colour spaces and the marked properties: they are small, and some
/// of them apply without being named.
const CUT_DOWN: [&[u8]; 5] = [b"XObject", b"ExtGState", b"Pattern", b"Shading", b"Font"];

/// `resources` with only those pictures, fonts and the like that `content`,
/// which is drawn with them, names.
///
/// Everything, where a name might be used from somewhere this does not look.
fn only_what_is_used(
    document: &Document,
    content: Option<Vec<u8>>,
    resources: Dictionary,
) -> Dictionary {
    let slimmed = || -> Option<Dictionary> {
        let names = names_in(content.as_deref()?)?;
        let mut slim = resources.clone();
        for list in CUT_DOWN {
            let Ok(entries) = resources.get(list) else {
                continue;
            };
            let mut used = Dictionary::new();
            for (name, entry) in resolved(document, entries)?.as_dict().ok()?.iter() {
                if !names.contains(name.as_slice()) {
                    continue;
                }
                if draws_with_the_pages(document, entry)? {
                    return None;
                }
                used.set(name.clone(), entry.clone());
            }
            slim.set(list.to_vec(), Object::Dictionary(used));
        }
        Some(slim)
    };
    slimmed().unwrap_or(resources)
}

/// Whether something is drawn by content of its own: a form, a tiling pattern,
/// or a font whose glyphs are drawn like a page is.
fn is_content(dictionary: &Dictionary) -> bool {
    match dictionary.get(b"Subtype").and_then(Object::as_name) {
        Ok(b"Form" | b"Type3") => true,
        _ => dictionary.get(b"PatternType").and_then(Object::as_i64).ok() == Some(1),
    }
}

/// Whether a resource is content of its own that names resources it does not
/// bring along — and so may mean any of the page's.
fn draws_with_the_pages(document: &Document, entry: &Object) -> Option<bool> {
    let dictionary = match resolved(document, entry)? {
        Object::Dictionary(dictionary) => dictionary,
        Object::Stream(stream) => &stream.dict,
        _ => return Some(false),
    };
    if is_content(dictionary) && dictionary.get(b"Resources").is_err() {
        return Some(true);
    }
    // A graphics state may carry a mask, which is a form.
    match dictionary.get(b"SMask") {
        Ok(mask) => match resolved(document, mask)? {
            Object::Dictionary(mask) => draws_with_the_pages(document, mask.get(b"G").ok()?),
            _ => Some(false),
        },
        Err(_) => Some(false),
    }
}

/// What draws the page, decoded. `None` if any part of it cannot be read.
fn content_of(document: &Document, page: ObjectId) -> Option<Vec<u8>> {
    let page = document.get_dictionary(page).ok()?;
    let Ok(contents) = page.get(b"Contents") else {
        return Some(Vec::new());
    };
    let mut content = Vec::new();
    match resolved(document, contents)? {
        Object::Stream(stream) => content = stream.get_plain_content().ok()?,
        Object::Array(parts) => {
            for part in parts {
                let part = resolved(document, part)?.as_stream().ok()?;
                content.extend(part.get_plain_content().ok()?);
                content.push(b'\n');
            }
        }
        _ => return None,
    }
    Some(content)
}

/// Everything in `content` that looks like a name.
///
/// Deliberately not a parser: text or picture data that happens to look like a
/// name only keeps a picture that was not needed, while a parser that lost its
/// way would drop one that was. `None` if a name is written with escapes,
/// which would have to be undone to compare it.
fn names_in(content: &[u8]) -> Option<HashSet<&[u8]>> {
    let mut names = HashSet::new();
    for (at, _) in content
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'/')
    {
        let rest = content.get(at + 1..)?;
        let end = rest
            .iter()
            .position(|byte| {
                matches!(
                    byte,
                    0 | b'\t'
                        | b'\n'
                        | 0x0c
                        | b'\r'
                        | b' '
                        | b'('
                        | b')'
                        | b'<'
                        | b'>'
                        | b'['
                        | b']'
                        | b'{'
                        | b'}'
                        | b'/'
                        | b'%'
                )
            })
            .unwrap_or(rest.len());
        let name = rest.get(..end)?;
        if name.contains(&b'#') {
            return None;
        }
        names.insert(name);
    }
    Some(names)
}

/// Writes an object down.
///
/// Not with `lopdf`, because of the numbers. It reads `525.59998` as the
/// nearest number it can hold and writes that back in as few digits as tell it
/// apart — `525.6`. The difference is nothing to look at, but it is enough for
/// a picture that ends right between two pixels to be drawn one pixel over.
/// Written out in full, the number is the one that was read.
fn write(bytes: &mut Vec<u8>, object: &Object) {
    match object {
        Object::Null => bytes.extend(b"null"),
        Object::Boolean(value) => bytes.extend(value.to_string().bytes()),
        Object::Integer(number) => bytes.extend(number.to_string().bytes()),
        Object::Real(number) => bytes.extend(f64::from(*number).to_string().bytes()),
        Object::Name(name) => write_name(bytes, name),
        Object::String(text, _) => {
            bytes.push(b'<');
            for byte in text {
                bytes.extend(format!("{byte:02X}").bytes());
            }
            bytes.push(b'>');
        }
        Object::Array(items) => {
            bytes.push(b'[');
            for item in items {
                write(bytes, item);
                bytes.push(b' ');
            }
            bytes.push(b']');
        }
        Object::Dictionary(dictionary) => write_dictionary(bytes, dictionary),
        Object::Stream(stream) => {
            write_dictionary(bytes, &stream.dict);
            bytes.extend(b"\nstream\n");
            bytes.extend(&stream.content);
            bytes.extend(b"\nendstream");
        }
        Object::Reference((number, generation)) => {
            bytes.extend(format!("{number} {generation} R").bytes());
        }
    }
}

fn write_name(bytes: &mut Vec<u8>, name: &[u8]) {
    bytes.push(b'/');
    for byte in name {
        if byte.is_ascii_graphic() && !b"()<>[]{}/%#".contains(byte) {
            bytes.push(*byte);
        } else {
            bytes.extend(format!("#{byte:02X}").bytes());
        }
    }
}

fn write_dictionary(bytes: &mut Vec<u8>, dictionary: &Dictionary) {
    bytes.extend(b"<<");
    for (key, value) in dictionary.iter() {
        write_name(bytes, key);
        bytes.push(b' ');
        write(bytes, value);
    }
    bytes.extend(b">>");
}

/// The objects `object` refers to, in the order it does.
fn references(object: &Object, found: &mut Vec<ObjectId>) {
    match object {
        Object::Reference(id) => found.push(*id),
        Object::Array(items) => items.iter().for_each(|item| references(item, found)),
        Object::Dictionary(dictionary) => dictionary
            .iter()
            .for_each(|(_, value)| references(value, found)),
        Object::Stream(stream) => stream
            .dict
            .iter()
            // Written afresh with the stream.
            .filter(|(key, _)| key.as_slice() != b"Length")
            .for_each(|(_, value)| references(value, found)),
        _ => {}
    }
}

fn renumber(object: &mut Object, numbers: &HashMap<ObjectId, ObjectId>) {
    match object {
        Object::Reference(id) => match numbers.get(id) {
            Some(number) => *id = *number,
            // A reference to nothing means null, and is written as that.
            None => *object = Object::Null,
        },
        Object::Array(items) => items.iter_mut().for_each(|item| renumber(item, numbers)),
        Object::Dictionary(dictionary) => dictionary
            .iter_mut()
            .for_each(|(_, value)| renumber(value, numbers)),
        Object::Stream(stream) => stream
            .dict
            .iter_mut()
            .for_each(|(_, value)| renumber(value, numbers)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    /// Two pages, two pictures and one list of resources for both — the way
    /// LibreOffice writes it — and an attachment.
    fn exported(second_page: &str) -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let tree = document.new_object_id();
        let picture = |byte: u8| {
            Stream::new(
                dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 100,
                "Height" => 100, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray" },
                vec![byte; 10_000],
            )
        };
        let first = document.add_object(picture(1));
        let second = document.add_object(picture(2));
        let resources = document.add_object(
            dictionary! { "XObject" => dictionary! { "Im1" => first, "Im2" => second } },
        );
        let attachment = document.add_object(Stream::new(
            dictionary! { "Type" => "EmbeddedFile" },
            vec![7; 50_000],
        ));
        let video = document.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Screen",
        "A" => dictionary! { "S" => "Rendition", "R" => attachment } });
        let pages: Vec<Object> = ["/Im1 Do", second_page]
            .iter()
            .map(|content| {
                let content = document
                    .add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
                document
                    .add_object(dictionary! { "Type" => "Page", "Parent" => tree,
                    "Contents" => content, "Resources" => resources,
                    "Annots" => vec![video.into()] })
                    .into()
            })
            .collect();
        document.objects.insert(
            tree,
            dictionary! { "Type" => "Pages", "Count" => 2, "Kids" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()] }
            .into(),
        );
        let root = document
            .add_object(dictionary! { "Type" => "Catalog", "Pages" => tree, "AF" => attachment });
        document.trailer.set("Root", root);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).expect("written");
        bytes
    }

    fn pictures_of(document: &Document, page: u32) -> Vec<Vec<u8>> {
        let id = *document.get_pages().get(&page).expect("the page");
        let resources = resources_of(document, id).expect("sound").expect("some");
        let pictures = resolved(document, resources.get(b"XObject").expect("pictures"))
            .expect("there")
            .as_dict()
            .expect("a dictionary");
        pictures
            .iter()
            .map(|(_, picture)| {
                let picture = resolved(document, picture).expect("there");
                picture.as_stream().expect("a picture").content.clone()
            })
            .collect()
    }

    #[test]
    fn a_page_names_only_its_own_pictures_and_they_are_untouched() {
        let original = exported("/Im2 Do");
        let copy = for_sharing(&original).expect("a copy");
        let document = Document::load_mem(&copy).expect("readable");
        assert_eq!(pictures_of(&document, 1), vec![vec![1; 10_000]]);
        assert_eq!(pictures_of(&document, 2), vec![vec![2; 10_000]]);
        // Without the attachment.
        assert!(copy.len() < original.len() - 50_000);
    }

    #[test]
    fn what_a_page_needs_lies_before_what_the_next_one_needs() {
        let copy = for_sharing(&exported("/Im2 Do")).expect("a copy");
        let position = |byte: u8| copy.windows(100).position(|part| part == [byte; 100]);
        assert!(position(1).expect("there") < position(2).expect("there"));
    }

    /// `/Im#32` is `/Im2`. A name that is not understood drops nothing.
    #[test]
    fn a_name_written_with_escapes_keeps_every_picture() {
        let copy = for_sharing(&exported("/Im#32 Do")).expect("a copy");
        let document = Document::load_mem(&copy).expect("readable");
        assert_eq!(pictures_of(&document, 2).len(), 2);
    }

    #[test]
    fn what_is_not_a_pdf_is_left_alone() {
        assert!(for_sharing(b"not a document").is_none());
    }

    #[test]
    fn the_documents_of_the_test_library_keep_their_pages() {
        for name in ["Example.pdf", "MultiPage.pdf"] {
            let original = std::fs::read(format!("testfiles/{name}")).expect("the file");
            let copy = for_sharing(&original).expect("a copy");
            let count = |bytes: &[u8]| {
                Document::load_mem(bytes)
                    .expect("readable")
                    .get_pages()
                    .len()
            };
            assert_eq!(count(&original), count(&copy), "{name}");
        }
    }
}
