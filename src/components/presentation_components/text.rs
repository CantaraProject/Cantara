//! Slides of song text: the title, one or more languages, and slides that
//! mix text with notation.

use super::*;
use crate::components::chord_lines::ChordLines;
use crate::logic::language::{as_html_lang, hyphenate};

/// The lines of a text as a slide shows them: divided where they are divided
/// in the song, and their words where the design asks for that.
fn verse_lines(
    text: &str,
    language: Option<&str>,
    alignment: HorizontalAlign,
    balanced: bool,
) -> Element {
    let text = if alignment == HorizontalAlign::JustifyWithHyphenation {
        hyphenate(text, language)
    } else {
        text.to_string()
    };

    if balanced {
        // A block for each: balanced together, the lines of a verse would
        // count as one text, and a long one is not balanced at all.
        return rsx! {
            for line in text.split('\n') {
                span { class: "verse-line", {line} }
            }
        };
    }
    rsx! {
        for (number , line) in text.split('\n').enumerate() {
            if number > 0 {
                br {}
            }
            {line}
        }
    }
}

#[component]
pub(super) fn TitleSlideComponent(
    title_slide: TitleSlide,
    title_font_representation: FontRepresentation,
    /// Font for the meta information line below the headline.
    meta_font: FontRepresentation,
    /// Whether the title is set in bold.
    bold: bool,
    /// Whether a title that wraps is divided evenly.
    balanced: bool,
    /// The gap between the title and its meta line. The same distance the
    /// design uses between main content and spoiler, so a slide has one
    /// consistent rhythm and needs no setting of its own for this.
    meta_distance: CssSize,
) -> Element {
    // Built on every render rather than memoised. A `use_memo` closure is
    // created once and captures the props of the render that created it, so a
    // memo over nothing but props never runs again — the design could change
    // underneath it and the slide would keep the type it was first drawn with.
    // That is what stopped the design editor's preview following the font
    // settings; the meta line below did follow, because it was built here.
    //
    // There is nothing to save by memoising it either: this is a handful of
    // string pushes, against a render that is already laying out a slide.
    let css_handler_string = {
        let mut css = CssHandler::new();
        css.opacity(1.0);
        css.z_index(2);
        let mut font = title_font_representation;
        if bold {
            font.weight = font.weight.max(crate::logic::settings::BOLD_WEIGHT);
        }
        css.extend(&CssHandler::from(font));
        css.to_string()
    };

    let meta_style = {
        let mut css = CssHandler::new();
        css.set_important(true);
        css.opacity(1.0);
        css.extend(&CssHandler::from(meta_font));
        css.margin_top(meta_distance);
        css.to_string()
    };
    let meta_text = title_slide
        .meta_text
        .clone()
        .filter(|text| !text.trim().is_empty());

    rsx! {
        div { class: "headline", style: "{css_handler_string}",
            p {
                class: if balanced { "verse-line" },
                style: "{css_handler_string}",
                {title_slide.title_text}
            }
            // On the title slide the meta information belongs under the
            // headline, in the normal flow, so it reads as part of the title.
            if let Some(text) = meta_text {
                p { class: "headline-meta-text", style: "{meta_style}", "{text}" }
            }
        }
    }
}

