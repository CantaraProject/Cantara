//! OpenDocument presentations: the same as [`ooxml`](super::ooxml) for the
//! format of LibreOffice.
//!
//! A presentation is one text here, `content.xml`, with every page in it. The
//! package in which each layer is a page is therefore the same package with
//! other pages in that text, and some styles added.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use roxmltree::{Document, Node};

use super::ooxml::from_to;
use super::package::{Edits, Package, child, content_start, escape, insert_first, parse, tag};
use super::timeline::{Action, Area, Key, Page, Property, Reveal, Side, Turn, TurnKind};
use super::timing::{
    Apart, Part, Piece, PieceKind, Shape, Target, Timed, What, path_points, steps,
};
use super::{Deck, OfficeError};

const CONTENT: &str = "content.xml";
const STYLES: &str = "styles.xml";

const DRAW: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const PRESENTATION: &str = "urn:oasis:names:tc:opendocument:xmlns:presentation:1.0";
const STYLE: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
const TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const SVG: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";
const SMIL: &str = "urn:oasis:names:tc:opendocument:xmlns:smil-compatible:1.0";
const ANIM: &str = "urn:oasis:names:tc:opendocument:xmlns:animation:1.0";
const LOEXT: &str = "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0";
const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// The style of a page with nothing behind it.
const EMPTY_PAGE: &str = "CantaraLayer";
/// What the names of the other added styles begin with.
const HIDDEN_TEXT: &str = "CantaraHidden";
const BARE_SHAPE: &str = "CantaraBare";
const NO_LABEL: &str = "CantaraNoLabel";

pub fn read(bytes: &[u8]) -> Result<Deck, OfficeError> {
    let mut package = Package::open(bytes)?;
    let content = package.text(CONTENT)?;
    let common = if package.contains(STYLES) {
        package.text(STYLES)?
    } else {
        String::from("<none/>")
    };
    let document = parse(CONTENT, &content)?;
    let common = parse(STYLES, &common)?;
    let styles = Styles::of(&content, &document);
    let presentation = document
        .descendants()
        .find(|node| {
            node.tag_name().name() == "presentation"
                && node
                    .parent()
                    .is_some_and(|above| above.tag_name().name() == "body")
        })
        .ok_or(OfficeError::NotAPresentation)?;
    let sources: Vec<Node> = presentation
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "page")
        .collect();
    let size = page_size(&common, sources.first().copied());

    let mut pages = Vec::new();
    let mut edits = Edits::default();
    let mut needed = Needed::default();
    let mut count = 0;
    for (index, node) in sources.into_iter().enumerate() {
        let style = node
            .attribute((DRAW, "style-name"))
            .and_then(|name| styles.properties(name, "drawing-page-properties"));
        let hidden = style
            .is_some_and(|style| style.attribute((PRESENTATION, "visibility")) == Some("hidden"));
        if hidden {
            edits.remove(node.range());
            continue;
        }
        let slide = Slide::read(&content, node, size, style);
        let mut layers = slide.apart.layers.clone();
        for layer in &mut layers {
            layer.index += count;
        }
        count += layers.len();
        let copies: String = slide
            .apart
            .drawings
            .iter()
            .enumerate()
            .map(|(number, drawing)| slide.layer(number, drawing, &mut needed))
            .collect();
        edits.replace(node.range(), copies);
        pages.push(Page {
            layers,
            steps: slide.apart.steps.clone(),
            turn: slide.turn,
            text: slide.text,
            number: index + 1,
        });
    }

    let added = needed.styles(&styles);
    match child(document.root_element(), "automatic-styles") {
        Some(list) => insert_first(&mut edits, &content, list, &added),
        None => {
            // They have to come before the body.
            let body =
                child(document.root_element(), "body").ok_or(OfficeError::NotAPresentation)?;
            let name = tag(&content, body);
            let prefix = name.strip_suffix("body").unwrap_or_default();
            edits.insert(
                body.range().start,
                format!("<{prefix}automatic-styles>{added}</{prefix}automatic-styles>"),
            );
        }
    }
    let parts = BTreeMap::from([(CONTENT.to_string(), edits.apply(&content, 0).into_bytes())]);
    // A preview of what the file looked like, and it is no longer that.
    let layered = package.with(&parts, |name| name.starts_with("Thumbnails/"))?;
    Ok(Deck {
        width: size.0,
        height: size.1,
        pages,
        layered: layered.into(),
    })
}

