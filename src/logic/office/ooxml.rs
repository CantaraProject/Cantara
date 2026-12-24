//! PowerPoint's own format: finding the slides, reading what happens on them,
//! and writing the package in which each layer is a slide.

use std::collections::{BTreeMap, HashMap};

use roxmltree::Node;

use super::package::{
    Edits, Package, attribute, below, child, escape, insert_first, parse, prefix, tag,
};
use super::timeline::{Action, Area, Key, Page, Property, Reveal, Side, Turn, TurnKind};
use super::timing::{
    Apart, Part, Piece, PieceKind, Shape, Target, Timed, What, path_points, steps,
};
use super::{Deck, OfficeError};

const TYPES: &str = "[Content_Types].xml";
const SLIDE_TYPE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";
const SLIDE_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// One entry of a `.rels` file.
#[derive(Clone, Debug, PartialEq)]
pub struct Relationship {
    pub id: String,
    /// What it is, without the address in front: `slide`, `image`.
    pub kind: String,
    /// The same with the address.
    pub full_kind: String,
    pub target: String,
    pub external: bool,
}

/// Where the relationships of `part` are kept.
pub fn relationships_of(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((folder, name)) => format!("{folder}/_rels/{name}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// `target` as it is meant in `part`, as a name in the archive.
pub fn resolve(part: &str, target: &str) -> String {
    let target = target.split(['#', '?']).next().unwrap_or_default();
    if let Some(absolute) = target.strip_prefix('/') {
        return absolute.to_string();
    }
    let mut folders: Vec<&str> = part.split('/').collect();
    folders.pop();
    for step in target.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                folders.pop();
            }
            name => folders.push(name),
        }
    }
    folders.join("/")
}

/// The relationships of `part`; none, if it has no file for them.
pub fn relationships(package: &mut Package, part: &str) -> Result<Vec<Relationship>, OfficeError> {
    let name = relationships_of(part);
    if !package.contains(&name) {
        return Ok(Vec::new());
    }
    let text = package.text(&name)?;
    let document = parse(&name, &text)?;
    Ok(document
        .root_element()
        .children()
        .filter(Node::is_element)
        .filter_map(|node| {
            let external = attribute(node, "TargetMode") == Some("External");
            let target = attribute(node, "Target")?;
            let full_kind = attribute(node, "Type")?.to_string();
            Some(Relationship {
                id: attribute(node, "Id")?.to_string(),
                kind: full_kind.rsplit('/').next().unwrap_or_default().to_string(),
                full_kind,
                target: if external {
                    target.to_string()
                } else {
                    resolve(part, target)
                },
                external,
            })
        })
        .collect())
}

/// The value of `r:id` — not `id`, which some elements have besides.
pub fn relationship_id<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    node.attributes()
        .find(|attribute| attribute.namespace().is_some() && attribute.name() == "id")
        .map(|attribute| attribute.value())
}

/// The part that is the presentation.
pub fn main_part(package: &mut Package) -> Result<String, OfficeError> {
    Ok(relationships(package, "")?
        .into_iter()
        .find(|relationship| relationship.kind == "officeDocument")
        .map_or_else(
            || "ppt/presentation.xml".to_string(),
            |relationship| relationship.target,
        ))
}

/// The slides of a presentation, in order, with their number in the file.
/// Hidden ones are left out, as PowerPoint leaves them out.
pub fn visible_slides(
    package: &mut Package,
    main: &str,
    presentation: &str,
) -> Result<Vec<(usize, String)>, OfficeError> {
    let targets: HashMap<String, String> = relationships(package, main)?
        .into_iter()
        .map(|relationship| (relationship.id, relationship.target))
        .collect();
    let document = parse(main, presentation)?;
    let mut slides = Vec::new();
    let list = child(document.root_element(), "sldIdLst");
    for (index, entry) in list
        .into_iter()
        .flat_map(|list| list.children())
        .filter(Node::is_element)
        .enumerate()
    {
        let Some(part) = relationship_id(entry).and_then(|id| targets.get(id)) else {
            continue;
        };
        let text = package.text(part)?;
        let slide = parse(part, &text)?;
        let hidden = matches!(attribute(slide.root_element(), "show"), Some("0" | "false"));
        if !hidden {
            slides.push((index + 1, part.clone()));
        }
    }
    Ok(slides)
}

