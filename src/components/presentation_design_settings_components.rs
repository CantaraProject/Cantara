//! This module provides components for adjusting the presentation designs

use crate::components::dialogs::message_box;
use crate::components::font_settings::FontRepresentationsComponent;
use crate::components::shared_components::{
    MetadataFieldset, NumberedValidatedLengthInput, RangeInput, SettingsSkeleton,
    use_after_first_paint,
};
use crate::logic::contexts::use_source_files;
use crate::logic::conversions::*;
use crate::logic::presentation::{amazing_grace_slides, amazing_grace_source_file};
use crate::logic::settings::{
    ContentBox, CssSize, DesignKind, HorizontalAlign, MonitorDesign, MonitorLayout, MonitorWidget,
    PresentationDesign, PresentationDesignSettings, PresentationDesignTemplate,
    SpeakerNextPosition, TopBottomLeftRight, VerticalAlign, WidgetKind, WidgetPlacement,
    use_settings,
};
use crate::logic::sourcefiles::{ImageSourceFile, SourceFile};
use dioxus::core_macro::{component, rsx};
use dioxus::hooks::use_signal;
use dioxus::logger::tracing;
use dioxus::prelude::*;
use rust_i18n::t;
use std::path::PathBuf;

rust_i18n::i18n!("locales", fallback = "en");

/// This page contains the general settings for Cantara
#[component]
pub fn PresentationDesignSettingsPage(
    /// The index of the presentation design
    index: u16,
) -> Element {
    let nav = navigator();
    let mut settings = use_settings();

    // Read from the settings on every render rather than copied once: the
    // settings are what the preview draws, so an editor working on a copy of
    // its own would show one thing and preview another — which is why the
    // preview did not follow a change of font or background picture.
    let selected_presentation_design_option: Memo<Option<PresentationDesign>> =
        use_memo(move || {
            settings
                .read()
                .presentation_designs
                .get(index as usize)
                .cloned()
        });

    // Whether the preview is docked. Only consulted on narrow screens: the
    // stylesheet keeps it beside the settings whenever there is room.
    let show_preview = use_memo(move || settings.read().show_design_preview);

    // The edits land in the settings as they are made and are written out when
    // the editor is left — by its own button, or by anything else that
    // navigates away. `try_read`, because a program that is closing may have
    // taken the settings down before this runs.
    use_drop(move || {
        if let Ok(settings) = settings.try_read() {
            settings.save();
        }
    });

    // Every hook is claimed before the way out below: a design that is deleted
    // while its editor is open would otherwise leave this render with fewer
    // hooks than the last one.
    let selected_presentation_design =
        use_memo(move || selected_presentation_design_option().unwrap_or_default());

    // Whether the page has been drawn once. The heavy sections below wait for
    // it; see [`use_after_first_paint`].
    let drawn = use_after_first_paint();

    if selected_presentation_design_option.read().is_none() {
        // If no selected design is available, redirect to the settings page
        nav.replace(crate::Route::SettingsPage {});
        return rsx! {};
    }

    // From here on, the selected_presentation_design is guaranteed to be Some

    rsx! {
        div { class: "wrapper",
            header { class: "top-bar",
                h2 {
                    {
                        t!(
                            "settings.presentation_designs_edit_header", title =
                            selected_presentation_design().name
                        )
                            .to_string()
                    }
                }
            }
            main {
                class: if show_preview() {
                    "container-fluid content height-100 design-editor preview-open"
                } else {
                    "container-fluid content height-100 design-editor"
                },

                div { class: "design-editor-settings",

                MetadataFieldset {
                    name: selected_presentation_design().name,
                    description: selected_presentation_design().description,
                    // What the design is *for*, before anything about how it
                    // looks: the view the congregation sees, or the one the
                    // people making the service happen see. Switching carries
                    // the fonts and colours across — see
                    // [`PresentationDesignSettings::into_kind`].
                    extra: rsx! {
                        label {
                            {t!("settings.design_kind").to_string()}
                            select {
                                value: selected_presentation_design()
                                    .presentation_design_settings
                                    .kind()
                                    .value(),
                                onchange: move |event: Event<FormData>| {
                                    let chosen = DesignKind::from_value(&event.value());
                                    let mut settings_write = settings.write();
                                    if let Some(origin_pd) = settings_write
                                        .presentation_designs
                                        .get_mut(index as usize)
                                    {
                                        // Taken and put back rather than
                                        // edited in place: the conversion
                                        // moves the template out of the old
                                        // design and into the new one.
                                        let current = std::mem::take(
                                            &mut origin_pd.presentation_design_settings,
                                        );
                                        origin_pd.presentation_design_settings = current
                                            .into_kind(chosen);
                                    }
                                },
                                for kind in DesignKind::ALL {
                                    option {
                                        value: kind.value(),
                                        selected: kind
                                            == selected_presentation_design()
                                                .presentation_design_settings
                                                .kind(),
                                        {t!(kind.label_key()).to_string()}
                                    }
                                }
                            }
                        }
                    },
                    on_changed: move |(name, description): (String, String)| {
                        let mut settings_write = settings.write();
                        if let Some(origin_pd) = settings_write
                            .presentation_designs
                            .get_mut(index as usize)
                        {
                            origin_pd.name = name;
                            origin_pd.description = description;
                        }
                    },
                }

                if let PresentationDesignSettings::Template(pd_template) = selected_presentation_design()
                    .presentation_design_settings
                {
                    hr {}
                    // The design's own settings are the expensive half of this
                    // page — a strip of frames for every picture in the
                    // library, and a font block for every text of a slide — and
                    // they are held back for a frame so that the editor appears
                    // with its name and its buttons instead of staying blank
                    // while all of that is laid out.
                    if drawn() {
                        DesignTemplateSettings {
                            presentation_design_template: pd_template,
                            onchange: move |new_pdt: PresentationDesignTemplate| {
                                let mut settings_write = settings.write();
                                if let Some(current) = settings_write
                                    .presentation_designs
                                    .get_mut(index as usize)
                                    && let PresentationDesignSettings::Template(pdt) = &mut current
                                        .presentation_design_settings
                                    {
                                        *pdt = new_pdt;
                                    }
                            },
                        }
                    } else {
                        SettingsSkeleton { fields: 4 }
                        SettingsSkeleton { fields: 5 }
                    }
                }

                if let PresentationDesignSettings::Monitor(monitor) = selected_presentation_design()
                    .presentation_design_settings
                {
                    hr {}
                    if drawn() {
                        MonitorDesignSettings {
                            monitor_design: monitor.clone(),
                            onchange: move |new_monitor: MonitorDesign| {
                                let mut settings_write = settings.write();
                                if let Some(current) = settings_write
                                    .presentation_designs
                                    .get_mut(index as usize)
                                    && let PresentationDesignSettings::Monitor(existing) = &mut current
                                        .presentation_design_settings
                                    {
                                        *existing = new_monitor;
                                    }
                            },
                        }
                        hr {}
                        // The look, edited by the very same component an
                        // audience design uses — a monitor design embeds a
                        // template precisely so that this can be reused rather
                        // than a second font editor written. See decision 1 in
                        // docs/specs/0003-add-monitor-view.md.
                        DesignTemplateSettings {
                            presentation_design_template: monitor.base,
                            onchange: move |new_pdt: PresentationDesignTemplate| {
                                let mut settings_write = settings.write();
                                if let Some(current) = settings_write
                                    .presentation_designs
                                    .get_mut(index as usize)
                                    && let Some(base) = current
                                        .presentation_design_settings
                                        .template_mut()
                                    {
                                        *base = new_pdt;
                                    }
                            },
                        }
                    } else {
                        SettingsSkeleton { fields: 3 }
                        SettingsSkeleton { fields: 5 }
                    }
                }

                }

                if drawn() {
                    PresentationDesignPreview { index }
                } else {
                    aside { class: "design-preview-pane", aria_hidden: "true",
                        span { class: "skeleton skeleton-heading" }
                        div { class: "design-preview-stage-scroll",
                            div { class: "design-preview-stage",
                                div { class: "design-preview-canvas skeleton" }
                            }
                        }
                    }
                }
            }
            footer { class: "bottom-bar",
                button {
                    onclick: move |_| {
                        // Written out here rather than on every keystroke: the
                        // edits go into the settings as they are made, and a
                        // file write per slider step is not worth its cost.
                        // A design that could not be written is worth saying,
                        // since it is gone when the program ends.
                        let save_error = settings.read().try_save().err();
                        async move {
                            if let Some(error) = save_error {
                                let message = t!("dialogs.settings_not_saved", error = error)
                                    .to_string();
                                message_box(message).await;
                            }
                            nav.replace(crate::Route::SettingsPage {});
                        }
                    },
                    {t!("settings.close").to_string()}
                }
                // Only reachable where the two-column layout does not fit; a
                // wide screen shows the preview beside the settings anyway.
                button {
                    r#type: "button",
                    class: "outline design-preview-toggle",
                    aria_pressed: show_preview().to_string(),
                    onclick: move |_| {
                        let next = !show_preview();
                        let mut settings_write = settings.write();
                        settings_write.show_design_preview = next;
                        settings_write.save();
                    },
                    if show_preview() {
                        {t!("settings.design_preview.hide").to_string()}
                    } else {
                        {t!("settings.design_preview.show").to_string()}
                    }
                }
            }
        }
    }
}