/// The styles that are written in the content itself. Lists have theirs beside
/// those of everything else.
struct Styles<'t, 'd> {
    source: &'t str,
    lists: HashMap<&'d str, Node<'d, 't>>,
    by_name: HashMap<&'d str, Node<'d, 't>>,
}

impl<'t: 'd, 'd> Styles<'t, 'd> {
    fn of(source: &'t str, document: &'d Document<'t>) -> Styles<'t, 'd> {
        let called = |kind: &str| {
            child(document.root_element(), "automatic-styles")
                .into_iter()
                .flat_map(|list| list.children())
                .filter(|node| node.tag_name().name() == kind)
                .filter_map(|node| Some((node.attribute((STYLE, "name"))?, node)))
                .collect()
        };
        Styles {
            source,
            lists: called("list-style"),
            by_name: called("style"),
        }
    }

    /// The list style `name` as one that puts nothing in front of its items,
    /// but leaves the room for it. Empty for a list whose style is elsewhere.
    fn without_label(&self, name: &str) -> String {
        let Some(node) = self.lists.get(name) else {
            return String::new();
        };
        let mut edits = Edits::default();
        for node in node.descendants() {
            for attribute in node.attributes() {
                let value = match (attribute.namespace(), attribute.name()) {
                    (Some(STYLE), "name") => escape(&format!("{NO_LABEL}{name}")),
                    (Some(TEXT), "bullet-char") => "\u{a0}".to_string(),
                    (Some(STYLE), "num-format" | "num-prefix" | "num-suffix") => String::new(),
                    _ => continue,
                };
                edits.replace(attribute.range_value(), value);
            }
        }
        edits.apply(&self.source[node.range()], node.range().start)
    }

    fn properties(&self, name: &str, kind: &str) -> Option<Node<'d, 't>> {
        child(*self.by_name.get(name)?, kind)
    }

    /// A style called `new` that is `name` but for what `declarations` says.
    /// One of the document's own styles is copied; any other — those of the
    /// template — is what the new one builds on.
    fn varied(
        &self,
        name: &str,
        new: &str,
        family: &str,
        kind: &str,
        declarations: &str,
    ) -> String {
        let open = format!(
            "<style:{kind} xmlns:style=\"{STYLE}\" xmlns:draw=\"{DRAW}\" \
             xmlns:loext=\"{LOEXT}\" {declarations}"
        );
        let Some(node) = self.by_name.get(name) else {
            let parent = if name.is_empty() {
                String::new()
            } else {
                format!(" style:parent-style-name=\"{}\"", escape(name))
            };
            return format!(
                "<style:style xmlns:style=\"{STYLE}\" style:name=\"{}\" \
                 style:family=\"{family}\"{parent}>{open}/></style:style>",
                escape(new)
            );
        };
        let mut edits = Edits::default();
        if let Some(attribute) = node.attribute_node((STYLE, "name")) {
            edits.replace(attribute.range_value(), escape(new));
        }
        match child(*node, kind) {
            None => insert_first(&mut edits, self.source, *node, &format!("{open}/>")),
            Some(properties) => {
                // What is overruled must not be there twice.
                let mut attributes = String::new();
                for attribute in properties.attributes() {
                    let written = &self.source[attribute.range()];
                    let name = written.split('=').next().unwrap_or_default().trim();
                    if !declarations.contains(&format!("{name}=")) {
                        attributes.push(' ');
                        attributes.push_str(written);
                    }
                }
                let range = properties.range();
                let start = content_start(self.source, properties);
                edits.replace(
                    range.start..start.unwrap_or(range.end),
                    format!(
                        "{}{attributes}{}",
                        // With the prefix it is closed with.
                        open.replacen(
                            &format!("<style:{kind}"),
                            &format!("<{}", tag(self.source, properties)),
                            1
                        ),
                        if start.is_some() { ">" } else { "/>" }
                    ),
                );
            }
        }
        edits.apply(&self.source[node.range()], node.range().start)
    }
}