/// Width and height of the slides, in EMU.
pub fn slide_size(root: Node) -> (f64, f64) {
    let size = child(root, "sldSz");
    let read = |name, default: f64| {
        size.and_then(|size| attribute(size, name)?.parse::<f64>().ok())
            .filter(|value| *value > 0.0)
            .unwrap_or(default)
    };
    (read("cx", 9_144_000.0), read("cy", 6_858_000.0))
}

pub fn read(bytes: &[u8]) -> Result<Deck, OfficeError> {
    let mut package = Package::open(bytes)?;
    let main = main_part(&mut package)?;
    let presentation = package.text(&main)?;
    let size = slide_size(parse(&main, &presentation)?.root_element());
    let slides = visible_slides(&mut package, &main, &presentation)?;

    let mut pages = Vec::with_capacity(slides.len());
    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut entries = String::new();
    let mut links = String::new();
    let mut types = String::new();
    let folder = main.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut count = 0;
    for (number, part) in slides {
        let source = package.text(&part)?;
        let document = parse(&part, &source)?;
        let places = Placeholders::of(&mut package, &part)?;
        let slide = Slide::read(&source, document.root_element(), size, &places);
        let first = count;
        let mut layers = slide.apart.layers.clone();
        for (index, drawing) in slide.apart.drawings.iter().enumerate() {
            let name = format!("cantara-layer-{count}.xml");
            let in_archive = resolve(&main, &format!("slides/{name}"));
            parts.insert(in_archive.clone(), slide.layer(index, drawing).into_bytes());
            let own = relationships_of(&part);
            if package.contains(&own) {
                let text = package.text(&own)?;
                parts.insert(
                    relationships_of(&in_archive),
                    without_notes(&own, &text)?.into_bytes(),
                );
            }
            // Well above anything a file uses, and below what it may.
            let id = 1_500_000_000 + count;
            entries.push_str(&format!(
                "<p:sldId xmlns:p=\"{}\" xmlns:r=\"{RELATIONSHIPS}\" \
                 id=\"{id}\" r:id=\"cantaraLayer{count}\"/>",
                escape(slide.namespace)
            ));
            links.push_str(&format!(
                "<Relationship xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\" \
                 Id=\"cantaraLayer{count}\" Type=\"{SLIDE_RELATIONSHIP}\" Target=\"slides/{name}\"/>"
            ));
            types.push_str(&format!(
                "<Override xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\" \
                 PartName=\"/{}\" ContentType=\"{SLIDE_TYPE}\"/>",
                if folder.is_empty() {
                    format!("slides/{name}")
                } else {
                    format!("{folder}/slides/{name}")
                }
            ));
            count += 1;
        }
        for layer in &mut layers {
            layer.index += first;
        }
        pages.push(Page {
            layers,
            steps: slide.apart.steps.clone(),
            turn: slide.turn,
            text: slide.text.clone(),
            number,
        });
    }

    let document = parse(&main, &presentation)?;
    let mut edits = Edits::default();
    if let Some(list) = child(document.root_element(), "sldIdLst") {
        for entry in list.children().filter(Node::is_element) {
            edits.remove(entry.range());
        }
        insert_first(&mut edits, &presentation, list, &entries);
    }
    parts.insert(main.clone(), edits.apply(&presentation, 0).into_bytes());
    for (name, added) in [(relationships_of(&main), links), (TYPES.to_string(), types)] {
        let text = package.text(&name)?;
        let document = parse(&name, &text)?;
        let mut edits = Edits::default();
        insert_first(&mut edits, &text, document.root_element(), &added);
        parts.insert(name, edits.apply(&text, 0).into_bytes());
    }
    let layered = package.with(&parts, |_| false)?;
    Ok(Deck {
        width: size.0,
        height: size.1,
        pages,
        layered: layered.into(),
    })
}

/// The relationships of a slide without its notes, which belong to one slide
/// only. The slide they are for is in the same folder, so the rest holds.
fn without_notes(name: &str, text: &str) -> Result<String, OfficeError> {
    let document = parse(name, text)?;
    let mut edits = Edits::default();
    for node in document.root_element().children().filter(Node::is_element) {
        if attribute(node, "Type")
            .is_some_and(|kind| kind.ends_with("/notesSlide") || kind.ends_with("/comments"))
        {
            edits.remove(node.range());
        }
    }
    Ok(edits.apply(text, 0))
}

/// Where the placeholders of a slide's layout and master stand. A slide says
/// nothing about the place of one that has not been moved.
#[derive(Default)]
struct Placeholders(Vec<Placeholder>);

struct Placeholder {
    kind: String,
    index: Option<String>,
    place: Place,
}

