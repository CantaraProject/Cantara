//! This module contains structures for building CSS rules which can be used to build a CSS string.

use crate::logic::settings::{
    CssSize, FontOutline, FontRepresentation, FontShadow, HorizontalAlign, TopBottomLeftRight,
};
use rgb::{RGB8, RGBA8};
use serde::{Deserialize, Serialize};
use std::fmt::Display;

/// How much smaller than designed the type of a slide is drawn. `slide_fit.js`
/// sets it on the stage of a small screen; everywhere else it is missing.
pub const TYPE_SCALE: &str = "var(--slide-type-scale, 1)";

/// No type is made smaller than this many pixels to suit a small screen. The
/// meta line is a third of the size of the words in some designs, and could
/// not be read on a phone if it stayed so.
const SMALLEST_TYPE: f32 = 12.0;

/// A length that is multiplied by a factor from the page.
///
/// Only an absolute one. An `em` or a percentage follows the type it stands in,
/// which `presentation.css` has scaled already.
fn scaled_length(size: &CssSize, factor: &str) -> String {
    match size {
        CssSize::Px(_) | CssSize::Pt(_) => {
            format!("calc({} * {factor})", size.to_css_string())
        }
        _ => size.to_css_string(),
    }
}

/// The size of a font on a slide, smaller on a small screen.
fn scaled_type(size: &CssSize) -> String {
    let Some(pixels) = size.absolute_pixels() else {
        return size.to_css_string();
    };
    format!(
        "max({}, {}px)",
        scaled_length(size, TYPE_SCALE),
        pixels.min(SMALLEST_TYPE)
    )
}

/// A handler representing a CSS declaration of an object
#[derive(Debug, Clone, PartialEq)]
pub struct CssHandler {
    declarations: Vec<CssEntry>,
    important: bool,
}

impl CssHandler {
    pub fn new() -> Self {
        CssHandler {
            declarations: vec![],
            important: false,
        }
    }

    fn push(&mut self, key: String, value: CssValue) {
        self.declarations.push(CssEntry {
            key,
            value,
            important_flag: self.important,
        })
    }

    /// Extends the CssHandler with the CSS Value from another one.
    pub fn extend(&mut self, other: &CssHandler) {
        for entry in other.declarations.clone() {
            self.push(entry.key, entry.value);
        }
    }

    /// Sets the important flag of the handler.
    /// If set to true, any following CSS entries will have the important flag
    pub fn set_important(&mut self, important: bool) {
        self.important = important;
    }

    pub fn background_color(&mut self, color: RGB8) {
        self.push("background-color".to_string(), CssValue::Rgb(color))
    }

    /// The margins of a stage, which `slide_fit.js` narrows on a small screen.
    pub fn stage_padding(&mut self, padding: &TopBottomLeftRight) {
        for (side, size, factor) in [
            ("left", &padding.left, "var(--slide-margin-x, 1)"),
            ("right", &padding.right, "var(--slide-margin-x, 1)"),
            ("top", &padding.top, "var(--slide-margin-y, 1)"),
            ("bottom", &padding.bottom, "var(--slide-margin-y, 1)"),
        ] {
            let length = match size {
                CssSize::Null => size.to_css_string(),
                // Percentages too: nothing else has scaled those.
                _ => format!("calc({} * {factor})", size.to_css_string()),
            };
            self.push(format!("padding-{side}"), CssValue::String(length));
        }
    }

    /// The size of the words of a design, for `slide_fit.js` to work from.
    pub fn stage_type_size(&mut self, size: &CssSize) {
        // Relative to the page, whose type is 16 pixels unless somebody has
        // set it otherwise.
        let pixels = size.absolute_pixels().unwrap_or(match size {
            CssSize::Em(value) => value * 16.0,
            CssSize::Percentage(value) => value * 0.16,
            _ => 0.0,
        });
        self.push(
            "--slide-type-size".to_string(),
            CssValue::String(format!("{pixels}")),
        );
    }

    pub fn color(&mut self, color: RGBA8) {
        self.push("color".to_string(), CssValue::Rgba(color))
    }

    pub fn font_size(&mut self, size: CssSize) {
        self.push(
            "font-size".to_string(),
            CssValue::String(scaled_type(&size)),
        )
    }

    pub fn text_align(&mut self, align: HorizontalAlign) {
        self.push("text-align".to_string(), CssValue::HorizontalAlign(align))
    }

