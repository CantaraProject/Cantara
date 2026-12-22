//! A font as a design names it: family, size, weight, outline and shadow.

use super::*;

/// Represents a font representation for an element in the presentation
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct FontRepresentation {
    /// The font family. If 'None', the web default will be displayed.
    pub font_family: Option<CssFontFamily>,

    /// The font size for normal paragraphs, song lyrics, etc.
    pub font_size: CssSize,

    /// Whether to show a shadow around the font
    pub shadow: bool,

    /// The height of the line (distance above and below)
    pub line_height: f64,

    /// The color of the font
    pub color: RGBA8,

    /// The horizontal alignment of the block
    pub horizontal_alignment: HorizontalAlign,

    /// How heavy the type is drawn, as a CSS font weight (100–900).
    #[serde(default = "default_font_weight")]
    pub weight: u16,

    /// Whether the type is slanted.
    ///
    /// A switch rather than a degree, unlike [`weight`](Self::weight): a face
    /// either has an italic or it does not, and where it does not the browser
    /// slants the upright one — which is the same thing every other program
    /// does with the same button.
    #[serde(default)]
    pub italic: bool,

    /// An outline drawn around the glyphs. Keeps light text readable on a busy
    /// background image without darkening the whole slide.
    #[serde(default)]
    pub outline: Option<FontOutline>,

    /// How the shadow is drawn when [`FontRepresentation::shadow`] is on.
    #[serde(default)]
    pub shadow_style: FontShadow,

    /// The language this block is for, as a language code such as `"de"`.
    ///
    /// Only meaningful for a complex presentation, where one slide shows the
    /// same passage in several languages: a row is drawn with the block
    /// carrying its language, and falls back to the main block when no block
    /// claims it. `None` means the block is not tied to a language.
    #[serde(default)]
    pub language: Option<String>,
}

/// An outline drawn around the glyphs of a [`FontRepresentation`].
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct FontOutline {
    pub color: RGBA8,
    /// The stroke width in pixels. Anything above roughly 3 starts to close up
    /// the counters of the letters.
    pub width: f64,
}

impl Default for FontOutline {
    fn default() -> Self {
        FontOutline {
            color: Rgba::new(0, 0, 0, 255),
            width: 1.0,
        }
    }
}

/// How a [`FontRepresentation`]'s shadow is drawn.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct FontShadow {
    pub color: RGBA8,
    pub offset_x: f64,
    pub offset_y: f64,
    pub blur: f64,
}

impl Default for FontShadow {
    fn default() -> Self {
        FontShadow {
            // A soft, slightly offset black shadow: enough to lift text off a
            // photograph without reading as an effect.
            color: Rgba::new(0, 0, 0, 180),
            offset_x: 2.0,
            offset_y: 2.0,
            blur: 6.0,
        }
    }
}

/// Regular weight — what type is drawn at unless the design says otherwise.
fn default_font_weight() -> u16 {
    400
}

/// The weight the bold switch turns type up to.
pub const BOLD_WEIGHT: u16 = 700;

/// From where up type reads as bold rather than merely a little heavier.
///
/// Semibold is included: a design set to 600 has a bold switch that says so,
/// which is less surprising than a switch that is off while the text on the
/// slide is plainly heavy.
const BOLD_THRESHOLD: u16 = 600;

impl FontRepresentation {
    /// Whether this block reads as bold.
    ///
    /// Derived from [`weight`](Self::weight) rather than kept beside it: two
    /// fields saying the same thing is two fields that can disagree, and the
    /// weight is the one a stylesheet is written from. The bold switch in the
    /// settings is a view of this and of [`set_bold`](Self::set_bold).
    pub fn is_bold(&self) -> bool {
        self.weight >= BOLD_THRESHOLD
    }

    /// Turns the weight up to bold, or back down to regular.
    ///
    /// Turning it off lands on regular even from light, which is the one place
    /// this loses something the weight list can say. The alternative —
    /// remembering what it was before — makes a switch whose off position
    /// depends on history, and there is a weight list right beside it for
    /// anyone who wants light.
    pub fn set_bold(&mut self, bold: bool) {
        self.weight = match bold {
            true => BOLD_WEIGHT,
            false => default_font_weight(),
        };
    }

    pub fn default_spoiler() -> Self {
        let mut default = Self::default();
        default
            .font_size
            .set_float(default.font_size.get_float() * 0.7);
        default
    }

    pub(super) fn default_meta() -> FontRepresentation {
        let mut default = Self::default();
        default
            .font_size
            .set_float(default.font_size.get_float() * 0.5);
        default
    }
}

impl Default for FontRepresentation {
    fn default() -> Self {
        FontRepresentation {
            font_family: None,
            font_size: CssSize::Pt(32.0),
            shadow: false,
            line_height: 1.2,
            color: Rgba::new(255, 255, 255, 255),
            horizontal_alignment: HorizontalAlign::default(),
            weight: default_font_weight(),
            italic: false,
            outline: None,
            shadow_style: FontShadow::default(),
            language: None,
        }
    }
}