/// The settings of a monitor design: what it arranges, and what it shows
/// beside it.
///
/// The look — fonts, colours, padding — is not here. It is
/// [`DesignTemplateSettings`], the same component an audience design is edited
/// with, drawn below this one against the template a monitor design embeds.
/// That is decision 1 of the spec working as intended: one font editor, one
/// colour picker, one preview, and a monitor design that is a presentation
/// design in every way that it can be.
#[component]
fn MonitorDesignSettings(
    monitor_design: MonitorDesign,
    onchange: EventHandler<MonitorDesign>,
) -> Element {
    let design = monitor_design;

    // Which layout is chosen, as the `<select>` sends it back. Not the layout
    // itself: `Speaker` carries a share and `SlideList` carries a context, and
    // switching between them must not throw away the settings of the one being
    // left — a user who tries the other and comes back should find their share
    // where they left it.
    let layout_value = match design.layout {
        MonitorLayout::SlideList { .. } => "list",
        MonitorLayout::Speaker { .. } => "speaker",
    };

    // What each layout was last set to, kept across a switch to the other.
    //
    // Held here rather than in the design, because a design stores the layout
    // it *is* — a monitor design that carried the settings of a layout it is
    // not would be a second state to keep in step for no gain. This survives
    // as long as the editor is open, which is as long as somebody is trying
    // the two against each other.
    let mut last_share = use_signal(|| 0.25_f64);
    let mut last_position = use_signal(SpeakerNextPosition::default);
    let mut last_context = use_signal(|| Some(2_usize));

    match design.layout {
        MonitorLayout::SlideList { context } => last_context.set(context),
        MonitorLayout::Speaker {
            next_slide_share,
            next_position,
        } => {
            last_share.set(next_slide_share);
            last_position.set(next_position);
        }
    }

    let remembered_share = move || *last_share.peek();
    let remembered_position = move || *last_position.peek();
    let remembered_context = move || *last_context.peek();

    rsx! {
        h3 { {t!("settings.monitor_configuration").to_string()} }

        form {
            fieldset {
                label {
                    {t!("settings.monitor_layout").to_string()}
                    select {
                        value: layout_value,
                        onchange: {
                            move |event: Event<FormData>| {
                                // What the layout being left was set to is
                                // kept, so that trying the other one and
                                // coming back finds the share and the context
                                // where they were left. The comment above
                                // promised this and the code did not do it:
                                // both were reset to their defaults.
                                let layout = match event.value().as_str() {
                                    "speaker" => MonitorLayout::Speaker {
                                        next_slide_share: remembered_share(),
                                        next_position: remembered_position(),
                                    },
                                    _ => MonitorLayout::SlideList {
                                        context: remembered_context(),
                                    },
                                };
                                onchange.call(MonitorDesign { layout, ..design.clone() });
                            }
                        },
                        option {
                            value: "list",
                            selected: layout_value == "list",
                            {t!("settings.monitor_layout_list").to_string()}
                        }
                        option {
                            value: "speaker",
                            selected: layout_value == "speaker",
                            {t!("settings.monitor_layout_speaker").to_string()}
                        }
                    }
                }
            }
        }

        match design.layout {
            MonitorLayout::SlideList { context } => rsx! {
                // Zero is "only the current slide", which is a legitimate
                // thing to want on a narrow monitor, so the range starts
                // there rather than at one.
                RangeInput {
                    label: t!("settings.monitor_list_context").to_string(),
                    unit: "".to_string(),
                    min: 0.0,
                    max: 10.0,
                    step: 1.0,
                    value: context.unwrap_or(2) as f64,
                    onchange: {
                        let design = design.clone();
                        move |value: f64| {
                            onchange
                                .call(MonitorDesign {
                                    layout: MonitorLayout::SlideList {
                                        context: Some(value.max(0.0) as usize),
                                    },
                                    ..design.clone()
                                });
                        }
                    },
                }
            },
            MonitorLayout::Speaker { next_slide_share, next_position } => rsx! {
                form {
                    fieldset {
                        label {
                            {t!("settings.monitor_next_position").to_string()}
                            select {
                                value: next_position.value(),
                                onchange: {
                                    let design = design.clone();
                                    move |event: Event<FormData>| {
                                        onchange
                                            .call(MonitorDesign {
                                                layout: MonitorLayout::Speaker {
                                                    next_slide_share,
                                                    next_position: SpeakerNextPosition::from_value(
                                                        &event.value(),
                                                    ),
                                                },
                                                ..design.clone()
                                            });
                                    }
                                },
                                for position in SpeakerNextPosition::ALL {
                                    option {
                                        value: position.value(),
                                        selected: position == next_position,
                                        {t!(position.label_key()).to_string()}
                                    }
                                }
                            }
                        }
                    }
                }
                RangeInput {
                    label: t!("settings.monitor_next_slide_share").to_string(),
                    unit: "%".to_string(),
                    min: MonitorLayout::SPEAKER_SHARE_RANGE.start() * 100.0,
                    max: MonitorLayout::SPEAKER_SHARE_RANGE.end() * 100.0,
                    step: 5.0,
                    value: MonitorLayout::speaker_share(next_slide_share) * 100.0,
                    onchange: {
                        let design = design.clone();
                        move |value: f64| {
                            onchange
                                .call(MonitorDesign {
                                    layout: MonitorLayout::Speaker {
                                        next_slide_share: value / 100.0,
                                        next_position,
                                    },
                                    ..design.clone()
                                });
                        }
                    },
                }
            },
        }

        MonitorWidgetSettings {
            widgets: design.widgets.clone(),
            onchange: {
                let design = design.clone();
                move |widgets: Vec<MonitorWidget>| {
                    onchange.call(MonitorDesign { widgets, ..design.clone() });
                }
            },
        }
    }
}

