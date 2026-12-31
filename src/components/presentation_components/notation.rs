//! Sheet music on a slide, drawn by abcjs from ABC notation.

use super::*;

/// The `%%staffsep` value a design's staff line height asks for, if it asks for
/// anything.
///
/// `staff_line_height` is a multiple of the engraver's own spacing, so 1.0
/// changes nothing and there is no directive to give.
///
/// Shared with [`crate::logic::stream`], which sends the number to a viewer's
/// browser to prepend there: a phone engraves the same tune as the projection,
/// so it has to be told the same spacing.
pub(crate) fn staff_separation(staff_line_height: f64) -> Option<f64> {
    let factor = staff_line_height.clamp(0.2, 5.0);
    if (factor - 1.0).abs() < f64::EPSILON {
        return None;
    }
    Some((ABCJS_NEUTRAL_STAFF_SEPARATION * factor).round())
}

/// Prefixes the tune with a `%%staffsep` directive for the wanted line height.
pub(crate) fn with_staff_separation(abc: &str, staff_line_height: f64) -> String {
    match staff_separation(staff_line_height) {
        Some(separation) => format!("%%staffsep {separation}\n{abc}"),
        None => abc.to_string(),
    }
}

/// Where a page loads abcjs from.
pub(crate) fn abcjs_url() -> String {
    format!("{ABCJS_LIB}")
}

/// The box the staff is drawn in: how wide it is and where it sits.
///
/// At 100% it is exactly the box the text rows use, so the staff and the words
/// line up on both edges — the notation block gets no padding of its own.
pub(crate) fn notation_block_style(notation: &NotationSettings) -> String {
    let width = notation.width_percent.clamp(10.0, 100.0);

    let margin = match notation.horizontal_alignment {
        HorizontalAlign::Left => "margin-left: 0; margin-right: auto;",
        HorizontalAlign::Right => "margin-left: auto; margin-right: 0;",
        // Justified text has no meaning for a staff; centring is the sane
        // reading of "fill the line" here.
        _ => "margin-left: auto; margin-right: auto;",
    };

    let limit = notation
        .widest_staff()
        .map(|widest| format!(" max-width: min(100%, {widest}px);"))
        .unwrap_or_default();

    format!("width: {width}%; {margin}{limit}")
}

/// The `vocalfont` string abcjs expects for the words under the staff.
///
/// abcjs only accepts this as a `"family size"` **string**; an object is
/// silently ignored and the words stay at the library's small default, which is
/// unreadable from the back of a hall. The size is a point value that abcjs
/// scales by about 4/3 when drawing.
///
/// The size follows the configured spoiler text, so the words under the notes
/// are never smaller than the preview line on the same slide.
///
/// `scale` is how far the finished staff is enlarged. The words are enlarged
/// with it, so they are asked for smaller by as much.
pub(crate) fn abcjs_vocal_font(font: &FontRepresentation, size: &CssSize, scale: f64) -> String {
    let points = match size {
        CssSize::Px(value) => value * 0.75,
        CssSize::Pt(value) => *value,
        CssSize::Em(value) => value * 12.0,
        CssSize::Percentage(value) => value / 100.0 * 12.0,
        CssSize::Null => 0.0,
    }
    // Never below abcjs's own default.
    .max(14.0);

    let family = font
        .font_family
        .as_ref()
        .and_then(|family| family.family.clone())
        .filter(|family| !family.trim().is_empty())
        .unwrap_or_else(|| "sans-serif".to_string());

    // abcjs reads the last whitespace-separated token as the size, so a family
    // name of several words still works.
    let points = (f64::from(points) / scale).round().max(1.0);
    format!("{} {points}", family.replace(['"', '\''], ""))
}

/// A number that is the same for the same tree and different for each scope
/// within it. `ScopeId` keeps its `usize` private since Dioxus 0.8, but is
/// `Hash`, and `DefaultHasher::new()` has fixed keys, so hashing it is as
/// stable as the number itself was.
pub(super) fn scope_handle() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    dioxus::core::current_scope_id().hash(&mut hasher);
    hasher.finish()
}

/// A staff as a PNG in a data URL, for the exports. Drawn out of sight, so no
/// presentation has to be running.
pub(crate) async fn staff_picture(drawing: &crate::logic::pptx::StaffDrawing) -> Option<String> {
    let script = include_str!("../../../assets/staff_export_inline.js")
        .replace(ENGRAVE_MARKER, ENGRAVE_JS)
        .replace("__DRAWING__", &serde_json::to_string(drawing).ok()?)
        .replace("__ABCJS_URL__", &serde_json::to_string(&abcjs_url()).ok()?);
    match document::eval(&script).await {
        Ok(answer) => {
            if let Some(data) = answer.get("data").and_then(|data| data.as_str()) {
                return Some(data.to_string());
            }
            log::error!("could not draw a staff for the export: {answer}");
        }
        Err(error) => log::error!("could not draw a staff for the export: {error:?}"),
    }
    None
}