/// Position and size, in EMU.
type Place = (f64, f64, f64, f64);

impl Placeholders {
    fn of(package: &mut Package, slide: &str) -> Result<Placeholders, OfficeError> {
        let mut found = Placeholders::default();
        let mut part = slide.to_string();
        for kind in ["slideLayout", "slideMaster"] {
            let Some(next) = relationships(package, &part)?
                .into_iter()
                .find(|relationship| relationship.kind == kind)
            else {
                break;
            };
            part = next.target;
            let text = package.text(&part)?;
            let document = parse(&part, &text)?;
            for shape in document
                .descendants()
                .filter(|node| node.is_element() && node.tag_name().name() == "sp")
            {
                if let (Some(place), Some((kind, index))) = (place_of(shape), placeholder(shape)) {
                    found.0.push(Placeholder { kind, index, place });
                }
            }
        }
        Ok(found)
    }

    /// The layout comes first in the list, so what it says counts before what
    /// the master says.
    fn place(&self, kind: &str, index: Option<&str>) -> Option<Place> {
        let same_kind = |other: &str| {
            let plain = |kind: &str| match kind {
                "ctrTitle" => "title".to_string(),
                "subTitle" | "obj" | "" => "body".to_string(),
                kind => kind.to_string(),
            };
            plain(kind) == plain(other)
        };
        self.0
            .iter()
            .find(|other| index.is_some() && other.index.as_deref() == index)
            .or_else(|| self.0.iter().find(|other| same_kind(&other.kind)))
            .map(|other| other.place)
    }
}

fn placeholder(shape: Node) -> Option<(String, Option<String>)> {
    let properties = shape
        .children()
        .find(|node| node.is_element() && node.tag_name().name().starts_with("nv"))?;
    let placeholder = below(properties, "ph")?;
    Some((
        attribute(placeholder, "type")
            .unwrap_or_default()
            .to_string(),
        attribute(placeholder, "idx").map(str::to_string),
    ))
}

fn place_of(shape: Node) -> Option<Place> {
    let frame = match shape.tag_name().name() {
        "graphicFrame" => child(shape, "xfrm")?,
        "grpSp" => child(child(shape, "grpSpPr")?, "xfrm")?,
        _ => child(child(shape, "spPr")?, "xfrm")?,
    };
    let number = |element, name| attribute(child(frame, element)?, name)?.parse::<f64>().ok();
    Some((
        number("off", "x")?,
        number("off", "y")?,
        number("ext", "cx")?,
        number("ext", "cy")?,
    ))
}

/// A slide that has been read, with the text it was read from.
struct Slide<'t, 'd> {
    source: &'t str,
    root: Node<'d, 't>,
    /// The namespace of the slide's own elements, which has two spellings.
    namespace: &'d str,
    shapes: Vec<Node<'d, 't>>,
    apart: Apart,
    turn: Option<Turn>,
    text: String,
}