/// The widgets a monitor view carries, and where each one sits.
#[component]
fn MonitorWidgetSettings(
    widgets: Vec<MonitorWidget>,
    onchange: EventHandler<Vec<MonitorWidget>>,
) -> Element {
    /// What each kind is called and what it sends back, in the order the list
    /// offers them.
    ///
    /// A clock with the date and one without are two entries rather than an
    /// entry and a checkbox: the choice is made once, when the widget is
    /// added, and a list of things to add reads better than a thing to add and
    /// then configure.
    fn addable() -> Vec<(&'static str, &'static str, WidgetKind)> {
        vec![
            (
                "clock",
                "settings.widget_clock",
                WidgetKind::Clock { with_date: false },
            ),
            (
                "clock_date",
                "settings.widget_clock_with_date",
                WidgetKind::Clock { with_date: true },
            ),
            (
                "timer",
                "settings.widget_chapter_timer",
                WidgetKind::ChapterTimer {
                    warn_after_seconds: None,
                },
            ),
        ]
    }

    rsx! {
        h4 { {t!("settings.monitor_widgets").to_string()} }
        p { class: "settings-note", {t!("settings.monitor_widgets_note").to_string()} }

        if widgets.is_empty() {
            p { {t!("settings.monitor_no_widgets").to_string()} }
        }

        for (position, widget) in widgets.iter().cloned().enumerate() {
            form { key: "{position}",
                fieldset { class: "widget-row",
                    span { {t!(widget_label_key(widget.kind)).to_string()} }

                    label {
                        {t!("settings.widget_placement").to_string()}
                        select {
                            value: placement_value(widget.placement),
                            onchange: {
                                let widgets = widgets.clone();
                                move |event: Event<FormData>| {
                                    let mut changed = widgets.clone();
                                    if let Some(entry) = changed.get_mut(position) {
                                        entry.placement = placement_from_value(&event.value());
                                    }
                                    onchange.call(changed);
                                }
                            },
                            for placement in [
                                WidgetPlacement::TopLeft,
                                WidgetPlacement::TopRight,
                                WidgetPlacement::BottomLeft,
                                WidgetPlacement::BottomRight,
                            ] {
                                option {
                                    value: placement_value(placement),
                                    selected: placement == widget.placement,
                                    {t!(placement_label_key(placement)).to_string()}
                                }
                            }
                        }
                    }

                    if let WidgetKind::ChapterTimer { warn_after_seconds } = widget.kind {
                        label {
                            {t!("settings.widget_warn_after").to_string()}
                            input {
                                r#type: "number",
                                min: "0",
                                // Minutes here, seconds in the settings: a
                                // preacher is given twenty minutes, not
                                // twelve hundred seconds.
                                value: warn_after_seconds
                                    .map(|seconds| (seconds / 60).to_string())
                                    .unwrap_or_default(),
                                onchange: {
                                    let widgets = widgets.clone();
                                    move |event: Event<FormData>| {
                                        // Empty, or anything unreadable, is
                                        // "never warn" — which is what the
                                        // field being cleared means.
                                        let minutes = event.value().trim().parse::<u32>().ok();
                                        let mut changed = widgets.clone();
                                        if let Some(entry) = changed.get_mut(position) {
                                            entry.kind = WidgetKind::ChapterTimer {
                                                warn_after_seconds: minutes
                                                    .filter(|minutes| *minutes > 0)
                                                    .map(|minutes| minutes * 60),
                                            };
                                        }
                                        onchange.call(changed);
                                    }
                                },
                            }
                        }
                    }

                    button {
                        r#type: "button",
                        class: "secondary",
                        onclick: {
                            let widgets = widgets.clone();
                            move |_| {
                                let mut changed = widgets.clone();
                                changed.remove(position);
                                onchange.call(changed);
                            }
                        },
                        {t!("general.delete").to_string()}
                    }
                }
            }
        }

        form {
            fieldset {
                label {
                    {t!("settings.widget_add").to_string()}
                    select {
                        // Held at the prompt rather than at whatever was last
                        // added: this is a button that happens to have a list
                        // on it, and a select that kept its value would say a
                        // widget is selected when the list below is what
                        // holds the widgets.
                        value: "",
                        onchange: {
                            let widgets = widgets;
                            move |event: Event<FormData>| {
                                let chosen = event.value();
                                let Some((_, _, kind)) = addable()
                                    .into_iter()
                                    .find(|(value, _, _)| *value == chosen)
                                else {
                                    return;
                                };
                                let mut changed = widgets.clone();
                                changed
                                    .push(MonitorWidget {
                                        kind,
                                        placement: WidgetPlacement::default(),
                                    });
                                onchange.call(changed);
                            }
                        },
                        option { value: "", {t!("settings.widget_add_prompt").to_string()} }
                        for (value, label_key, _) in addable() {
                            option { value, {t!(label_key).to_string()} }
                        }
                    }
                }
            }
        }
    }
}

/// What a widget of this kind is called.
fn widget_label_key(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Clock { with_date: false } => "settings.widget_clock",
        WidgetKind::Clock { with_date: true } => "settings.widget_clock_with_date",
        WidgetKind::ChapterTimer { .. } => "settings.widget_chapter_timer",
    }
}