/// Renders one ABC notation snippet with [abcjs](https://abcjs.net).
///
/// Each notation row handed over by the song library is a complete ABC tune —
/// its own header plus one `w:` lyrics line per system — so it can be drawn
/// as-is.
///
/// The library is loaded by the render script itself rather than by a
/// `document::Script` tag: a tag gives no guarantee that the library has
/// arrived by the time the first slide draws, which used to leave the first
/// notation blank.
#[component]
pub(crate) fn AbcNotationRenderer(
    /// The ABC notation string to render
    abc_notation: String,
    /// Font settings for styling the notation
    notation_font: FontRepresentation,
    /// How large the words under the notes should be drawn.
    lyrics_font_size: CssSize,
    /// The height of one staff line, as a multiple of the engraver's default.
    staff_line_height: f64,
    /// How large the notes are, as a multiple of the engraver's own size.
    #[props(default = 1.0)]
    scale: f64,
    /// How much larger than they would be here. Unlike `scale`, which leaves
    /// the words as large as a design wants them, this enlarges both and
    /// breaks the systems again.
    #[props(default = 1.0)]
    zoom: f64,

    /// Whether this is on a page that can be scrolled, and not on a slide. The
    /// notes then keep their size: a system that is too long is broken, and a
    /// bar that is too long makes the staff wider than its box.
    #[props(default)]
    is_page: bool,

    /// How wide a system is on such a page, as a part of its width. As many of
    /// them stand beside each other as there is room for.
    #[props(default = 1.0)]
    column: f64,

    /// Take the surrounding text colour instead of the font's own.
    ///
    /// A presentation font is chosen for a slide — white, as a rule, because
    /// slides are dark. Drawn on an ordinary page that is invisible, so
    /// anything outside a presentation asks to inherit instead.
    #[props(default)]
    inherit_color: bool,
) -> Element {
    // A handle for the script below to find this container by, and nothing
    // more — the stream's own engraver walks `[data-abc]` and never looks at
    // it.
    //
    // The scope's number rather than a fresh [`Uuid`], because a random one
    // made **every rendering of a notation slide different from the last**.
    // That is not cosmetic: the stream compares what it is about to send
    // against what it last sent, so an id that changed each time meant a slide
    // with notation on it was republished to every phone in the building on
    // every tick of the widget clock — a second apart, all service long. Each
    // of those republishes rebuilt the page's stage, which re-engraves the
    // staff and restarts any video on it. The same instability defeated the
    // patch-only-the-widgets path in `stream_viewer.html`, which is what keeps
    // a slide from being rebuilt once a second in the first place.
    //
    // A scope id is assigned by the `VirtualDom` as it builds the tree, so it
    // is the same number for the same tree and a different one for each
    // container within it — stable *and* unique, which is exactly the pair of
    // properties a handle here needs and which neither a random id nor a hash
    // of the notation has on its own.
    let container_id = use_hook(|| format!("abc-{}", scope_handle()));

    let notation_style = {
        let mut css = CssHandler::new();
        css.set_important(true);
        // The staff is drawn in `currentColor`, so leaving the colour out makes
        // it follow whatever the page uses — in either theme.
        css.extend(&CssHandler::from_font(
            notation_font.clone(),
            !inherit_color,
        ));
        // `text-shadow` reaches no drawing, and the lines of a staff need to
        // be lifted off a picture even more than the words do.
        let shadow = notation_font
            .shadow
            .then_some(notation_font.shadow_style)
            .map(|shadow| {
                let color = shadow.color;
                format!(
                    " filter: drop-shadow({}px {}px {}px rgba({}, {}, {}, {}));",
                    shadow.offset_x,
                    shadow.offset_y,
                    // The same blur is twice as wide in a filter.
                    shadow.blur / 2.0,
                    color.r,
                    color.g,
                    color.b,
                    f64::from(color.a) / 255.0,
                )
            })
            .unwrap_or_default();
        format!("{css}{shadow}")
    };

    let vocal_font = abcjs_vocal_font(&notation_font, &lyrics_font_size, scale);
    // The gap between systems only reacts to the `%%staffsep` directive in the
    // ABC source; the same value passed as a render option is ignored, exactly
    // as `vocalfont` is unless it sits inside `format`.
    let abc_notation = with_staff_separation(&abc_notation, staff_line_height);

    // Every value is passed through serde so that quotes and newlines in the
    // notation cannot break out of the script.
    let script = ABC_RENDER_JS
        .replace(ENGRAVE_MARKER, ENGRAVE_JS)
        .replace(
            "__CONTAINER_ID__",
            &serde_json::to_string(&container_id).unwrap_or_default(),
        )
        .replace(
            "__ABCJS_URL__",
            &serde_json::to_string(&abcjs_url()).unwrap_or_default(),
        )
        .replace(
            "__ABC_NOTATION__",
            &serde_json::to_string(&abc_notation).unwrap_or_default(),
        )
        .replace(
            "__VOCAL_FONT__",
            &serde_json::to_string(&vocal_font).unwrap_or_default(),
        )
        .replace(
            "__SCALE__",
            &serde_json::to_string(&scale).unwrap_or_default(),
        )
        .replace(
            "__ZOOM__",
            &serde_json::to_string(&zoom).unwrap_or_default(),
        )
        .replace(
            "__COLUMN__",
            &serde_json::to_string(&column).unwrap_or_default(),
        )
        .replace(
            "__IS_PAGE__",
            &serde_json::to_string(&is_page).unwrap_or_default(),
        );

    // Drawn once the container is there, and again whenever there is something
    // else to draw. Another song opened in the detail view keeps the container
    // and gives it another tune; drawing only on mounting left the notes of
    // the song before it on the page.
    let mut mounted = use_signal(|| false);
    use_effect(use_reactive!(|script| {
        if !mounted() {
            return;
        }
        spawn(async move {
            if let Err(error) = document::eval(&script).await {
                log::error!("could not render ABC notation: {error:?}");
            }
        });
    }));

    rsx! {
        div {
            id: "{container_id}",
            class: "abc-notation-container",
            style: "{notation_style}",
            // The staff's own source, in the markup rather than only in the
            // handler below.
            //
            // The handler is what engraves it *here*, in a web view that
            // mounts elements. A rendering made without one — the network
            // stream, which renders these components to HTML — has no mount
            // event and would otherwise carry an empty box with the notation
            // nowhere in it. With these the markup says what it is, and
            // whoever displays it can engrave it with the same library.
            "data-abc": "{abc_notation}",
            "data-vocal-font": "{vocal_font}",
            "data-scale": "{scale}",
            onmounted: move |_| mounted.set(true),
        }
    }
}

