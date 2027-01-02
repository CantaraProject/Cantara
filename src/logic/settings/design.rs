//! Presentation designs and slide divisions: how a slide looks and how a song
//! is cut into slides.

use super::*;

/// A configured Presentation Design which is used both for creating the presentation slides as well as for rendering them.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct PresentationDesign {
    /// A name which helps to identify the design
    pub name: String,

    /// A description (can be empty)
    pub description: String,

    /// Presentation Design settings for that PresentationDesign
    pub presentation_design_settings: PresentationDesignSettings,

    /// What a later Cantara has to say here. See [`crate::logic::unknown`].
    #[serde(flatten)]
    pub unknown: crate::logic::unknown::Unknown,
}

impl Default for PresentationDesign {
    fn default() -> Self {
        PresentationDesign {
            name: "Default".to_string(),
            description: "".to_string(),
            presentation_design_settings: PresentationDesignSettings::default(),
            unknown: Default::default(),
        }
    }
}

impl PresentationDesign {
    /// The design without what this version does not know of it.
    ///
    /// For a presentation, which is not written back anywhere, but is sent to
    /// others, with the files it names: nothing the user has never been shown
    /// belongs in there.
    pub fn without_unknown(mut self) -> Self {
        self.unknown.clear();
        if let Some(template) = self.presentation_design_settings.template_mut() {
            template.unknown.clear();
        }
        if let PresentationDesignSettings::Monitor(monitor) = &mut self.presentation_design_settings
        {
            monitor.unknown.clear();
        }
        self
    }
}

/// A slide division the user maintains, under a name.
///
/// [`SlideSettings`] says how a song is broken into slides, and is compared to
/// tell whether two of them do the same. What it has no room for is what the *user* needs to tell one of
/// them from another in a list — so the name and the description are added
/// here rather than there.
///
/// The division itself is flattened into the same JSON object, which is what
/// keeps a settings file written before this existed readable: the two new
/// fields are simply absent and default to empty.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct SongSlideSettings {
    /// What the user calls it. Empty for a division that has never been named
    /// — the views then fall back to its position in the list.
    #[serde(default)]
    pub name: String,

    /// What it is for, in the user's own words.
    #[serde(default)]
    pub description: String,

    /// The division itself, as the slides are made by it.
    #[serde(flatten)]
    pub settings: SlideSettings,
}

impl SongSlideSettings {
    /// The name to show for the division at `index`.
    ///
    /// A division that has never been named is called by its position, which
    /// is what the list showed before names existed.
    pub fn display_name(&self, index: usize) -> String {
        match self.name.trim().is_empty() {
            true => format!("{} {}", t!("settings.slide_settings"), index + 1),
            false => self.name.clone(),
        }
    }
}

impl From<SlideSettings> for SongSlideSettings {
    fn from(settings: SlideSettings) -> Self {
        SongSlideSettings {
            name: String::new(),
            description: String::new(),
            settings,
        }
    }
}

/// This enum describes the general design of the presentation (background color, font-colors etc.).
/// It can be configured via a Template or imputed by direct HTML/CSS
///
/// The two variants differ a lot in size, and that is left as it is: a design
/// exists once per configured design — a handful per installation, never a
/// collection worth the indirection — and the template is read on every frame
/// the presentation renders.
#[allow(clippy::large_enum_variant)]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum PresentationDesignSettings {
    /// Describe the design via a template set up in Cantara
    Template(PresentationDesignTemplate),

    /// Manually specified template with HTML/CSS/Javascript (not implemented yet)
    Custom(String),

    /// Describes a *monitor view* — the screen the people making the service
    /// happen are looking at, rather than the one the congregation is.
    ///
    /// See `docs/specs/0003-add-monitor-view.md`.
    Monitor(MonitorDesign),
}

/// Which kind of view a presentation design describes.
///
/// The choice the editor offers under "Darstellungsart": what the design is
/// *for*, before anything about how it looks. Two kinds rather than a flag
/// because a third is imaginable — and because "not a monitor" is not a good
/// name for what an audience view is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DesignKind {
    /// What the congregation sees. Everything Cantara did before monitor
    /// views existed.
    #[default]
    Audience,

    /// What the people making the service happen see.
    Monitor,
}