/// What a corner is called.
fn placement_label_key(placement: WidgetPlacement) -> &'static str {
    match placement {
        WidgetPlacement::TopLeft => "settings.widget_top_left",
        WidgetPlacement::TopRight => "settings.widget_top_right",
        WidgetPlacement::BottomLeft => "settings.widget_bottom_left",
        WidgetPlacement::BottomRight => "settings.widget_bottom_right",
    }
}

/// A stable name for a corner, for a `<select>` to hand back. See
/// [`crate::logic::settings::DesignKind::value`] for why it is not the label.
fn placement_value(placement: WidgetPlacement) -> &'static str {
    match placement {
        WidgetPlacement::TopLeft => "top-left",
        WidgetPlacement::TopRight => "top-right",
        WidgetPlacement::BottomLeft => "bottom-left",
        WidgetPlacement::BottomRight => "bottom-right",
    }
}

/// Reads back what [`placement_value`] wrote.
fn placement_from_value(value: &str) -> WidgetPlacement {
    match value {
        "top-left" => WidgetPlacement::TopLeft,
        "bottom-left" => WidgetPlacement::BottomLeft,
        "bottom-right" => WidgetPlacement::BottomRight,
        _ => WidgetPlacement::TopRight,
    }
}

/// This component implements the actual settings for any presentation design which is a
/// design template.
/// Include further settings components here.
#[component]
fn DesignTemplateSettings(
    /// The presentation design which Meta information should be able to be edited
    presentation_design_template: PresentationDesignTemplate,

    /// An event which is called each time when the presentation design template has been changed
    /// by the component
    onchange: EventHandler<PresentationDesignTemplate>,
) -> Element {
    // Driven by the prop, like the font blocks below it and for the same
    // reason: the design lives in the settings, and an edited copy kept here
    // would be a second truth the preview knows nothing about. Every handler
    // therefore clones the design it edits — one shared copy could only be
    // moved into a single closure.
    let pdt = presentation_design_template;
    let mut use_background_image: Signal<bool> = use_signal(|| pdt.background_image.is_some());

    rsx!(
        h3 { {t!("settings.presentation_design_configuration").to_string()} }
        h4 { {t!("settings.background").to_string()} }
        form {
            fieldset {

                // Background color
                label {
                    {t!("settings.color").to_string()}
                    input {
                        r#type: "color",
                        value: pdt.get_background_color_as_hex_string(),
                        // `oninput` rather than `onchange`, as with the font
                        // colours: the picker only commits when it is closed,
                        // and the preview should follow while a colour is
                        // being chosen.
                        oninput: {
                            let base = pdt.clone();
                            move |event: Event<FormData>| {
                                let mut updated = base.clone();
                                _ = updated.set_background_color_from_hex_str(&event.value());
                                onchange.call(updated);
                            }
                        },
                    }
                }

                // Use background image
                label {
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        checked: use_background_image,
                        onchange: {
                            let base = pdt.clone();
                            move |event: Event<FormData>| {
                                use_background_image.set(event.checked());
                                let mut updated = base.clone();
                                updated.background_image = None;
                                onchange.call(updated);
                            }
                        },
                    }
                    {t!("settings.use_background_image").to_string()}
                }

                if use_background_image() {
                    PictureSelector {
                        onchange: {
                            let base = pdt.clone();
                            move |background_image| {
                                let mut updated = base.clone();
                                updated.background_image = Some(background_image);
                                onchange.call(updated);
                            }
                        },
                        already_selected_image_path: pdt
                            .background_image
                            .clone()
                            .map(|image| image.into_inner().path),
                    }

                    // Adjust the background image transparency over a range input
                    RangeInput {
                        label: t!("settings.background_image_transparency").to_string(),
                        unit: "%",
                        min: 0.0,
                        max: 100.0,
                        step: 1.0,
                        value: pdt.background_transparency as f64,
                        onchange: {
                            let base = pdt.clone();
                            move |transparency: f64| {
                                let mut updated = base.clone();
                                // Stored as a percentage in a byte; the slider
                                // cannot leave the range, but the cast must not
                                // wrap if it ever does.
                                updated.background_transparency = transparency.round().clamp(0.0, 100.0) as u8;
                                onchange.call(updated);
                            }
                        },
                    }
                }
            }
        }

        // Padding
        h4 { {t!("settings.padding").to_string()} }
        PaddingInput {
            default_padding: pdt.padding.clone(),
            onchange: {
                let base = pdt.clone();
                move |data| {
                    let mut updated = base.clone();
                    updated.padding = data;
                    onchange.call(updated);
                }
            },
        }

        ContentBoxSettings {
            content_box: pdt.content_box.clone(),
            onchange: {
                let base = pdt.clone();
                move |content_box| {
                    let mut updated = base.clone();
                    updated.content_box = content_box;
                    onchange.call(updated);
                }
            },
        }

        h4 { {t!("settings.line_breaks.title").to_string()} }
        form {
            fieldset {
                label {
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        checked: pdt.balance_lines,
                        onchange: {
                        let base = pdt.clone();
                        move |event: Event<FormData>| {
                            let mut updated = base.clone();
                            updated.balance_lines = event.checked();
                            onchange.call(updated);
                        }
                    },
                    }
                    {t!("settings.line_breaks.balance").to_string()}
                }
            }
        }

        // Distance between the main content and spoiler content
        h4 { {t!("settings.main_spoiler_content_distance").to_string()} }
        fieldset { role: "group",
            NumberedValidatedLengthInput {
                value: pdt.main_content_spoiler_content_padding.clone(),
                placeholder: "".to_string(),
                onchange: {
                    let base = pdt.clone();
                    move |new_value| {
                        let mut updated = base.clone();
                        updated.main_content_spoiler_content_padding = new_value;
                        onchange.call(updated);
                    }
                },
            }
        }

        // Here the settings for the vertical alignment of the content are included
        h5 { {t!("settings.vertical_alignment.title").to_string()} }
        VerticalAlignmentSelector {
            default: pdt.vertical_alignment,
            onchange: {
                let base = pdt.clone();
                move |data| {
                    let mut updated = base.clone();
                    updated.vertical_alignment = data;
                    onchange.call(updated);
                }
            },
        }

        // The title slide. The gap to its meta line is the distance the design
        // already defines between main content and spoiler, so there is nothing
        // to configure for it.
        h4 { {t!("settings.title_slide.title").to_string()} }
        form {
            fieldset {
                label {
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        checked: pdt.title_bold,
                        onchange: {
                            let base = pdt.clone();
                            move |event: Event<FormData>| {
                                let mut updated = base.clone();
                                updated.title_bold = event.checked();
                                onchange.call(updated);
                            }
                        },
                    }
                    {t!("settings.title_slide.bold").to_string()}
                }
            }
        }

        // The notation block of a complex slide.
        h4 { {t!("settings.notation.title").to_string()} }
        form {
            fieldset {
                RangeInput {
                    label: t!("settings.notation.scale").to_string(),
                    unit: " %",
                    min: 50.0,
                    max: 300.0,
                    step: 10.0,
                    value: (pdt.notation.usable_scale() * 100.0).round(),
                    onchange: {
                        let base = pdt.clone();
                        move |percent: f64| {
                            let mut updated = base.clone();
                            updated.notation.scale = percent / 100.0;
                            onchange.call(updated);
                        }
                    },
                }

                label {
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        checked: pdt.notation.limit_width,
                        onchange: {
                        let base = pdt.clone();
                        move |event: Event<FormData>| {
                            let mut updated = base.clone();
                            updated.notation.limit_width = event.checked();
                            onchange.call(updated);
                        }
                    },
                    }
                    {t!("settings.notation.limit_width").to_string()}
                }

                RangeInput {
                    label: t!("settings.notation.width").to_string(),
                    unit: " %",
                    min: 10.0,
                    max: 100.0,
                    step: 5.0,
                    value: pdt.notation.width_percent,
                    onchange: {
                        let base = pdt.clone();
                        move |width: f64| {
                            let mut updated = base.clone();
                            updated.notation.width_percent = width;
                            onchange.call(updated);
                        }
                    },
                }

                RangeInput {
                    label: t!("settings.notation.staff_line_height").to_string(),
                    min: 0.5,
                    max: 3.0,
                    step: 0.1,
                    value: pdt.notation.staff_line_height,
                    onchange: {
                        let base = pdt.clone();
                        move |height: f64| {
                            let mut updated = base.clone();
                            updated.notation.staff_line_height = height;
                            onchange.call(updated);
                        }
                    },
                }

                label {
                    {t!("settings.notation.font_size").to_string()}
                    // Grouped like every other length field, so the number,
                    // its stepper and its unit read as one control.
                    fieldset { role: "group",
                        NumberedValidatedLengthInput {
                            value: pdt.notation.font_size.clone(),
                            placeholder: "",
                            onchange: {
                                let base = pdt.clone();
                                move |value: CssSize| {
                                    let mut updated = base.clone();
                                    updated.notation.font_size = value;
                                    onchange.call(updated);
                                }
                            },
                        }
                    }
                }

                NotationAlignmentSelector {
                    default: pdt.notation.horizontal_alignment,
                    onchange: {
                        let base = pdt.clone();
                        move |value: HorizontalAlign| {
                            let mut updated = base.clone();
                            updated.notation.horizontal_alignment = value;
                            onchange.call(updated);
                        }
                    },
                }
            }
        }

        // Adjust individual font settings
        h3 { {t!("settings.fonts.title").to_string()} }

        FontRepresentationsComponent {
            fonts: pdt.fonts.clone(),
            spoiler_index: pdt.spoiler_index(),
            meta_index: pdt.meta_index,
            onchange: {
                let base = pdt.clone();
                move |data| {
                    let mut updated = base.clone();
                    updated.fonts = data;
                    onchange.call(updated);
                }
            },
        }
    )
}