#[cfg(test)]
mod notation_tests {
    use super::*;

    /// A neutral setting must leave the tune exactly as the song library wrote
    /// it — an ABC file is data, not a place to leave stray directives.
    #[test]
    fn test_normal_line_height_leaves_the_tune_alone() {
        let abc = "X:1\nK:D\nA2 B2 |\n";

        assert_eq!(with_staff_separation(abc, 1.0), abc);
    }

    /// The directive has to come first: abcjs only honours it ahead of the
    /// tune, and only from the source — the render option is ignored.
    #[test]
    fn test_the_directive_is_prefixed() {
        let abc = "X:1\nK:D\nA2 B2 |\n";

        let wide = with_staff_separation(abc, 2.0);

        assert!(wide.starts_with("%%staffsep 92\n"), "got: {wide:?}");
        assert!(wide.ends_with(abc));
    }

    /// Half the height means half the separation, measured against the value
    /// at which abcjs engraves as it does untouched.
    #[test]
    fn test_the_factor_scales_the_separation() {
        let abc = "X:1\n";

        assert!(with_staff_separation(abc, 0.5).starts_with("%%staffsep 23\n"));
        assert!(with_staff_separation(abc, 1.5).starts_with("%%staffsep 69\n"));
    }

    /// An absurd setting must not produce an unusable staff.
    #[test]
    fn test_extreme_values_are_clamped() {
        let abc = "X:1\n";

        assert!(with_staff_separation(abc, 100.0).starts_with("%%staffsep 230\n"));
        assert!(with_staff_separation(abc, -5.0).starts_with("%%staffsep 9\n"));
    }

    /// At full width the staff gets the same box as the text rows, so the two
    /// line up; anything narrower is placed by the alignment.
    #[test]
    fn test_notation_block_width_and_alignment() {
        let full = NotationSettings::default();
        assert!(notation_block_style(&full).contains("width: 100%"));

        let left = NotationSettings {
            width_percent: 60.0,
            horizontal_alignment: HorizontalAlign::Left,
            ..NotationSettings::default()
        };
        let style = notation_block_style(&left);
        assert!(style.contains("width: 60%"));
        assert!(style.contains("margin-left: 0"));

        let right = NotationSettings {
            horizontal_alignment: HorizontalAlign::Right,
            ..NotationSettings::default()
        };
        assert!(notation_block_style(&right).contains("margin-left: auto"));
    }

    /// A width outside the usable range must not make the staff vanish.
    #[test]
    fn test_notation_width_is_clamped() {
        let tiny = NotationSettings {
            width_percent: 0.0,
            ..NotationSettings::default()
        };
        assert!(notation_block_style(&tiny).contains("width: 10%"));

        let huge = NotationSettings {
            width_percent: 400.0,
            ..NotationSettings::default()
        };
        assert!(notation_block_style(&huge).contains("width: 100%"));
    }

    /// Larger notes may take more room before they are too far apart, and the
    /// words under them keep the size the design gives them.
    #[test]
    fn test_the_size_of_the_notes_moves_the_limit_and_not_the_words() {
        let limited = NotationSettings {
            limit_width: true,
            scale: 1.5,
            ..NotationSettings::default()
        };
        assert!(notation_block_style(&limited).contains("max-width: min(100%, 1350px)"));
        assert!(!notation_block_style(&NotationSettings::default()).contains("max-width"));

        let font = FontRepresentation::default();
        let size = CssSize::Pt(30.0);
        assert!(abcjs_vocal_font(&font, &size, 1.0).ends_with(" 30"));
        assert!(abcjs_vocal_font(&font, &size, 1.5).ends_with(" 20"));
    }
}
