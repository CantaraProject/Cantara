use crate::components::shared_components::SelectedItemPreview;
use crate::logic::settings::{
    AfterLastSlide, PathProblem, PresentationDesign, Settings, SlideTimerSettings, SlideTransition,
    View, ViewOutput, check_network_path, use_settings,
};
use crate::logic::sourcefiles::SourceFileType;
use crate::logic::states::SelectedItemRepresentation;
use crate::logic::stream_view::reconcile_max_lines;
use cantara_songlib::slides::SlideSettings;
use dioxus::prelude::*;
use rust_i18n::t;

#[derive(Debug, Clone, PartialEq, Eq)]
enum PresentationOptionTabState {
    General,
    Specific,
}

/// One choice out of the configured presentation designs.
///
/// Every panel that offers this choice offers the same list, differing only in
/// what an unmade choice means — the general setting, the projection's design,
/// or nothing at all where the choice cannot be left open. That difference is
/// the `fallback` label; the list itself is written once, here, so that the
/// names on offer cannot drift apart between the panels.
#[component]
fn DesignSelect(
    label: String,
    fallback: Option<String>,
    selected: Option<usize>,
    onselect: EventHandler<Option<usize>>,
) -> Element {
    let settings = use_settings();

    rsx! {
        div {
            label { {label} }
            select {
                onchange: move |event| onselect.call(event.value().parse::<usize>().ok()),
                if let Some(fallback) = fallback {
                    option { value: "", selected: selected.is_none(), {fallback} }
                }
                for (index , design) in settings.read().presentation_designs.iter().enumerate() {
                    option {
                        value: "{index}",
                        selected: selected == Some(index),
                        "{design.name}"
                    }
                }
            }
        }
    }
}

/// One choice out of the configured slide settings — the counterpart to
/// [`DesignSelect`], and written once for the same reason: an entry is named by
/// the user, and a panel that made up its own label for it would show a
/// different name for the very same thing.
#[component]
fn SlideSettingsSelect(
    label: String,
    fallback: Option<String>,
    selected: Option<usize>,
    onselect: EventHandler<Option<usize>>,
) -> Element {
    let settings = use_settings();

    rsx! {
        div {
            label { {label} }
            select {
                onchange: move |event| onselect.call(event.value().parse::<usize>().ok()),
                if let Some(fallback) = fallback {
                    option { value: "", selected: selected.is_none(), {fallback} }
                }
                for (index , named) in settings.read().song_slide_settings.iter().enumerate() {
                    option {
                        value: "{index}",
                        selected: selected == Some(index),
                        {named.display_name(index)}
                    }
                }
            }
        }
    }
}

/// Where a design an element carries sits in the configured list, if it is
/// still one of them. Matched by name, as the rest of the program does.
fn design_position(settings: &Settings, chosen: &Option<PresentationDesign>) -> Option<usize> {
    let chosen = chosen.as_ref()?;
    settings
        .presentation_designs
        .iter()
        .position(|design| design.name == chosen.name)
}

/// The same for slide settings, which carry no name of their own once chosen
/// and so are matched on what they say.
fn slide_settings_position(settings: &Settings, chosen: &Option<SlideSettings>) -> Option<usize> {
    let chosen = chosen.as_ref()?;
    settings
        .song_slide_settings
        .iter()
        .position(|named| named.settings == *chosen)
}

#[component]
pub(crate) fn PresentationOptions(
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    active_selected_item_id: Signal<Option<usize>>,
) -> Element {
    let mut tab_state: Signal<PresentationOptionTabState> =
        use_signal(|| PresentationOptionTabState::General);

    use_effect(move || {
        if active_selected_item_id.read().is_some() {
            tab_state.set(PresentationOptionTabState::Specific);
        }
    });

    // Only the *specific* half needs an element; the general half is about the
    // presentation as a whole and has to be reachable before anything is
    // picked — the streaming switch lives there.
    let selected_index = active_selected_item_id
        .read()
        .filter(|index| *index < selected_items.read().len());

    rsx! {
        div { role: "group",
            button {
                class: "smaller-buttons",
                class: if *tab_state.read() != PresentationOptionTabState::General { "secondary" },
                onclick: move |_| { tab_state.set(PresentationOptionTabState::General) },
                {t!("selection.presentation_options.tab.general").to_string()}
            }
            button {
                class: "smaller-buttons",
                class: if *tab_state.read() != PresentationOptionTabState::Specific { "secondary" },
                onclick: move |_| { tab_state.set(PresentationOptionTabState::Specific) },
                {t!("selection.presentation_options.tab.specific").to_string()}
            }
        }

        match *tab_state.read() {
            PresentationOptionTabState::General => {
                rsx! {
                    DefaultDesignSettings {}
                    ViewList {}
                    OtherDevices {}
                }
            }
            PresentationOptionTabState::Specific => {
                rsx! {
                    SpecificOptions { selected_items, selected_index }
                }
            }
        }
    }
}

