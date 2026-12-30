//! Slides with verses of the Bible, in one or several translations.
//!
//! The text was divided for the room there is by an estimate, see
//! `cantara_bible::breaking`. The distances here are those it reckons with;
//! what is too tall all the same is made smaller by `slide_fit.js`.

use super::*;
use crate::components::bible_components::direction_of;
use crate::logic::bible::{
    BibleSlide, Layout, SlideVersion, between_verses, fonts_of, heading_font,
};
use crate::logic::css::CssString;
use crate::logic::language::{as_html_lang, hyphenate};

/// The size of the text as a part of the design's, on top of what the stage
/// asks for.
fn scaled(size: &CssSize, scale: f64) -> String {
    let size = match size {
        CssSize::Null => "1em".to_string(),
        size => size.to_css_string(),
    };
    format!("calc({size} * {TYPE_SCALE} * var(--bible-fit, 1) * {scale:.3})")
}

/// What a font looks like on the slide. `side` is where its lines begin, if
/// not where the font says.
fn style_of(font: FontRepresentation, scale: f64, side: Option<&str>) -> String {
    let size = scaled(&font.font_size, scale);
    let mut css = CssHandler::new();
    css.set_important(true);
    css.opacity(1.0);
    css.z_index(2);
    css.extend(&CssHandler::from(font));
    let side = side
        .map(|side| format!(" text-align: {side} !important;"))
        .unwrap_or_default();
    format!("{css} font-size: {size} !important;{side}")
}

#[component]
pub(super) fn BibleSlideComponent(slide: BibleSlide, pds: PresentationDesignTemplate) -> Element {
    let beside = slide.layout == Layout::SideBySide && slide.versions.len() > 1;
    let class = if beside {
        "bible-slide bible-slide-beside"
    } else {
        "bible-slide"
    };
    // As many equal columns as translations.
    let columns = if beside {
        format!(
            " grid-template-columns: repeat({}, minmax(0, 1fr));",
            slide.versions.len()
        )
    } else {
        String::new()
    };
    // The distances go by the size of the words, and the fine lines take
    // their colour.
    let font = pds.get_default_font();
    let style = format!(
        "--bible-type: {}; color: {};{columns}",
        scaled(&font.font_size, slide.scale),
        CssValue::Rgba(font.color),
    );

    let languages = slide.versions.iter().map(|v| v.language.as_str());
    let fonts = fonts_of(&pds, slide.layout, languages);
    let meta_font = pds.get_default_meta_font();
    let heading_style = style_of(heading_font(&pds), slide.scale, None);

    rsx! {
        div { class, style: "{style}",
            if !slide.heading.is_empty() {
                p { class: "bible-heading", style: "{heading_style}", "{slide.heading}" }
            }
            for (index , (version , font)) in slide.versions.iter().zip(fonts).enumerate() {
                BibleVersionBlock {
                    key: "{index}",
                    version: version.clone(),
                    beside,
                    scale: slide.scale,
                    font,
                    meta_font: meta_font.clone(),
                }
            }
        }
    }
}

#[component]
fn BibleVersionBlock(
    version: SlideVersion,
    beside: bool,
    scale: f64,
    font: FontRepresentation,
    meta_font: FontRepresentation,
) -> Element {
    let alignment = font.horizontal_alignment;
    // Running text begins at the side its script begins at. Centred lines are
    // for a single column; in a narrow one they are hard to follow.
    let side = match alignment {
        HorizontalAlign::Left => Some("start"),
        HorizontalAlign::Centered if beside => Some("start"),
        _ => None,
    };
    // The reference keeps the size of the design's meta line: it is small
    // already, and has to be read from the last row as well.
    let caption_style = style_of(meta_font, 1.0, side);
    let text_style = style_of(font, scale, side);
    let language = version.language.clone();
    let between = between_verses(&language);
    let verses: Vec<_> = version
        .verses
        .iter()
        .map(|verse| {
            let text = if alignment == HorizontalAlign::JustifyWithHyphenation {
                hyphenate(&verse.text, Some(&language))
            } else {
                verse.text.clone()
            };
            (verse.clone(), text)
        })
        .collect();

    rsx! {
        div {
            class: "bible-version",
            lang: as_html_lang(Some(&language)),
            dir: direction_of(&language),
            p { class: "bible-verses", style: "{text_style}",
                for (index , (verse , text)) in verses.into_iter().enumerate() {
                    if index > 0 { {between} }
                    if verse.title {
                        em { "{text}" }
                    } else {
                        if !verse.label.is_empty() {
                            sup { class: "verse-number", "{verse.label}" }
                        }
                        // Keeps the number with the first word.
                        if verse.label.is_empty() { "{text}" } else { "\u{2060}{text}" }
                    }
                }
            }
            if !version.caption.is_empty() {
                p { class: "bible-caption", style: "{caption_style}", "{version.caption}" }
            }
        }
    }
}