impl<'t: 'd, 'd> Slide<'t, 'd> {
    fn read(
        source: &'t str,
        root: Node<'d, 't>,
        size: (f64, f64),
        places: &Placeholders,
    ) -> Slide<'t, 'd> {
        let tree = below(root, "spTree");
        let shapes: Vec<Node> = tree
            .into_iter()
            .flat_map(|tree| tree.children())
            .filter(|node| {
                node.is_element()
                    && !matches!(node.tag_name().name(), "nvGrpSpPr" | "grpSpPr" | "extLst")
            })
            .collect();

        // Every number in a shape leads to the shape: what is in a group
        // moves with the group.
        let mut by_id: HashMap<&str, usize> = HashMap::new();
        for (index, shape) in shapes.iter().enumerate() {
            for node in shape
                .descendants()
                .filter(|node| node.is_element() && node.tag_name().name() == "cNvPr")
            {
                if let Some(id) = attribute(node, "id") {
                    by_id.entry(id).or_insert(index);
                }
            }
        }

        let facts: Vec<Shape> = shapes
            .iter()
            .map(|shape| {
                // Which of the alternatives is drawn makes no difference to
                // where it is.
                let inner = match shape.tag_name().name() {
                    "AlternateContent" => shape
                        .descendants()
                        .skip(1)
                        .find(|node| {
                            node.is_element()
                                && !matches!(node.tag_name().name(), "Choice" | "Fallback")
                        })
                        .unwrap_or(*shape),
                    _ => *shape,
                };
                let place = place_of(inner).or_else(|| {
                    let (kind, index) = placeholder(inner)?;
                    places.place(&kind, index.as_deref())
                });
                Shape {
                    area: place.map_or(Area::WHOLE, |(x, y, width, height)| Area {
                        x: x / size.0,
                        y: y / size.1,
                        width: width / size.0,
                        height: height / size.1,
                    }),
                    paragraphs: if shape.tag_name().name() == "sp" {
                        paragraphs(*shape).count()
                    } else {
                        0
                    },
                }
            })
            .collect();

        let (automatic, clicks) = read_timing(root, &by_id);
        let text = text_of(tree);
        Slide {
            source,
            root,
            namespace: root.tag_name().namespace().unwrap_or_default(),
            apart: steps(&facts, &automatic, &clicks),
            shapes,
            turn: read_transition(root),
            text,
        }
    }

    /// The slide with only `drawing` on it. All but the first have nothing
    /// behind it: no background, and nothing of the layout.
    fn layer(&self, index: usize, drawing: &[Piece]) -> String {
        let mut edits = Edits::default();
        for node in self.root.children().filter(Node::is_element) {
            let plays = matches!(node.tag_name().name(), "transition" | "timing")
                || (node.tag_name().name() == "AlternateContent"
                    && below(node, "transition")
                        .or_else(|| below(node, "timing"))
                        .is_some());
            if plays {
                edits.remove(node.range());
            }
        }
        if index > 0
            && let Some(content) = child(self.root, "cSld")
        {
            let p = prefix(self.source, content);
            let nothing = format!(
                "<{p}bg><{p}bgPr><a:noFill xmlns:a=\"{DRAWING}\"/>\
                 <a:effectLst xmlns:a=\"{DRAWING}\"/></{p}bgPr></{p}bg>",
                DRAWING = self.drawing_namespace()
            );
            if let Some(background) = child(content, "bg") {
                edits.remove(background.range());
            }
            insert_first(&mut edits, self.source, content, &nothing);
            match self
                .root
                .attributes()
                .find(|attribute| attribute.name() == "showMasterSp")
            {
                Some(shown) => edits.replace(shown.range_value(), "0"),
                None => {
                    let start = self.root.range().start;
                    let name = tag(self.source, self.root);
                    edits.insert(start + 1 + name.len(), " showMasterSp=\"0\"");
                }
            }
        }
        for (index, shape) in self.shapes.iter().enumerate() {
            let pieces: Vec<&PieceKind> = drawing
                .iter()
                .filter(|piece| piece.shape == index)
                .map(|piece| &piece.kind)
                .collect();
            match pieces.first() {
                None => edits.remove(shape.range()),
                Some(PieceKind::Whole) => {}
                Some(PieceKind::Without(ranges)) => {
                    self.hide_paragraphs(&mut edits, *shape, |number| {
                        ranges
                            .iter()
                            .any(|(first, last)| (*first..=*last).contains(&number))
                    });
                }
                Some(PieceKind::Only(first, last)) => {
                    self.hide_paragraphs(&mut edits, *shape, |number| {
                        !(*first..=*last).contains(&number)
                    });
                    self.hide_shape(&mut edits, *shape);
                }
            }
        }
        edits.apply(self.source, 0)
    }

    fn drawing_namespace(&self) -> &'static str {
        if self.namespace.starts_with("http://purl.oclc.org") {
            "http://purl.oclc.org/ooxml/drawingml/main"
        } else {
            "http://schemas.openxmlformats.org/drawingml/2006/main"
        }
    }

    /// Makes paragraphs invisible without taking them away: those that stay
    /// keep their place, and a numbered list its numbers.
    fn hide_paragraphs(&self, edits: &mut Edits, shape: Node, hidden: impl Fn(usize) -> bool) {
        for (number, paragraph) in paragraphs(shape).enumerate() {
            if !hidden(number) {
                continue;
            }
            let a = prefix(self.source, paragraph);
            let clear = format!("<{a}srgbClr val=\"000000\"><{a}alpha val=\"0\"/></{a}srgbClr>");
            let bullet = format!("<{a}buClr>{clear}</{a}buClr>");
            match child(paragraph, "pPr") {
                None => insert_first(
                    edits,
                    self.source,
                    paragraph,
                    &format!("<{a}pPr>{bullet}</{a}pPr>"),
                ),
                Some(properties) => {
                    let mut spacing_end = None;
                    for node in properties.children().filter(Node::is_element) {
                        match node.tag_name().name() {
                            "lnSpc" | "spcBef" | "spcAft" => {
                                spacing_end = Some(node.range().end);
                            }
                            "buClr" | "buClrTx" => edits.remove(node.range()),
                            // A picture for a bullet has no colour to take.
                            "buBlip" => {
                                edits.replace(node.range(), format!("<{a}buChar char=\"•\"/>"));
                            }
                            _ => {}
                        }
                    }
                    match spacing_end {
                        Some(at) => edits.insert(at, bullet),
                        None => insert_first(edits, self.source, properties, &bullet),
                    }
                }
            }
            for run in paragraph.children().filter(Node::is_element) {
                match run.tag_name().name() {
                    "r" | "fld" | "br" => match child(run, "rPr") {
                        Some(properties) => self.clear_run(edits, properties, a, &clear),
                        None => insert_first(
                            edits,
                            self.source,
                            run,
                            &format!("<{a}rPr><{a}solidFill>{clear}</{a}solidFill></{a}rPr>"),
                        ),
                    },
                    "pPr" | "endParaRPr" => {}
                    // A formula, which cannot be made transparent.
                    _ => edits.remove(run.range()),
                }
            }
        }
    }

    fn clear_run(&self, edits: &mut Edits, properties: Node, a: &str, clear: &str) {
        for node in properties.children().filter(Node::is_element) {
            if matches!(
                node.tag_name().name(),
                "ln" | "noFill"
                    | "solidFill"
                    | "gradFill"
                    | "blipFill"
                    | "pattFill"
                    | "grpFill"
                    | "effectLst"
                    | "effectDag"
                    | "highlight"
                    | "hlinkClick"
                    | "hlinkMouseOver"
            ) {
                edits.remove(node.range());
            }
        }
        insert_first(
            edits,
            self.source,
            properties,
            &format!("<{a}solidFill>{clear}</{a}solidFill>"),
        );
    }

    /// Takes the fill, the outline and the shadow from a shape and leaves its
    /// text.
    fn hide_shape(&self, edits: &mut Edits, shape: Node) {
        let Some(properties) = child(shape, "spPr") else {
            return;
        };
        let namespace = self.drawing_namespace();
        let bare = format!(
            "<a:noFill xmlns:a=\"{namespace}\"/>\
             <a:ln xmlns:a=\"{namespace}\"><a:noFill/></a:ln>\
             <a:effectLst xmlns:a=\"{namespace}\"/>"
        );
        let mut outline_end = None;
        for node in properties.children().filter(Node::is_element) {
            match node.tag_name().name() {
                "xfrm" | "custGeom" | "prstGeom" => outline_end = Some(node.range().end),
                _ => edits.remove(node.range()),
            }
        }
        match outline_end {
            Some(at) => edits.insert(at, bare),
            None => insert_first(edits, self.source, properties, &bare),
        }
    }
}