#[component]
pub(super) fn SingleLanguageMainContentSlideRenderer(
    /// The slide as a [SingleLanguageMainContentSlide]
    main_slide: SingleLanguageMainContentSlide,

    /// The [FontRepresentation] for the main content font.
    main_content_font: FontRepresentation,

    /// The [FontRepresentation] for the spoiler content font.
    spoiler_content_font: FontRepresentation,

    /// The distance between the main content and the spoiler, default is `4 em`.
    distance: Option<CssSize>,

    /// The language of the text.
    languages: SlideLanguages,

    /// Whether a line that wraps is divided evenly.
    balanced: bool,
) -> Element {
    let alignment = main_content_font.horizontal_alignment;
    let language = languages.of(0);
    let main_text = main_slide.clone().main_text();

    // Built on every render rather than memoised — see the note in
    // [`TitleSlideComponent`] for why a memo over nothing but props is a memo
    // that never runs again.
    let main_css = {
        let mut css = CssHandler::new();

        css.set_important(true);
        css.opacity(1.0);
        css.z_index(2);
        css.extend(&CssHandler::from(main_content_font));
        css.to_string()
    };

    let distance_css = {
        let mut css = CssHandler::new();

        css.set_important(true);
        css.min_height(distance.unwrap_or(CssSize::Em(4.0)));

        css.to_string()
    };

    rsx! {
        div {
            div { class: "main-content", style: "{main_css}",
                p { style: "{main_css}", lang: as_html_lang(language),
                    {verse_lines(&main_text, language, alignment, balanced)}
                }
            }
            if let Some(spoiler_content) = main_slide.spoiler_text() {
                div { class: "distance slide-spoiler-distance", style: "{distance_css}" }
                div { class: "spoiler-content slide-spoiler",
                    SpoilerText { texts: vec![spoiler_content], font: spoiler_content_font }
                }
            }
        }
    }
}

/// Renders a multi-language slide with the main content in multiple languages stacked vertically.
#[component]
pub(super) fn MultiLanguageMainContentSlideRenderer(
    /// The slide as a [MultiLanguageMainContentSlide]
    multi_slide: MultiLanguageMainContentSlide,

    /// The [FontRepresentation] for the main content font.
    main_content_font: FontRepresentation,

    /// The [FontRepresentation] for the spoiler content font.
    spoiler_content_font: FontRepresentation,

    /// The distance between sections, default is `4 em`.
    distance: Option<CssSize>,

    /// The languages of the texts.
    languages: SlideLanguages,

    /// Whether a line that wraps is divided evenly.
    balanced: bool,
) -> Element {
    let alignment = main_content_font.horizontal_alignment;
    // Built on every render rather than memoised — see the note in
    // [`TitleSlideComponent`].
    let main_css = {
        let mut css = CssHandler::new();
        css.set_important(true);
        css.opacity(1.0);
        css.z_index(2);
        css.extend(&CssHandler::from(main_content_font));
        css.to_string()
    };

    let distance_css = {
        let mut css = CssHandler::new();
        css.set_important(true);
        css.min_height(distance.unwrap_or(CssSize::Em(4.0)));
        css.to_string()
    };

    rsx! {
        div {
            for (lang_idx , text) in multi_slide.main_text_list.iter().enumerate() {
                div { class: "language-section",
                    p { style: "{main_css}", lang: as_html_lang(languages.of(lang_idx)),
                        {verse_lines(text, languages.of(lang_idx), alignment, balanced)}
                    }
                }
                if lang_idx < multi_slide.main_text_list.len() - 1 {
                    div {
                        class: "distance",
                        style: "{distance_css}",
                    }
                }
            }
            if !multi_slide.spoiler_text_vector.is_empty() {
                div { class: "distance slide-spoiler-distance", style: "{distance_css}" }
                div { class: "spoiler-content slide-spoiler",
                    SpoilerText {
                        texts: multi_slide.spoiler_text_vector.clone(),
                        font: spoiler_content_font,
                    }
                }
            }
        }
    }
}