    pub fn background_image(&mut self, url: &str) {
        self.push(
            "background-image".to_string(),
            CssValue::Url(url.to_string()),
        )
    }

    pub fn background_image_none(&mut self) {
        self.push(
            "background-image".to_string(),
            CssValue::String("none".to_string()),
        )
    }

    pub fn background_size(&mut self, content: &str) {
        self.push(
            "background-size".to_string(),
            CssValue::String(content.to_string()),
        )
    }

    pub fn background_position(&mut self, content: &str) {
        self.push(
            "background-position".to_string(),
            CssValue::String(content.to_string()),
        )
    }

    pub fn background_repeat(&mut self, content: &str) {
        self.push(
            "background-repeat".to_string(),
            CssValue::String(content.to_string()),
        )
    }

    pub fn opacity(&mut self, opacity: f32) {
        let opacity = opacity.clamp(0.0, 1.0);

        self.push("opacity".to_string(), CssValue::Float(opacity))
    }

    pub fn z_index(&mut self, index: i32) {
        self.push("z-index".to_string(), CssValue::Int(index))
    }

    pub fn place_items(&mut self, place_items: PlaceItems) {
        self.push("place-items".to_string(), CssValue::PlaceItems(place_items))
    }

    pub fn font_family(&mut self, font_family: CssFontFamily) {
        self.push("font-family".to_string(), CssValue::FontFamily(font_family))
    }

    pub fn line_height(&mut self, line_height: f32) {
        self.push("line-height".to_string(), CssValue::Float(line_height))
    }

    pub fn margin_top(&mut self, size: CssSize) {
        self.push(
            "margin-top".to_string(),
            CssValue::String(scaled_length(&size, TYPE_SCALE)),
        )
    }

    pub fn min_height(&mut self, min_height: CssSize) {
        self.push(
            "min-height".to_string(),
            CssValue::String(scaled_length(&min_height, TYPE_SCALE)),
        )
    }

    pub fn hyphens(&mut self, value: &str) {
        self.push("hyphens".to_string(), CssValue::String(value.to_string()))
    }

    /// How heavy the type is drawn, as a CSS font weight.
    pub fn font_weight(&mut self, weight: u16) {
        self.push(
            "font-weight".to_string(),
            CssValue::String(weight.to_string()),
        )
    }

    /// Whether the type is slanted.
    ///
    /// Written out either way rather than only when it is on: these
    /// declarations are also handed to a viewer's browser and merged into
    /// whatever the page already had, so leaving it out would mean "keep
    /// whatever was there" rather than "upright".
    pub fn font_style(&mut self, italic: bool) {
        self.push(
            "font-style".to_string(),
            CssValue::String(match italic {
                true => "italic".to_string(),
                false => "normal".to_string(),
            }),
        )
    }

    /// An outline around the glyphs.
    ///
    /// `paint-order` goes with it: without it the stroke is drawn on top of the
    /// fill and eats into the letterforms from the inside, which thins the text
    /// instead of outlining it.
    pub fn text_stroke(&mut self, width: f64, color: RGBA8) {
        self.push(
            "-webkit-text-stroke".to_string(),
            CssValue::String(format!(
                "{}px rgba({}, {}, {}, {})",
                width,
                color.r,
                color.g,
                color.b,
                color.a as f32 / 255.0
            )),
        );
        self.push(
            "paint-order".to_string(),
            CssValue::String("stroke fill".to_string()),
        );
    }

    /// An outline around the glyphs and a drop shadow behind them.
    ///
    /// The outline is a ring of hard shadows here and not a stroke: WebKitGTK,
    /// the engine of the Linux build, draws no `text-shadow` at all on text
    /// with a `paint-order`, and a stroke needs one (see [`Self::text_stroke`]).
    ///
    /// The stroke is turned off by name because it inherits, and the text
    /// around this may have one.
    pub fn outline_and_shadow(&mut self, outline: FontOutline, shadow: FontShadow) {
        // Half of a stroke lies outside the glyph, which is the half that shows.
        let radius = outline.width / 2.0;
        // A copy for every half pixel of the way around, so that the ring has
        // no gaps and its edge no steps.
        let copies = (radius * 4.0 * std::f64::consts::PI)
            .ceil()
            .clamp(8.0, 64.0) as u32;

        let mut layers: Vec<String> = (0..copies)
            .map(|copy| {
                let angle = std::f64::consts::TAU * f64::from(copy) / f64::from(copies);
                format!(
                    "{:.2}px {:.2}px 0 {}",
                    radius * angle.cos(),
                    radius * angle.sin(),
                    CssValue::Rgba(outline.color)
                )
            })
            .collect();
        // Last, because the first layer is the one on top.
        layers.push(format!(
            "{}px {}px {}px {}",
            shadow.offset_x,
            shadow.offset_y,
            shadow.blur,
            CssValue::Rgba(shadow.color)
        ));

        self.push(
            "-webkit-text-stroke".to_string(),
            CssValue::String("0".to_string()),
        );
        self.push(
            "text-shadow".to_string(),
            CssValue::String(layers.join(", ")),
        );
    }