fn paragraphs<'d, 't>(shape: Node<'d, 't>) -> impl Iterator<Item = Node<'d, 't>> {
    child(shape, "txBody")
        .into_iter()
        .flat_map(|body| body.children())
        .filter(|node| node.is_element() && node.tag_name().name() == "p")
}

/// The words of a slide, a paragraph to a line.
fn text_of(tree: Option<Node>) -> String {
    let mut lines: Vec<String> = Vec::new();
    for paragraph in tree
        .into_iter()
        .flat_map(|tree| tree.descendants())
        .filter(|node| {
            node.is_element()
                && node.tag_name().name() == "p"
                // The same thing again, for programs that know less.
                && !node
                    .ancestors()
                    .any(|above| above.tag_name().name() == "Fallback")
        })
    {
        let mut line = String::new();
        for node in paragraph.descendants().filter(Node::is_element) {
            match node.tag_name().name() {
                "t" => line.push_str(node.text().unwrap_or_default()),
                "br" => line.push(' '),
                _ => {}
            }
        }
        if !line.trim().is_empty() {
            lines.push(line.trim().to_string());
        }
    }
    lines.join("\n")
}

/// What starts by itself, and what each click starts.
fn read_timing(root: Node, by_id: &HashMap<&str, usize>) -> (Vec<Timed>, Vec<Timed>) {
    // Only the main sequence. The others wait for a click on a certain shape,
    // and nobody at a projector clicks on one.
    let Some(main) = root.descendants().find(|node| {
        node.is_element()
            && node.tag_name().name() == "cTn"
            && attribute(*node, "nodeType") == Some("mainSeq")
    }) else {
        return (Vec::new(), Vec::new());
    };
    let mut automatic = Vec::new();
    let mut clicks = Vec::new();
    for (index, node) in child(main, "childTnLst")
        .into_iter()
        .flat_map(|list| list.children())
        .filter(Node::is_element)
        .enumerate()
    {
        let Some(tree) = read_node(node, by_id) else {
            continue;
        };
        if index == 0 && starts_by_itself(node) {
            automatic.push(tree);
        } else {
            clicks.push(tree);
        }
    }
    (automatic, clicks)
}