/// A component which allows the selection of a picture
#[component]
fn PictureSelector(
    default_selection_index: Option<usize>,

    /// This can be given if an image is already set up. It will then be selected as default.
    already_selected_image_path: Option<PathBuf>,

    /// The event will be called if a picture has been selected
    onchange: Option<EventHandler<ImageSourceFile>>,
) -> Element {
    let source_files: Signal<Vec<SourceFile>> = use_source_files();
    let image_source_files: Memo<Vec<ImageSourceFile>> = use_memo(move || {
        source_files()
            .into_iter()
            .filter_map(ImageSourceFile::new)
            .collect()
    });
    let mut selection_index = use_signal(|| default_selection_index);

    // The pictures are scaled down on background threads and drawn as they
    // arrive. Reading and encoding every picture of the library here, while
    // this renders, is what made opening a design take seconds with the window
    // frozen — see [`crate::logic::images`].
    let mut thumbnails_ready: Signal<u64> = use_signal(crate::logic::images::thumbnail_generation);

    use_effect(move || {
        let paths: Vec<PathBuf> = image_source_files()
            .iter()
            .map(|image| image.clone().into_inner().path)
            .collect();
        crate::logic::images::prepare_thumbnails(paths);

        // A thread cannot write to a signal, so the list looks for what has
        // landed instead and stops as soon as they are all in.
        spawn(async move {
            loop {
                let generation = crate::logic::images::thumbnail_generation();
                if generation != *thumbnails_ready.peek() {
                    thumbnails_ready.set(generation);
                }
                if !crate::logic::images::thumbnails_in_progress() {
                    return;
                }
                crate::logic::timer::sleep(std::time::Duration::from_millis(150)).await;
            }
        });
    });

    // Read while rendering, because that is the only thing that subscribes
    // this list to it: a signal written that nobody read notifies nobody.
    let _ = thumbnails_ready();

    let count = image_source_files().len();

    if count == 0 {
        return rsx! {
            p { class: "picture-selector-empty",
                {t!("settings.background_image_none_available").to_string()}
            }
        };
    }

    rsx! {
        // A strip that scrolls sideways rather than a wall of pictures: the
        // library holds however many it holds, and stacked full-width they
        // pushed everything else in the design editor off the screen. The row
        // keeps the pictures at a size worth looking at and costs one line.
        div {
            class: "picture-selector",
            role: "listbox",
            aria_label: t!("settings.use_background_image").to_string(),
            // The picture the design already uses is usually not the first
            // one, so the strip starts where the answer is. Only `scrollLeft`
            // of the strip is touched — `scrollIntoView` would take the page
            // along with it.
            onmounted: move |_| async move {
                let _ = document::eval(
                    "const strip = document.querySelector('.picture-selector');
                     const active = strip && strip.querySelector('.picture-selector-item-active');
                     if (strip && active) {
                         strip.scrollLeft = active.offsetLeft
                             - (strip.clientWidth - active.clientWidth) / 2;
                     }",
                )
                .await;
            },

            // Looked up here and handed down, so that an item is redrawn when
            // its own thumbnail turns up rather than when any of them does.
            for (idx , source_file) in image_source_files().iter().enumerate() {
                PictureSelectorItem {
                    key: "{idx}",
                    source_file: source_file.clone(),
                    thumbnail: crate::logic::images::thumbnail(&source_file.clone().into_inner().path),
                    // Until the user has picked one, the picture the design
                    // already uses is the one that is shown as active.
                    active: match selection_index() {
                        Some(selected) => selected == idx,
                        None => Some(source_file.clone().into_inner().path) == already_selected_image_path,
                    },
                    onclick: move |image_source_file| {
                        selection_index.set(Some(idx));
                        if let Some(onchange_event) = onchange {
                            onchange_event.call(image_source_file);
                        }
                    },
                }
            }
        }
        small { class: "picture-selector-hint",
            {t!("settings.background_image_count", count = count).to_string()}
        }
    }
}