    /// A drop shadow behind the text.
    pub fn text_shadow(&mut self, offset_x: f64, offset_y: f64, blur: f64, color: RGBA8) {
        self.push(
            "text-shadow".to_string(),
            CssValue::String(format!(
                "{}px {}px {}px rgba({}, {}, {}, {})",
                offset_x,
                offset_y,
                blur,
                color.r,
                color.g,
                color.b,
                color.a as f32 / 255.0
            )),
        );
    }
}

impl Display for CssHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for entry in &self.declarations {
            write!(f, "{entry}")?;
        }
        Ok(())
    }
}

/// Represents a single CssEntry
#[derive(Debug, Clone, PartialEq)]
pub struct CssEntry {
    pub key: String,
    pub value: CssValue,
    pub important_flag: bool,
}

impl Display for CssEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{}{};",
            self.key,
            self.value,
            match self.important_flag {
                true => "!important",
                false => "",
            }
        )
    }
}

/// Any Css Value
#[derive(Debug, Clone, PartialEq)]
pub enum CssValue {
    String(String),
    Rgb(RGB8),
    Rgba(RGBA8),
    Url(String),
    Int(i32),
    Float(f32),
    HorizontalAlign(HorizontalAlign),
    PlaceItems(PlaceItems),
    FontFamily(CssFontFamily),
}

impl Display for CssValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CssValue::String(s) => write!(f, "{s}"),
            CssValue::Rgb(rgb) => write!(f, "rgb({}, {}, {})", rgb.r, rgb.g, rgb.b),
            CssValue::Rgba(rgba) => {
                // CSS counts the opacity from 0 to 1.
                let alpha = f32::from(rgba.a) / 255.0;
                write!(f, "rgba({}, {}, {}, {alpha})", rgba.r, rgba.g, rgba.b)
            }
            CssValue::Url(s) => write!(f, "url('{s}')"),
            CssValue::Int(i) => write!(f, "{i}"),
            CssValue::Float(float) => write!(f, "{float}"),
            CssValue::HorizontalAlign(align) => write!(f, "{}", align.to_css_string()),
            CssValue::PlaceItems(place_items) => write!(f, "{place_items}"),
            CssValue::FontFamily(font_family) => write!(f, "{}", font_family.to_css_string()),
        }
    }
}

impl CssHandler {
    /// The declarations of a font, optionally without its colour.
    ///
    /// Leaving the colour out lets the text follow whatever surrounds it. That
    /// matters outside a presentation: a slide font is normally white, which is
    /// invisible on an ordinary page.
    pub fn from_font(font: FontRepresentation, include_color: bool) -> CssHandler {
        let mut css_handler = CssHandler::from(font);
        if !include_color {
            css_handler
                .declarations
                .retain(|entry| entry.key != "color");
        }
        css_handler
    }
}

impl From<FontRepresentation> for CssHandler {
    fn from(font: FontRepresentation) -> CssHandler {
        let mut css_handler = CssHandler::new();

        css_handler.font_family(font.font_family.unwrap_or_default());
        css_handler.font_size(font.font_size);
        css_handler.line_height(font.line_height as f32);
        css_handler.color(font.color);
        css_handler.text_align(font.horizontal_alignment);
        css_handler.font_weight(font.weight);
        css_handler.font_style(font.italic);
        if font.horizontal_alignment == HorizontalAlign::JustifyWithHyphenation {
            // The renderer has marked where the words may be divided; see
            // `logic::language`. `auto` would add the web view's own ideas.
            css_handler.hyphens("manual");
        }

        // The flag used to be carried in the settings without ever reaching the
        // stylesheet, so turning the shadow on did nothing.
        let shadow = font.shadow.then_some(font.shadow_style);
        match (font.outline, shadow) {
            // The copies of the ring lie on top of each other, so a translucent
            // outline would come out solid. It stays a stroke.
            (Some(outline), Some(shadow)) if outline.color.a == u8::MAX => {
                css_handler.outline_and_shadow(outline, shadow);
            }
            (outline, shadow) => {
                if let Some(outline) = outline {
                    css_handler.text_stroke(outline.width, outline.color);
                }
                if let Some(shadow) = shadow {
                    css_handler.text_shadow(
                        shadow.offset_x,
                        shadow.offset_y,
                        shadow.blur,
                        shadow.color,
                    );
                }
            }
        }

        css_handler
    }
}