impl DesignKind {
    /// Both kinds, in the order the editor offers them.
    ///
    /// The audience view first: it is what nearly every design is, and what a
    /// new one should be.
    pub const ALL: [DesignKind; 2] = [DesignKind::Audience, DesignKind::Monitor];

    /// The translation key for what this kind is called.
    ///
    /// The key rather than the text, so that the logic stays out of the
    /// interface's business — the caller has the user's language.
    pub fn label_key(self) -> &'static str {
        match self {
            DesignKind::Audience => "settings.design_kind_audience",
            DesignKind::Monitor => "settings.design_kind_monitor",
        }
    }

    /// A stable name for this kind, for a `<select>` to hand back.
    ///
    /// Not the translated label: a form sends back the value it was given, and
    /// matching on translated text would break the moment somebody switched
    /// language mid-edit.
    pub fn value(self) -> &'static str {
        match self {
            DesignKind::Audience => "audience",
            DesignKind::Monitor => "monitor",
        }
    }

    /// Reads back what [`value`](Self::value) wrote.
    ///
    /// Anything unrecognised is the audience view: a selector that has somehow
    /// sent something else should not be able to turn a design into a monitor
    /// one by accident.
    pub fn from_value(value: &str) -> DesignKind {
        match value {
            "monitor" => DesignKind::Monitor,
            _ => DesignKind::Audience,
        }
    }
}

impl Default for PresentationDesignSettings {
    fn default() -> Self {
        PresentationDesignSettings::Template(PresentationDesignTemplate::default())
    }
}

impl PresentationDesignSettings {
    /// The look of this design — fonts, colours, padding — whatever kind of
    /// view it describes.
    ///
    /// A monitor design carries the same template as an audience design, by
    /// decision 1 of the spec, and almost everything that reaches for one
    /// wants it for that reason: to lay out text, to carry a font into an
    /// export, to draw a preview. Those places ask here rather than matching
    /// on the variant, so that adding a kind of design does not mean editing
    /// every one of them — and so that a monitor design's fonts travel with it
    /// through the export exactly as an audience design's do.
    ///
    /// `None` only for [`Custom`](Self::Custom), which is a string of HTML and
    /// has no template to give. That variant is still not implemented.
    pub fn template(&self) -> Option<&PresentationDesignTemplate> {
        match self {
            PresentationDesignSettings::Template(template) => Some(template),
            PresentationDesignSettings::Monitor(monitor) => Some(&monitor.base),
            PresentationDesignSettings::Custom(_) => None,
        }
    }

    /// The same, to be written to.
    pub fn template_mut(&mut self) -> Option<&mut PresentationDesignTemplate> {
        match self {
            PresentationDesignSettings::Template(template) => Some(template),
            PresentationDesignSettings::Monitor(monitor) => Some(&mut monitor.base),
            PresentationDesignSettings::Custom(_) => None,
        }
    }

    /// Which kind of view this design describes.
    ///
    /// [`Custom`](Self::Custom) answers [`DesignKind::Audience`]: it is a page
    /// of HTML meant for the congregation, and it is still not implemented.
    pub fn kind(&self) -> DesignKind {
        match self {
            PresentationDesignSettings::Monitor(_) => DesignKind::Monitor,
            _ => DesignKind::Audience,
        }
    }

