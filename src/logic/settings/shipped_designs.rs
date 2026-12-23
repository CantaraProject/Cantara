//! The designs a new installation offers beside the plain default one.
//!
//! Each is a background colour with a palette that stays readable on it. No
//! pictures and no fonts are shipped, so a design names a family that is on
//! practically every computer, and a generic one to fall back on.

use super::*;
use crate::logic::css::GenericFontFamily;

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
}

const LOOKS: [Look; 6] = [
    Look {
        key: "midnight",
        background: Rgb::new(0x14, 0x21, 0x3D),
        text: Rgb::new(0xF8, 0xF9, 0xFA),
        spoiler: Rgb::new(0xA9, 0xB8, 0xD4),
        meta: Rgb::new(0xE0, 0xB3, 0x54),
        serif: None,
        size: 40.0,
        weight: 400,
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
    },
];

/// The shipped designs, named in the language Cantara runs in.
pub(super) fn shipped_designs() -> Vec<PresentationDesign> {
    LOOKS.iter().map(Look::design).collect()
}

impl Look {
    fn design(&self) -> PresentationDesign {
        PresentationDesign {
            name: t!(format!("shipped_designs.{}.name", self.key)).to_string(),
            description: t!(format!("shipped_designs.{}.description", self.key)).to_string(),
            presentation_design_settings: PresentationDesignSettings::Template(self.template()),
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
            padding: TopBottomLeftRight {
                top: CssSize::Px(48.0),
                bottom: CssSize::Px(48.0),
                left: CssSize::Px(96.0),
                right: CssSize::Px(96.0),
            },
            main_content_spoiler_content_padding: CssSize::Px(32.0),
            title_bold: true,
            balance_lines: true,
            ..PresentationDesignTemplate::default()
        }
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
        for look in &LOOKS {
            assert!(contrast(look.text, look.background) >= 10.0, "{}", look.key);
            for quiet in [look.spoiler, look.meta] {
                assert!(contrast(quiet, look.background) >= 5.0, "{}", look.key);
            }
        }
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