/// The styles the layers refer to, by the style each is made from.
#[derive(Default)]
struct Needed {
    hidden_text: BTreeSet<String>,
    /// With the family, which is one of two.
    bare_shapes: BTreeSet<(String, &'static str)>,
    lists: BTreeSet<String>,
}

impl Needed {
    fn styles(&self, styles: &Styles) -> String {
        let mut added = format!(
            "<style:style xmlns:style=\"{STYLE}\" xmlns:draw=\"{DRAW}\" \
             xmlns:presentation=\"{PRESENTATION}\" style:name=\"{EMPTY_PAGE}\" \
             style:family=\"drawing-page\"><style:drawing-page-properties draw:fill=\"none\" \
             presentation:background-visible=\"false\" \
             presentation:background-objects-visible=\"false\"/></style:style>"
        );
        for name in &self.hidden_text {
            added.push_str(&styles.varied(
                name,
                &format!("{HIDDEN_TEXT}{name}"),
                "text",
                "text-properties",
                "loext:opacity=\"0%\"",
            ));
        }
        for (name, family) in &self.bare_shapes {
            added.push_str(&styles.varied(
                name,
                &format!("{BARE_SHAPE}{name}"),
                family,
                "graphic-properties",
                "draw:fill=\"none\" draw:stroke=\"none\" draw:shadow=\"hidden\"",
            ));
        }
        for name in &self.lists {
            added.push_str(&styles.without_label(name));
        }
        added
    }
}

/// Width and height of the pages, in centimetres.
fn page_size(common: &Document, first: Option<Node>) -> (f64, f64) {
    let named = |kind: &str, name: Option<&str>| {
        common
            .descendants()
            .find(|node| node.tag_name().name() == kind && node.attribute((STYLE, "name")) == name)
    };
    first
        .and_then(|page| {
            let master = named("master-page", page.attribute((DRAW, "master-page-name")))?;
            let layout = named("page-layout", master.attribute((STYLE, "page-layout-name")))?;
            let properties = child(layout, "page-layout-properties")?;
            let side = |name| {
                let attribute = properties
                    .attributes()
                    .find(|attribute| attribute.name() == name)?;
                length(attribute.value()).filter(|value| *value > 0.0)
            };
            Some((side("page-width")?, side("page-height")?))
        })
        .unwrap_or((28.0, 15.75))
}

/// A length in centimetres.
fn length(value: &str) -> Option<f64> {
    let value = value.trim();
    let end = value
        .find(|character: char| character.is_ascii_alphabetic())
        .unwrap_or(value.len());
    let number: f64 = value[..end].trim().parse().ok()?;
    let unit = match &value[end..] {
        "cm" => 1.0,
        "mm" => 0.1,
        "in" => 2.54,
        "pt" => 2.54 / 72.0,
        "pc" => 2.54 / 6.0,
        "px" => 2.54 / 96.0,
        _ => return None,
    };
    Some(number * unit).filter(|value| value.is_finite())
}

/// Where a shape is, in centimetres.
fn place_of(shape: Node) -> Option<Area> {
    if shape.tag_name().name() == "g" {
        return shape
            .children()
            .filter(Node::is_element)
            .filter_map(place_of)
            .reduce(|whole, area| whole.around(&area));
    }
    let measure = |name: &str| shape.attribute((SVG, name)).and_then(length);
    if let (Some(x1), Some(y1), Some(x2), Some(y2)) =
        (measure("x1"), measure("y1"), measure("x2"), measure("y2"))
    {
        return Some(Area {
            x: x1.min(x2),
            y: y1.min(y2),
            width: (x1 - x2).abs(),
            height: (y1 - y2).abs(),
        });
    }
    let width = measure("width")?;
    let height = measure("height").unwrap_or(0.0);
    let (mut x, mut y) = (measure("x").unwrap_or(0.0), measure("y").unwrap_or(0.0));
    if let Some(transform) = shape.attribute((DRAW, "transform")) {
        // A shape that is turned has its place in here. What is wanted is the
        // shape as it was before turning, around the middle it has after it.
        let mut middle = (x + width / 2.0, y + height / 2.0);
        for step in transform.split(')') {
            let Some((name, values)) = step.split_once('(') else {
                continue;
            };
            let values: Vec<&str> = values.split([' ', ',']).filter(|v| !v.is_empty()).collect();
            match name.trim() {
                "rotate" => {
                    let angle: f64 = values.first()?.parse().ok()?;
                    let (sin, cos) = angle.sin_cos();
                    middle = (
                        middle.0 * cos + middle.1 * sin,
                        middle.1 * cos - middle.0 * sin,
                    );
                }
                "translate" => {
                    middle.0 += values.first().and_then(|value| length(value))?;
                    middle.1 += values.get(1).and_then(|value| length(value)).unwrap_or(0.0);
                }
                _ => {}
            }
        }
        (x, y) = (middle.0 - width / 2.0, middle.1 - height / 2.0);
    }
    Some(Area {
        x,
        y,
        width,
        height,
    })
}

struct Slide<'t, 'd> {
    source: &'t str,
    node: Node<'d, 't>,
    shapes: Vec<Node<'d, 't>>,
    apart: Apart,
    turn: Option<Turn>,
    text: String,
}

impl<'t: 'd, 'd> Slide<'t, 'd> {
    fn read(
        source: &'t str,
        node: Node<'d, 't>,
        size: (f64, f64),
        style: Option<Node>,
    ) -> Slide<'t, 'd> {
        let shapes: Vec<Node> = node.children().filter(|node| is_shape(*node)).collect();

        let mut by_id: HashMap<&str, (usize, Option<usize>)> = HashMap::new();
        for (index, shape) in shapes.iter().enumerate() {
            for node in shape.descendants().filter(Node::is_element) {
                for id in ids(node) {
                    by_id.entry(id).or_insert((index, None));
                }
            }
            if has_own_text(*shape) {
                for (number, paragraph) in paragraphs(*shape).enumerate() {
                    for id in ids(paragraph) {
                        by_id.insert(id, (index, Some(number)));
                    }
                }
            }
        }

        let facts: Vec<Shape> = shapes
            .iter()
            .map(|shape| Shape {
                area: place_of(*shape).map_or(Area::WHOLE, |area| Area {
                    x: area.x / size.0,
                    y: area.y / size.1,
                    width: area.width / size.0,
                    height: area.height / size.1,
                }),
                paragraphs: if has_own_text(*shape) {
                    paragraphs(*shape).count()
                } else {
                    0
                },
            })
            .collect();

        let mut automatic = Vec::new();
        let mut clicks = Vec::new();
        let main = node.descendants().find(|node| {
            node.tag_name().namespace() == Some(ANIM)
                && node.attribute((PRESENTATION, "node-type")) == Some("main-sequence")
        });
        for (index, node) in main
            .into_iter()
            .flat_map(|main| main.children())
            .filter(Node::is_element)
            .enumerate()
        {
            let Some(mut tree) = read_node(node, &by_id, None) else {
                continue;
            };
            let waits = node.attribute((SMIL, "begin")) == Some("next");
            tree.begin = 0.0;
            if index == 0 && !waits {
                automatic.push(tree);
            } else {
                clicks.push(tree);
            }
        }

        let text = shapes
            .iter()
            .flat_map(|shape| shape.descendants())
            .filter(|node| {
                matches!(node.tag_name().name(), "p" | "h")
                    && node.tag_name().namespace() == Some(TEXT)
            })
            .map(|paragraph| words(paragraph).trim().to_string())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        Slide {
            source,
            node,
            apart: steps(&facts, &automatic, &clicks),
            shapes,
            turn: read_transition(node, style),
            text,
        }
    }