    /// The same design, describing the other kind of view.
    ///
    /// The look is carried across — fonts, colours, padding — which is the
    /// whole point of decision 1 of the spec: somebody who has spent time on a
    /// design and then decides it belongs on a stage monitor should not have
    /// to set it up again. Switching back and forth is therefore lossless for
    /// everything the two kinds share.
    ///
    /// What does not survive is what only one kind has: turning a monitor
    /// design into an audience design forgets its layout and its widgets, and
    /// turning one back gives it the default layout and no widgets. There is
    /// nowhere to keep them, and the alternative — a design quietly carrying
    /// the settings of a kind it no longer is — is worse than losing two
    /// choices the user can see they have lost.
    ///
    /// Returns `self` unchanged when it is already that kind, so that the
    /// selector writing on every change costs nothing and cannot destroy a
    /// layout by being clicked on the value it already has.
    pub fn into_kind(self, kind: DesignKind) -> PresentationDesignSettings {
        if self.kind() == kind {
            return self;
        }

        // Not `template()` — this consumes the design, and taking the template
        // by value is what makes the carry-across free rather than a clone of
        // every font in it.
        let template = match self {
            PresentationDesignSettings::Template(template) => template,
            PresentationDesignSettings::Monitor(monitor) => monitor.base,
            // A hand-written HTML design has no template to carry, so the
            // design it becomes starts from the defaults.
            PresentationDesignSettings::Custom(_) => PresentationDesignTemplate::default(),
        };

        match kind {
            DesignKind::Audience => PresentationDesignSettings::Template(template),
            DesignKind::Monitor => PresentationDesignSettings::Monitor(MonitorDesign {
                base: template,
                ..MonitorDesign::default()
            }),
        }
    }

    /// The monitor design this describes, if it describes one.
    ///
    /// What tells the two kinds of view apart at the point of drawing: a
    /// design that answers `None` here is an audience design and is drawn the
    /// way Cantara has always drawn one.
    pub fn monitor(&self) -> Option<&MonitorDesign> {
        match self {
            PresentationDesignSettings::Monitor(monitor) => Some(monitor),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct PresentationDesignTemplate {
    /// The font configuration for all kinds of contents
    pub fonts: Vec<FontRepresentation>,

    /// The index of the font configuration for default headlines
    pub(super) headline_index: Option<u16>,

    /// The index of the font configuration for default spoilers
    pub spoiler_index: Option<u16>,

    /// The index of the font configuration for default meta-block
    pub meta_index: Option<u16>,

    /// The vertical alignment of the content
    pub vertical_alignment: VerticalAlign,

    /// The factor for the font size of the spoiler content relative to the main content font size
    pub spoiler_content_fontsize_factor: f64,

    /// The background color of the presentation
    pub background_color: RGB8,

    /// The background color transparancy towards an image (0-255)
    pub background_transparency: u8,

    /// The padding of the presentation (top, bottom, left, right)
    pub padding: TopBottomLeftRight,

    /// An optional background picture
    pub background_image: Option<ImageSourceFile>,

    /// The distance between the main content and the spoiler content.
    ///
    /// Also used between the title and its meta line, so a design only has to
    /// state one "distance between the two blocks of a slide".
    pub main_content_spoiler_content_padding: CssSize,

    /// How the notation block is drawn.
    #[serde(default)]
    pub notation: NotationSettings,

    /// Whether the title on a title slide is set in bold.
    ///
    /// Kept apart from the headline block's weight so that turning it on does
    /// not also thicken the body text — by default both are the same block.
    #[serde(default)]
    pub title_bold: bool,

    /// The box behind the words, if the design has one.
    #[serde(default)]
    pub content_box: Option<ContentBox>,

    /// Whether a line that has to wrap is divided into parts of about the
    /// same length, instead of leaving one word alone on the second.
    #[serde(default)]
    pub balance_lines: bool,

    /// What a later Cantara has to say here. See [`crate::logic::unknown`].
    #[serde(flatten)]
    pub unknown: crate::logic::unknown::Unknown,
}

/// A box behind the words, which keeps them readable on a restless picture
/// without darkening all of it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ContentBox {
    /// Its colour, and in the alpha channel how much of the picture it hides.
    pub color: RGBA8,
    /// How round its corners are, in pixels of the presentation.
    pub corner_radius: f64,
    /// The room between its edge and the words, in pixels of the presentation.
    pub padding: f64,
    /// Whether it always spans the whole content width. If not, it is as wide
    /// as the words, and a different width on every slide.
    pub full_width: bool,
}

impl Default for ContentBox {
    fn default() -> Self {
        ContentBox {
            color: Rgba::new(0, 0, 0, 140),
            corner_radius: 24.0,
            padding: 32.0,
            full_width: false,
        }
    }
}

impl ContentBox {
    /// How much of the picture it hides, in percent.
    pub fn opacity_percent(&self) -> f64 {
        (f64::from(self.color.a) / 2.55).round()
    }

    pub fn set_opacity_percent(&mut self, percent: f64) {
        self.color.a = (percent.clamp(0.0, 100.0) * 2.55).round() as u8;
    }
}

/// How the notation block of a complex slide is drawn.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct NotationSettings {
    /// The width of the staff as a percentage of the content width.
    ///
    /// At 100 the staff spans exactly the same box as the text blocks around
    /// it, so the two line up on the left and right edges.
    pub width_percent: f64,

    /// Where a staff narrower than the content sits.
    pub horizontal_alignment: HorizontalAlign,

    /// The height of one staff line, as a multiple of the engraver's default.
    ///
    /// Reads like the `line_height` of a text block: 1.0 is normal spacing,
    /// larger values open the systems up.
    pub staff_line_height: f64,

    /// The size of the words printed under the notes.
    pub font_size: CssSize,

    /// How large the notes are, as a multiple of the engraver's own size.
    ///
    /// The engraver draws them at one size whatever the screen, and fills a
    /// wide one by pulling them apart.
    #[serde(default = "engraved_size")]
    pub scale: f64,

    /// Whether the staff stops growing at the width up to which its notes
    /// still read as one line — see
    /// [`READABLE_STAFF_WIDTH`](Self::READABLE_STAFF_WIDTH).
    #[serde(default)]
    pub limit_width: bool,
}

fn engraved_size() -> f64 {
    1.0
}

impl NotationSettings {
    /// The width in pixels up to which notes of the engraver's own size stay
    /// close enough together: a phrase of three or four bars.
    pub const READABLE_STAFF_WIDTH: f64 = 900.0;

