//! The designs a new installation offers beside the plain default one.
//!
//! Each is a background colour with a palette that stays readable on it, and
//! some lay a picture over the colour. No fonts are shipped, so a design names
//! a family that is on practically every computer, and a generic one to fall
//! back on.
//!
//! A design names its picture by the path of a file, wherever it is used: on a
//! slide, on a phone in the network, in an export. The shipped pictures are
//! therefore put down as files when Cantara starts, see [`provide_pictures`].

use super::*;
use crate::logic::css::GenericFontFamily;
use crate::logic::sourcefiles::SourceFileType;

/// What tells one shipped design from another.
struct Look {
    /// The name of the design in the translations.
    key: &'static str,
    background: RGB8,
    text: RGB8,
    /// The next lines, quieter than the text.
    spoiler: RGB8,
    /// The line with the author and the copyright.
    meta: RGB8,
    /// `None` is the sans-serif face of the computer.
    serif: Option<&'static str>,
    /// The size of the words in points.
    size: f32,
    weight: u16,
    /// What lies over the background colour.
    picture: Option<Picture>,
    /// Whether the content reaches the edges of the screen, for elements that
    /// bring their own margins.
    borderless: bool,
}

/// A picture that comes with Cantara.
struct Picture {
    file_name: &'static str,
    bytes: &'static [u8],
    /// How much of the background colour shows through, in percent. It calms
    /// the picture down until the words can be read on it.
    transparency: u8,
    /// Whether the words cast a shadow, which lifts light ones off the bright
    /// places of a picture.
    shadow: bool,
}

/// The design for PowerPoint and LibreOffice presentations.
const FOR_PRESENTATIONS: &str = "presentations";

