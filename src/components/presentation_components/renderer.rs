//! Drawing one slide: the stage, its background and the content on it,
//! whatever kind of slide it is.

use super::*;

#[component]
pub fn PresentationRendererComponent(
    /// The running presentation as a signal: This will be changed by the component if the user moves the current slide
    running_presentation: Signal<RunningPresentation>,
    /// What this rendering is for. Defaults to [`PresentationRole::Audience`]:
    /// the presentation window renders it without saying so, and every other
    /// view has to name itself.
    #[props(default)]
    role: PresentationRole,
    /// The design to draw with, when it is not the chapter's own.
    ///
    /// `None` draws every chapter in the design it carries — the audience
    /// window, a card in the list of designs. A surface that shows the
    /// presentation in a design of its *own* names it here: the design
    /// editor's live preview, whose chapter carries no design at all and which
    /// therefore came out in Cantara's defaults whatever was being edited.
    #[props(default)]
    design: Option<PresentationDesign>,
) -> Element {
    // Handed down rather than threaded through every slide component between
    // here and the `<video>` element that needs it. What a rendering is *for*
    // is the same for everything inside it, and the only thing that asks is
    // several layers down — see [`VideoSlideComponent`].
    use_context_provider(|| role);

    let current_slide: Memo<Option<Slide>> =
        use_memo(move || running_presentation.read().get_current_slide());

    let current_slide_number: Memo<usize> =
        use_memo(move || match running_presentation.read().clone().position {
            Some(position) => position.slide_total(),
            None => 0,
        });

    // Starts *shown*, and is flipped off and on again to replay the entry
    // animation — see the timer below and `onmounted`.
    //
    // Not hidden until the element has mounted: that is a browser event, and
    // a rendering that never gets one would have no slide in it at all. The
    // network stream renders these very components to HTML (see
    // [`crate::components::stream_render`]) and would come out as a
    // background and nothing else. Content that exists only after a mount is content no
    // server-side rendering can produce.
    //
    // The animation is unaffected: it is a CSS class on the slide container,
    // and a CSS animation plays when the element is inserted into the document
    // — which happens on the first render either way.
    let mut presentation_is_visible = use_signal(|| true);

    let is_black_screen = use_memo(move || running_presentation.read().is_black_screen);

    // Derive the CSS transition class for the current chapter.
    let transition_class = use_memo(move || {
        match running_presentation.read().get_current_transition() {
            SlideTransition::None => "",
            SlideTransition::Fade => "presentation-fade-in",
            SlideTransition::SlideFromRight => "presentation-slide-from-right",
            SlideTransition::SlideFromLeft => "presentation-slide-from-left",
            SlideTransition::ZoomIn => "presentation-zoom-in",
            // The morph is driven by `morph_transition.js`, which watches for
            // the class rather than being told about the change.
            SlideTransition::Morph => "presentation-morph",
        }
    });

    let watch_only = use_hook(watches_only);

    let mut go_to_next_slide = move || {
        if !watch_only {
            running_presentation.write().next_slide();
        }
    };

    let mut go_to_previous_slide = move || {
        if !watch_only {
            running_presentation.write().previous_slide();
        }
    };

    // The slide on the stage, and what identifies the element it lives in.
    //
    // For everything but a PDF that is the slide number, so each slide gets an
    // element of its own — which is the only thing that starts a CSS animation
    // and therefore the only way the configured effect runs at all.
    //
    // For a PDF it is the *document*. Stepping through its pages then reuses
    // one element, and with it one canvas, so the page on screen stays until
    // the next has been drawn beside it and copied across: no empty screen
    // between two pages, whatever the effect. The effect itself is started by
    // `pdf_viewer.js` at the moment the new page appears, so the container
    // carries none — see [`crate::logic::pdf::show`].
    //
    // The slides of a presentation made elsewhere share one as well, for the
    // same reason and because their effects start from what is on screen. See
    // [`office`].
    let stage: Memo<Option<(String, Slide, SlideLanguages, &'static str)>> = use_memo(move || {
        let slide = current_slide.read().clone()?;
        let languages = running_presentation.read().get_current_languages();
        match shared_element_of(&slide.slide_content) {
            Some(element) => Some((element, slide, languages, "")),
            None => Some((
                format!("slide:{}", current_slide_number()),
                slide,
                languages,
                transition_class(),
            )),
        }
    });

    // The presentation window measures the size it is actually laid out at and
    // publishes it, so that anything showing the same slide beside it — the
    // console's preview, its overview — lays it out at exactly the same size
    // and breaks its lines in the same places.
    //
    // Only the window the audience is looking at does this: it is the one
    // whose layout everything else has to match — and only one of them where
    // there are several, see `sets_the_layout`. Watched rather than measured
    // once, because a window that is not fullscreen can be resized in the
    // middle of a presentation.
    #[cfg(feature = "desktop")]
    let sets_the_layout = {
        let shown =
            use_hook(try_consume_context::<crate::components::selection_components::ShownView>);
        move || shown.is_none_or(|view| crate::components::window_host::sets_the_layout(view.0))
    };
    #[cfg(not(feature = "desktop"))]
    let sets_the_layout = || true;
    use_effect(move || {
        if !role.is_audience_view() {
            return;
        }
        spawn(async move {
            loop {
                if sets_the_layout()
                    && let Ok(measured) = document::eval(
                        "var el = document.querySelector('.presentation');
                     if (!el) return null;
                     return { w: el.clientWidth, h: el.clientHeight };",
                    )
                    .await
                    && let (Some(width), Some(height)) = (
                        measured.get("w").and_then(|w| w.as_f64()),
                        measured.get("h").and_then(|h| h.as_f64()),
                    )
                    && width > 0.0
                    && height > 0.0
                {
                    let measured = Some((width, height));
                    if running_presentation.peek().presentation_layout != measured {
                        running_presentation.write().presentation_layout = measured;
                    }
                }
                let _ = document::eval("await new Promise(r => setTimeout(r, 500))").await;
            }
        });
    });

    // Auto-advance timer: each time the slide changes, a new `spawn`-ed task
    // is launched via `use_effect`. A generation counter ensures that only the
    // most-recent timer fires – if the user (or a previous timer) navigated to
    // a new slide before the sleep completed, the old task detects the changed
    // generation and exits without advancing again.
    //
    // Only a view that [`PresentationRole::fires_timer`] does this. Without the
    // guard every window hosting a `PresentationRendererComponent` would
    // advance the slide independently, and slides would be skipped as fast as
    // there are windows.
    let mut timer_generation: Signal<u64> = use_signal(|| 0);

    use_effect(move || {
        // Track slide changes by reading current_slide_number (subscribes to it)
        let _ = current_slide_number();

        // A viewer is moved on by the presenting computer's timer, not its own.
        if !role.fires_timer() || watch_only {
            return;
        }

        // Increment the generation so any in-flight timer task will abort.
        let generation_id = {
            let mut g = timer_generation.write();
            *g += 1;
            *g
        };

        let timer_opt = running_presentation.read().get_current_timer_settings();
        if let Some(timer) = timer_opt {
            let after_last = timer.after_last_slide;
            // Read through the setting's own bound rather than used as it
            // stands: `setTimeout` takes a signed 32-bit count of
            // milliseconds, and a value past that fires at once rather than
            // never. See [`SlideTimerSettings::usable_seconds`].
            let seconds =
                crate::logic::settings::SlideTimerSettings::usable_seconds(timer.timer_seconds)
                    as u64;
            let ms = seconds * 1000;

            spawn(async move {
                // Sleep via JS setTimeout – works on both desktop (WebView) and web.
                // A pure Rust sleep (tokio/async_std) does not pump the WebView event loop.
                // The generation counter (checked below) is sufficient to prevent a stale
                // sleeping task from advancing the slide after the user navigated away.
                let js_sleep = format!("await new Promise(r => setTimeout(r, {ms}))");
                let _ = document::eval(&js_sleep).await;

                // If the slide changed while we were sleeping, abort.
                if *timer_generation.peek() != generation_id {
                    return;
                }

                let is_last = running_presentation.peek().is_last_slide_in_chapter();
                match (is_last, after_last) {
                    (true, AfterLastSlide::RestartCurrentChapter) => {
                        running_presentation.write().restart_current_chapter();
                    }
                    _ => {
                        running_presentation.write().next_slide();
                    }
                }
                presentation_is_visible.set(false);
                presentation_is_visible.set(true);
            });
        }
    });

    // Stop rendering if no slide can be rendered.
    if current_slide.read().clone().is_none() {
        return rsx! { NoPresentationData {} };
    }

    // The named design goes through a signal: a memo only reruns when a
    // signal it reads changes, and a prop is not one. Reading the prop from
    // the memo below kept the design of the first render, so the editor's
    // preview showed the picture and colour that were set when it opened and
    // nothing that was changed afterwards.
    let mut named_design: Signal<Option<PresentationDesign>> = use_signal(|| design.clone());
    if *named_design.peek() != design {
        named_design.set(design);
    }

    let current_design = use_memo(move || {
        named_design().unwrap_or_else(|| {
            running_presentation
                .read()
                .get_current_presentation_design()
        })
    });

    // The current presentation design settings
    let current_pds =
        use_memo(
            move || match current_design.read().presentation_design_settings.clone() {
                PresentationDesignSettings::Template(template) => template,
                _ => PresentationDesignTemplate::default(),
            },
        );

    // The stage this presentation stands on — the same one
    // [`StaticSlideRendererComponent`] builds, from the same function. See
    // [`stage_style`]. Named for the style rather than the stage, because
    // `stage` below is the other half of the word: which slides are standing
    // on it.
    let stage_css: Memo<String> = use_memo(move || stage_style(&current_pds()));

    // Have the scaled-down background made, for the views that will use it.
    //
    // Asking here rather than where the picture is read, because that happens
    // while the view is being drawn and must not start any work. The counter is
    // read below so that the tile is redrawn once the small copy has landed;
    // until then it shows the full picture and looks no different.
    let mut thumbnails_ready: Signal<u64> = use_signal(crate::logic::images::thumbnail_generation);
    use_effect(move || {
        if role.is_audience_view() {
            return;
        }
        let Some(path) = current_pds()
            .background_image
            .as_ref()
            .map(|image| image.as_source().path.clone())
        else {
            return;
        };
        if crate::logic::images::thumbnail(&path).is_some() {
            return;
        }
        crate::logic::images::prepare_thumbnails(vec![path]);

        // A background thread cannot write to a signal, so the view looks for
        // the result instead and stops as soon as it is in.
        spawn(async move {
            loop {
                let generation = crate::logic::images::thumbnail_generation();
                if generation != *thumbnails_ready.peek() {
                    thumbnails_ready.set(generation);
                }
                if !crate::logic::images::thumbnails_in_progress() {
                    return;
                }
                let _ = document::eval("await new Promise(r => setTimeout(r, 100))").await;
            }
        });
    });

    // A viewer's screen is filled by the picture, whatever this renderer's role
    // says about it, so it gets the full one.
    #[cfg(feature = "network")]
    let pictures_by_name =
        use_hook(|| try_consume_context::<crate::logic::contexts::PicturesByName>().is_some());
    #[cfg(not(feature = "network"))]
    let pictures_by_name = false;
    let background_css: Memo<String> = use_memo(move || {
        // Read so that this is rebuilt when the scaled copy arrives.
        let _ = thumbnails_ready();
        let pds = current_pds();

        // A `url()` pointing into the file system is as unreachable for the
        // page as an `img` source is, so the picture is inlined the same way.
        //
        // Everything that is not the audience's screen takes the scaled-down
        // copy. A design's background is a photograph off a camera, several
        // thousand pixels across, and the design tiles in the settings show it
        // four hundred pixels wide — where it is not merely displayed small but
        // rescaled on every paint. Scrolling past two of those asks for that
        // sixty times a second; on the wall the full picture is the point, in a
        // tile it is what makes the page stutter.
        //
        // The small copy is only taken when it is already there. Nothing here
        // may wait for a file: this runs while the view is being drawn.
        //
        // Finding the picture is this renderer's own business; what is done
        // with it once found is [`stage_background_style`], which the static
        // renderer uses as well.
        let source = pds.background_image.as_ref().and_then(|image| {
            let path = &image.as_source().path;
            if !role.is_audience_view()
                && !pictures_by_name
                && let Some(small) = crate::logic::images::thumbnail(path)
            {
                return Some(small);
            }
            crate::logic::contexts::picture_address(&path.to_string_lossy())
        });

        stage_background_style(&pds, source.as_deref())
    });

    rsx! {
        document::Link { rel: "stylesheet", href: PRESENTATION_CSS }
        document::Script { src: PRESENTATION_JS }
        document::Script { src: SLIDE_FIT_JS }
        document::Script { src: MORPH_JS }
        div {
            class: "presentation",
            style: "{stage_css}",

            tabindex: 0,
            onkeydown: move |event: Event<KeyboardData>| {
                let key = event.key();
                match key {
                    Key::Named(NamedKey::ArrowRight) | Key::Named(NamedKey::ArrowDown) | Key::Named(NamedKey::PageDown) | Key::Named(NamedKey::Enter) => go_to_next_slide(),
                    Key::Character(ref c) if c == " " => go_to_next_slide(),
                    Key::Named(NamedKey::ArrowLeft) | Key::Named(NamedKey::ArrowUp) | Key::Named(NamedKey::PageUp) => go_to_previous_slide(),
                    _ => {}
                }
            },
            onclick: move |_| {
                go_to_next_slide();
            },
            onmounted: move |_| {
                presentation_is_visible.set(true);
            },
            // Black screen overlay, the same one the static renderer puts
            // over a preview of a blacked-out screen.
            if is_black_screen() {
                div { style: BLACK_SCREEN_STYLE }
            }
            div { class: "background", style: background_css() }
            // A keyed list of one, so that the key decides the element's
            // identity — outside a list it does not, which is why the
            // configured effect used to be re-triggered by hand in the click
            // and key handlers, and therefore not at all when the slide was
            // changed from the presenter console.
            if presentation_is_visible() {
                for (identity , slide , languages , transition) in stage() {
                    {
                        let slide_content = slide.slide_content;
                        let container_style = slide_container_style(&slide_content);

                        rsx! {
                            div {
                                key: "{identity}",
                                class: "slide-container {transition}",
                                style: "{container_style}",
                                SlideContentRenderer {
                                    slide_content,
                                    languages,
                                    pds: current_pds(),
                                    running_presentation: Some(running_presentation),
                                    transition: transition_class(),
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn EmptySlideComponent() -> Element {
    rsx! {
        div { class: "empty-content" }
    }
}

/// Determines the container style for a slide based on its content type.
/// Picture and markdown slides need `height: 100%` to fill the grid cell,
/// so that their content can scroll or scale within a constrained area.
/// What is drawn over a slide when the projection is blacked out.
///
/// One string for the two renderers. A black screen that only one of them knew
/// about is what the console showed for a service that had been blacked out:
/// the wall went black and the preview beside the operator went on showing the
/// slide.
pub(crate) const BLACK_SCREEN_STYLE: &str = "position: absolute; top: 0; left: 0; width: 100%; height: 100%; \
     background-color: black; z-index: 1000;";

/// The style of the `.presentation` element for a design: the stage every
/// slide stands on.
///
/// One function for the two renderers, because the stage is not what
/// distinguishes them. Written twice it drifted, and each difference was a
/// preview that lied about what the room was seeing — the vertical alignment
/// of a design was the plainest of them, since a stage that centres its slide
/// and one that does not are two different screens.
fn stage_style(pds: &PresentationDesignTemplate) -> String {
    let font = pds
        .fonts
        .first()
        .cloned()
        .unwrap_or_else(FontRepresentation::default);

    let mut css = CssHandler::new();
    // All of it, for the reason a design is a design: what the service asked
    // for beats anything a stylesheet has to say about a `div`.
    css.set_important(true);
    css.background_color(pds.background_color);
    css.padding_left(pds.padding.left.clone());
    css.padding_right(pds.padding.right.clone());
    css.padding_top(pds.padding.top.clone());
    css.padding_bottom(pds.padding.bottom.clone());
    css.text_align(font.horizontal_alignment);
    css.color(font.color);
    css.place_items(match pds.vertical_alignment {
        VerticalAlign::Top => PlaceItems::StartStretch,
        VerticalAlign::Middle => PlaceItems::CenterStretch,
        VerticalAlign::Bottom => PlaceItems::EndStretch,
    });
    css.to_string()
}

/// The style of the `.background` layer under a slide.
///
/// `source` is the picture as the caller could get it — the two renderers find
/// it differently, one from a hook and one from whatever is already in memory,
/// and that difference is the only one there is. What is *done* with it is
/// here, once.
fn stage_background_style(pds: &PresentationDesignTemplate, source: Option<&str>) -> String {
    let mut css = CssHandler::new();
    css.set_important(true);
    match source {
        Some(source) => {
            css.background_image(source);
            css.background_size("cover");
            css.background_position("center");
            css.background_repeat("no-repeat");
            css.opacity(1.0 - pds.background_transparency as f32 / 100.0f32);
        }
        // Nothing to show, and nothing to show through: a layer left at full
        // opacity with no picture in it is a rectangle of its own colour over
        // the design's.
        None => {
            css.background_image_none();
            css.opacity(0.0);
        }
    }
    css.to_string()
}

fn slide_container_style(slide_content: &SlideContent) -> &'static str {
    match slide_content {
        // A video is fitted into the cell like a picture, so it needs one with
        // a height: `height: 100%` against a parent that has none is zero.
        //
        // A PDF page is here for the same reason, and it took a browser to
        // notice: on this machine pdf.js sizes the canvas itself, so the cell
        // having no height never showed. Over the network the page is an
        // image, and an image told to be `100%` of a parent with no height is
        // left at its own size — which is exactly how a page came out sitting
        // small in the middle of the design's background.
        SlideContent::SimplePicture(_) | SlideContent::Video(_) | SlideContent::PdfPage(_) => {
            "height: 100%;"
        }
        // A markdown slide scrolls, so it needs the whole cell to scroll
        // inside; the same slide holding plain lyrics is laid out by the
        // design and must not be stretched.
        SlideContent::SingleLanguageMainContent(main_slide)
            if get_markdown_html(&main_slide.clone().main_text()).is_some() =>
        {
            "height: 100%;"
        }
        _ => "",
    }
}

/// Renders the content of a single slide based on its [SlideContent] type.
/// Shared between [PresentationRendererComponent] and [StaticSlideRendererComponent]
/// to avoid duplicating the slide content matching logic.
/// The meta information line a slide carries, if any.
///
/// Which slides get one is decided by the song library from
/// `ShowMetaInformation`; the renderer only has to put it on screen.
/// `SingleLanguageMainContentSlide::meta_text` is private in the song library
/// and has no accessor, so it is read through serde — the same workaround this
/// module already uses for `SimplePictureSlide::picture_path`.
pub(crate) fn meta_text_of(slide_content: &SlideContent) -> Option<String> {
    let text = match slide_content {
        SlideContent::Title(title) => title.meta_text.clone(),
        SlideContent::MultiLanguageMainContent(multi) => multi.meta_text.clone(),
        SlideContent::Complex(complex) => complex.meta_text.clone(),
        SlideContent::SingleLanguageMainContent(_) => {
            serde_json::to_value(slide_content).ok().and_then(|value| {
                value
                    .as_object()
                    .and_then(|map| map.values().next())
                    .and_then(|inner| inner.get("meta_text"))
                    .and_then(|meta| meta.as_str())
                    .map(String::from)
            })
        }
        // None of these carry text of their own to say anything about.
        SlideContent::Empty(_)
        | SlideContent::SimplePicture(_)
        | SlideContent::PdfPage(_)
        | SlideContent::Video(_) => None,
    };
    text.filter(|text| !text.trim().is_empty())
}

/// Declares the `@font-face` rules for the fonts bundled in `assets/fonts/`.
///
/// Needed in every window that draws text with a bundled family — the app shell
/// and each presentation window are separate documents, so the rules cannot be
/// inherited.
#[component]
pub fn BundledFontFaces() -> Element {
    // The fonts that came with an imported design are declared alongside the
    // bundled ones: to everything that draws, both are simply families that
    // exist. See [`crate::logic::fonts`].
    let css = use_hook(|| {
        format!(
            "{}{}",
            crate::logic::fonts::bundled_font_face_css(),
            crate::logic::fonts::imported_font_face_css()
        )
    });

    if css.is_empty() {
        return rsx! {};
    }

    rsx! {
        document::Style { {css} }
    }
}

/// The meta information line in the corner of a content slide.
///
/// Rendered as an overlay rather than inside the slide, because the slide
/// container is sized to its content — anything positioned inside it would
/// land on top of the last line of lyrics instead of at the bottom of the
/// screen.
#[component]
fn MetaTextCorner(text: String, meta_font: FontRepresentation) -> Element {
    let style = {
        let mut css = CssHandler::new();
        css.set_important(true);
        // The design's meta font already carries the intended colour.
        css.opacity(1.0);
        css.extend(&CssHandler::from(meta_font));
        css.to_string()
    };

    rsx! {
        div { class: "slide-meta-corner", style: "{style}", "{text}" }
    }
}

#[component]
fn SlideContentRenderer(
    slide_content: SlideContent,
    languages: SlideLanguages,
    pds: PresentationDesignTemplate,
    running_presentation: Option<Signal<RunningPresentation>>,
    /// The effect a PDF page should arrive with. Every other slide gets its
    /// effect from its container being created; a PDF page's canvas is kept
    /// between pages, so it has to be told.
    #[props(default)]
    transition: String,
) -> Element {
    let meta_text = meta_text_of(&slide_content);
    let meta_font = pds.get_default_meta_font();

    // The title slide shows the meta information right below the headline, so
    // it reads as part of the title. Every other slide keeps it out of the way
    // in the bottom corner.
    let is_title_slide = matches!(slide_content, SlideContent::Title(_));

    let content_box = pds
        .content_box
        .as_ref()
        .and_then(|content_box| content_box_of(content_box, &slide_content, &pds));

    rsx! {
        if let Some((class, style)) = content_box {
            div { class, style,
                {slide_body(slide_content, languages, pds, running_presentation, transition)}
            }
        } else {
            {slide_body(slide_content, languages, pds, running_presentation, transition)}
        }
        if let Some(text) = meta_text {
            if !is_title_slide {
                MetaTextCorner { text, meta_font }
            }
        }
    }
}

/// The box behind the words of a slide, as the class and the style of the
/// element around them. `None` for a slide without words: a picture has
/// nothing that needs one.
fn content_box_of(
    content_box: &ContentBox,
    slide_content: &SlideContent,
    pds: &PresentationDesignTemplate,
) -> Option<(&'static str, String)> {
    let mut full_width = content_box.full_width;
    let mut class = "slide-content-box";
    // The room a staff of limited width needs.
    let mut staff_width = None;
    match slide_content {
        SlideContent::Title(_) | SlideContent::MultiLanguageMainContent(_) => {}
        SlideContent::SingleLanguageMainContent(main) => {
            // A Markdown slide scrolls inside the box.
            if get_markdown_html(&main.clone().main_text()).is_some() {
                class = "slide-content-box slide-content-box-scrolling";
            }
        }
        SlideContent::Complex(complex) => {
            if complex.rows.iter().any(|row| row.is_notation()) {
                match pds.notation.widest_staff() {
                    Some(widest) if pds.notation.width_percent >= 100.0 => {
                        staff_width = Some(widest);
                    }
                    // A staff is as wide as what it is in, so there is no
                    // width of its own for the box to take.
                    _ => full_width = true,
                }
            }
        }
        SlideContent::Empty(_)
        | SlideContent::SimplePicture(_)
        | SlideContent::Video(_)
        | SlideContent::PdfPage(_) => return None,
    }

    let place = if full_width {
        "width: 100%;"
    } else {
        // Where the words themselves stand.
        let font = match slide_content {
            SlideContent::Title(_) => pds.get_default_headline_font(),
            _ => pds.get_default_font(),
        };
        match font.horizontal_alignment {
            HorizontalAlign::Centered => "width: fit-content; margin: 0 auto;",
            HorizontalAlign::Right => "width: fit-content; margin: 0 0 0 auto;",
            _ => "width: fit-content; margin: 0 auto 0 0;",
        }
    };
    let padding = content_box.padding.max(0.0);
    let room = staff_width
        .map(|staff| format!(" min-width: min(100%, {}px);", staff + 2.0 * padding))
        .unwrap_or_default();
    let style = format!(
        "{place}{room} background-color: {}; border-radius: {}px; padding: {padding}px;",
        CssValue::Rgba(content_box.color),
        content_box.corner_radius.max(0.0),
    );
    Some((class, style))
}

/// The slide itself, without the meta information line.
fn slide_body(
    slide_content: SlideContent,
    languages: SlideLanguages,
    pds: PresentationDesignTemplate,
    running_presentation: Option<Signal<RunningPresentation>>,
    transition: String,
) -> Element {
    match slide_content {
        SlideContent::Title(title_slide) => rsx! {
            TitleSlideComponent {
                title_slide: title_slide,
                title_font_representation: pds.get_default_headline_font(),
                meta_font: pds.get_default_meta_font(),
                bold: pds.title_bold,
                balanced: pds.balance_lines,
                meta_distance: pds.main_content_spoiler_content_padding,
            }
        },
        SlideContent::SingleLanguageMainContent(main_slide) => {
            let text = main_slide.clone().main_text();
            if let Some(html) = get_markdown_html(&text) {
                let html_owned = crate::logic::presentation::clean_html(html);
                rsx! {
                    MarkdownSlideComponent {
                        html_content: html_owned,
                        running_presentation,
                        main_content_font: pds.get_default_font(),
                        language: languages.of(0).map(String::from),
                    }
                }
            } else {
                rsx! {
                    SingleLanguageMainContentSlideRenderer {
                        main_slide: main_slide,
                        main_content_font: pds.get_default_font(),
                        spoiler_content_font: pds.get_default_spoiler_font(),
                        distance: pds.main_content_spoiler_content_padding,
                        languages,
                        balanced: pds.balance_lines,
                    }
                }
            }
        }
        SlideContent::MultiLanguageMainContent(multi_slide) => rsx! {
            MultiLanguageMainContentSlideRenderer {
                multi_slide: multi_slide,
                main_content_font: pds.get_default_font(),
                spoiler_content_font: pds.get_default_spoiler_font(),
                distance: pds.main_content_spoiler_content_padding,
                languages,
                balanced: pds.balance_lines,
            }
        },
        SlideContent::Complex(complex_slide) => rsx! {
            ComplexSlideRenderer {
                complex_slide: complex_slide,
                pds: pds,
                languages,
            }
        },
        SlideContent::Empty(_) => rsx! {
            EmptySlideComponent {}
        },
        SlideContent::SimplePicture(picture_slide) => rsx! {
            SimplePictureSlideComponent {
                picture_slide: picture_slide,
                transition,
                live: running_presentation.is_some(),
            }
        },
        SlideContent::PdfPage(pdf_slide) => rsx! {
            PdfPageCanvas {
                pdf_path: pdf_slide.pdf_path.clone(),
                page_num: pdf_slide.page_number,
            }
        },
        SlideContent::Video(video_slide) => rsx! {
            VideoSlideComponent { video_slide: video_slide, running_presentation }
        },
    }
}

/// A static (non-interactive) slide renderer that renders a single slide with
/// its presentation design. Used for the console's overview thumbnails and for
/// its preview of what the phones are showing.
///
/// The same stage as [`PresentationRendererComponent`] — the same root style,
/// the same background layer, the same black screen — with the interactivity
/// left out: no click or keyboard handlers, no transitions, no timer. What it
/// draws is a slide, not a presentation being run.
#[component]
pub fn StaticSlideRendererComponent(
    slide: Slide,
    /// The languages of the slide's texts, so that its words are divided here
    /// where the presentation divides them.
    #[props(default)]
    languages: SlideLanguages,
    presentation_design: PresentationDesign,
    /// Whether the projection is blacked out.
    ///
    /// A preview of a screen that has been blacked out has to be black, or the
    /// console shows the operator a slide the room cannot see. Off by default:
    /// a thumbnail in the overview is a picture of a slide rather than of a
    /// screen, and the whole overview going black would say nothing about
    /// which slide is up.
    #[props(default)]
    blacked_out: bool,
) -> Element {
    // A monitor design has a template too, and this is asked to draw one: the
    // speaker layout renders the slide it is showing with the design it was
    // given. Matching on `Template` alone gave a monitor design the *default*
    // template, so a slide on a stage monitor came out in Cantara's colours
    // rather than the ones the design was set up with.
    let pds = presentation_design
        .presentation_design_settings
        .template()
        .cloned()
        .unwrap_or_default();

    // Asked for before anything is drawn, and drawn without it until it is
    // there — this view must never wait for a file.
    let background_source = use_inlined_picture(
        pds.background_image
            .as_ref()
            .map(|image| image.as_source().path.clone()),
    );

    let stage = stage_style(&pds);
    let background_css = stage_background_style(&pds, background_source.as_deref());

    let slide_content = slide.slide_content;
    let container_style = slide_container_style(&slide_content);

    rsx! {
        document::Link { rel: "stylesheet", href: PRESENTATION_CSS }
        document::Script { src: PRESENTATION_JS }
        document::Script { src: SLIDE_FIT_JS }
        div { class: "presentation", style: "{stage}",
            if blacked_out {
                div { style: BLACK_SCREEN_STYLE }
            }
            div { class: "background", style: "{background_css}" }
            div { class: "slide-container", style: "{container_style}",
                SlideContentRenderer { slide_content, languages, pds }
            }
        }
    }
}

#[cfg(test)]
mod stage_tests {
    use super::*;

    /// A picture slide, built the way [`get_picture_path`] reads one — the
    /// song library keeps the path private.
    fn picture(path: &str) -> SlideContent {
        SlideContent::SimplePicture(
            serde_json::from_value(serde_json::json!({ "picture_path": path }))
                .expect("a picture slide is its path"),
        )
    }

    /// Every page of one PDF shares an element, so stepping through it keeps
    /// the page that is up until the next has been drawn. What identifies that
    /// element is therefore the document, and it must not change with the
    /// page.
    #[test]
    fn every_page_of_one_pdf_belongs_to_the_same_element() {
        let first = Slide::new_pdf_page_slide("handout.pdf".to_string(), 1);
        let second = Slide::new_pdf_page_slide("handout.pdf".to_string(), 7);

        assert_eq!(
            pdf_document_of(&first.slide_content),
            pdf_document_of(&second.slide_content)
        );
        assert_eq!(
            pdf_document_of(&first.slide_content).as_deref(),
            Some("handout.pdf")
        );
    }

    /// A PDF reached as a picture slide — which is how one added to a
    /// presentation arrives — has to be recognised the same way, or its pages
    /// would each get an element of their own and the screen would empty
    /// between them.
    #[test]
    fn a_pdf_reached_as_a_picture_is_recognised() {
        assert_eq!(
            pdf_document_of(&picture("handout.pdf#page=2")).as_deref(),
            Some("handout.pdf")
        );
        assert_eq!(
            pdf_document_of(&picture("handout.pdf#page=9")).as_deref(),
            Some("handout.pdf")
        );
    }

    /// Two documents must not share an element: the canvas holds the page last
    /// drawn into it, and one document's page has no business showing while
    /// another is being opened.
    #[test]
    fn two_documents_do_not_share_an_element() {
        assert_ne!(
            pdf_document_of(&picture("a.pdf#page=1")),
            pdf_document_of(&picture("b.pdf#page=1"))
        );
    }

    /// Everything else gets an element per slide, which is what starts the
    /// effect it was configured to arrive with.
    #[test]
    fn everything_else_gets_an_element_of_its_own() {
        let contents = [
            Slide::new_content_slide("Amazing grace".to_string(), None, None).slide_content,
            Slide::new_title_slide("Amazing Grace".to_string(), None).slide_content,
            Slide::new_empty_slide(false).slide_content,
            picture("background.png"),
        ];

        for content in contents {
            assert_eq!(pdf_document_of(&content), None);
        }
    }
}

/// Does a slide follow the design it is drawn with?
///
/// These render a slide twice — once with a design, once with the design after
/// an edit — and assert that what comes out is different. That is the one
/// question the rest of the suite cannot answer: everything else here checks
/// what a *function* returns, and the bug this guards against was that a
/// perfectly correct stylesheet was built once and then never again.
///
/// A `use_memo` closure is created on the first render and captures that
/// render's props. A memo over nothing but props therefore never recomputes,
/// however often the props change. Three slide renderers were written that
/// way, and the symptom was the design editor's live preview: switching a font
/// to italic left the title exactly as it was, while the meta line underneath
/// — built without a memo — followed at once.
#[cfg(test)]
mod one_stage_tests {
    use super::*;
    use crate::logic::settings::PresentationDesign;
    use crate::logic::states::{RunningPresentation, SlideChapter};
    use cantara_songlib::slides::Slide;

    /// A design with everything about the stage set away from its default, so
    /// that a renderer ignoring any of it would be caught.
    fn design() -> PresentationDesign {
        let mut design = PresentationDesign::default();
        let PresentationDesignSettings::Template(template) =
            &mut design.presentation_design_settings
        else {
            panic!("the default design is a template");
        };
        template.vertical_alignment = VerticalAlign::Middle;
        template.background_color = rgb::RGB8::new(10, 20, 30);
        for font in &mut template.fonts {
            font.horizontal_alignment = HorizontalAlign::Left;
        }
        design
    }

    fn chapter(design: PresentationDesign) -> SlideChapter {
        SlideChapter::new(
            vec![Slide::new_empty_slide(false)],
            crate::logic::sourcefiles::SourceFile {
                name: "Test".to_string(),
                path: std::path::PathBuf::from("Test.song"),
                file_type: crate::logic::sourcefiles::SourceFileType::Song,
                md5_hash: None,
                relative_path: None,
            },
            Some(design),
            None,
        )
    }

    /// The `style` of the `.presentation` element in some rendered HTML.
    fn stage_of(html: &str) -> String {
        let at = html
            .find(r#"<div class="presentation"#)
            .unwrap_or_else(|| panic!("no stage in {html}"));
        let style = html[at..]
            .find(r#"style=""#)
            .map(|offset| at + offset + r#"style=""#.len())
            .unwrap_or_else(|| panic!("the stage has no style in {html}"));
        let end = html[style..]
            .find('"')
            .map(|offset| style + offset)
            .unwrap_or_else(|| panic!("an unterminated style in {html}"));
        html[style..end].to_string()
    }

    fn rendered(component: fn() -> Element) -> String {
        let mut dom = VirtualDom::new(component);
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    /// The two renderers stand a slide on the same stage.
    ///
    /// They are one component in two moods — one runs a presentation, the
    /// other draws a slide — and everything around the slide is the same in
    /// both: the design's colours, its padding, where the text sits on the
    /// screen. Written twice, that agreement lasted exactly as long as nobody
    /// edited one of them: the console's preview of the network stream ended
    /// up aligning its text to the top of a design that asked for the middle,
    /// beside a live preview of the same design that had it right. Both now
    /// build it with [`stage_style`], and this is what says so.
    #[test]
    fn both_renderers_build_the_same_stage() {
        #[component]
        fn Live() -> Element {
            let running_presentation =
                use_signal(|| RunningPresentation::new(vec![chapter(design())]));
            rsx! {
                PresentationRendererComponent {
                    running_presentation,
                    role: PresentationRole::Follower,
                }
            }
        }

        #[component]
        fn Static() -> Element {
            rsx! {
                StaticSlideRendererComponent {
                    slide: Slide::new_empty_slide(false),
                    presentation_design: design(),
                }
            }
        }

        let live = stage_of(&rendered(Live));
        let still = stage_of(&rendered(Static));

        assert_eq!(live, still, "the two renderers disagree about the stage");
        assert!(
            live.contains("place-items:center stretch"),
            "the design asked for the middle: {live}"
        );
    }

    /// A preview of a blacked-out screen is black.
    ///
    /// The console previews the stream with the static renderer, and the
    /// stream goes black with the projection — so a preview that could not go
    /// black showed the operator a slide that nobody in the room could see.
    #[test]
    fn a_blacked_out_preview_is_covered() {
        #[component]
        fn Black() -> Element {
            rsx! {
                StaticSlideRendererComponent {
                    slide: Slide::new_empty_slide(false),
                    presentation_design: design(),
                    blacked_out: true,
                }
            }
        }

        #[component]
        fn Lit() -> Element {
            rsx! {
                StaticSlideRendererComponent {
                    slide: Slide::new_empty_slide(false),
                    presentation_design: design(),
                }
            }
        }

        assert!(
            rendered(Black).contains(BLACK_SCREEN_STYLE),
            "the black screen is not over the preview"
        );
        assert!(
            !rendered(Lit).contains(BLACK_SCREEN_STYLE),
            "a thumbnail of a slide is not a screen and must not go black by itself"
        );
    }
}

#[cfg(test)]
mod design_follows_tests {
    use super::*;
    use crate::logic::settings::PresentationDesign;
    use cantara_songlib::slides::Slide;

    /// Renders a slide with `design`, without a window.
    ///
    /// The design goes in through a signal that is written *between* renders,
    /// which is what a settings page does — a component rendered once with two
    /// different sets of props would not reproduce the bug, since the fault is
    /// in what a hook remembers across renders.
    fn render_twice(
        slide: Slide,
        first: PresentationDesign,
        second: PresentationDesign,
    ) -> (String, String) {
        use std::cell::RefCell;

        // A thread local rather than a signal, so that the test can change
        // what the harness renders without needing to be inside the Dioxus
        // runtime — and so that tests running side by side cannot see each
        // other's design.
        thread_local! {
            static INPUT: RefCell<Option<(Slide, PresentationDesign)>> =
                const { RefCell::new(None) };
        }

        #[component]
        fn Harness() -> Element {
            let Some((slide, design)) = INPUT.with(|input| input.borrow().clone()) else {
                return rsx! {};
            };
            rsx! {
                StaticSlideRendererComponent { slide, presentation_design: design }
            }
        }

        INPUT.with(|input| *input.borrow_mut() = Some((slide.clone(), first)));
        let mut dom = VirtualDom::new(Harness);
        dom.rebuild_in_place();
        let before = dioxus_ssr::render(&dom);

        // The design is edited and the page redrawn — the path a settings page
        // takes, and the one the memos did not survive.
        INPUT.with(|input| *input.borrow_mut() = Some((slide, second)));
        // `APP`, not `ROOT`: `ScopeId::ROOT` is the virtual DOM's own base
        // scope, and the component passed to `VirtualDom::new` is `APP`.
        dom.mark_dirty(ScopeId::APP);
        dom.render_immediate(&mut dioxus::dioxus_vdom::NoOpMutations);
        let after = dioxus_ssr::render(&dom);

        (before, after)
    }

    /// A design with every text block set the given way.
    fn design_with(change: impl Fn(&mut FontRepresentation)) -> PresentationDesign {
        let mut design = PresentationDesign::default();
        let PresentationDesignSettings::Template(template) =
            &mut design.presentation_design_settings
        else {
            panic!("the default design is a template");
        };
        for font in &mut template.fonts {
            change(font);
        }
        design
    }

    /// The title slide is what the design editor's preview opens on, and the
    /// one the bug was reported against.
    #[test]
    fn a_title_slide_follows_the_design() {
        let slide = Slide::new_title_slide("Amazing Grace".to_string(), None);

        let (upright, slanted) = render_twice(
            slide.clone(),
            design_with(|font| font.italic = false),
            design_with(|font| font.italic = true),
        );

        assert!(
            upright.contains("font-style:normal"),
            "the first render was not upright: {upright}"
        );
        assert!(
            slanted.contains("font-style:italic"),
            "switching the design to italic left the slide unchanged: {slanted}"
        );

        // …and back again, since a switch has two directions and only one of
        // them was ever exercised by hand.
        let (slanted, upright) = render_twice(
            slide,
            design_with(|font| font.italic = true),
            design_with(|font| font.italic = false),
        );
        assert!(slanted.contains("font-style:italic"), "got {slanted}");
        assert!(
            !upright.contains("font-style:italic"),
            "switching italic off left the slide slanted: {upright}"
        );
    }

    /// The same for the slide the congregation actually sings from, which is
    /// drawn by a different renderer that had the same three memos.
    #[test]
    fn a_content_slide_follows_the_design() {
        let slide = Slide::new_content_slide(
            "Amazing grace, how sweet the sound".to_string(),
            Some("That saved a wretch like me".to_string()),
            None,
        );

        let (light, heavy) = render_twice(
            slide.clone(),
            design_with(|font| font.set_bold(false)),
            design_with(|font| font.set_bold(true)),
        );

        assert!(light.contains("font-weight:400"), "got {light}");
        assert!(
            heavy.contains("font-weight:700"),
            "switching the design to bold left the slide unchanged: {heavy}"
        );

        // The spoiler is drawn from a font block of its own and had a memo of
        // its own, so it is worth its own turn.
        let (upright, slanted) = render_twice(
            slide,
            design_with(|font| font.italic = false),
            design_with(|font| font.italic = true),
        );
        assert!(
            slanted.matches("font-style:italic").count()
                > upright.matches("font-style:italic").count(),
            "the spoiler did not follow the design: {slanted}"
        );
    }

    /// The colour was never memoised and so never broke. It is asserted here
    /// so that a future tidy-up that "helpfully" wraps it in a memo is caught
    /// by this file rather than by somebody at a projector.
    #[test]
    fn the_colour_follows_the_design_too() {
        let (white, red) = render_twice(
            Slide::new_content_slide("Amazing grace".to_string(), None, None),
            design_with(|font| font.color = rgb::Rgba::new(255, 255, 255, 255)),
            design_with(|font| font.color = rgb::Rgba::new(255, 0, 0, 255)),
        );

        assert!(white.contains("255, 255, 255"), "got {white}");
        assert!(red.contains("255, 0, 0"), "got {red}");
    }
}