    /// The width in pixels at which a staff stops growing, if it does. Larger
    /// notes may take more room before they are too far apart.
    pub fn widest_staff(&self) -> Option<f64> {
        self.limit_width
            .then(|| Self::READABLE_STAFF_WIDTH * self.usable_scale())
    }

    /// [`scale`](Self::scale), within what can be drawn.
    pub fn usable_scale(&self) -> f64 {
        if self.scale.is_finite() {
            self.scale.clamp(0.5, 4.0)
        } else {
            1.0
        }
    }
}

impl Default for NotationSettings {
    fn default() -> Self {
        NotationSettings {
            width_percent: 100.0,
            horizontal_alignment: HorizontalAlign::Centered,
            staff_line_height: 1.0,
            // Matches the default spoiler size, which is what the notation
            // lyrics were drawn at before this became configurable.
            font_size: CssSize::Pt(22.4),
            scale: engraved_size(),
            limit_width: false,
        }
    }
}

impl PresentationDesignTemplate {
    /// Returns the background color as a hexadecimal string
    /// for example, pure black would equal to #000000
    pub fn get_background_color_as_hex_string(&self) -> String {
        rgb_to_hex_string(&self.background_color)
    }

    /// Set the background color from a hex str if the hex string is valid.
    /// Returns `Ok(())` if the setting was successfully and `Err(())` if the validation of the string failed.
    pub fn set_background_color_from_hex_str(&mut self, hex_string: &str) -> Result<(), ()> {
        match hex_string_to_rgb(hex_string) {
            Some(rgb) => {
                self.background_color = rgb;
                Ok(())
            }
            None => Err(()),
        }
    }

    pub fn spoiler_index(&self) -> Option<u16> {
        self.spoiler_index
    }

    /// Gets the default [FontRepresentation] (the first element of the `fonts` vector or the configured default
    /// font as a fallback
    pub fn get_default_font(&self) -> FontRepresentation {
        match self.fonts.first() {
            Some(font) => font.clone(),
            None => FontRepresentation::default(),
        }
    }