/// Renders a complex slide with notation (ABCjs) and lyrics in multiple languages.
/// The notation is rendered using ABCjs library for musical notation display.
#[component]
pub(super) fn ComplexSlideRenderer(
    /// The slide as a [ComplexSlide]
    complex_slide: ComplexSlide,

    /// The design, which decides how each row is drawn: a lyrics row takes the
    /// block claiming its language and falls back to the main block, and the
    /// notation row takes the notation settings.
    pds: PresentationDesignTemplate,

    /// The languages of the rows, the staff counted among them.
    languages: SlideLanguages,
) -> Element {
    // The rows come in the order the user configured, and that order is kept:
    // asking for "english, notation, german" puts the staff between the two
    // languages. Rows whose text the notation already prints underneath its
    // notes are dropped, so nothing is shown twice.
    let visible_rows: Vec<(SlideRow, Option<String>)> = complex_slide
        .rows_without_repetition()
        .map(|row| {
            let place = complex_slide.rows.iter().position(|other| other == row);
            let language = place.and_then(|place| languages.of(place));
            (row.clone(), language.map(String::from))
        })
        .collect();

    let spoiler_rows: Vec<String> = complex_slide
        .spoiler
        .iter()
        .filter(|row| !row.is_notation())
        .map(|row| row.content.clone())
        .collect();

    // Without notes, a slide with chords is the slide without them and nothing
    // else, down to the distance the design has below the words.
    let spoiler_distance = (complex_slide.rows.iter().any(SlideRow::has_chords)
        && !complex_slide.rows.iter().any(SlideRow::is_notation))
    .then(|| {
        let mut css = CssHandler::new();
        css.margin_top(pds.main_content_spoiler_content_padding.clone());
        css.to_string()
    });

    let notation = pds.notation.clone();
    let notation_font = pds.get_default_font();
    let notation_style = notation_block_style(&notation);

    rsx! {
        div { class: "complex-slide",
            for (row , language) in visible_rows {
                if row.is_notation() {
                    div {
                        class: "complex-slide-row notation-row",
                        style: "{notation_style}",
                        AbcNotationRenderer {
                            abc_notation: row.content,
                            notation_font: notation_font.clone(),
                            lyrics_font_size: notation.font_size.clone(),
                            staff_line_height: notation.staff_line_height,
                            scale: notation.usable_scale(),
                        }
                    }
                } else {
                    {
                        // The block that claims this row's language, or the
                        // main block when none does.
                        let row_font = pds.font_for_row(row_language(&row).as_deref());
                        let alignment = row_font.horizontal_alignment;
                        let mut css = CssHandler::new();
                        css.set_important(true);
                        css.opacity(1.0);
                        css.z_index(2);
                        css.extend(&CssHandler::from(row_font));
                        let row_style = css.to_string();

                        rsx! {
                            div {
                                class: "complex-slide-row lyrics-row",
                                style: "{row_style}",
                                lang: as_html_lang(language.as_deref()),
                                if row.has_chords() {
                                    ChordLines { lines: row.chord_lines(), balanced: pds.balance_lines }
                                } else {
                                    {
                                        verse_lines(
                                            row.content.trim_end_matches('\n'),
                                            language.as_deref(),
                                            alignment,
                                            pds.balance_lines,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if !spoiler_rows.is_empty() {
                div { class: "complex-slide-spoiler slide-spoiler", style: spoiler_distance,
                    SpoilerText { texts: spoiler_rows, font: pds.get_default_spoiler_font() }
                }
            }
        }
    }
}

/// The words of what comes next, below the words that are up.
///
/// One element for every kind of slide, with nothing but lines in it. When the
/// stage is too small, `slide_fit.js` has it cut to its first line, and only
/// lines of the same element are counted as left out — a second element for a
/// second language would vanish without the "…" that says so.
#[component]
fn SpoilerText(texts: Vec<String>, font: FontRepresentation) -> Element {
    let style = {
        let mut css = CssHandler::new();
        css.set_important(true);
        // The colour comes from the design's spoiler font. Pinning the opacity
        // keeps a stylesheet rule from dimming it on top of that.
        css.opacity(1.0);
        css.z_index(2);
        css.extend(&CssHandler::from(font));
        css.to_string()
    };

    rsx! {
        p { class: "spoiler-text", style: "{style}",
            for (number , line) in texts.iter().flat_map(|text| text.lines()).enumerate() {
                if number > 0 {
                    br {}
                }
                {line}
            }
        }
    }
}

/// The language a lyrics row is in, if the song stated one.
fn row_language(row: &SlideRow) -> Option<String> {
    match &row.kind {
        SlideRowKind::Lyrics { language } => language.clone(),
        SlideRowKind::Notation { .. } => None,
    }
}