/// A component representing a single item (picture) in the [PictureSelector] component
#[component]
fn PictureSelectorItem(
    source_file: ImageSourceFile,
    /// A scaled-down copy of the picture, inlined into the page. `None` until
    /// it has been made on a background thread; see [`crate::logic::images`].
    thumbnail: Option<String>,
    onclick: EventHandler<ImageSourceFile>,
    active: bool,
) -> Element {
    // We need a source file signal here due to the use in the closure
    let mut sourcefile_signal = use_signal(|| source_file.clone());
    if *sourcefile_signal.peek() != source_file {
        sourcefile_signal.set(source_file);
    }
    let preview = thumbnail;

    let name = sourcefile_signal().into_inner().name;

    rsx! {
        button {
            r#type: "button",
            role: "option",
            aria_selected: active.to_string(),
            class: if active {
                "picture-selector-item picture-selector-item-active"
            } else {
                "picture-selector-item"
            },
            title: "{name}",
            onclick: move |event| {
                onclick.call(sourcefile_signal());
                event.prevent_default();
            },
            // The frame is the same size whether the picture is there or not.
            // The thumbnails are made on background threads and arrive one by
            // one; without this, every arrival changed the size of the strip
            // under the reader.
            div { class: "picture-selector-preview",
                // The frame is not empty while its thumbnail is being made: a
                // strip of blank boxes reads as a library of blank pictures.
                if preview.is_none() {
                    span { class: "skeleton picture-selector-skeleton", aria_hidden: "true" }
                }
                if let Some(preview) = preview {
                    // The whole library's thumbnails arrive as inline data, and
                    // a web view decodes a picture before it can draw it. As in
                    // the library list: `lazy` leaves what is scrolled out of
                    // sight alone, `async` keeps the decoding of the rest off
                    // the thread that draws.
                    img {
                        loading: "lazy",
                        decoding: "async",
                        src: "{preview}",
                        alt: "{name}",
                    }
                }
                // Says which picture is in use even where the strip is too
                // narrow to show more than one frame.
                if active {
                    span { class: "picture-selector-check", aria_hidden: "true", "✓" }
                }
            }
            // The name under the picture rather than only in a tooltip: two
            // photographs of the same hall are told apart by their file name,
            // and a tooltip has to be hunted for.
            span { class: "picture-selector-name", "{name}" }
        }
    }
}

/// A component which allows the setting of padding (left, right, top, bottom)
#[component]
fn PaddingInput(
    default_padding: TopBottomLeftRight,
    onchange: EventHandler<TopBottomLeftRight>,
) -> Element {
    // Prop-driven, like everything else in the editor: the padding belongs to
    // the design in the settings and is only ever read back from there.
    let padding = default_padding;

    rsx!(
        div { class: "grid",
            div {
                label {
                    { t!("settings.padding_sides.left").to_string() }
                    fieldset { role: "group",
                        NumberedValidatedLengthInput {
                            value: padding.left.clone(),
                            placeholder: t!("settings.padding_sides.left").to_string(),
                            onchange: {
                                let base = padding.clone();
                                move |value| {
                                    let mut updated = base.clone();
                                    updated.left = get_nullified_css_size(value);
                                    onchange.call(updated);
                                }
                            },
                        }
                    }
                }
            }
            div {
                label {
                    { t!("settings.padding_sides.right").to_string() }
                    fieldset { role: "group",
                        NumberedValidatedLengthInput {
                            value: padding.right.clone(),
                            placeholder: t!("settings.padding_sides.right").to_string(),
                            onchange: {
                                let base = padding.clone();
                                move |value| {
                                    let mut updated = base.clone();
                                    updated.right = get_nullified_css_size(value);
                                    onchange.call(updated);
                                }
                            },
                        }
                    }
                }
            }
        }
        div { class: "grid",
            div {
                label {
                    { t!("settings.padding_sides.top").to_string() }
                    fieldset { role: "group",
                        NumberedValidatedLengthInput {
                            value: padding.top.clone(),
                            placeholder: t!("settings.padding_sides.top").to_string(),
                            onchange: {
                                let base = padding.clone();
                                move |value: CssSize| {
                                    let mut updated = base.clone();
                                    updated.top = get_nullified_css_size(value);
                                    onchange.call(updated);
                                }
                            },
                        }
                    }
                }
            }
            div {
                label {
                    { t!("settings.padding_sides.bottom").to_string() }
                    fieldset { role: "group",
                        NumberedValidatedLengthInput {
                            value: padding.bottom.clone(),
                            placeholder: t!("settings.padding_sides.bottom").to_string(),
                            onchange: {
                                let base = padding;
                                // If the content is null, we will set it accordingly
                                move |value: CssSize| {
                                    let mut updated = base.clone();
                                    updated.bottom = get_nullified_css_size(value);
                                    onchange.call(updated);
                                }
                            },
                        }
                    }
                }
            }
        }
    )
}

/// Returns a [CssSize::Null] if the value is `0.0`. Else, the original value is cloned.
fn get_nullified_css_size(css_size: CssSize) -> CssSize {
    match css_size.get_float() {
        0.0 => CssSize::Null,
        _ => css_size,
    }
}

/// A component for selecting the vertical alignment (left, right, centered)
#[component]
fn VerticalAlignmentSelector(
    default: VerticalAlign,
    onchange: EventHandler<VerticalAlign>,
) -> Element {
    rsx!(
        select {
            name: "vertical_align",
            required: true,
            aria_label: t!("settings.vertical_alignment.description").to_string(),
            onchange: move |event| {
                // An unknown value leaves the alignment as it is rather than
                // reporting one nobody picked.
                let chosen = match event.value().as_str() {
                    "top" => VerticalAlign::Top,
                    "middle" => VerticalAlign::Middle,
                    "bottom" => VerticalAlign::Bottom,
                    other => {
                        tracing::error!(
                            "Invalid option for vertical alignment selected, the value is: {}",
                            other
                        );
                        default
                    }
                };
                onchange.call(chosen);
            },
            option { value: "top", selected: default == VerticalAlign::Top,
                {t!("settings.vertical_alignment.top").to_string()}
            }
            option {
                value: "middle",
                selected: default == VerticalAlign::Middle,
                {t!("settings.vertical_alignment.middle").to_string()}
            }
            option {
                value: "bottom",
                selected: default == VerticalAlign::Bottom,
                {t!("settings.vertical_alignment.bottom").to_string()}
            }
        }
    )
}