    /// Gets the default font [FontRepresentation] for the spoiler part.
    /// If none is defined, the system default will be returned as a fallback.
    pub fn get_default_spoiler_font(&self) -> FontRepresentation {
        match self.spoiler_index {
            Some(spoiler_index) => match self.fonts.get(spoiler_index as usize) {
                Some(font) => font.clone(),
                None => FontRepresentation::default_spoiler(),
            },
            None => FontRepresentation::default_spoiler(),
        }
    }

    /// Gets the default font [FontRepresentation] for the headline part.
    /// If none is defined, the system default will be returned as a fallback.
    pub fn get_default_headline_font(&self) -> FontRepresentation {
        match self.headline_index {
            Some(headline_index) => match self.fonts.get(headline_index as usize) {
                Some(font) => font.clone(),
                None => FontRepresentation::default(),
            },
            None => FontRepresentation::default(),
        }
    }

    /// The block configured for `language`, if a design defines one.
    ///
    /// A block claims a language by carrying its code; the comparison ignores
    /// case and surrounding space so that `"DE"` and `"de "` still match a
    /// song tagged `de`.
    pub fn font_for_language(&self, language: &str) -> Option<FontRepresentation> {
        let wanted = language.trim().to_lowercase();
        if wanted.is_empty() {
            return None;
        }

        self.fonts
            .iter()
            .find(|font| {
                font.language
                    .as_deref()
                    .map(|code| code.trim().to_lowercase() == wanted)
                    .unwrap_or(false)
            })
            .cloned()
    }

    /// The block a row of a complex slide is drawn with.
    ///
    /// A row is drawn with the block that claims its language; where no block
    /// does, it falls back to the main block. That one rule covers both cases
    /// the design has to handle: the first row of a slide is its main text and
    /// normally lands on the main block, and a song in a language the design
    /// was never set up for still gets drawn.
    pub fn font_for_row(&self, language: Option<&str>) -> FontRepresentation {
        language
            .and_then(|code| self.font_for_language(code))
            .unwrap_or_else(|| self.get_default_font())
    }

    /// The blocks that have no part of their own: not the main one, nor the
    /// headline's, the spoiler's or the meta line's, nor that of a language.
    pub fn secondary_fonts(&self) -> Vec<FontRepresentation> {
        let taken = [
            Some(0),
            self.headline_index,
            self.spoiler_index,
            self.meta_index,
        ];
        self.fonts
            .iter()
            .enumerate()
            .filter(|(index, font)| {
                !taken.iter().flatten().any(|of| usize::from(*of) == *index)
                    && font
                        .language
                        .as_deref()
                        .is_none_or(|code| code.trim().is_empty())
            })
            .map(|(_, font)| font.clone())
            .collect()
    }

    /// Gets the default font [FontRepresentation] for the meta part.
    /// If none is defined, the system default will be returned as a fallback.
    pub fn get_default_meta_font(&self) -> FontRepresentation {
        match self.meta_index {
            Some(meta_index) => match self.fonts.get(meta_index as usize) {
                Some(font) => font.clone(),
                None => FontRepresentation::default_meta(),
            },
            None => FontRepresentation::default_meta(),
        }
    }
}

impl Default for PresentationDesignTemplate {
    fn default() -> Self {
        PresentationDesignTemplate {
            fonts: vec![
                FontRepresentation::default(),
                FontRepresentation::default_spoiler(),
                FontRepresentation::default_meta(),
            ],
            headline_index: Some(0),
            spoiler_index: Some(1),
            meta_index: Some(2),
            vertical_alignment: VerticalAlign::default(),
            spoiler_content_fontsize_factor: 0.6,
            background_color: Rgb::new(0, 0, 0),
            background_transparency: 0,
            padding: default_padding(),
            background_image: None,
            main_content_spoiler_content_padding: CssSize::Px(20.0),
            notation: NotationSettings::default(),
            content_box: None,
            balance_lines: false,
            title_bold: false,
            unknown: Default::default(),
        }
    }
}
