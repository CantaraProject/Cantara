//! Markdown slides, and the CSS they need to override PicoCSS.

use super::*;
use crate::logic::contexts::use_shared_presentations;

/// Generates a CSS string from a [FontRepresentation] with `!important` flags,
/// for use as inline style on markdown slide containers.
fn markdown_font_css(font: FontRepresentation) -> String {
    let mut css = CssHandler::new();
    css.set_important(true);
    css.extend(&CssHandler::from(font));
    css.to_string()
}

/// The opening tags of an HTML fragment: the tag name, then everything up to
/// the closing `>`.
static OPENING_TAG: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)<([a-z][a-z0-9]*)([^>]*)>").ok());

/// A `style` attribute among the attributes of a tag, with its value.
///
/// The name has to stand on its own, after white space: `\b` alone would also
/// find the end of `data-style`. The value may be in double quotes, in single
/// quotes or in none.
static STYLE_ATTRIBUTE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r#"(?i)(^|\s)style\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))"#).ok()
});

/// This helper function injects a CSS style into all HTML tags of a string. That is needed
/// to override default CSS definitions coming from PicoCSS.
///
/// A tag that already has a `style` attribute keeps it, with the injected style
/// added to it. Writing a second attribute instead does nothing: a browser
/// keeps the first of two attributes with the same name and drops the other.
fn inject_css_into_html_elements(html: &str, css_style: &CssHandler) -> String {
    let (Some(opening_tag), Some(style_attribute)) =
        (OPENING_TAG.as_ref(), STYLE_ATTRIBUTE.as_ref())
    else {
        return html.to_string();
    };

    // Elements that are not drawn, or have nothing in them to style.
    const IGNORED_TAGS: [&str; 8] = [
        "html", "head", "meta", "link", "script", "style", "br", "hr",
    ];

    // Into an attribute value: a quote in a font name must not end it.
    let injected = css_style.to_string().replace('"', "&quot;");

    opening_tag
        .replace_all(html, |caps: &regex::Captures| {
            let tag = &caps[1];
            let attributes = &caps[2];

            if IGNORED_TAGS.contains(&tag.to_lowercase().as_str()) {
                return caps[0].to_string();
            }

            if let Some(existing) = style_attribute.captures(attributes) {
                let value = existing
                    .get(2)
                    .or_else(|| existing.get(3))
                    .or_else(|| existing.get(4))
                    .map_or("", |value| value.as_str());
                // The merged value goes into double quotes, whatever it was
                // quoted with before.
                let mut existing_style = value.trim_end().replace('"', "&quot;");
                if !existing_style.is_empty() && !existing_style.ends_with(';') {
                    existing_style.push(';');
                }
                let merged = style_attribute.replace(attributes, |caps: &regex::Captures| {
                    format!("{}style=\"{existing_style}{injected}\"", &caps[1])
                });
                format!("<{tag}{merged}>")
            } else {
                format!("<{tag} style=\"{injected}\"{attributes}>")
            }
        })
        .to_string()
}