    fn layer(&self, index: usize, drawing: &[Piece], needed: &mut Needed) -> String {
        let mut edits = Edits::default();
        for node in self.node.children().filter(Node::is_element) {
            let is_shape = self.shapes.iter().any(|shape| shape.id() == node.id());
            // Neither its animations nor its notes: a layer is a picture. The
            // declarations of the forms and the like stay.
            if !is_shape
                && matches!(
                    node.tag_name().name(),
                    "notes" | "par" | "seq" | "animations"
                )
            {
                edits.remove(node.range());
            }
        }
        if index > 0 {
            match self.node.attribute_node((DRAW, "style-name")) {
                Some(style) => edits.replace(style.range_value(), EMPTY_PAGE),
                None => {
                    let name = tag(self.source, self.node);
                    edits.insert(
                        self.node.range().start + 1 + name.len(),
                        format!(" xmlns:draw=\"{DRAW}\" draw:style-name=\"{EMPTY_PAGE}\""),
                    );
                }
            }
        }
        for (index, shape) in self.shapes.iter().enumerate() {
            match drawing
                .iter()
                .find(|piece| piece.shape == index)
                .map(|piece| &piece.kind)
            {
                None => edits.remove(shape.range()),
                Some(PieceKind::Whole) => {}
                Some(PieceKind::Without(ranges)) => {
                    self.hide_paragraphs(&mut edits, *shape, needed, |number| {
                        ranges
                            .iter()
                            .any(|(first, last)| (*first..=*last).contains(&number))
                    });
                }
                Some(PieceKind::Only(first, last)) => {
                    self.hide_paragraphs(&mut edits, *shape, needed, |number| {
                        !(*first..=*last).contains(&number)
                    });
                    self.hide_shape(&mut edits, *shape, needed);
                }
            }
        }
        edits.apply(&self.source[self.node.range()], self.node.range().start)
    }