const LOOKS: [Look; 11] = [
    Look {
        key: "dawn",
        background: Rgb::new(0x0A, 0x0E, 0x22),
        text: Rgb::new(0xFF, 0xFF, 0xFF),
        spoiler: Rgb::new(0xF6, 0xD9, 0xB4),
        meta: Rgb::new(0xFF, 0xE2, 0xB0),
        serif: Some("Georgia"),
        size: 42.0,
        weight: 400,
        picture: Some(Picture {
            file_name: "dawn.jpg",
            bytes: include_bytes!("../../../assets/backgrounds/dawn.jpg"),
            transparency: 10,
            shadow: true,
        }),
        borderless: false,
    },
    Look {
        key: "cross",
        background: Rgb::new(0x0B, 0x1E, 0x3A),
        text: Rgb::new(0xFF, 0xFF, 0xFF),
        spoiler: Rgb::new(0xCF, 0xE3, 0xF7),
        meta: Rgb::new(0xFF, 0xE2, 0xA8),
        serif: None,
        size: 42.0,
        weight: 600,
        picture: Some(Picture {
            file_name: "cross.jpg",
            bytes: include_bytes!("../../../assets/backgrounds/cross.jpg"),
            transparency: 50,
            shadow: true,
        }),
        borderless: false,
    },
    Look {
        key: "misty_hills",
        background: Rgb::new(0x24, 0x19, 0x0F),
        text: Rgb::new(0xFF, 0xFF, 0xFF),
        spoiler: Rgb::new(0xF6, 0xDD, 0xB8),
        meta: Rgb::new(0xFF, 0xD8, 0x90),
        serif: Some("Georgia"),
        size: 42.0,
        weight: 400,
        picture: Some(Picture {
            file_name: "misty-hills.jpg",
            bytes: include_bytes!("../../../assets/backgrounds/misty-hills.jpg"),
            transparency: 55,
            shadow: true,
        }),
        borderless: false,
    },
    Look {
        key: "morning_mist",
        background: Rgb::new(0xFF, 0xF8, 0xEA),
        text: Rgb::new(0x2B, 0x1D, 0x10),
        spoiler: Rgb::new(0x4A, 0x36, 0x23),
        meta: Rgb::new(0x6B, 0x3A, 0x12),
        serif: Some("Georgia"),
        size: 42.0,
        weight: 400,
        picture: Some(Picture {
            file_name: "misty-hills.jpg",
            bytes: include_bytes!("../../../assets/backgrounds/misty-hills.jpg"),
            transparency: 45,
            shadow: false,
        }),
        borderless: false,
    },
    Look {
        key: "midnight",
        background: Rgb::new(0x14, 0x21, 0x3D),
        text: Rgb::new(0xF8, 0xF9, 0xFA),
        spoiler: Rgb::new(0xA9, 0xB8, 0xD4),
        meta: Rgb::new(0xE0, 0xB3, 0x54),
        serif: None,
        size: 40.0,
        weight: 400,
        picture: None,
        borderless: false,
    },
    Look {
        key: "candlelight",
        background: Rgb::new(0x24, 0x1C, 0x17),
        text: Rgb::new(0xF7, 0xEB, 0xD8),
        spoiler: Rgb::new(0xC2, 0xA8, 0x86),
        meta: Rgb::new(0xD9, 0x9A, 0x4E),
        serif: Some("Georgia"),
        size: 40.0,
        weight: 400,
        picture: None,
        borderless: false,
    },
    Look {
        key: "forest",
        background: Rgb::new(0x12, 0x37, 0x2A),
        text: Rgb::new(0xFB, 0xFA, 0xEE),
        spoiler: Rgb::new(0xAD, 0xC8, 0xB0),
        meta: Rgb::new(0xD8, 0xC2, 0x7A),
        serif: Some("Georgia"),
        size: 40.0,
        weight: 400,
        picture: None,
        borderless: false,
    },
    Look {
        key: "burgundy",
        background: Rgb::new(0x3F, 0x0F, 0x1E),
        text: Rgb::new(0xFF, 0xF4, 0xEC),
        spoiler: Rgb::new(0xDF, 0xAE, 0xA8),
        meta: Rgb::new(0xE3, 0xB9, 0x6B),
        serif: Some("Georgia"),
        size: 40.0,
        weight: 400,
        picture: None,
        borderless: false,
    },
    Look {
        key: "daylight",
        background: Rgb::new(0xFA, 0xF8, 0xF3),
        text: Rgb::new(0x1F, 0x2D, 0x3A),
        spoiler: Rgb::new(0x5A, 0x68, 0x75),
        meta: Rgb::new(0x8A, 0x4B, 0x1F),
        serif: None,
        size: 40.0,
        weight: 400,
        picture: None,
        borderless: false,
    },
    Look {
        key: "large_print",
        background: Rgb::new(0x00, 0x00, 0x00),
        text: Rgb::new(0xFF, 0xFF, 0xFF),
        spoiler: Rgb::new(0xFF, 0xD8, 0x4D),
        meta: Rgb::new(0xD0, 0xD0, 0xD0),
        serif: None,
        size: 50.0,
        weight: 700,
        picture: None,
        borderless: false,
    },
    Look {
        key: FOR_PRESENTATIONS,
        background: Rgb::new(0x00, 0x00, 0x00),
        text: Rgb::new(0xFF, 0xFF, 0xFF),
        spoiler: Rgb::new(0xC8, 0xC8, 0xC8),
        meta: Rgb::new(0xC8, 0xC8, 0xC8),
        serif: None,
        size: 40.0,
        weight: 400,
        picture: None,
        borderless: true,
    },
];

/// The shipped designs, named in the language Cantara runs in.
pub(super) fn shipped_designs() -> Vec<PresentationDesign> {
    LOOKS.iter().map(Look::design).collect()
}

/// The shipped design meant for finished slides.
pub(super) fn for_presentations() -> PresentationDesign {
    LOOKS
        .iter()
        .find(|look| look.key == FOR_PRESENTATIONS)
        .map(Look::design)
        .unwrap_or_default()
}

/// Where the shipped pictures lie on this computer. `None` where there is no
/// place for them; the designs then show their colour.
fn picture_path(file_name: &str) -> Option<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    {
        Some(PathBuf::from(format!("cantara-backgrounds/{file_name}")))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        get_settings_folder().map(|folder| folder.join("backgrounds").join(file_name))
    }
}