/// Whether the first step waits for the operator. PowerPoint says so in the
/// condition; other programs only in the kind of the first effect.
fn starts_by_itself(node: Node) -> bool {
    let on_begin = child(node, "cTn")
        .and_then(|time| child(time, "stCondLst"))
        .is_some_and(|conditions| {
            conditions
                .children()
                .any(|condition| attribute(condition, "evt") == Some("onBegin"))
        });
    on_begin
        || node
            .descendants()
            .filter_map(|node| attribute(node, "nodeType"))
            .find(|kind| kind.ends_with("Effect"))
            .is_some_and(|kind| kind != "clickEffect")
}

fn read_node(node: Node, by_id: &HashMap<&str, usize>) -> Option<Timed> {
    let name = node.tag_name().name();
    if matches!(name, "par" | "seq" | "excl") {
        let time = child(node, "cTn")?;
        let children: Vec<Timed> = child(time, "childTnLst")
            .into_iter()
            .flat_map(|list| list.children())
            .filter(Node::is_element)
            .filter_map(|node| read_node(node, by_id))
            .collect();
        let children = if name == "seq" {
            What::InTurn(children)
        } else {
            What::Together(children)
        };
        return Some(timed(time, children));
    }
    let behaviour = child(node, "cBhvr")?;
    let time = child(behaviour, "cTn")?;
    let target = read_target(child(behaviour, "tgtEl")?, by_id)?;
    let attribute_name = child(behaviour, "attrNameLst")
        .and_then(|list| child(list, "attrName"))
        .and_then(|name| name.text())
        .unwrap_or_default()
        .trim();
    let action = read_action(node, attribute_name)?;
    let mut leaf = timed(time, What::Act(target, action));
    // Without a length something is done at once.
    leaf.duration = Some(leaf.duration.unwrap_or(0.0));
    if name == "set" {
        leaf.duration = Some(0.0);
        // As long as what it is in, which is to say: from now on.
        leaf.hold = true;
    }
    Some(leaf)
}

fn timed(time: Node, what: What) -> Timed {
    let share = |name| {
        attribute(time, name)
            .and_then(|value| value.parse::<f64>().ok())
            .map_or(0.0, |value| (value / 100_000.0).clamp(0.0, 1.0))
    };
    let begin = child(time, "stCondLst")
        .into_iter()
        .flat_map(|list| list.children())
        .filter_map(|condition| attribute(condition, "delay"))
        .find_map(milliseconds)
        .unwrap_or(0.0);
    let is_leaf = matches!(what, What::Act(..));
    let duration = attribute(time, "dur").and_then(milliseconds);
    let speed = attribute(time, "spd")
        .and_then(|value| value.parse::<f64>().ok())
        .map(|value| value / 100_000.0)
        .filter(|speed| *speed > 0.0)
        .unwrap_or(1.0);
    let duration = duration.map(|duration| duration / speed);
    let length = duration.unwrap_or(0.0);
    let repeat = match (attribute(time, "repeatCount"), attribute(time, "repeatDur")) {
        (Some("indefinite"), _) | (_, Some("indefinite")) => f64::INFINITY,
        (Some(count), _) => count.parse::<f64>().map_or(1.0, |count| count / 1000.0),
        (None, Some(whole)) if length > 0.0 => {
            milliseconds(whole).map_or(1.0, |whole| whole / length)
        }
        _ => 1.0,
    };
    Timed {
        begin,
        duration: if is_leaf {
            duration
        } else {
            duration.filter(|duration| *duration > 0.0)
        },
        repeat,
        and_back: matches!(attribute(time, "autoRev"), Some("1" | "true")),
        accelerate: share("accel"),
        decelerate: share("decel"),
        hold: matches!(
            attribute(time, "fill"),
            Some("hold" | "freeze" | "transition")
        ),
        what,
    }
}

/// A time in seconds; `None` for `indefinite`.
fn milliseconds(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .map(|value| (value / 1000.0).clamp(0.0, 3600.0))
}