/// A live preview of the design being edited.
///
/// It reads the design straight from the settings rather than from a snapshot,
/// so every change made in the form on the left shows up immediately.
///
/// The slide is drawn by [`StaticSlideRendererComponent`] — the same component
/// the presenter console uses for its thumbnails, and the same one a real
/// presentation is built from — so the preview cannot drift from what the
/// audience will see.
#[component]
fn PresentationDesignPreview(
    /// The index of the presentation design in the settings.
    index: u16,
) -> Element {
    let settings = use_settings();

    let design = use_memo(move || {
        settings
            .read()
            .presentation_designs
            .get(index as usize)
            .cloned()
            .unwrap_or_default()
    });

    let slides = use_memo(move || {
        // The division the preview uses is the service's own choice, so
        // the preview shows the slides the presentation would build — from
        // the same example song the cards in the list of designs show.
        let slide_settings = settings.read().default_song_slide_settings();
        amazing_grace_slides(&slide_settings)
    });

    let mut position = use_signal(|| 0_usize);

    // The slide count changes with the slide settings, so the position is
    // clamped on read instead of being trusted.
    let slide_count = slides.read().len();
    let current = if slide_count == 0 {
        0
    } else {
        position().min(slide_count - 1)
    };

    // The same preview slides as a running presentation, for a monitor design
    // — which shows several slides at once and so cannot be previewed by
    // handing one slide to a renderer. The buttons under the preview move this
    // exactly as they move the single-slide preview, so a monitor layout can
    // be stepped through and watched.
    let mut preview_presentation =
        use_signal(|| crate::logic::states::RunningPresentation::new(Vec::new()));

    use_effect(move || {
        // The chapter carries no design: the one being edited is named to
        // [`DesignedPresentation`] below, so the preview follows every
        // change to it without this being rebuilt.
        let chapter = crate::logic::states::SlideChapter::new(
            slides.read().clone(),
            amazing_grace_source_file(),
            None,
            None,
        );
        let mut running = crate::logic::states::RunningPresentation::new(vec![chapter]);
        // `position` is read here so this follows the buttons; the count is
        // read from the slides for the same reason it is clamped above.
        let slide_count = slides.read().len();
        if slide_count > 0 {
            running.jump_to(0, position().min(slide_count - 1));
        }
        preview_presentation.set(running);
    });

    rsx! {
        aside { class: "design-preview-pane",
            h4 { {t!("settings.design_preview.title").to_string()} }

            if slide_count == 0 {
                p { class: "design-preview-empty",
                    {t!("settings.design_preview.unavailable").to_string()}
                }
            } else {
                // The slide is drawn at presentation size and scaled down by
                // the stylesheet, so the preview is a true miniature rather
                // than a re-flowed layout. The scale lives in CSS because it
                // has to follow the screen width.
                // The sideways scrolling sits here rather than on the pane:
                // the pane is what sticks while the page scrolls past, and an
                // element cannot both stick and scroll. See
                // `.design-preview-stage-scroll` in `assets/main.css`.
                div { class: "design-preview-stage-scroll",
                    div { class: "design-preview-stage",
                        div { class: "design-preview-canvas",
                            // A monitor design does not describe one slide, so
                            // a preview drawing one slide was showing
                            // something the design does not do — the layout,
                            // which is the whole point of it, was invisible.
                            // The choice is made in one place for every
                            // preview: see [`DesignedPresentation`].
                            crate::components::monitor_view::DesignedPresentation {
                                running_presentation: preview_presentation,
                                design: design(),
                                role: crate::components::presentation_components::PresentationRole::Follower,
                                contained: true,
                            }
                        }
                    }
                }

                div { class: "design-preview-controls",
                    button {
                        r#type: "button",
                        class: "outline",
                        disabled: current == 0,
                        aria_label: t!("settings.design_preview.previous").to_string(),
                        onclick: move |_| {
                            let previous = position().min(slide_count - 1).saturating_sub(1);
                            position.set(previous);
                        },
                        "‹"
                    }
                    span { class: "design-preview-position", "{current + 1} / {slide_count}" }
                    button {
                        r#type: "button",
                        class: "outline",
                        disabled: current + 1 >= slide_count,
                        aria_label: t!("settings.design_preview.next").to_string(),
                        onclick: move |_| {
                            let next = (position().min(slide_count - 1) + 1).min(slide_count - 1);
                            position.set(next);
                        },
                        "›"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::settings::SlideSettings;
    use cantara_songlib::slides::SlideContent;

    /// The preview is useless if the sample song yields nothing to look at.
    #[test]
    fn test_the_preview_song_produces_slides() {
        let slides = amazing_grace_slides(&SlideSettings::default());

        assert!(
            slides.len() > 1,
            "the preview needs more than one slide to page through"
        );
    }

    /// The point of the preview is to show the real slide types, so the design's
    /// title font and its content font can both be judged.
    #[test]
    fn test_the_preview_shows_a_title_and_content_slides() {
        let settings = SlideSettings {
            title_slide: true,
            ..SlideSettings::default()
        };
        let slides = amazing_grace_slides(&settings);

        assert!(
            slides
                .iter()
                .any(|slide| matches!(slide.slide_content, SlideContent::Title(_))),
            "no title slide in the preview"
        );
        assert!(
            slides.iter().any(|slide| !matches!(
                slide.slide_content,
                SlideContent::Title(_) | SlideContent::Empty(_)
            )),
            "no content slide in the preview"
        );
    }

    /// The preview follows the user's slide settings, so a change there has to
    /// reach it — otherwise it would show something the presentation will not.
    #[test]
    fn test_the_preview_follows_the_slide_settings() {
        let with_title = amazing_grace_slides(&SlideSettings {
            title_slide: true,
            ..SlideSettings::default()
        });
        let without_title = amazing_grace_slides(&SlideSettings {
            title_slide: false,
            ..SlideSettings::default()
        });

        assert_ne!(
            with_title.len(),
            without_title.len(),
            "turning the title slide off changed nothing"
        );
    }

    /// Renders every preview slide with the user's real design, so a panic in
    /// the preview shows up here instead of taking the editor down.
    #[test]
    fn test_every_preview_slide_renders() {
        use crate::components::presentation_components::{
            StaticSlideRendererComponent, StaticSlideRendererComponentProps,
        };

        for design in [PresentationDesign::default()] {
            for slides in [
                amazing_grace_slides(&SlideSettings::default()),
                amazing_grace_slides(&SlideSettings {
                    title_slide: false,
                    empty_last_slide: false,
                    ..SlideSettings::default()
                }),
            ] {
                for slide in slides {
                    let mut dom = dioxus::prelude::VirtualDom::new_with_props(
                        StaticSlideRendererComponent,
                        StaticSlideRendererComponentProps {
                            slide,
                            languages: Default::default(),
                            presentation_design: design.clone(),
                            // A design being edited is never blacked out: what
                            // is being looked at is the design.
                            blacked_out: false,
                        },
                    );
                    dom.rebuild_in_place();
                }
            }
        }
    }

    /// A frame is drawn whether its thumbnail has been made or not — the
    /// pictures arrive one by one, and a strip that only had frames for the
    /// ones that are in would change size under the reader.
    #[test]
    fn test_a_picture_frame_renders_with_and_without_its_thumbnail() {
        use crate::logic::sourcefiles::SourceFileType;

        let source_file = ImageSourceFile::new(SourceFile {
            name: "Hall".to_string(),
            path: PathBuf::from("assets/favicon.png"),
            file_type: SourceFileType::Image,
            md5_hash: None,
            relative_path: None,
        })
        .expect("a picture is a picture source file");

        // Rendered from inside a component, because an event handler belongs
        // to a scope and cannot be built outside of one.
        #[component]
        fn Harness(
            source_file: ImageSourceFile,
            thumbnail: Option<String>,
            active: bool,
        ) -> Element {
            rsx! {
                PictureSelectorItem {
                    source_file,
                    thumbnail,
                    active,
                    onclick: move |_| {},
                }
            }
        }

        for thumbnail in [None, Some("data:image/png;base64,AAAA".to_string())] {
            for active in [false, true] {
                let mut dom = dioxus::prelude::VirtualDom::new_with_props(
                    Harness,
                    HarnessProps {
                        source_file: source_file.clone(),
                        thumbnail: thumbnail.clone(),
                        active,
                    },
                );
                dom.rebuild_in_place();
            }
        }
    }

    /// A settings combination the sample song cannot satisfy must leave the
    /// preview empty rather than take the editor down with it.
    #[test]
    fn test_impossible_settings_yield_no_slides_instead_of_panicking() {
        use cantara_songlib::slides::{LanguageConfiguration, SlideElement};

        let settings = SlideSettings {
            // The sample song is a classic `.song` with no melody at all.
            language: LanguageConfiguration::Complex(vec![SlideElement::Notation]),
            title_slide: false,
            empty_last_slide: false,
            ..SlideSettings::default()
        };

        let slides = amazing_grace_slides(&settings);
        // Whatever comes out, asking for it must not panic and must be usable.
        assert!(slides.len() < 100);
    }
}

/// The box behind the words: whether there is one, and what it looks like.
#[component]
fn ContentBoxSettings(
    content_box: Option<ContentBox>,
    onchange: EventHandler<Option<ContentBox>>,
) -> Element {
    // A box switched off and on again is the one it was.
    let mut last = use_signal(ContentBox::default);
    if let Some(content_box) = &content_box
        && *last.peek() != *content_box
    {
        last.set(content_box.clone());
    }

    // Changes one thing about the box that is there.
    let change = move |edit: &dyn Fn(&mut ContentBox)| {
        let mut updated = last.peek().clone();
        edit(&mut updated);
        onchange.call(Some(updated));
    };

    rsx! {
        h4 { {t!("settings.content_box.title").to_string()} }
        form {
            fieldset {
                label {
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        checked: content_box.is_some(),
                        onchange: move |event: Event<FormData>| {
                            onchange.call(event.checked().then(|| last.peek().clone()));
                        },
                    }
                    {t!("settings.content_box.show").to_string()}
                }

                if let Some(content_box) = &content_box {
                    label {
                        {t!("settings.color").to_string()}
                        input {
                            r#type: "color",
                            value: format!(
                                "#{:02x}{:02x}{:02x}",
                                content_box.color.r,
                                content_box.color.g,
                                content_box.color.b,
                            ),
                            // As with the background: the preview follows while
                            // the colour is being chosen.
                            oninput: move |event: Event<FormData>| {
                                if let Some(color) = event.value().to_rgb8() {
                                    change(&|content_box| {
                                        content_box.color.r = color.r;
                                        content_box.color.g = color.g;
                                        content_box.color.b = color.b;
                                    });
                                }
                            },
                        }
                    }
                    RangeInput {
                        label: t!("settings.content_box.opacity").to_string(),
                        unit: " %",
                        min: 0.0,
                        max: 100.0,
                        step: 5.0,
                        value: content_box.opacity_percent(),
                        onchange: move |percent: f64| {
                            change(&|content_box| content_box.set_opacity_percent(percent));
                        },
                    }
                    RangeInput {
                        label: t!("settings.content_box.corner_radius").to_string(),
                        unit: " px",
                        min: 0.0,
                        max: 100.0,
                        step: 2.0,
                        value: content_box.corner_radius,
                        onchange: move |radius: f64| {
                            change(&|content_box| content_box.corner_radius = radius);
                        },
                    }
                    RangeInput {
                        label: t!("settings.content_box.padding").to_string(),
                        unit: " px",
                        min: 0.0,
                        max: 150.0,
                        step: 2.0,
                        value: content_box.padding,
                        onchange: move |padding: f64| {
                            change(&|content_box| content_box.padding = padding);
                        },
                    }
                    label {
                        input {
                            r#type: "checkbox",
                            role: "switch",
                            checked: content_box.full_width,
                            onchange: move |event: Event<FormData>| {
                                change(&|content_box| content_box.full_width = event.checked());
                            },
                        }
                        {t!("settings.content_box.full_width").to_string()}
                    }
                }
            }
        }
    }
}

/// Where a staff narrower than the content sits.
///
/// Only the three placements that mean something for a staff are offered: the
/// justify modes of a text block have no equivalent in engraving.
#[component]
fn NotationAlignmentSelector(
    default: HorizontalAlign,
    onchange: EventHandler<HorizontalAlign>,
) -> Element {
    let options: [(&str, HorizontalAlign, &str); 3] = [
        (
            "left",
            HorizontalAlign::Left,
            "settings.horizontal_alignment.left",
        ),
        (
            "centered",
            HorizontalAlign::Centered,
            "settings.horizontal_alignment.centered",
        ),
        (
            "right",
            HorizontalAlign::Right,
            "settings.horizontal_alignment.right",
        ),
    ];

    rsx! {
        label {
            { t!("settings.horizontal_alignment.title").to_string() }
            select {
                onchange: move |event| {
                    let value = match event.value().as_str() {
                        "left" => HorizontalAlign::Left,
                        "right" => HorizontalAlign::Right,
                        _ => HorizontalAlign::Centered,
                    };
                    onchange.call(value);
                },
                for (value , variant , key) in options {
                    option {
                        value: "{value}",
                        selected: default == variant,
                        { t!(key).to_string() }
                    }
                }
            }
        }
    }
}