/// The half of the options that belongs to one selected element.
///
/// A component of its own, because everything here needs an element to work
/// on: without one it says so and stops, and that has to leave the two tabs
/// above it standing.
#[component]
fn SpecificOptions(
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    /// Which element is open, if any.
    selected_index: Option<usize>,
) -> Element {
    let settings = use_settings();

    let items = selected_items.read();
    let Some(item) = selected_index.and_then(|index| items.get(index).cloned()) else {
        // Everything on this half belongs to one element, so
        // without one there is nothing to set — and an empty panel
        // would not say why.
        return rsx! {
            p { class: "presentation-options-hint",
                {t!("selection.presentation_options.select_item_first").to_string()}
            }
        };
    };
    let item_index = selected_index.unwrap_or(0);

    let timer_enabled = item.timer_settings_option.is_some();
    let default_timer_settings = SlideTimerSettings::default();
    let timer_seconds = item
        .timer_settings_option
        .as_ref()
        .map(|t| t.timer_seconds)
        .unwrap_or(default_timer_settings.timer_seconds);
    let after_last = item
        .timer_settings_option
        .as_ref()
        .map(|t| t.after_last_slide)
        .unwrap_or_default();
    let current_transition = item.transition_effect;

    // Only a PDF has pages to choose between. What the field says about a
    // pattern it cannot read is worked out here rather than on every keystroke
    // in the handler, so that the message and the value can never disagree.
    let is_pdf = item.source_file.file_type == SourceFileType::Pdf;

    // …and only a video is played rather than merely shown.
    let is_video = item.source_file.file_type == SourceFileType::Video;
    let video_settings = item.video_settings;
    let pdf_pages = item.pdf_pages.clone();
    let pdf_path = item.source_file.path.clone();

    // How long the document is, so that a page it does not have can be said
    // rather than silently dropped. Counting means opening and parsing the
    // file, which must not happen while this is being drawn — so it is asked
    // for here and read when it arrives. Until then only the pattern itself is
    // checked, which is the honest thing: nothing yet knows the length.
    let mut pages_ready: Signal<u64> = use_signal(crate::logic::pdf::page_count_generation);
    use_effect({
        let pdf_path = pdf_path.clone();
        move || {
            if !is_pdf {
                return;
            }
            crate::logic::pdf::prepare_page_count(pdf_path.clone());

            spawn(async move {
                loop {
                    let generation = crate::logic::pdf::page_count_generation();
                    if generation != *pages_ready.peek() {
                        pages_ready.set(generation);
                    }
                    if !crate::logic::pdf::page_counts_in_progress() {
                        return;
                    }
                    let _ = document::eval("await new Promise(r => setTimeout(r, 100))").await;
                }
            });
        }
    });

    // Read while rendering, because that is what subscribes this to it.
    let _ = pages_ready();
    let page_total = crate::logic::pdf::page_count(&pdf_path);

    let pdf_pages_problem = crate::logic::pdf_pages::PageSelection::parse(&pdf_pages)
        .and_then(|selection| match page_total {
            Some(total) => selection.check_against(total),
            // Not counted yet. Saying nothing beats guessing.
            None => Ok(()),
        })
        .err()
        .map(|error| {
            let (key, parameters) = error.message_key();
            crate::components::shared_components::translate(key, &parameters)
        });

    // The element keeps what it was given, not where it came from; the lists
    // are addressed by position, so a choice is looked back up here. An entry
    // that has since been edited away no longer matches, and the element then
    // reads as following the general setting — which is what it now does.
    let design_choice = design_position(&settings.read(), &item.presentation_design_option);
    let stream_design_choice = design_position(&settings.read(), &item.stream_design_option);
    let slide_settings_choice =
        slide_settings_position(&settings.read(), &item.slide_settings_option);
    let stream_slide_settings_choice =
        slide_settings_position(&settings.read(), &item.stream_slide_settings_option);

    rsx! {
        div { class: "grid",
            DesignSelect {
                label: t!("selection.presentation_options.design").to_string(),
                fallback: t!("selection.presentation_options.default").to_string(),
                selected: design_choice,
                onselect: move |chosen: Option<usize>| {
                    let picked = chosen.map(|index| settings.read().presentation_designs[index].clone());
                    selected_items.write()[item_index].presentation_design_option = picked;
                },
            }
            SlideSettingsSelect {
                label: t!("selection.presentation_options.slide_settings").to_string(),
                fallback: t!("selection.presentation_options.default").to_string(),
                selected: slide_settings_choice,
                onselect: move |chosen: Option<usize>| {
                    let picked = chosen
                        .map(|index| settings.read().song_slide_settings[index].settings.clone());
                    selected_items.write()[item_index].slide_settings_option = picked;
                },
            }
        }

        div { style: "margin-top: 20px; display: flex; flex-direction: column; align-items: center;",
            SelectedItemPreview {
                selected_item: item.clone(),
                // "Default" here means what the general half was set
                // to, so the preview shows what this element will
                // actually look like.
                default_presentation_design: settings.read().default_presentation_design(),
                default_slide_settings: settings.read().default_song_slide_settings(),
                width: 400,
            }
        }

        if is_pdf {
            div {
                label { {t!("selection.pdf_pages_label").to_string()} }
                input {
                    r#type: "text",
                    // Keys typed in here belong in here. The library view sends
                    // any key it sees to the search field so that looking a
                    // song up needs no click first, and it decides that by what
                    // reaches it — so a field that is being typed into keeps
                    // its own keys. See the `onkeydown` on `main` in
                    // `selection_components.rs`.
                    onkeydown: move |event: Event<KeyboardData>| event.stop_propagation(),
                    // `aria-invalid` is what Pico marks a bad field with, so a
                    // wrong pattern looks the way every other wrong field does.
                    aria_invalid: pdf_pages_problem.is_some().to_string(),
                    value: "{pdf_pages}",
                    placeholder: t!("selection.pdf_pages_placeholder").to_string(),
                    oninput: move |event| {
                        // Kept as typed, wrong or not: a pattern is wrong for
                        // as long as it takes to finish writing it, and a field
                        // that refuses the half of it cannot be typed into.
                        selected_items.write()[item_index].pdf_pages = event.value();
                    },
                }
                match pdf_pages_problem.clone() {
                    Some(problem) => rsx! {
                        small { class: "pdf-pages-problem", "{problem}" }
                    },
                    None => rsx! {
                        small { class: "pdf-pages-hint",
                            {t!("selection.pdf_pages_hint").to_string()}
                        }
                    },
                }
            }
        }

        if is_video {
            fieldset {
                legend { {t!("selection.video.headline").to_string()} }

                label {
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        checked: video_settings.autostart,
                        onchange: move |event: Event<FormData>| {
                            selected_items.write()[item_index].video_settings.autostart = event
                                .checked();
                        },
                    }
                    {t!("selection.video.autostart").to_string()}
                }
                small { class: "video-option-hint",
                    {t!("selection.video.autostart_hint").to_string()}
                }

                label {
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        checked: video_settings.looping,
                        onchange: move |event: Event<FormData>| {
                            selected_items.write()[item_index].video_settings.looping = event
                                .checked();
                        },
                    }
                    {t!("selection.video.loop").to_string()}
                }
                small { class: "video-option-hint",
                    {t!("selection.video.loop_hint").to_string()}
                }
            }
        }

        // What the phones are shown for *this* element, overriding
        // whatever the service chose generally. "Same as the
        // presentation" here means exactly that and not "fall back
        // to the general choice": an element singled out to look
        // like the projection has to be able to say so even when
        // the service as a whole does not.
        hgroup { style: "margin-top: 1rem;",
            h6 { {t!("selection.presentation_options.stream_view.headline").to_string()} }
        }
        div { class: "grid",
            DesignSelect {
                label: t!("selection.presentation_options.stream_view.design").to_string(),
                fallback: t!("selection.presentation_options.default").to_string(),
                selected: stream_design_choice,
                onselect: move |chosen: Option<usize>| {
                    let picked = chosen.map(|index| settings.read().presentation_designs[index].clone());
                    selected_items.write()[item_index].stream_design_option = picked;
                },
            }
            SlideSettingsSelect {
                label: t!("selection.presentation_options.stream_view.slide_settings").to_string(),
                fallback: t!("selection.presentation_options.default").to_string(),
                selected: stream_slide_settings_choice,
                onselect: move |chosen: Option<usize>| {
                    let picked = chosen
                        .map(|index| settings.read().song_slide_settings[index].settings.clone());
                    selected_items.write()[item_index].stream_slide_settings_option = picked;
                },
            }
        }

        {
            // Reconciled against *this* element's own wrap, which
            // is the reference the mapping is built on.
            let projection_wrap = item
                .slide_settings_option
                .clone()
                .or_else(|| Some(settings.read().default_song_slide_settings()))
                .and_then(|slide_settings| slide_settings.max_lines);
            let chosen_wrap = item
                .stream_slide_settings_option
                .as_ref()
                .and_then(|slide_settings| slide_settings.max_lines);
            wrap_note(chosen_wrap, reconcile_max_lines(projection_wrap, chosen_wrap))
        }

        div { class: "grid",
            div {
                label { {t!("selection.presentation_options.transition.label").to_string()} }
                select {
                    onchange: move |evt| {
                        let val = evt.value();
                        let transition = match val.as_str() {
                            "none" => SlideTransition::None,
                            "fade" => SlideTransition::Fade,
                            "slide_from_right" => SlideTransition::SlideFromRight,
                            "slide_from_left" => SlideTransition::SlideFromLeft,
                            "zoom_in" => SlideTransition::ZoomIn,
                            "morph" => SlideTransition::Morph,
                            _ => SlideTransition::Fade,
                        };
                        selected_items.write()[item_index].transition_effect = transition;
                    },
                    option {
                        value: "none",
                        selected: current_transition == SlideTransition::None,
                        {t!("selection.presentation_options.transition.none").to_string()}
                    }
                    option {
                        value: "fade",
                        selected: current_transition == SlideTransition::Fade,
                        {t!("selection.presentation_options.transition.fade").to_string()}
                    }
                    option {
                        value: "slide_from_right",
                        selected: current_transition == SlideTransition::SlideFromRight,
                        {t!("selection.presentation_options.transition.slide_from_right").to_string()}
                    }
                    option {
                        value: "slide_from_left",
                        selected: current_transition == SlideTransition::SlideFromLeft,
                        {t!("selection.presentation_options.transition.slide_from_left").to_string()}
                    }
                    option {
                        value: "zoom_in",
                        selected: current_transition == SlideTransition::ZoomIn,
                        {t!("selection.presentation_options.transition.zoom_in").to_string()}
                    }
                    option {
                        value: "morph",
                        selected: current_transition == SlideTransition::Morph,
                        {t!("selection.presentation_options.transition.morph").to_string()}
                    }
                }
            }
            div {
                div { role: "group",
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        id: "timer-enabled-{item_index}",
                        checked: timer_enabled,
                        onchange: move |evt| {
                            let checked = evt.checked();
                            let mut items = selected_items.write();
                            if checked {
                                items[item_index].timer_settings_option = Some(
                                    SlideTimerSettings::default(),
                                );
                            } else {
                                items[item_index].timer_settings_option = None;
                            }
                        },
                    }
                    label {
                        r#for: "timer-enabled-{item_index}",
                        style: "margin-left: 4px;",
                        {t!("selection.presentation_options.timer.label").to_string()}
                    }
                }
                if timer_enabled {
                    label {
                        r#for: "timer-seconds-{item_index}",
                        style: "margin-top: 8px;",
                        {t!("selection.presentation_options.timer.seconds").to_string()}
                    }
                    input {
                        id: "timer-seconds-{item_index}",
                        r#type: "number",
                        min: "1",
                        max: "{SlideTimerSettings::MAX_SECONDS}",
                        value: "{timer_seconds}",
                        // As with the field above: what is typed into a field
                        // stays in it.
                        onkeydown: move |event: Event<KeyboardData>| event.stop_propagation(),
                        onchange: move |evt| {
                            if let Ok(secs) = evt.value().parse::<u32>()
                                && secs > 0 {
                                    let mut items = selected_items.write();
                                    if let Some(ref mut ts) = items[item_index].timer_settings_option {
                                        // Kept inside what the field says and
                                        // what a browser timer can be given —
                                        // the bound is stated once, on the
                                        // setting itself.
                                        ts.timer_seconds = SlideTimerSettings::usable_seconds(secs);
                                    }
                                }
                        },
                    }
                    div { style: "margin-top: 8px;",
                        label { {t!("selection.presentation_options.timer.after_last_slide.label").to_string()} }
                        select {
                            onchange: move |evt| {
                                let val = evt.value();
                                let behavior = match val.as_str() {
                                    "restart" => AfterLastSlide::RestartCurrentChapter,
                                    _ => AfterLastSlide::GoToNextChapter,
                                };
                                let mut items = selected_items.write();
                                if let Some(ref mut ts) = items[item_index].timer_settings_option {
                                    ts.after_last_slide = behavior;
                                }
                            },
                            option {
                                value: "next",
                                selected: after_last == AfterLastSlide::GoToNextChapter,
                                {
                                    t!("selection.presentation_options.timer.after_last_slide.go_to_next")
                                        .to_string()
                                }
                            }
                            option {
                                value: "restart",
                                selected: after_last == AfterLastSlide::RestartCurrentChapter,
                                {
                                    t!("selection.presentation_options.timer.after_last_slide.restart_chapter")
                                        .to_string()
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Says what a chosen line wrap will actually come to, where that is not what
/// was asked for.
///
/// Silence where the two agree: a note that only ever says "yes, that one" is
/// noise, and the user stops reading it before the one time it matters.
fn wrap_note(chosen: Option<usize>, used: Option<usize>) -> Element {
    if chosen == used {
        return rsx! {};
    }

    let text = match (chosen, used) {
        (Some(chosen), Some(used)) => t!(
            "selection.presentation_options.stream_view.max_lines_note",
            chosen = chosen,
            used = used
        )
        .to_string(),
        // Asked for a wrap under a projection that has none.
        _ => t!("selection.presentation_options.stream_view.max_lines_dropped").to_string(),
    };

    rsx! {
        p { class: "stream-wrap-note", { text } }
    }
}

/// The design and the slide division everything is shown with unless the
/// element says otherwise.
///
/// The same two choices the specific half offers, one level up: what is picked
/// here is what "Standard" means down there. Kept in the settings rather than
/// with the service, because it is a choice between designs the user has
/// already built and is not worth making again every Sunday — the same
/// reasoning as for the stream's own defaults below.
///
/// Both are stored as a position in their list, so that editing the chosen
/// design reaches every presentation built from it. See
/// [`Settings::default_presentation_design`](crate::logic::settings::Settings::default_presentation_design).
#[component]
fn DefaultDesignSettings() -> Element {
    let mut settings = use_settings();

    let design_index = use_memo(move || settings.read().default_design_index);
    let slide_settings_index = use_memo(move || settings.read().default_slide_settings_index);

    rsx! {
        div { class: "grid",
            DesignSelect {
                label: t!("selection.presentation_options.design").to_string(),
                selected: Some(design_index()),
                onselect: move |chosen: Option<usize>| {
                    if let Some(index) = chosen {
                        settings.write().default_design_index = index;
                        settings.read().save();
                    }
                },
            }
            SlideSettingsSelect {
                label: t!("selection.presentation_options.slide_settings").to_string(),
                selected: Some(slide_settings_index()),
                onselect: move |chosen: Option<usize>| {
                    if let Some(index) = chosen {
                        settings.write().default_slide_settings_index = index;
                        settings.read().save();
                    }
                },
            }
        }
    }
}

/// The button that opens the view list, and a word about what is set up.
///
/// The list itself is a dialog rather than part of this panel. It is a column
/// about a third of a window wide, and three dropdowns and a name field do not
/// fit across it — the labels wrapped, the values were cut off mid-word
/// ("Wie die Pr", "Einem Bild"), and every view made it worse. A dialog has the
/// room, and the panel keeps a line saying what is there.
#[component]
fn ViewList() -> Element {
    let settings = use_settings();
    let mut showing = use_signal(|| false);

    // What the button says underneath itself: how many views there are and how
    // many of them are on. Enough to see at a glance that the second screen is
    // set up, without opening anything.
    let summary = use_memo(move || {
        let settings = settings.read();
        let total = settings.views.len();
        let on = settings.views.iter().filter(|view| view.enabled).count();
        t!(
            "selection.presentation_options.views.summary",
            total = total,
            enabled = on,
        )
        .to_string()
    });

    rsx! {
        hgroup { style: "margin-top: 1.5rem;",
            h6 { {t!("selection.presentation_options.views.headline").to_string()} }
            p { {t!("selection.presentation_options.views.description").to_string()} }
        }

        button {
            class: "secondary smaller-buttons",
            onclick: move |_| showing.set(true),
            {t!("selection.presentation_options.views.open").to_string()}
        }
        p { class: "view-row-note", {summary()} }

        if showing() {
            ViewListDialog { showing }
        }
    }
}

/// The view list, with room to lay a view out across a line.
#[component]
fn ViewListDialog(showing: Signal<bool>) -> Element {
    let mut settings = use_settings();
    let views = use_memo(move || settings.read().views.clone());
    let reference = use_memo(move || settings.read().reference_view_index);

    rsx! {
        div {
            class: "modal-overlay view-list-overlay",
            onclick: move |_| showing.set(false),
            div {
                class: "view-list-modal",
                // Without this a click anywhere inside the dialog reaches the
                // overlay behind it and closes it — including a click on a
                // dropdown.
                onclick: move |event: Event<MouseData>| event.stop_propagation(),

                h3 { {t!("selection.presentation_options.views.headline").to_string()} }
                p { {t!("selection.presentation_options.views.description").to_string()} }

                div { class: "view-list-body",
                    for (index , view) in views().into_iter().enumerate() {
                        ViewRow { key: "{index}", index, view, is_reference: index == reference() }
                    }
                }

                footer { class: "view-list-footer",
                    button {
                        class: "secondary smaller-buttons",
                        onclick: move |_| {
                            // Named by its position, the way a new slide
                            // division is: "Darstellung 3" is something to
                            // rename, and an empty name is something to
                            // wonder about.
                            let name = t!(
                                "selection.presentation_options.views.new_name", number = settings
                                .read().views.len() + 1
                            )
                                .to_string();
                            settings.write().add_view(name);
                            settings.read().save();
                        },
                        {t!("selection.presentation_options.views.add").to_string()}
                    }
                    button {
                        class: "smaller-buttons",
                        onclick: move |_| showing.set(false),
                        {t!("general.close").to_string()}
                    }
                }
            }
        }
    }
}

/// One view: where it goes, what it shows it with, and whether it is on.
#[component]
fn ViewRow(index: usize, view: View, is_reference: bool) -> Element {
    let mut settings = use_settings();

    let is_network = matches!(view.output, ViewOutput::Network { .. });

    // What the projection's division comes to, which is what a second view's
    // is reconciled against — a slide change on the wall must not land in the
    // middle of a slide anywhere else.
    let projection_wrap = settings.read().default_song_slide_settings().max_lines;
    let chosen_wrap = settings
        .read()
        .slide_settings_of_view(&view)
        .and_then(|slide_settings| slide_settings.max_lines);
    let used_wrap = reconcile_max_lines(projection_wrap, chosen_wrap);

    rsx! {
        article { class: "view-row",
            div { class: "view-row-header",
                input {
                    r#type: "text",
                    value: "{view.name}",
                    aria_label: t!("selection.presentation_options.views.name").to_string(),
                    onchange: move |event: Event<FormData>| {
                        let name = event.value();
                        let mut writing = settings.write();
                        if let Some(view) = writing.views.get_mut(index) {
                            view.name = name;
                        }
                        drop(writing);
                        settings.read().save();
                    },
                }

                if is_reference {
                    // Everything else is counted and described against this
                    // one, so it cannot be deleted and says why.
                    span {
                        class: "view-row-reference",
                        title: t!("selection.presentation_options.views.reference_note").to_string(),
                        {t!("selection.presentation_options.views.reference").to_string()}
                    }
                } else {
                    button {
                        class: "secondary smaller-buttons",
                        onclick: move |_| {
                            settings.write().delete_view(index);
                            settings.read().save();
                        },
                        {t!("general.delete").to_string()}
                    }
                }
            }

            div { class: "grid",
                ViewOutputSelect { index, view: view.clone(), is_reference }

                DesignSelect {
                    label: t!("selection.presentation_options.design").to_string(),
                    // "Nothing chosen" means the reference view's design for
                    // any other view, and the service default for the
                    // reference view itself. Both are "the same as the
                    // presentation", which is what the label says.
                    fallback: t!("selection.presentation_options.views.same_as_presentation")
                        .to_string(),
                    selected: view.design_index,
                    onselect: move |chosen: Option<usize>| {
                        let mut writing = settings.write();
                        if let Some(view) = writing.views.get_mut(index) {
                            view.design_index = chosen;
                        }
                        drop(writing);
                        settings.read().save();
                    },
                }

                SlideSettingsSelect {
                    label: t!("selection.presentation_options.slide_settings").to_string(),
                    fallback: t!("selection.presentation_options.views.same_as_presentation")
                        .to_string(),
                    selected: view.slide_settings_index,
                    onselect: move |chosen: Option<usize>| {
                        let mut writing = settings.write();
                        if let Some(view) = writing.views.get_mut(index) {
                            view.slide_settings_index = chosen;
                        }
                        drop(writing);
                        settings.read().save();
                    },
                }
            }

            if !is_reference && !is_network {
                label {
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        checked: view.enabled,
                        onchange: move |event: Event<FormData>| {
                            let on = event.checked();
                            let mut writing = settings.write();
                            if let Some(view) = writing.views.get_mut(index) {
                                view.enabled = on;
                            }
                            drop(writing);
                            settings.read().save();
                        },
                    }
                    {t!("selection.presentation_options.views.enabled").to_string()}
                }
            }

            if is_network {
                // Whether the stream runs is the switch below, not this — it
                // is deliberately not remembered between sessions, so a view
                // that carried it would start broadcasting services nobody
                // asked to broadcast.
                p { class: "view-row-note",
                    {t!("selection.presentation_options.views.network_note").to_string()}
                }

            }

            // The note on the division, for whichever view asked for one
            // of its own.
            {wrap_note(chosen_wrap, used_wrap)}
        }
    }
}

/// Where a view is shown: a screen, or the network.
#[component]
fn ViewOutputSelect(index: usize, view: View, is_reference: bool) -> Element {
    let mut settings = use_settings();

    // The screens this machine has, so that a view can be pointed at one by
    // name. Only a desktop build has any; on the web there is one page and no
    // second monitor to put anything on.
    #[cfg(feature = "desktop")]
    let monitors = crate::logic::screens::enumerate_monitors(&dioxus::desktop::window());
    #[cfg(not(feature = "desktop"))]
    let monitors: Vec<()> = Vec::new();

    let chosen_monitor = match &view.output {
        ViewOutput::Screen { monitor_name } => monitor_name.clone(),
        ViewOutput::Network { .. } => None,
    };
    let is_network = matches!(view.output, ViewOutput::Network { .. });
    let network_path = match &view.output {
        ViewOutput::Network { path } => path.clone(),
        ViewOutput::Screen { .. } => String::new(),
    };

    rsx! {
        div {
            label { {t!("selection.presentation_options.views.output").to_string()} }

            // The reference view is the projection and stays one: making it a
            // network view would leave the service with no screen to count
            // against. Everything else may be either.
            if !is_reference {
                select {
                    onchange: move |event: Event<FormData>| {
                        let output = match event.value().as_str() {
                            // A fresh network view starts at the bare address
                            // if nothing has it yet, and otherwise at one named
                            // after itself. Two views on one path is two
                            // handlers on one address, and the second would
                            // never be reached.
                            "network" => ViewOutput::Network {
                                path: free_network_path(&settings.read(), index),
                            },
                            _ => ViewOutput::Screen { monitor_name: None },
                        };
                        let mut writing = settings.write();
                        if let Some(view) = writing.views.get_mut(index) {
                            view.output = output;
                        }
                        drop(writing);
                        settings.read().save();
                    },
                    option {
                        value: "screen",
                        selected: !is_network,
                        {t!("selection.presentation_options.views.output_screen").to_string()}
                    }
                    option {
                        value: "network",
                        selected: is_network,
                        {t!("selection.presentation_options.views.output_network").to_string()}
                    }
                }
            }

            if is_network {
                label {
                    {t!("selection.presentation_options.views.path").to_string()}
                    input {
                        r#type: "text",
                        value: "{network_path}",
                        onchange: move |event: Event<FormData>| {
                            let wanted = event.value();
                            let mut writing = settings.write();
                            // Refused rather than stored where it cannot work:
                            // an address the server already claims is two
                            // handlers on one path, which is a panic in the
                            // server thread at the moment a service starts.
                            // See `check_network_path`.
                            let taken = writing
                                .views
                                .iter()
                                .enumerate()
                                .any(|(other, view)| {
                                    other != index
                                        && matches!(
                                            &view.output,
                                            ViewOutput::Network { path } if *path == wanted
                                        )
                                });
                            if check_network_path(&wanted).is_ok()
                                && !taken
                                && let Some(view) = writing.views.get_mut(index)
                            {
                                view.output = ViewOutput::Network { path: wanted };
                            }
                            drop(writing);
                            settings.read().save();
                        },
                    }
                }
                if let Err(problem) = check_network_path(&network_path) {
                    p { class: "view-row-warning", {path_problem(problem)} }
                }
            }

            if !is_network {
                select {
                    onchange: move |event: Event<FormData>| {
                        let name = match event.value().as_str() {
                            "" => None,
                            chosen => Some(chosen.to_string()),
                        };
                        let mut writing = settings.write();
                        if let Some(view) = writing.views.get_mut(index) {
                            view.output = ViewOutput::Screen { monitor_name: name };
                        }
                        drop(writing);
                        settings.read().save();
                    },
                    // "Whichever is free" — and `place_screen_views` makes
                    // sure two views asking for that do not land on the same
                    // one, which is what would put one window invisibly under
                    // another.
                    option {
                        value: "",
                        selected: chosen_monitor.is_none(),
                        {t!("selection.presentation_options.views.screen_automatic").to_string()}
                    }
                    for monitor in monitors.iter() {
                        option {
                            value: screen_value(monitor),
                            selected: chosen_monitor.as_deref() == Some(screen_value(monitor).as_str()),
                            {screen_label(monitor)}
                        }
                    }
                }
            }
        }
    }
}

/// An address no other view has, for a view that has just become a network
/// one.
///
/// The bare address if it is free — that is what a congregation is given and
/// what most services need — and otherwise one named after the view's place in
/// the list. Two views on one path is two handlers on one address, and the
/// second is never reached.
fn free_network_path(settings: &Settings, index: usize) -> String {
    let taken = |wanted: &str| {
        settings.views.iter().enumerate().any(|(other, view)| {
            other != index && matches!(&view.output, ViewOutput::Network { path } if path == wanted)
        })
    };

    if !taken("/") {
        return "/".to_string();
    }

    (2..)
        .map(|number| format!("/view{number}"))
        .find(|candidate| !taken(candidate))
        // The range is unbounded, so this cannot be reached; the bare address
        // is a safe thing to answer with rather than a panic.
        .unwrap_or_else(|| "/".to_string())
}

/// What is wrong with an address, in the user's own language.
fn path_problem(problem: PathProblem) -> String {
    let key = match problem {
        PathProblem::Empty => "selection.presentation_options.views.path_empty",
        PathProblem::NotAbsolute => "selection.presentation_options.views.path_not_absolute",
        PathProblem::BadCharacter => "selection.presentation_options.views.path_bad_character",
        PathProblem::Reserved => "selection.presentation_options.views.path_reserved",
    };
    t!(key).to_string()
}

/// The name a screen is stored under. See [`screen_label`].
#[cfg(feature = "desktop")]
fn screen_value(monitor: &crate::logic::screens::MonitorInfo) -> String {
    crate::logic::screens::screen_key(monitor)
}

/// A build with no screens to enumerate has none to name.
///
/// The browser has one page and no second monitor to put anything on, and
/// `crate::logic::screens` does not exist there at all — so the list these
/// would label is empty and neither is ever called. They exist so the loop
/// that would call them still compiles.
#[cfg(not(feature = "desktop"))]
fn screen_value(_monitor: &()) -> String {
    String::new()
}

#[cfg(not(feature = "desktop"))]
fn screen_label(_monitor: &()) -> String {
    String::new()
}

/// What a screen is called in the list.
///
/// A monitor's reported name is often empty, and on some platforms always is,
/// so a list of blank entries is a real possibility. The size stands in — two
/// screens on a machine are nearly always different sizes, and "1920 × 1080"
/// is something the user can match against what they see.
#[cfg(feature = "desktop")]
fn screen_label(monitor: &crate::logic::screens::MonitorInfo) -> String {
    let size = format!("{} × {}", monitor.size.0, monitor.size.1);
    match monitor.name.trim().is_empty() {
        true => format!("{} ({size})", monitor.id + 1),
        false => format!("{} ({size})", monitor.name),
    }
}

/// Turns network streaming on for the presentation at hand, and says where to
/// find it.
///
/// The switch is here rather than in the settings on purpose: how streaming
/// works — the port, the password — is a setting and worth keeping, but
/// *whether* a given service is broadcast to the network is a decision for
/// Starts the network helper off the thread the window is drawn on.
///
/// Switching either service on spawns a second copy of Cantara and waits for it
/// to connect back and say it is serving — a handshake with a fifteen-second
/// deadline behind it (see [`crate::logic::network_host`]). Run where it was
/// written, in the `onchange` handler, that wait is the window: the panel, the
/// running order and the presentation all stop until the helper answers, and a
/// helper that will never answer freezes the program for a quarter of a minute
/// while the operator is preparing a service.
///
/// So it is run on a thread of its own and what it says comes back over a
/// channel, which the switch waits for without holding anything up.
///
/// A plain thread rather than `spawn_blocking`, though everything Dioxus
/// spawns on the desktop is in tokio's runtime today: `spawn_blocking` panics
/// where there is no runtime, and a panic when the switch is clicked would be
/// a worse answer than the freeze this replaces. Waiting on the channel needs
/// no runtime at all — it is a future like any other, woken by the thread that
/// finishes. This happens when somebody clicks a switch, so the thread costs
/// nothing worth counting.
///
/// A thread that panics drops the sending end, which arrives here as the
/// channel closing; it is reported like any other reason the switch did not go
/// on, rather than as a switch that stays busy for ever.
#[cfg(feature = "network")]
async fn starting_a_helper<F>(start: F) -> Result<String, String>
where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    let (tell, told) = tokio::sync::oneshot::channel();

    if let Err(error) = std::thread::Builder::new()
        .name("cantara-network-switch".to_string())
        .spawn(move || {
            // Nobody left to tell is not a failure: the panel was closed while
            // the helper was starting, and the helper is running either way.
            let _ = tell.send(start());
        })
    {
        return Err(format!("{error}"));
    }

    told.await
        .unwrap_or_else(|_| Err("the network server was lost while starting".to_string()))
}

/// Everything that brings the presentation to a device other than this one:
/// the stream, the remote control and the sharing through a server.
///
/// Folded away, because most services need none of it — unless one of them is
/// running, which nobody should have to go looking for.
#[component]
fn OtherDevices() -> Element {
    use crate::components::server_components::{ServerShareSwitch, can_share_through_server};

    let settings = use_settings();
    let open_at_first = use_hook(anything_on_other_devices);

    // A browser has no network side, so without a server there is nothing here.
    if !cfg!(feature = "network") && !can_share_through_server(&settings.read()) {
        return rsx! {};
    }

    rsx! {
        details {
            id: "other-devices",
            class: "other-devices",
            open: open_at_first,
            onkeydown: super::source_items::keep_key_press,
            summary { {t!("selection.other_devices_headline").to_string()} }
            p { {t!("selection.other_devices_description").to_string()} }
            div { class: "other-devices-section", StreamSwitch {} }
            div { class: "other-devices-section", RemoteConsoleSwitch {} }
            div { class: "other-devices-section", ServerShareSwitch {} }
        }
    }
}

/// Whether the presentation is being offered to another device right now.
fn anything_on_other_devices() -> bool {
    #[cfg(feature = "network")]
    if crate::logic::network_host::is_viewer_enabled() {
        return true;
    }
    #[cfg(all(not(target_arch = "wasm32"), feature = "desktop"))]
    if crate::logic::network_host::is_console_enabled() {
        return true;
    }
    crate::logic::server::session::status().is_some()
}

/// Turns network streaming on for the presentation at hand, and says where to
/// find it.
///
/// The switch is here rather than in the settings on purpose: how streaming
/// works — the port, the password — is a setting and worth keeping, but
/// *whether* a given service is broadcast to the network is a decision for
/// that service. A program that streamed once should not quietly start doing
/// it again the next time it opens.
///
/// Wherever there is a network side: the desktop, where the server is a
/// process of its own, and a phone, where it is a thread of the app — see
/// [`crate::logic::network_host`]. Not the browser, which has no server to
/// put up. The console switch beside it is the desktop's alone.
#[cfg(feature = "network")]
#[component]
fn StreamSwitch() -> Element {
    let settings = use_settings();
    // Read from the server rather than remembered here: this panel is built
    // and thrown away as the user moves about, and the server is not.
    let mut enabled = use_signal(crate::logic::network_host::is_viewer_enabled);
    let mut address = use_signal(crate::logic::network_host::viewer_address);
    let mut failure: Signal<Option<String>> = use_signal(|| None);
    // `None` while nothing has been clicked, then whether it worked.
    let mut copied: Signal<Option<bool>> = use_signal(|| None);
    // Bumped so that the publisher in `App` comes round and sends the
    // presentation as it stands — switching this on is not a change to the
    // presentation, and a viewer should not have to wait for the next slide.
    let mut stream_generation: Signal<u64> = crate::logic::contexts::use_stream_generation();
    // While the helper is being started. See [`starting_a_helper`].
    let mut starting = use_signal(|| false);

    rsx! {
        hgroup {
            h6 { { t!("selection.stream_headline").to_string() } }
            p { { t!("selection.stream_description").to_string() } }
        }
        label {
            class: "switch",
            input {
                r#type: "checkbox",
                role: "switch",
                // The switch stands where it was put while the helper starts,
                // and comes back by itself if it could not be started. Both
                // edges of `starting` change this attribute, which is what
                // makes the second of those happen: `enabled` is false before
                // the attempt and false after a failed one, and an attribute
                // that does not change is not written back to a checkbox the
                // user has already clicked.
                checked: enabled() || starting(),
                // One attempt at a time. Two helpers for one port is the
                // failure this avoids, and a switch that cannot be clicked is
                // how the panel says it is busy.
                disabled: starting(),
                onchange: move |event| {
                    let wanted: bool = event.value().parse().unwrap_or(false);
                    failure.set(None);
                    if !wanted {
                        crate::logic::network_host::disable_viewer();
                        enabled.set(false);
                        address.set(None);
                        stream_generation += 1;
                        return;
                    }

                    let stream = settings.read().stream.clone();
                    // Every address the helper is to serve, and the view
                    // behind each. Without these the helper would not know
                    // which slides belong at which address.
                    // The same list `serve_views` keeps in step while the
                    // service runs — see [`Settings::served_views`]. Built
                    // here as well once, and the two had already begun to
                    // differ.
                    let views = settings.read().served_views();
                    starting.set(true);
                    spawn(async move {
                        let started = starting_a_helper(move || {
                            crate::logic::network_host::enable_viewer(
                                stream.port,
                                stream.password,
                                views,
                            )
                        })
                            .await;
                        starting.set(false);
                        match started {
                            Ok(reachable_at) => {
                                enabled.set(true);
                                address.set(Some(reachable_at));
                                stream_generation += 1;
                            }
                            // A port that is already in use is the likeliest
                            // outcome and is worth saying out loud, next to the
                            // switch that did not go on.
                            Err(reason) => {
                                enabled.set(false);
                                address.set(None);
                                failure.set(Some(
                                    t!("selection.stream_failed", reason = reason).to_string(),
                                ));
                            }
                        }
                    });
                },
            }
            span { class: "slider" }
            { t!("selection.stream_enable").to_string() }
        }

        if let Some(reachable_at) = address() {
            p {
                style: "margin-top: 0.5rem;",
                { t!("selection.stream_address_hint").to_string() }
                br {}
                code {
                    class: "stream-address",
                    title: t!("selection.stream_copy_hint").to_string(),
                    onclick: {
                        let address = reachable_at;
                        move |_| {
                            let address = address.clone();
                            spawn(async move {
                                copied.set(Some(crate::logic::clipboard::copy(&address).await));
                                // Long enough to be read, short enough that the
                                // panel does not keep saying it forever.
                                //
                                // Through the WebView rather than `tokio::time`,
                                // as everywhere else here: a Rust-side sleep does
                                // not pump the WebView's event loop.
                                let _ = document::eval(
                                    "await new Promise(r => setTimeout(r, 3000))",
                                )
                                .await;
                                copied.set(None);
                            });
                        }
                    },
                    { reachable_at.clone() }
                }
                match copied() {
                    Some(true) => rsx! {
                        span {
                            class: "stream-copied",
                            { t!("selection.stream_copied").to_string() }
                        }
                    },
                    // Worth saying: a webview without clipboard access leaves
                    // the user clicking a thing that appears to do nothing.
                    Some(false) => rsx! {
                        span {
                            class: "stream-copy-failed",
                            { t!("selection.stream_copy_failed").to_string() }
                        }
                    },
                    None => rsx! {},
                }
            }
        }

        if let Some(reason) = failure() {
            p { style: "color: var(--pico-del-color, #b3261e);", { reason } }
        }

    }
}

/// Offers the presenter console to a browser on the network.
///
/// Beside the streaming switch because it is the same kind of decision about
/// the same service, and — like it — not remembered between services: a
/// program that was driven from a tablet once must not quietly offer that
/// again next Sunday. The password is a setting; the switch is a decision
/// about this service.
///
/// Independent of streaming. A service can be remote-controlled without being
/// streamed, and streamed without being remote-controlled; both switches feed
/// one server on one port.
#[cfg(all(not(target_arch = "wasm32"), feature = "desktop"))]
#[component]
fn RemoteConsoleSwitch() -> Element {
    let settings = use_settings();
    // Asked of the server, for the reason the streaming switch gives: this
    // panel comes and goes, the server does not.
    let mut enabled = use_signal(crate::logic::network_host::is_console_enabled);
    let mut address = use_signal(crate::logic::network_host::console_address);
    // What is running now, to hand over the moment the helper is up. Switching
    // this on is not a change to the presentation, so the publisher in `App`
    // will not come round by itself — the same trap the streaming switch
    // documents next door. Without this, a console switched on mid-service
    // says that nothing is running.
    let running_presentations: Signal<Vec<crate::logic::states::RunningPresentation>> =
        crate::logic::contexts::use_shared_presentations();
    let mut failure: Signal<Option<String>> = use_signal(|| None);
    let mut copied: Signal<Option<bool>> = use_signal(|| None);

    // Whether anyone who reaches the address may drive the presentation. Said
    // plainly beside the switch rather than prevented: a locked room on a
    // network with nothing else on it is a real situation, and the person
    // running the service is the one who knows which network they are on.
    let remote_presenter_console_is_open_to_anyone =
        use_memo(move || settings.read().stream.remote_password.is_empty());

    // How many browsers have the console open, as a signal rather than as a
    // number read while rendering.
    //
    // The count lives in an atomic that the thread reading the helper writes
    // to (see [`crate::logic::network_host`]). Nothing about reading an atomic
    // tells Dioxus to render this panel again, so the line said whatever had
    // been true when the panel was last built — in practice "0 connected",
    // for as long as the panel stayed open.
    //
    // Polled rather than pushed because the writer is another thread, and a
    // signal belongs to the runtime that made it. A second is far below what
    // this is read at — somebody glancing to see whether the tablet at the
    // back has arrived — and the loop stops with the panel.
    let mut connected = use_signal(crate::logic::network_host::connected);
    // While the helper is being started. See [`starting_a_helper`].
    let mut starting = use_signal(|| false);
    use_future(move || async move {
        loop {
            crate::logic::timer::sleep(std::time::Duration::from_secs(1)).await;
            let now = crate::logic::network_host::connected();
            // Only on a change: writing a signal renders everything that
            // reads it, and this loop would otherwise do that once a second
            // for as long as the panel is open.
            if now != *connected.peek() {
                connected.set(now);
            }
        }
    });

    rsx! {
        hgroup {
            h6 { { t!("selection.remote_headline").to_string() } }
            p { { t!("selection.remote_description").to_string() } }
        }
        label {
            class: "switch",
            input {
                r#type: "checkbox",
                role: "switch",
                // Held where it was clicked while the helper starts, and put
                // back by itself if it could not be — see the streaming switch
                // above, where the same two lines are explained.
                checked: enabled() || starting(),
                disabled: starting(),
                onchange: move |event| {
                    // A checkbox that says something other than "true" or
                    // "false" is not a checkbox; off is the safe reading of
                    // anything else.
                    let wanted = event.value().parse::<bool>().unwrap_or(false);
                    failure.set(None);
                    if !wanted {
                        crate::logic::network_host::disable_console();
                        enabled.set(false);
                        address.set(None);
                        return;
                    }

                    let stream = settings.read().stream.clone();
                    starting.set(true);
                    spawn(async move {
                        // The same port the stream uses, because it is the
                        // same server: both are served by the helper process
                        // in [`crate::logic::network_server`]. Whichever
                        // switch goes on first starts it.
                        let started = starting_a_helper(move || {
                            crate::logic::network_host::enable_console(
                                stream.port,
                                stream.remote_password,
                            )
                        })
                            .await;
                        starting.set(false);
                        match started {
                            Ok(reachable_at) => {
                                enabled.set(true);
                                address.set(Some(reachable_at));
                                crate::logic::network_host::publish(
                                    running_presentations.read().first(),
                                );
                            }
                            Err(reason) => {
                                enabled.set(false);
                                address.set(None);
                                failure.set(Some(
                                    t!("selection.remote_failed", reason = reason).to_string(),
                                ));
                            }
                        }
                    });
                },
            }
            span { class: "slider" }
            { t!("selection.remote_enable").to_string() }
        }

        if remote_presenter_console_is_open_to_anyone() {
            p { style: "margin-top: 0.5rem;",
                { t!("selection.remote_no_password").to_string() }
            }
        }

        if let Some(reachable_at) = address() {
            p {
                style: "margin-top: 0.5rem;",
                { t!("selection.remote_address_hint").to_string() }
                br {}
                code {
                    class: "stream-address",
                    title: t!("selection.stream_copy_hint").to_string(),
                    onclick: {
                        let address = reachable_at;
                        move |_| {
                            let address = address.clone();
                            spawn(async move {
                                copied.set(Some(crate::logic::clipboard::copy(&address).await));
                                let _ = document::eval(
                                    "await new Promise(r => setTimeout(r, 3000))",
                                )
                                .await;
                                copied.set(None);
                            });
                        }
                    },
                    { reachable_at.clone() }
                }
                match copied() {
                    Some(true) => rsx! {
                        span {
                            class: "stream-copied",
                            { t!("selection.stream_copied").to_string() }
                        }
                    },
                    Some(false) => rsx! {
                        span {
                            class: "stream-copy-failed",
                            { t!("selection.stream_copy_failed").to_string() }
                        }
                    },
                    None => rsx! {},
                }
            }
            // How many browsers have it open. Several are allowed — a phone
            // that locked and was opened again is a second connection for a
            // while — and the last thing anyone did is what the presentation
            // shows.
            p { style: "margin-top: 0.25rem; opacity: 0.8;",
                { t!("selection.remote_connected", count = connected()).to_string() }
            }
        }

        if let Some(reason) = failure() {
            p { style: "color: var(--pico-del-color, #b3261e);", { reason } }
        }
    }
}

/// A build without a desktop has no console to offer and no server to offer it
/// from.
#[cfg(any(target_arch = "wasm32", not(feature = "desktop")))]
#[component]
fn RemoteConsoleSwitch() -> Element {
    rsx! {}
}

/// There is no server inside a browser, so the web build has no switch.
#[cfg(target_arch = "wasm32")]
#[component]
fn StreamSwitch() -> Element {
    rsx! {}
}

/// A native build without a network side has no stream to switch on. Every
/// build there is has one — this keeps the panel compiling where it does not.
#[cfg(all(not(target_arch = "wasm32"), not(feature = "network")))]
#[component]
fn StreamSwitch() -> Element {
    rsx! {}
}