    fn hide_paragraphs(
        &self,
        edits: &mut Edits,
        shape: Node,
        needed: &mut Needed,
        hidden: impl Fn(usize) -> bool,
    ) {
        for (number, paragraph) in paragraphs(shape).enumerate() {
            if !hidden(number) {
                continue;
            }
            self.hide_label(edits, paragraph, needed);
            for span in paragraph.descendants().filter(|node| {
                node.tag_name().namespace() == Some(TEXT)
                    && matches!(node.tag_name().name(), "span" | "a")
            }) {
                if let Some(style) = span.attribute_node((TEXT, "style-name")) {
                    needed.hidden_text.insert(style.value().to_string());
                    edits.replace(
                        style.range_value(),
                        escape(&format!("{HIDDEN_TEXT}{}", style.value())),
                    );
                }
            }
            // And what stands in no span, or in one without a style. Piece by
            // piece, and not all of it in one more span: the bullet in front
            // takes its colour from the first one there is.
            for piece in paragraph.children() {
                let styled = piece.attribute((TEXT, "style-name")).is_some();
                let note = matches!(piece.tag_name().name(), "bookmark" | "annotation");
                if styled || note || piece.range().is_empty() {
                    continue;
                }
                needed.hidden_text.insert(String::new());
                edits.insert(
                    piece.range().start,
                    format!("<text:span xmlns:text=\"{TEXT}\" text:style-name=\"{HIDDEN_TEXT}\">"),
                );
                edits.insert(piece.range().end, "</text:span>");
            }
        }
    }

    /// The bullet or the number in front of a paragraph is that of the item it
    /// is in.
    fn hide_label(&self, edits: &mut Edits, paragraph: Node, needed: &mut Needed) {
        let Some(item) = paragraph.parent().filter(|above| {
            above.tag_name().name() == "list-item"
                && above.first_element_child().map(|first| first.id()) == Some(paragraph.id())
        }) else {
            return;
        };
        let Some(style) = item
            .ancestors()
            .filter(|above| above.tag_name().name() == "list")
            .find_map(|list| list.attribute((TEXT, "style-name")))
        else {
            return;
        };
        needed.lists.insert(style.to_string());
        let without = escape(&format!("{NO_LABEL}{style}"));
        match item.attribute_node((TEXT, "style-override")) {
            Some(attribute) => edits.replace(attribute.range_value(), without),
            None => {
                let name = tag(self.source, item);
                edits.insert(
                    item.range().start + 1 + name.len(),
                    format!(" xmlns:text=\"{TEXT}\" text:style-override=\"{without}\""),
                );
            }
        }
    }