fn read_target(target: Node, by_id: &HashMap<&str, usize>) -> Option<Target> {
    let shape = child(target, "spTgt")?;
    let index = *by_id.get(attribute(shape, "spid")?)?;
    let part = if child(shape, "bg").is_some() {
        Part::Background
    } else if let Some(range) = child(shape, "txEl").and_then(|text| child(text, "pRg")) {
        let number = |name| attribute(range, name)?.parse::<usize>().ok();
        let first = number("st")?;
        Part::Paragraphs(first, number("end").unwrap_or(first).max(first))
    } else {
        Part::Whole
    };
    Some(Target { shape: index, part })
}

fn read_action(node: Node, attribute_name: &str) -> Option<Action> {
    match node.tag_name().name() {
        "set" => {
            let value = value_in(child(node, "to")?)?;
            match attribute_name {
                "style.visibility" => Some(Action::Show(value != "hidden")),
                name => Some(Action::Property {
                    property: property(name)?,
                    keys: vec![Key {
                        at: 0.0,
                        value,
                        formula: None,
                    }],
                }),
            }
        }
        "anim" => {
            let property = property(attribute_name)?;
            let mut keys: Vec<Key> = child(node, "tavLst")
                .into_iter()
                .flat_map(|list| list.children())
                .filter(Node::is_element)
                .filter_map(|key| {
                    Some(Key {
                        at: attribute(key, "tm")
                            .and_then(|time| time.parse::<f64>().ok())
                            .map_or(0.0, |time| (time / 100_000.0).clamp(0.0, 1.0)),
                        value: value_in(child(key, "val")?)?,
                        formula: attribute(key, "fmla")
                            .filter(|formula| !formula.is_empty())
                            .map(str::to_string),
                    })
                })
                .collect();
            if keys.is_empty() {
                let own = own_name(property);
                let from = attribute(node, "from").unwrap_or(own).to_string();
                let to = match (attribute(node, "to"), attribute(node, "by")) {
                    (Some(to), _) => to.to_string(),
                    (None, Some(by)) => format!("({from})+({by})"),
                    (None, None) => own.to_string(),
                };
                keys = from_to(from, to);
            }
            keys.sort_by(|a, b| a.at.total_cmp(&b.at));
            Some(Action::Property { property, keys })
        }
        "animEffect" => {
            let out = match attribute(node, "transition") {
                Some("out") => true,
                Some("none") => return None,
                _ => false,
            };
            let reveal = attribute(node, "filter")
                .unwrap_or_default()
                .split(';')
                .find_map(filter)?;
            Some(Action::Reveal { reveal, out })
        }
        "animMotion" => {
            let points = match attribute(node, "path") {
                Some(path) => path_points(path),
                None => {
                    let place = |name| {
                        let node = child(node, name)?;
                        Some((hundredth(node, "x")?, hundredth(node, "y")?))
                    };
                    let from = place("from").unwrap_or((0.0, 0.0));
                    let to = place("to")
                        .or_else(|| place("by").map(|by| (from.0 + by.0, from.1 + by.1)))?;
                    vec![from, to]
                }
            };
            (points.len() > 1).then_some(Action::Move(points))
        }
        "animScale" => {
            let size = |name| {
                let node = child(node, name)?;
                Some((hundredth(node, "x")?, hundredth(node, "y")?))
            };
            let from = size("from").unwrap_or((1.0, 1.0));
            let to = size("to").or_else(|| size("by").map(|by| (from.0 * by.0, from.1 * by.1)))?;
            Some(Action::Scale { from, to })
        }
        "animRot" => {
            let angle = |name| {
                attribute(node, name)
                    .and_then(|value| value.parse::<f64>().ok())
                    .map(|value| value / 60_000.0)
            };
            let from = angle("from").unwrap_or(0.0);
            angle("by")
                .or_else(|| angle("to").map(|to| to - from))
                .map(Action::Turn)
        }
        // Colours, sounds and videos.
        _ => None,
    }
}

/// A value in thousandths of a percent.
fn hundredth(node: Node, name: &str) -> Option<f64> {
    let value = attribute(node, name)?;
    match value.strip_suffix('%') {
        Some(percent) => percent.parse::<f64>().ok().map(|value| value / 100.0),
        None => value.parse::<f64>().ok().map(|value| value / 100_000.0),
    }
}

pub fn from_to(from: String, to: String) -> Vec<Key> {
    let key = |at, value| Key {
        at,
        value,
        formula: None,
    };
    vec![key(0.0, from), key(1.0, to)]
}