/// Puts the shipped pictures where the designs look for them.
///
/// At every start, as the browser forgets its files with the page, and as a
/// folder may have been cleared. A file that is there is left as it is.
pub(super) fn provide_pictures() {
    for picture in LOOKS.iter().filter_map(|look| look.picture.as_ref()) {
        let Some(path) = picture_path(picture.file_name) else {
            continue;
        };
        #[cfg(target_arch = "wasm32")]
        RepositoryType::store_web_file(&path.to_string_lossy(), picture.bytes.to_vec());
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = put_down(&path, picture.bytes) {
            log::warn!("{} could not be written: {error}", path.display());
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn put_down(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    crate::logic::atomic_file::write(path, bytes)
}

impl Look {
    fn design(&self) -> PresentationDesign {
        PresentationDesign {
            name: t!(format!("shipped_designs.{}.name", self.key)).to_string(),
            description: t!(format!("shipped_designs.{}.description", self.key)).to_string(),
            presentation_design_settings: PresentationDesignSettings::Template(self.template()),
            unknown: Default::default(),
        }
    }

    fn template(&self) -> PresentationDesignTemplate {
        PresentationDesignTemplate {
            fonts: vec![
                self.font(self.text, 1.0, self.weight),
                self.font(self.spoiler, 0.65, 400),
                self.font(self.meta, 0.45, 400),
            ],
            background_color: self.background,
            background_image: self.background_image(),
            background_transparency: self
                .picture
                .as_ref()
                .map_or(0, |picture| picture.transparency),
            padding: self.padding(),
            main_content_spoiler_content_padding: CssSize::Px(32.0),
            title_bold: true,
            balance_lines: true,
            ..PresentationDesignTemplate::default()
        }
    }

    fn padding(&self) -> TopBottomLeftRight {
        let (vertical, horizontal) = match self.borderless {
            true => (0.0, 0.0),
            false => (48.0, 96.0),
        };
        TopBottomLeftRight {
            top: CssSize::Px(vertical),
            bottom: CssSize::Px(vertical),
            left: CssSize::Px(horizontal),
            right: CssSize::Px(horizontal),
        }
    }

    fn background_image(&self) -> Option<ImageSourceFile> {
        let picture = self.picture.as_ref()?;
        ImageSourceFile::new(SourceFile {
            name: t!(format!("shipped_designs.{}.name", self.key)).to_string(),
            path: picture_path(picture.file_name)?,
            file_type: SourceFileType::Image,
            md5_hash: None,
            relative_path: None,
        })
    }

    fn font(&self, color: RGB8, share: f32, weight: u16) -> FontRepresentation {
        FontRepresentation {
            font_family: self.serif.map(|family| CssFontFamily {
                family: Some(family.to_string()),
                genereric_family: GenericFontFamily::Serif,
            }),
            font_size: CssSize::Pt(self.size * share),
            line_height: 1.3,
            color: color.with_alpha(255),
            weight,
            shadow: self.picture.as_ref().is_some_and(|picture| picture.shadow),
            ..FontRepresentation::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contrast ratio of two colours as WCAG defines it, from 1 to 21.
    fn contrast(one: RGB8, other: RGB8) -> f64 {
        fn luminance(color: RGB8) -> f64 {
            let channel = |value: u8| {
                let value = f64::from(value) / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
        }
        let (one, other) = (luminance(one), luminance(other));
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    #[test]
    fn every_shipped_design_can_be_read_from_the_back_row() {
        for look in LOOKS.iter().filter(|look| look.picture.is_none()) {
            assert!(contrast(look.text, look.background) >= 10.0, "{}", look.key);
            for quiet in [look.spoiler, look.meta] {
                assert!(contrast(quiet, look.background) >= 5.0, "{}", look.key);
            }
        }
    }

    /// Against what the picture comes to on average, with the colour showing
    /// through. The shadow does the rest where it is brighter.
    #[cfg(feature = "network")]
    #[test]
    fn the_words_can_be_read_on_every_picture() {
        for look in &LOOKS {
            let Some(picture) = &look.picture else {
                continue;
            };
            let pixels = image::load_from_memory(picture.bytes)
                .expect("a shipped picture can be opened")
                .thumbnail(64, 64)
                .into_rgb8();
            let share = f64::from(picture.transparency) / 100.0;
            let behind = |channel: usize, color: u8| {
                let sum: f64 = pixels.pixels().map(|pixel| f64::from(pixel[channel])).sum();
                let average = sum / f64::from(pixels.width() * pixels.height());
                (average * (1.0 - share) + f64::from(color) * share) as u8
            };
            let behind = Rgb::new(
                behind(0, look.background.r),
                behind(1, look.background.g),
                behind(2, look.background.b),
            );
            assert!(contrast(look.text, behind) >= 5.0, "{}", look.key);
            for quiet in [look.spoiler, look.meta] {
                assert!(contrast(quiet, behind) >= 4.0, "{}", look.key);
            }
        }
    }

    #[test]
    fn a_picture_is_put_down_once_and_then_left_alone() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("backgrounds").join("dawn.jpg");

        put_down(&path, b"shipped").expect("written");
        assert_eq!(std::fs::read(&path).expect("there"), b"shipped");

        std::fs::write(&path, b"the user's own").expect("changed");
        put_down(&path, b"shipped").expect("nothing to do");
        assert_eq!(std::fs::read(&path).expect("there"), b"the user's own");
    }

    #[test]
    fn every_shipped_design_has_a_name_and_a_description() {
        for language in ["en", "de"] {
            for look in &LOOKS {
                for part in ["name", "description"] {
                    let key = format!("shipped_designs.{}.{part}", look.key);
                    let text = t!(key.as_str(), locale = language);
                    assert!(!text.contains("shipped_designs"), "{language}: {key}");
                }
            }
        }
    }

    /// The plain design stays first and stays the one that is used, and a
    /// settings file that exists already is left alone.
    #[test]
    fn only_a_first_start_brings_the_shipped_designs() {
        let fresh = Settings::started_fresh();
        assert_eq!(fresh.presentation_designs.len(), 1 + LOOKS.len());
        assert_eq!(
            fresh.default_presentation_design(),
            PresentationDesign::default()
        );

        let mut kept = fresh.clone();
        kept.presentation_designs.truncate(2);
        let stored = serde_json::to_string(&kept).expect("the settings can be written");
        let read = Settings::from_stored(&stored).expect("and read again");
        assert_eq!(read.presentation_designs, kept.presentation_designs);
    }

    /// Only presentation files start out with a design of their own, and it is
    /// black to the edges of the screen.
    #[test]
    fn a_first_start_shows_presentations_without_a_frame() {
        let fresh = Settings::started_fresh();
        assert_eq!(fresh.design_by_type.len(), 2);
        assert_eq!(
            fresh.design_of_type(SourceFileType::Pdf),
            fresh.design_of_type(SourceFileType::Presentation)
        );
        let design = fresh
            .design_of_type(SourceFileType::Presentation)
            .expect("a design for presentations");
        let template = design
            .presentation_design_settings
            .template()
            .expect("a shipped design has a template");
        assert_eq!(template.background_color, Rgb::new(0, 0, 0));
        assert!(template.background_image.is_none());
        let padding = &template.padding;
        for side in [&padding.top, &padding.bottom, &padding.left, &padding.right] {
            assert_eq!(*side, CssSize::Px(0.0));
        }
    }

    #[test]
    fn only_the_missing_designs_are_added() {
        let mut settings = Settings::started_fresh();
        assert!(settings.missing_shipped_designs().is_empty());

        // One renamed, one changed, one deleted.
        settings.presentation_designs[1].name = "Sunday".to_string();
        settings.presentation_designs[2]
            .presentation_design_settings
            .template_mut()
            .expect("a shipped design has a template")
            .balance_lines = false;
        let deleted = settings.presentation_designs.remove(3);
        let before = settings.presentation_designs.clone();

        settings.add_missing_shipped_designs();

        let (kept, added) = settings.presentation_designs.split_at(before.len());
        assert_eq!(kept, before);
        assert_eq!(added, [deleted]);
    }
}