    fn hide_shape(&self, edits: &mut Edits, shape: Node, needed: &mut Needed) {
        // A frame's own style is what its text box is drawn with.
        for (namespace, family) in [(DRAW, "graphic"), (PRESENTATION, "presentation")] {
            if let Some(style) = shape.attribute_node((namespace, "style-name")) {
                needed
                    .bare_shapes
                    .insert((style.value().to_string(), family));
                edits.replace(
                    style.range_value(),
                    escape(&format!("{BARE_SHAPE}{}", style.value())),
                );
            }
        }
    }
}

fn ids<'a>(node: Node<'a, '_>) -> impl Iterator<Item = &'a str> {
    [(XML, "id"), (DRAW, "id"), (TEXT, "id")]
        .into_iter()
        .filter_map(move |name| node.attribute(name))
}

fn is_shape(node: Node) -> bool {
    node.is_element()
        && (node.tag_name().namespace() == Some(DRAW) || node.tag_name().name() == "scene")
        && node.tag_name().name() != "layer-set"
}

/// Whether the paragraphs in a shape are its own, and not those of a table or
/// of the members of a group.
fn has_own_text(shape: Node) -> bool {
    match shape.tag_name().name() {
        "custom-shape" | "rect" | "ellipse" | "circle" => true,
        "frame" => child(shape, "text-box").is_some(),
        _ => false,
    }
}

fn paragraphs<'d, 't>(shape: Node<'d, 't>) -> impl Iterator<Item = Node<'d, 't>> {
    shape.descendants().filter(|node| {
        node.tag_name().namespace() == Some(TEXT) && matches!(node.tag_name().name(), "p" | "h")
    })
}

/// The text of a paragraph. Several spaces are written as an element.
fn words(paragraph: Node) -> String {
    let mut line = String::new();
    for node in paragraph.descendants() {
        if node.is_text() {
            line.push_str(node.text().unwrap_or_default());
        } else if matches!(node.tag_name().name(), "s" | "tab" | "line-break") {
            line.push(' ');
        }
    }
    line
}

type Ids<'a> = HashMap<&'a str, (usize, Option<usize>)>;

fn read_node(node: Node, by_id: &Ids, inherited: Option<&Target>) -> Option<Timed> {
    let name = node.tag_name().name();
    let target = node
        .attribute((SMIL, "targetElement"))
        .and_then(|id| by_id.get(id))
        .map(|(shape, paragraph)| Target {
            shape: *shape,
            part: match (paragraph, node.attribute((ANIM, "sub-item"))) {
                (Some(paragraph), _) => Part::Paragraphs(*paragraph, *paragraph),
                (None, Some("background")) => Part::Background,
                (None, _) => Part::Whole,
            },
        })
        .or_else(|| inherited.cloned());
    // An `iterate` does its work letter by letter; here it is done to all of
    // them at once.
    if matches!(name, "par" | "seq" | "iterate") {
        let children: Vec<Timed> = node
            .children()
            .filter(Node::is_element)
            .filter_map(|node| read_node(node, by_id, target.as_ref()))
            .collect();
        return Some(timed(
            node,
            if name == "seq" {
                What::InTurn(children)
            } else {
                What::Together(children)
            },
        ));
    }
    let action = read_action(node)?;
    let mut leaf = timed(node, What::Act(target?, action));
    leaf.duration = Some(leaf.duration.unwrap_or(0.0));
    if name == "set" {
        leaf.duration = Some(0.0);
        leaf.hold = true;
    }
    Some(leaf)
}

fn timed(node: Node, what: What) -> Timed {
    let smil = |name: &str| node.attribute((SMIL, name));
    let share = |name| {
        smil(name)
            .and_then(|value| value.parse::<f64>().ok())
            .map_or(0.0, |value| value.clamp(0.0, 1.0))
    };
    let is_leaf = matches!(what, What::Act(..));
    let duration = smil("dur").and_then(seconds);
    let repeat = match (smil("repeatCount"), smil("repeatDur")) {
        (Some("indefinite"), _) | (_, Some("indefinite")) => f64::INFINITY,
        (Some(count), _) => count.parse().unwrap_or(1.0),
        (None, Some(whole)) => match (seconds(whole), duration) {
            (Some(whole), Some(length)) if length > 0.0 => whole / length,
            _ => 1.0,
        },
        _ => 1.0,
    };
    Timed {
        begin: smil("begin").and_then(seconds).unwrap_or(0.0),
        duration: if is_leaf {
            duration
        } else {
            duration.filter(|duration| *duration > 0.0)
        },
        repeat,
        and_back: smil("autoReverse") == Some("true"),
        accelerate: share("accelerate"),
        decelerate: share("decelerate"),
        hold: matches!(smil("fill"), Some("hold" | "freeze" | "transition")),
        what,
    }
}