fn value_in(node: Node) -> Option<String> {
    node.children()
        .find(Node::is_element)
        .and_then(|value| attribute(value, "val"))
        .map(str::to_string)
}

fn property(name: &str) -> Option<Property> {
    match name {
        "ppt_x" => Some(Property::X),
        "ppt_y" => Some(Property::Y),
        "ppt_w" => Some(Property::Width),
        "ppt_h" => Some(Property::Height),
        "r" | "ppt_r" | "style.rotation" => Some(Property::Rotation),
        "style.opacity" => Some(Property::Opacity),
        _ => None,
    }
}

/// What a property is called in a formula.
fn own_name(property: Property) -> &'static str {
    match property {
        Property::X => "#ppt_x",
        Property::Y => "#ppt_y",
        Property::Width => "#ppt_w",
        Property::Height => "#ppt_h",
        Property::Rotation => "0",
        Property::Opacity => "1",
    }
}

/// PowerPoint's name for a way of appearing. Those that would need something
/// drawn — a checkerboard, a wheel — become the nearest that does not.
fn filter(name: &str) -> Option<Reveal> {
    let (name, option) = match name.trim().split_once('(') {
        Some((name, option)) => (name, option.trim_end_matches(')')),
        None => (name.trim(), ""),
    };
    match name {
        "image" => None,
        "wipe" => Some(Reveal::Wipe(match option {
            // The side it begins at, not the way it goes.
            "right" => Side::Right,
            "up" => Side::Top,
            "down" => Side::Bottom,
            _ => Side::Left,
        })),
        "slide" => Some(Reveal::Wipe(match option {
            "fromLeft" => Side::Left,
            "fromRight" => Side::Right,
            "fromTop" => Side::Top,
            _ => Side::Bottom,
        })),
        "strips" => Some(Reveal::Wipe(if option.ends_with("Left") {
            Side::Right
        } else {
            Side::Left
        })),
        "box" | "diamond" | "plus" => Some(Reveal::Box),
        "barn" => Some(if option.ends_with("Horizontal") {
            Reveal::SplitHorizontal
        } else {
            Reveal::SplitVertical
        }),
        "circle" | "wheel" | "wedge" => Some(Reveal::Circle),
        _ => Some(Reveal::Fade),
    }
}

/// How a slide takes the place of the one before.
fn read_transition(root: Node) -> Option<Turn> {
    let transition =
        root.children()
            .filter(Node::is_element)
            .find_map(|node| match node.tag_name().name() {
                "transition" => Some(node),
                "AlternateContent" => below(node, "transition"),
                _ => None,
            })?;
    let duration = transition
        .attributes()
        .find(|attribute| attribute.name() == "dur")
        .and_then(|attribute| milliseconds(attribute.value()))
        .unwrap_or(match attribute(transition, "spd") {
            Some("slow") => 1.0,
            Some("med") => 0.75,
            _ => 0.5,
        });
    let effect = transition
        .children()
        .find(|node| node.is_element() && !matches!(node.tag_name().name(), "sndAc" | "extLst"));
    let direction = effect
        .and_then(|effect| attribute(effect, "dir"))
        .unwrap_or_default();
    // The direction something moves in; the side it comes from is the other.
    let from = match direction {
        "r" | "ru" | "rd" => Side::Left,
        "u" => Side::Bottom,
        "d" => Side::Top,
        _ => Side::Right,
    };
    let vertical = effect.and_then(|effect| attribute(effect, "orient")) == Some("vert");
    let kind = match effect.map(|effect| effect.tag_name().name()) {
        // Written without an effect: a sound, or the time after which the
        // slide goes on.
        None => return None,
        Some("cut") => TurnKind::Cut,
        Some("push" | "pan" | "ferris" | "conveyor" | "gallery") => TurnKind::Push(from),
        Some("cover" | "pull" | "reveal") => TurnKind::Cover(from),
        Some("wipe" | "strips" | "blinds" | "comb") => TurnKind::Reveal(Reveal::Wipe(from)),
        Some("split") => TurnKind::Reveal(if vertical {
            Reveal::SplitVertical
        } else {
            Reveal::SplitHorizontal
        }),
        Some("circle" | "wheel" | "wheelReverse" | "wedge") => TurnKind::Reveal(Reveal::Circle),
        Some("diamond" | "plus") => TurnKind::Reveal(Reveal::Box),
        Some("zoom" | "warp" | "flythrough") => TurnKind::Zoom,
        Some(_) => TurnKind::Reveal(Reveal::Fade),
    };
    Some(Turn { kind, duration })
}