/// The `place-items` values the presentation uses.
///
/// The shared `Stretch` is not a naming accident: these are the CSS values
/// themselves, and the second word of `place-items` is `stretch` in each of
/// them.
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, PartialEq)]
pub enum PlaceItems {
    StartStretch,
    CenterStretch,
    EndStretch,
}

impl Display for PlaceItems {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                PlaceItems::StartStretch => "start stretch",
                PlaceItems::CenterStretch => "center stretch",
                PlaceItems::EndStretch => "end stretch",
            }
        )
    }
}

/// A trait which allows the conversion of an object to a CSS string
pub trait CssString {
    fn to_css_string(&self) -> String;
}

/// An item representing a CSS font family entry
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct CssFontFamily {
    pub family: Option<String>,
    pub genereric_family: GenericFontFamily,
}

impl Default for CssFontFamily {
    fn default() -> Self {
        CssFontFamily::without_family()
    }
}

impl CssFontFamily {
    /// Create the [CssFontFamily] with the builder pattern
    pub fn with_family(family: String) -> Self {
        Self {
            family: Some(family),
            genereric_family: GenericFontFamily::default(),
        }
    }

    /// Create the [CssFontFamily] with the builder pattern
    pub fn without_family() -> Self {
        CssFontFamily {
            family: None,
            genereric_family: GenericFontFamily::SansSerif,
        }
    }
}