/// A component for rendering a Markdown slide with scrollable content.
///
/// The HTML content (already converted from Markdown) is displayed inside a scrollable
/// container. Font colors are injected into all HTML elements via inline CSS to override
/// PicoCSS defaults.
///
/// ## Scroll synchronization
///
/// When `running_presentation` is `Some`, the scroll position is kept the same
/// in the presentation window and in the presenter console's preview, both
/// ways, through the `markdown_scroll_position` of the shared presentation.
///
/// - **This window scrolls:** a `scroll` listener in the page reports the
///   position, at most once per frame, and it is written to the shared
///   signal.
/// - **The other window scrolled:** an effect reads the shared signal and
///   hands the position to the page, which scrolls there.
///
/// A difference of less than [`SCROLL_SYNC_THRESHOLD`] pixels is not passed
/// on, which is what keeps the two directions from answering each other.
/// Only while the slide this component was made for is up: a slide change
/// must never be held up or undone by a scroll that arrives late.
///
/// Nothing is asked of the page while nobody scrolls: no timer, and no
/// script run for as long as the slide is up.
///
/// When `running_presentation` is `None` (used in static grid thumbnails), no
/// synchronization takes place.
#[component]
pub(super) fn MarkdownSlideComponent(
    html_content: String,
    running_presentation: Option<Signal<RunningPresentation>>,
    main_content_font: FontRepresentation,
    /// The language of the text, if it is known.
    language: Option<String>,
) -> Element {
    // Access the shared context signal directly — both windows (presentation
    // and presenter console) share the exact same Signal handle, so writes
    // from one window are visible in the other.
    let mut shared: Signal<Vec<RunningPresentation>> = use_shared_presentations();

    // An element of its own, so that two Markdown slides drawn in the same
    // window — the console's current and next slide — are not taken for one.
    let element_id = use_hook(|| format!("markdown-slide-{}", Uuid::new_v4()));

    // The slide this component was made for. A scroll is only passed on while
    // it is still the one that is up.
    let slide_position = use_hook(|| shared.peek().first().and_then(|rp| rp.position.clone()));

    // The connection to the page: positions come from it as the user scrolls,
    // and go to it when the other window has scrolled.
    let mut page: Signal<Option<document::Eval>> = use_signal(|| None);

    let font_css = markdown_font_css(main_content_font.clone());

    let mut html_content_css = CssHandler::new();
    html_content_css.set_important(true);
    html_content_css.color(main_content_font.color);

    let html_content = inject_css_into_html_elements(&html_content, &html_content_css);
    let html_content =
        if main_content_font.horizontal_alignment == HorizontalAlign::JustifyWithHyphenation {
            crate::logic::language::hyphenate_html(&html_content, language.as_deref())
        } else {
            html_content
        };

    // This window → the shared signal.
    {
        let element_id = element_id.clone();
        let slide_position = slide_position.clone();
        use_future(move || {
            let element_id = element_id.clone();
            let slide_position = slide_position.clone();
            async move {
                if running_presentation.is_none() {
                    return;
                }
                let mut script = document::eval(&scroll_bridge_script(&element_id));
                page.set(Some(script));

                while let Ok(position) = script.recv::<f64>().await {
                    let shared_now = shared.peek();
                    let Some(first) = shared_now.first() else {
                        continue;
                    };
                    if first.position != slide_position
                        || (first.markdown_scroll_position - position).abs()
                            <= SCROLL_SYNC_THRESHOLD
                    {
                        continue;
                    }
                    drop(shared_now);
                    if let Some(first) = shared.write().first_mut() {
                        first.markdown_scroll_position = position;
                    }
                }
            }
        });
    }

    // The shared signal → this window.
    use_effect(move || {
        let Some(position) = shared
            .read()
            .first()
            .and_then(|rp| (rp.position == slide_position).then_some(rp.markdown_scroll_position))
        else {
            return;
        };
        if let Some(script) = page.read().as_ref() {
            let _ = script.send(position);
        }
    });

    rsx! {
        div {
            id: "{element_id}",
            class: "markdown-slide",
            lang: crate::logic::language::as_html_lang(language.as_deref()),
            style: format!(
                "overflow-y: auto; max-height: 100%; padding: 1em calc(2em * {TYPE_SCALE}); box-sizing: border-box; {font_css}",
            )
                ,
            dangerous_inner_html: html_content,
        }
    }
}

/// Minimum pixel difference to pass a scroll position on.
const SCROLL_SYNC_THRESHOLD: f64 = 2.0;

