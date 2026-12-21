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
/// When `running_presentation` is `Some`, a bidirectional scroll sync polling loop runs
/// to keep the scroll position consistent between the presentation window and the
/// presenter console preview. The mechanism works as follows:
///
/// - Both windows (presentation and presenter console) share the same
///   `Signal<Vec<RunningPresentation>>` context handle. Writes from one window are
///   immediately visible to `.peek()` in the other.
/// - Every 50ms, the loop reads the DOM `scrollTop` of the `.markdown-slide` element
///   and compares it against the last known position:
///   - **Local scroll detected** (DOM changed): the new position is written to the
///     shared signal's `markdown_scroll_position` field, so the other window picks it up.
///   - **Remote scroll detected** (signal changed): the DOM `scrollTop` is updated via
///     JavaScript to match the signal value.
/// - A threshold of 2px prevents feedback loops between the two directions.
/// - DOM values are read via `document::eval` with an explicit `return` inside an IIFE,
///   which is required by Dioxus 0.7's desktop eval to propagate return values to Rust.
///
/// When `running_presentation` is `None` (used in static grid thumbnails), the polling
/// loop exits immediately and no synchronization takes place.
#[component]
pub(super) fn MarkdownSlideComponent(
    html_content: String,
    running_presentation: Option<Signal<RunningPresentation>>,
    main_content_font: FontRepresentation,
) -> Element {
    /// Minimum pixel difference to trigger a scroll position sync update
    const SCROLL_SYNC_THRESHOLD: f64 = 2.0;
    /// Polling interval in milliseconds
    const POLL_MS: u32 = 50;

    // Access the shared context signal directly — both windows (presentation
    // and presenter console) share the exact same Signal handle, so writes
    // from one window are immediately visible to .peek() in the other.
    let mut shared: Signal<Vec<RunningPresentation>> = use_shared_presentations();

    let font_css = markdown_font_css(main_content_font.clone());

    let mut html_content_css = CssHandler::new();
    html_content_css.set_important(true);
    html_content_css.color(main_content_font.color);

    let html_content = inject_css_into_html_elements(&html_content, &html_content_css);

    // Bidirectional scroll sync polling loop. Runs only when running_presentation
    // is Some (i.e. in the interactive presentation/preview, not in static thumbnails).
    // Reads/writes the shared context signal directly, bypassing local signal chains,
    // because reactive use_effect subscriptions don't reliably wake other windows'
    // event loops in Dioxus desktop (each window runs a separate VirtualDom).
    //
    // The loop captures the slide position at mount time and exits immediately if the
    // position changes (i.e. slide change). This ensures scroll sync never interferes
    // with slide navigation — slide changes always take priority.
    use_future(move || async move {
        // No sync needed for static thumbnails
        if running_presentation.is_none() {
            return;
        }

        // Capture the slide position when this component was mounted.
        // If the position changes, we must stop immediately — the component will
        // be unmounted/recreated for the new slide anyway.
        let initial_position = shared.peek().first().and_then(|rp| rp.position.clone());

        let mut last_pos: f64 = 0.0;
        loop {
            // Sleep using a JS-level await to keep the WebView event loop alive.
            // A Rust-side sleep (tokio/async_std) would not pump the WebView.
            let js_sleep = format!("await new Promise(r => setTimeout(r, {POLL_MS}))");
            let _ = document::eval(&js_sleep).await;

            // Check if the slide position changed — if so, stop this loop immediately.
            // Slide changes must never be interfered with by scroll sync writes.
            let current_position = shared.peek().first().and_then(|rp| rp.position.clone());
            if current_position != initial_position {
                break;
            }

            // Read the current DOM scroll position via JS eval.
            // Note: Dioxus 0.7 desktop eval requires an explicit `return` inside an
            // IIFE to propagate values back to Rust — a bare expression returns null.
            let dom_pos = {
                let js = r#"
                    return (function() {
                        var el = document.querySelector('.markdown-slide');
                        return el ? el.scrollTop : -1;
                    })();
                "#;
                document::eval(js)
                    .await
                    .ok()
                    .and_then(|val| val.as_f64())
                    .unwrap_or(-1.0)
            };
            // Element not yet in the DOM (e.g. during initial render); retry next tick
            if dom_pos < 0.0 {
                continue;
            }

            // Read the shared signal without subscribing (peek avoids triggering re-renders)
            let signal_pos = shared
                .peek()
                .first()
                .map(|rp| rp.markdown_scroll_position)
                .unwrap_or(0.0);

            if (dom_pos - last_pos).abs() > SCROLL_SYNC_THRESHOLD {
                // Local user scrolled — push the new position to the shared signal
                // so the other window (presenter console or presentation) picks it up
                last_pos = dom_pos;
                if (signal_pos - dom_pos).abs() > SCROLL_SYNC_THRESHOLD
                    && let Some(first) = shared.write().first_mut()
                {
                    first.markdown_scroll_position = dom_pos;
                }
            } else if (signal_pos - last_pos).abs() > SCROLL_SYNC_THRESHOLD {
                // Remote scroll detected (the other window updated the signal) —
                // apply the new scroll position to this window's DOM
                last_pos = signal_pos;
                let js = format!(
                    r#"
                    var el = document.querySelector('.markdown-slide');
                    if (el) {{ el.scrollTop = {}; }}
                    "#,
                    signal_pos
                );
                let _ = document::eval(&js).await;
            }
        }
    });

    rsx! {
        div {
            class: "markdown-slide",
            style: format!(
                "overflow-y: auto; max-height: 100%; padding: 1em 2em; box-sizing: border-box; {}",
                font_css,
            )
                .to_string(),
            dangerous_inner_html: html_content,
        }
    }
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