/// A time in seconds; `None` for one that is not a number, such as `next`.
fn seconds(value: &str) -> Option<f64> {
    let value = value.trim();
    let (number, unit) = if let Some(number) = value.strip_suffix("ms") {
        (number, 0.001)
    } else if let Some(number) = value.strip_suffix("min") {
        (number, 60.0)
    } else if let Some(number) = value.strip_suffix('s') {
        (number, 1.0)
    } else if let Some(number) = value.strip_suffix('h') {
        (number, 3600.0)
    } else {
        (value, 1.0)
    };
    number
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .map(|number| (number * unit).clamp(0.0, 3600.0))
}

fn read_action(node: Node) -> Option<Action> {
    let smil = |name: &str| node.attribute((SMIL, name));
    let attribute_name = smil("attributeName").unwrap_or_default();
    match node.tag_name().name() {
        "set" => match attribute_name {
            "visibility" => Some(Action::Show(smil("to") != Some("hidden"))),
            name => Some(Action::Property {
                property: property(name)?,
                keys: vec![Key {
                    at: 0.0,
                    value: smil("to")?.to_string(),
                    formula: None,
                }],
            }),
        },
        "animate" => {
            let property = property(attribute_name)?;
            Some(Action::Property {
                property,
                keys: keys(node, property)?,
            })
        }
        "transitionFilter" => {
            let mode_out = smil("mode") == Some("out");
            Some(Action::Reveal {
                reveal: reveal(
                    smil("type").unwrap_or_default(),
                    smil("subtype").unwrap_or_default(),
                    smil("direction") == Some("reverse"),
                ),
                out: mode_out,
            })
        }
        "animateMotion" => {
            let points = path_points(node.attribute((SVG, "path"))?);
            (points.len() > 1).then_some(Action::Move(points))
        }
        "animateTransform" => {
            let pair = |value: &str| {
                let mut values = value.split([',', ' ']).filter(|value| !value.is_empty());
                let first: f64 = values.next()?.parse().ok()?;
                let second = values
                    .next()
                    .map_or(Some(first), |value| value.parse().ok())?;
                Some((first, second))
            };
            let (from, to, by) = (
                smil("from").and_then(pair),
                smil("to").and_then(pair),
                smil("by").and_then(pair),
            );
            match node.attribute((SVG, "type"))? {
                "rotate" => {
                    let from = from.map_or(0.0, |(angle, _)| angle);
                    by.map(|(angle, _)| angle)
                        .or_else(|| to.map(|(angle, _)| angle - from))
                        .map(Action::Turn)
                }
                "scale" => {
                    let from = from.unwrap_or((1.0, 1.0));
                    // Here `by` is what is added, not what it is multiplied by.
                    let to = to.or_else(|| by.map(|by| (from.0 + by.0, from.1 + by.1)))?;
                    Some(Action::Scale { from, to })
                }
                "translate" => {
                    let from = from.unwrap_or((0.0, 0.0));
                    let to = to.or_else(|| by.map(|by| (from.0 + by.0, from.1 + by.1)))?;
                    Some(Action::Move(vec![from, to]))
                }
                _ => None,
            }
        }
        // Colours, sounds and videos.
        _ => None,
    }
}