impl CssString for CssFontFamily {
    fn to_css_string(&self) -> String {
        match &self.family {
            Some(family_name) => {
                format!("{}, {}", family_name, self.genereric_family.to_css_string())
            }
            None => self.genereric_family.to_css_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default, Debug)]
pub enum GenericFontFamily {
    Serif,
    #[default]
    SansSerif,
    Monospace,
    Cursive,
    Fantasy,
    SystemUi,
    Inherit,
}

impl CssString for GenericFontFamily {
    fn to_css_string(&self) -> String {
        match self {
            GenericFontFamily::Serif => "serif".to_string(),
            GenericFontFamily::SansSerif => "sans-serif".to_string(),
            GenericFontFamily::Monospace => "monospace".to_string(),
            GenericFontFamily::Cursive => "cursive".to_string(),
            GenericFontFamily::Fantasy => "fantasy".to_string(),
            GenericFontFamily::SystemUi => "system-ui".to_string(),
            GenericFontFamily::Inherit => "inherit".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_css_handler() {
        let mut handler = CssHandler::new();
        handler.background_color(RGB8::new(100, 100, 100));
        handler.set_important(true);
        handler.color(RGBA8::new(255, 255, 255, 255));
        handler.set_important(false);
        handler.stage_padding(&TopBottomLeftRight::default());

        assert_eq!(
            handler.to_string().as_str(),
            "background-color:rgb(100, 100, 100);color:rgba(255, 255, 255, 1)!important;padding-left:0;padding-right:0;padding-top:0;padding-bottom:0;"
        );
    }

    /// WebKitGTK draws no shadow on text with a `paint-order`, so the two
    /// together must not ask for one.
    #[test]
    fn an_outline_does_not_cost_the_shadow() {
        let font = FontRepresentation {
            outline: Some(FontOutline::default()),
            shadow: true,
            ..FontRepresentation::default()
        };
        let css = CssHandler::from(font).to_string();

        assert!(!css.contains("paint-order"), "got: {css}");
        assert!(css.contains("-webkit-text-stroke:0;"), "got: {css}");
        assert!(
            css.contains("0.50px 0.00px 0 rgba(0, 0, 0, 1)"),
            "the outline, got: {css}"
        );
        assert!(
            css.contains(", 2px 2px 6px rgba("),
            "the shadow, got: {css}"
        );
    }

    /// Without a shadow there is nothing to lose, and a stroke is the cheaper
    /// and the more exact outline.
    #[test]
    fn an_outline_alone_is_a_stroke() {
        let font = FontRepresentation {
            outline: Some(FontOutline::default()),
            shadow: false,
            ..FontRepresentation::default()
        };
        let css = CssHandler::from(font).to_string();

        assert!(css.contains("-webkit-text-stroke:1px"), "got: {css}");
        assert!(css.contains("paint-order:stroke fill"), "got: {css}");
        assert!(!css.contains("text-shadow"), "got: {css}");
    }

    /// Type and margins follow the screen; what the page has no say in stays.
    #[test]
    fn absolute_lengths_follow_the_screen() {
        assert_eq!(
            scaled_type(&CssSize::Pt(42.0)),
            "max(calc(42pt * var(--slide-type-scale, 1)), 12px)"
        );
        // Small already, and not made larger.
        assert!(scaled_type(&CssSize::Px(8.0)).ends_with(", 8px)"));
        assert_eq!(scaled_type(&CssSize::Em(2.0)), "2em");
        // `calc(0 * 1)` is a number and no length.
        assert_eq!(scaled_length(&CssSize::Null, TYPE_SCALE), "0");

        let mut stage = CssHandler::new();
        stage.stage_padding(&TopBottomLeftRight {
            left: CssSize::Px(96.0),
            top: CssSize::Percentage(5.0),
            ..TopBottomLeftRight::default()
        });
        assert_eq!(
            stage.to_string(),
            "padding-left:calc(96px * var(--slide-margin-x, 1));padding-right:0;\
             padding-top:calc(5% * var(--slide-margin-y, 1));padding-bottom:0;"
        );
    }

    #[test]
    fn test_empty_handler_css() {
        let handler = CssHandler::new();
        assert_eq!(handler.to_string().as_str(), "");
    }
}

#[cfg(test)]
mod font_color_tests {
    use super::*;
    use crate::logic::settings::FontRepresentation;

    /// A presentation font is white, because slides are dark. Drawn on an
    /// ordinary page that is invisible, so the detail view asks for the colour
    /// to be left out and lets `currentColor` decide.
    #[test]
    fn test_the_colour_can_be_left_out() {
        let font = FontRepresentation::default();

        let with_color = CssHandler::from_font(font.clone(), true).to_string();
        let without_color = CssHandler::from_font(font, false).to_string();

        assert!(with_color.contains("color:"), "got {with_color:?}");
        assert!(
            !without_color.contains("color:"),
            "the colour still forces itself on the page: {without_color:?}"
        );
    }

    /// Only the colour goes; everything else about the font has to survive.
    #[test]
    fn test_nothing_else_is_lost() {
        let font = FontRepresentation {
            font_size: CssSize::Pt(19.0),
            weight: 700,
            ..FontRepresentation::default()
        };

        let style = CssHandler::from_font(font, false).to_string();

        assert!(style.contains("font-size"), "got {style:?}");
        assert!(style.contains("font-weight"), "got {style:?}");
        assert!(style.contains("line-height"), "got {style:?}");
    }

    /// A design that asks for slanted type has to get it. This used to be the
    /// bug the shadow had: the flag was in the settings and never reached the
    /// stylesheet.
    #[test]
    fn test_italic_reaches_the_stylesheet() {
        let upright = FontRepresentation::default();
        let slanted = FontRepresentation {
            italic: true,
            ..FontRepresentation::default()
        };

        assert!(
            CssHandler::from(slanted)
                .to_string()
                .contains("font-style:italic"),
            "a design asking for italic did not get it"
        );
        // And "upright" is said out loud rather than left unsaid: these
        // declarations are merged into a page that may already be slanting
        // something, and silence there means "leave it as it is".
        assert!(
            CssHandler::from(upright)
                .to_string()
                .contains("font-style:normal"),
            "upright type was left to whatever the page had"
        );
    }

    /// Transparent would have been the obvious shortcut and the wrong one: the
    /// staff is drawn in `currentColor`, so a transparent colour hides it.
    #[test]
    fn test_leaving_it_out_is_not_the_same_as_transparent() {
        let font = FontRepresentation::default();

        let omitted = CssHandler::from_font(font, false).to_string();

        assert!(!omitted.contains("rgba"), "got {omitted:?}");
        assert!(!omitted.contains("transparent"), "got {omitted:?}");
    }
}