/// The script that ties one Markdown slide in the page to Rust.
///
/// It waits for the element to be drawn, reports its scroll position as the
/// user scrolls — once per frame at most, however many `scroll` events there
/// are — and scrolls it to every position it is sent. A position it is sent
/// and already has is not applied, and the `scroll` event that applying one
/// causes reports the position Rust already holds, which goes no further.
fn scroll_bridge_script(element_id: &str) -> String {
    // Through JSON, as everywhere a value goes into a script.
    let id = serde_json::to_string(element_id).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"
        const id = {id};
        let el = document.getElementById(id);
        for (let frame = 0; !el && frame < 600; frame++) {{
            await new Promise((resolve) => requestAnimationFrame(resolve));
            el = document.getElementById(id);
        }}
        if (!el) {{ return; }}

        let queued = false;
        el.addEventListener("scroll", () => {{
            if (queued) {{ return; }}
            queued = true;
            requestAnimationFrame(() => {{
                queued = false;
                dioxus.send(el.scrollTop);
            }});
        }}, {{ passive: true }});

        while (true) {{
            const position = await dioxus.recv();
            if (!el.isConnected) {{ return; }}
            if (Math.abs(el.scrollTop - position) > {SCROLL_SYNC_THRESHOLD}) {{
                el.scrollTop = position;
            }}
        }}
        "#
    )
}

#[cfg(test)]
mod inject_css_tests {
    use super::*;

    fn red() -> CssHandler {
        let mut css = CssHandler::new();
        css.color(rgb::RGBA8::new(255, 0, 0, 255));
        css
    }

    #[test]
    fn a_tag_without_a_style_gets_one() {
        let css = red();
        let html = inject_css_into_html_elements("<p>Text</p>", &css);
        assert_eq!(html, format!("<p style=\"{css}\">Text</p>"));
    }

    /// A browser keeps only the first of two `style` attributes, so a second
    /// one would leave the injected colour without effect.
    #[test]
    fn an_existing_style_is_extended_and_not_doubled() {
        let css = red();
        let html = inject_css_into_html_elements(
            r#"<td style="text-align: left" class="cell">x</td>"#,
            &css,
        );
        assert_eq!(html.matches("style=").count(), 1, "{html}");
        assert!(
            html.contains(&format!("style=\"text-align: left;{css}\"")),
            "{html}"
        );
        assert!(html.contains("class=\"cell\""), "{html}");
    }

    /// `data-style` is another attribute; its end must not be taken for a
    /// `style` of its own.
    #[test]
    fn an_attribute_ending_in_style_is_not_the_style() {
        let css = red();
        let html = inject_css_into_html_elements(r#"<p data-style="note">x</p>"#, &css);
        assert_eq!(html, format!(r#"<p style="{css}" data-style="note">x</p>"#));
    }

    #[test]
    fn a_style_in_single_quotes_is_extended_too() {
        let css = red();
        let html = inject_css_into_html_elements("<td style='text-align:left'>x</td>", &css);
        assert_eq!(html, format!(r#"<td style="text-align:left;{css}">x</td>"#));
    }

    #[test]
    fn an_unquoted_style_is_extended_too() {
        let css = red();
        let html = inject_css_into_html_elements("<td style=text-align:left>x</td>", &css);
        assert_eq!(html, format!(r#"<td style="text-align:left;{css}">x</td>"#));
    }

    #[test]
    fn tags_that_are_not_drawn_are_left_alone() {
        let html = inject_css_into_html_elements("<br><hr/><script src=\"a.js\">", &red());
        assert_eq!(html, "<br><hr/><script src=\"a.js\">");
    }

    #[test]
    fn closing_tags_are_left_alone() {
        let html = inject_css_into_html_elements("<em>a</em>", &red());
        assert!(html.ends_with("a</em>"), "{html}");
    }

    #[test]
    fn a_quote_in_the_style_cannot_end_the_attribute() {
        let mut css = CssHandler::new();
        css.font_family(crate::logic::css::CssFontFamily {
            family: Some("\"Odd\" Font".to_string()),
            ..Default::default()
        });
        let html = inject_css_into_html_elements("<p>x</p>", &css);
        assert!(!html.contains("\"Odd\""), "{html}");
        assert!(html.contains("&quot;Odd&quot;"), "{html}");
    }
}