fn keys(node: Node, property: Property) -> Option<Vec<Key>> {
    let smil = |name: &str| node.attribute((SMIL, name));
    let formula = node
        .attribute((ANIM, "formula"))
        .filter(|formula| !formula.is_empty())
        .map(str::to_string);
    if let Some(values) = smil("values") {
        let values: Vec<&str> = values.split(';').collect();
        let times: Vec<f64> = smil("keyTimes")
            .unwrap_or_default()
            .split(';')
            .filter_map(|time| time.trim().parse().ok())
            .collect();
        let last = (values.len().max(2) - 1) as f64;
        return Some(
            values
                .iter()
                .enumerate()
                .map(|(index, value)| Key {
                    at: times
                        .get(index)
                        .copied()
                        .unwrap_or(index as f64 / last)
                        .clamp(0.0, 1.0),
                    value: value.trim().to_string(),
                    formula: formula.clone(),
                })
                .collect(),
        );
    }
    let own = match property {
        Property::X => "x",
        Property::Y => "y",
        Property::Width => "width",
        Property::Height => "height",
        Property::Rotation => "0",
        Property::Opacity => "1",
    };
    let from = smil("from").unwrap_or(own).to_string();
    let to = match (smil("to"), smil("by")) {
        (Some(to), _) => to.to_string(),
        (None, Some(by)) => format!("({from})+({by})"),
        (None, None) => return None,
    };
    Some(from_to(from, to))
}

fn property(name: &str) -> Option<Property> {
    match name {
        "x" => Some(Property::X),
        "y" => Some(Property::Y),
        "width" => Some(Property::Width),
        "height" => Some(Property::Height),
        "rotate" | "r" => Some(Property::Rotation),
        "opacity" => Some(Property::Opacity),
        _ => None,
    }
}

/// SMIL's names for a way of appearing.
fn reveal(kind: &str, subtype: &str, reversed: bool) -> Reveal {
    let turned = |side: Side| match (side, reversed) {
        (side, false) => side,
        (Side::Left, true) => Side::Right,
        (Side::Right, true) => Side::Left,
        (Side::Top, true) => Side::Bottom,
        (Side::Bottom, true) => Side::Top,
    };
    match kind {
        "barWipe" | "blindsWipe" | "slideWipe" | "pushWipe" | "waterfallWipe" => {
            Reveal::Wipe(turned(match subtype {
                "topToBottom" | "fromTop" | "horizontal" => Side::Top,
                "fromBottom" => Side::Bottom,
                "fromRight" => Side::Right,
                _ => Side::Left,
            }))
        }
        "barnDoorWipe" => {
            if subtype == "horizontal" {
                Reveal::SplitHorizontal
            } else {
                Reveal::SplitVertical
            }
        }
        "irisWipe" | "fourBoxWipe" | "boxWipe" => Reveal::Box,
        "ellipseWipe" | "pinWheelWipe" | "clockWipe" | "fanWipe" => Reveal::Circle,
        _ => Reveal::Fade,
    }
}

fn read_transition(page: Node, style: Option<Node>) -> Option<Turn> {
    // In the animations of the page, or — older, and still written beside
    // them — in its style.
    let node = page
        .descendants()
        .find(|node| {
            node.tag_name().name() == "transitionFilter"
                && node.attribute((SMIL, "targetElement")).is_none()
                && !node.ancestors().any(|above| {
                    above.attribute((PRESENTATION, "node-type")) == Some("main-sequence")
                })
        })
        .or_else(|| style.filter(|style| style.has_attribute((SMIL, "type"))))?;
    let smil = |name: &str| node.attribute((SMIL, name));
    let kind = smil("type")?;
    let subtype = smil("subtype").unwrap_or_default();
    let reversed = smil("direction") == Some("reverse");
    let speed = style.and_then(|style| style.attribute((PRESENTATION, "transition-speed")));
    let duration = smil("dur").and_then(seconds).unwrap_or(match speed {
        Some("slow") => 1.0,
        Some("fast") => 0.5,
        _ => 0.75,
    });
    let side = match subtype {
        "fromLeft" | "leftToRight" => Side::Left,
        "fromTop" | "topToBottom" => Side::Top,
        "fromBottom" => Side::Bottom,
        _ => Side::Right,
    };
    let kind = match kind {
        "" | "none" => return None,
        "pushWipe" => TurnKind::Push(side),
        "slideWipe" => TurnKind::Cover(side),
        "zoom" => TurnKind::Zoom,
        kind => TurnKind::Reveal(reveal(kind, subtype, reversed)),
    };
    Some(Turn { kind, duration })
}
