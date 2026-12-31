//! Shared components reusable across different parts of the program.

use crate::components::icons::{
    FaBookBible, FaFileCode, FaFilePdf, FaFilePowerpoint, FaFilm, FaGripVertical, FaImage, FaMusic,
    FaPenToSquare, FaPersonChalkboard, FaTrashCan, Icon,
};
use crate::components::monitor_view::DesignedPresentation;
use crate::components::presentation_components::{PresentationRole, SlideStep};
use crate::components::reorder::{GRIP_STYLE, ReorderDrag, refuse_native_drag, use_reorder_drag};
use crate::components::selection_components::keep_key_press;
use crate::components::swipe::SwipeArea;
use crate::logic::presentation::{
    create_amazing_grace_presentation, create_single_item_presentation,
};
use crate::logic::reorder::Layout;
use crate::logic::settings::SelectionSidebarType;
use crate::logic::settings::SlideSettings;
use crate::logic::settings::{CssSize, PresentationDesign, use_settings};
use crate::logic::sourcefiles::{SourceFile, SourceFileType};
use crate::logic::states::{Division, RunningPresentation, SelectedItemRepresentation};
use dioxus::logger::tracing;
use dioxus::prelude::*;
use rust_i18n::t;

/// Whether the page has been drawn once already.
///
/// A section that is expensive to build asks this and shows a placeholder
/// until it is true, so that the page appears at once and fills in rather than
/// staying blank while the whole of it is laid out. The design editor is the
/// case that needs it: a library's worth of picture frames and a full-size
/// slide preview are more work than a web view gets through in a frame, and on
/// the Linux web view considerably more.
///
/// Returns `false` on the first render and `true` from the next tick on. The
/// wait is a timer rather than a script in the page — see
/// [`crate::logic::timer`].
pub fn use_after_first_paint() -> ReadSignal<bool> {
    let mut drawn = use_signal(|| false);

    // `use_hook` rather than `use_effect`: this has to happen exactly once per
    // mount, and `use_hook` says so outright. An effect would be right too —
    // it re-runs only when a signal it read has changed, and this reads none —
    // but that is a rule about the body of the closure, and a later edit that
    // read a signal in here would quietly start a timer per change.
    use_hook(|| {
        spawn(async move {
            // One frame's worth: long enough that the first paint is out,
            // short enough not to be a visible pause of its own.
            crate::logic::timer::sleep(std::time::Duration::from_millis(16)).await;
            drawn.set(true);
        });
    });

    drawn.into()
}

/// A stand-in for a block of settings that has not been drawn yet.
///
/// Sized like the thing it replaces, so the page is laid out once instead of
/// jumping as each section arrives.
#[component]
pub fn SettingsSkeleton(
    /// How many fields to stand in for.
    fields: usize,
) -> Element {
    rsx! {
        div { class: "skeleton-font-block", aria_hidden: "true",
            span { class: "skeleton skeleton-heading" }
            for field in 0..fields {
                span { key: "{field}", class: "skeleton skeleton-field" }
            }
        }
    }
}

#[component]
pub fn DeleteIcon() -> Element {
    rsx! { Icon { icon: FaTrashCan } }
}

#[component]
pub fn EditIcon() -> Element {
    rsx! { Icon { icon: FaPenToSquare } }
}

#[component]
pub fn MusicIcon(width: Option<u32>) -> Element {
    rsx! { Icon { icon: FaMusic, width: width.unwrap_or(20) } }
}

#[component]
pub fn ImageIcon(width: Option<u32>) -> Element {
    rsx! { Icon { icon: FaImage, width: width.unwrap_or(20) } }
}

#[component]
pub fn PdfIcon(width: Option<u32>) -> Element {
    rsx! { Icon { icon: FaFilePdf, width: width.unwrap_or(20) } }
}

#[component]
pub fn PresentationIcon(width: Option<u32>) -> Element {
    rsx! { Icon { icon: FaFilePowerpoint, width: width.unwrap_or(20) } }
}

#[component]
pub fn MarkdownIcon(width: Option<u32>) -> Element {
    rsx! { Icon { icon: FaFileCode, width: width.unwrap_or(20) } }
}

#[component]
pub fn VideoIcon(width: Option<u32>) -> Element {
    rsx! { Icon { icon: FaFilm, width: width.unwrap_or(20) } }
}

#[component]
pub fn BibleIcon(width: Option<u32>) -> Element {
    rsx! { Icon { icon: FaBookBible, width: width.unwrap_or(20) } }
}

/// The icon of the presentation files as a whole. A single one has the icon of
/// its format.
#[component]
pub fn PresentationFilesIcon(width: Option<u32>) -> Element {
    rsx! { Icon { icon: FaPersonChalkboard, width: width.unwrap_or(20) } }
}

/// What a list of the library is called.
pub fn list_name(list: SelectionSidebarType) -> String {
    match list {
        SelectionSidebarType::Songs => t!("settings.source_type.songs"),
        SelectionSidebarType::Pictures => t!("settings.source_type.pictures"),
        SelectionSidebarType::Videos => t!("settings.source_type.videos"),
        SelectionSidebarType::Presentations => t!("settings.source_type.presentation_files"),
        SelectionSidebarType::Markdown => t!("settings.source_type.markdown"),
        SelectionSidebarType::Bible => t!("bible.title"),
    }
    .to_string()
}

/// What a single element is called: its kind, and for a presentation file its
/// format as well.
pub fn element_type_name(file: &SourceFile) -> String {
    match file.file_type {
        SourceFileType::Song => t!("general.song"),
        SourceFileType::Image => t!("general.picture"),
        SourceFileType::Pdf | SourceFileType::Presentation => {
            let name = t!("general.presentation_file");
            return match file.path.extension().and_then(|ending| ending.to_str()) {
                Some(ending) => format!("{name} ({})", ending.to_uppercase()),
                None => name.to_string(),
            };
        }
        SourceFileType::Markdown => t!("general.markdown"),
        SourceFileType::Video => t!("general.video"),
        SourceFileType::Bible => t!("bible.title"),
    }
    .to_string()
}

/// The icon of what kind of element something is.
#[component]
pub fn SourceTypeIcon(file_type: SourceFileType) -> Element {
    match file_type {
        SourceFileType::Song => rsx! { MusicIcon {} },
        SourceFileType::Image => rsx! { ImageIcon {} },
        SourceFileType::Pdf => rsx! { PdfIcon {} },
        SourceFileType::Presentation => rsx! { PresentationIcon {} },
        SourceFileType::Markdown => rsx! { MarkdownIcon {} },
        SourceFileType::Video => rsx! { VideoIcon {} },
        SourceFileType::Bible => rsx! { BibleIcon {} },
    }
}

/// A component displaying multiple presentation designs in an "Amazing Grace" presentation.
#[component]
pub fn PresentationDesignSelector(
    /// Read-only, so that the list may be handed a memo over the settings
    /// rather than a copy that has to be written back.
    presentation_designs: ReadSignal<Vec<PresentationDesign>>,
    song_slide_settings: Option<SlideSettings>,
    active_item: Signal<Option<usize>>,
    /// A design was dragged: the one at the first position, into the gap at
    /// the second — see [`crate::logic::reorder`]. The caller changes the
    /// list; the selector only says what was asked for.
    on_move: EventHandler<(usize, usize)>,
) -> Element {
    let song_slide_settings = use_signal(|| song_slide_settings.unwrap_or_default());
    let len = presentation_designs.read().len();
    let drag = use_reorder_drag(Layout::Grid, DESIGN_LIST_ID, len, move |gap| {
        on_move.call(gap)
    });

    rsx! {
        div {
            id: DESIGN_LIST_ID,
            class: "presentation-design-selector {drag.container_class()}",
            onpointermove: move |event: Event<PointerData>| drag.moved(&event.data()),
            onpointerup: move |_| drag.released(),
            onpointercancel: move |_| drag.cancelled(),
            onpointerenter: move |event: Event<PointerData>| drag.entered(&event.data()),
            ondragstart: refuse_native_drag,

            for (index, design) in presentation_designs.read().iter().enumerate() {
                DesignTile {
                    key: "{index}",
                    design: design.clone(),
                    index,
                    song_slide_settings: song_slide_settings(),
                    active_item,
                    drag,
                }
            }
        }
    }
}

/// One design in the list: its preview, and the grip to carry it by.
///
/// A component of its own so that a drag redraws only what it changes. The
/// carried tile follows the pointer, and if the list itself read where the
/// pointer is, every move would build every preview again.
#[component]
fn DesignTile(
    design: PresentationDesign,
    index: usize,
    song_slide_settings: SlideSettings,
    active_item: Signal<Option<usize>>,
    drag: ReorderDrag,
) -> Element {
    rsx! {
        span {
            class: if active_item() == Some(index) {
                "presentation-design-selector-item active {drag.item_class(index)}"
            } else {
                "presentation-design-selector-item {drag.item_class(index)}"
            },
            style: drag.item_style(index),
            // Every tile in the order of the page. Not the tile's
            // position: that makes every tile after the first a
            // *positive* tab index, reached before anything else on
            // the page.
            tabindex: 0,
            "data-reorder-index": "{index}",
            onmounted: move |event: Event<MountedData>| drag.mounted(index, event),
            onkeydown: move |event: Event<KeyboardData>| {
                drag.keydown(index, &event, false);
            },
            // The grip the tile is dragged by, with a finger and with a mouse
            // alike: anywhere else on the tile, moving sideways turns the
            // pages of the preview. Shown always where the pointer is a
            // finger, and on hover elsewhere — see
            // `.presentation-design-grip` in `assets/main.css`.
            span {
                class: "presentation-design-grip reorder-grip",
                style: GRIP_STYLE,
                aria_label: t!("selection.reorder_handle").to_string(),
                title: t!("selection.reorder_hint").to_string(),
                onpointerdown: move |event: Event<PointerData>| drag.press(index, &event.data(), true),
                // Pressing the grip is not choosing the design.
                onclick: move |event: Event<MouseData>| event.stop_propagation(),
                Icon { icon: FaGripVertical }
            }
            DesignPreview {
                title: design.name.clone(),
                design,
                slide_settings: song_slide_settings,
                selected: active_item() == Some(index),
                onclick: move |_| {
                    // The release at the end of a drag is a click as far as the
                    // browser is concerned. It is not choosing a design.
                    if drag.swallows_click() {
                        return;
                    }
                    tracing::debug!("Selected Presentation: {}", index);
                    active_item.set(Some(index));
                },
            }
        }
    }
}

/// The `id` of the list of designs, which the drag finds its scrolling area
/// from.
const DESIGN_LIST_ID: &str = "presentation-design-list";

/// "Amazing Grace" in a design: a tile in the list of designs, and the live
/// preview beside the editor.
///
/// Built from the design, and only built again when the design or the division
/// changes — not each time it is drawn somewhere else.
#[component]
pub fn DesignPreview(
    design: PresentationDesign,
    slide_settings: SlideSettings,
    #[props(default)] title: Option<String>,
    #[props(default)] selected: bool,
    #[props(default)] onclick: Option<EventHandler<MouseEvent>>,
) -> Element {
    let presentation = use_memo(use_reactive!(|(design, slide_settings)| {
        create_amazing_grace_presentation(&design, &slide_settings)
    }));

    rsx! {
        PresentationViewer { presentation: presentation(), title, selected, onclick }
    }
}

/// What an entry in a settings list is called and what it is for.
///
/// A presentation design and a slide division are different things, but a list
/// of either is unusable without these two fields, and they were written out
/// once for each. `on_changed` is given both every time — the two are edited
/// together and stored together, and a caller that has to remember which of
/// the pair it just received is a caller waiting to write the wrong one.
#[component]
pub fn MetadataFieldset(
    name: String,
    description: String,
    /// Shown in the name field while it is empty. The name may be left empty —
    /// the list then falls back to the entry's position — so this is where a
    /// list says what it will call the entry until it is named.
    #[props(default)]
    name_placeholder: String,
    /// Anything else that belongs among an entry's meta information, drawn
    /// under the description.
    ///
    /// Only a presentation design has a third field here — what kind of view
    /// it describes — and a slide division has no use for one. Passed in
    /// rather than added to this component so that the two lists that share it
    /// do not both grow a field only one of them means.
    #[props(default)]
    extra: Option<Element>,
    on_changed: EventHandler<(String, String)>,
) -> Element {
    rsx! {
        h3 { {t!("general.meta_information").to_string()} }
        form {
            fieldset {
                label {
                    {t!("general.name").to_string()}
                    input {
                        value: name.clone(),
                        placeholder: name_placeholder,
                        onchange: {
                            let description = description.clone();
                            move |event: Event<FormData>| {
                                on_changed.call((event.value(), description.clone()));
                            }
                        },
                    }
                }

                label {
                    {t!("general.description").to_string()}
                    input {
                        value: description,
                        onchange: {
                            let name = name;
                            move |event: Event<FormData>| {
                                on_changed.call((name.clone(), event.value()));
                            }
                        },
                    }
                }

                if let Some(extra) = extra {
                    {extra}
                }
            }
        }
    }
}

/// A slider with the value it stands for written beside its name.
///
/// Every setting that is a number within known bounds is offered this way, and
/// each one used to answer for itself what an unreadable event means - one
/// snapped to `1.0`, the next to `100.0`, a third to the field's default. The
/// answer that is right everywhere is *nothing*: a value that cannot be read
/// is not a value the user asked for, so `onchange` is simply not called and
/// the setting keeps what it had.
///
/// The value goes in and comes out as `f64`; a setting stored as something
/// narrower converts at the call site, where the field being written is in
/// view.
#[component]
pub fn RangeInput(
    /// What the setting is called. The current value is appended to it.
    label: String,
    /// What the value is measured in, written straight after it. Empty for a
    /// bare number.
    #[props(default)]
    unit: String,
    min: f64,
    max: f64,
    step: f64,
    value: f64,
    onchange: EventHandler<f64>,
) -> Element {
    rsx! {
        label {
            {format!("{label}: {value}{unit}")}
            input {
                r#type: "range",
                min: "{min}",
                max: "{max}",
                step: "{step}",
                value: "{value}",
                oninput: move |event: Event<FormData>| {
                    if let Ok(value) = event.value().parse::<f64>() {
                        onchange.call(value);
                    }
                },
            }
        }
    }
}

/// A presentation in small, to be paged through: the one preview there is.
///
/// It is turned by the arrows that come up over it, by swiping, by the keys and,
/// where a click means nothing else, by a click.
///
/// The slide is laid out at the presentation's own resolution and scaled down
/// as a whole, so that its lines break where they do in the room. How wide it is
/// shown is up to the stylesheet; see `.presentation-preview` in
/// `assets/main.css`.
#[component]
pub fn PresentationViewer(
    presentation: RunningPresentation,
    #[props(default)] title: Option<String>,
    /// Whether it is marked as the one that has been chosen.
    #[props(default)]
    selected: bool,
    /// Whether a slide timer runs in it.
    #[props(default = PresentationRole::Follower)]
    role: PresentationRole,
    /// What a click does instead of turning the page.
    #[props(default)]
    onclick: Option<EventHandler<MouseEvent>>,
) -> Element {
    let mut presentation = presentation;
    let mut shown = use_signal(|| presentation.clone());
    // Only when what is shown has changed, and then at the slide it was on:
    // somebody trying out settings compares them on the slide they turned to.
    let changed = {
        let shown = shown.peek();
        presentation.continue_preview(&shown)
    };
    if changed {
        shown.set(presentation);
    }

    let mut turn = move |step: SlideStep| step.take_in(&mut shown.write());

    let running = shown.read();
    let (native_w, native_h) = running.presentation_resolution;
    // Counted the way every other counter in the program counts — see
    // [`RunningPresentation::counter_in`].
    let (current, total) = running.counter_in(Division::Projection).unwrap_or((0, 0));
    let timer_seconds = running
        .get_current_timer_settings()
        .map(|timer| timer.timer_seconds);
    let arrows = [
        (
            SlideStep::Previous,
            running.has_previous_slide(),
            t!("settings.design_preview.previous"),
            "‹",
        ),
        (
            SlideStep::Next,
            running.has_next_slide(),
            t!("settings.design_preview.next"),
            "›",
        ),
    ]
    .map(|(step, possible, label, sign)| {
        rsx! {
            button {
                r#type: "button",
                class: "preview-navigation-button",
                aria_label: "{label}",
                disabled: !possible,
                // An unsteady hand on a small button does not swipe.
                onpointerdown: move |event: Event<PointerData>| event.stop_propagation(),
                onclick: move |event: MouseEvent| {
                    // Turning the page is not a click on the preview.
                    event.stop_propagation();
                    turn(step);
                },
                "{sign}"
            }
        }
    });
    let [back, forth] = arrows;

    rsx! {
        SwipeArea {
            class: if selected { "presentation-preview presentation-preview-selected" } else { "presentation-preview" },
            style: "--preview-native-width: {native_w}; --preview-native-height: {native_h};",
            onswipe: turn,
            onclick: move |event| match onclick {
                Some(onclick) => onclick.call(event),
                None => turn(SlideStep::Next),
            },
            div { class: "presentation-preview-slide",
                // Drawn the way the design says, which for a monitor design is
                // its layout rather than a single slide.
                DesignedPresentation {
                    running_presentation: shown,
                    role,
                    // Inside a box that is scaled down, not filling a window.
                    contained: true,
                    turns_on_click: false,
                }
            }
            if let Some(title) = title {
                div { class: "presentation-title", "{title}" }
            }
            if let Some(seconds) = timer_seconds {
                SlideCountdown { seconds, slide: current }
            }
            if total > 1 {
                // Across the lower third of the preview, and only there while
                // the pointer is on it — see `.preview-navigation`.
                div {
                    class: "preview-navigation",
                    // A button is pressed by the space bar, which the selection
                    // would otherwise send to the search field.
                    onkeydown: keep_key_press,
                    {back}
                    span { class: "preview-navigation-position", "{current} / {total}" }
                    {forth}
                }
            }
        }
    }
}

/// How long the slide has left before the timer turns the page, as a bar at the
/// bottom of a preview.
#[component]
pub fn SlideCountdown(seconds: u32, slide: usize) -> Element {
    rsx! {
        // In a list, because Dioxus looks at the key of nothing else, and only
        // a new element runs its animation again.
        for slide in [slide] {
            div {
                key: "{slide}",
                class: "slide-countdown",
                style: "animation-duration: {seconds}s;",
            }
        }
    }
}

/// A live preview of the selected element with its own slides, its transition
/// and its slide timer.
#[component]
pub fn SelectedItemPreview(
    selected_item: SelectedItemRepresentation,
    default_presentation_design: PresentationDesign,
    default_slide_settings: SlideSettings,
) -> Element {
    // The preview is what the audience will see, so it reads the song by
    // the same rules the presentation will — tag mappings included.
    let settings = use_settings();
    let as_shown = crate::logic::presentation::with_settings(
        std::slice::from_ref(&selected_item),
        &settings.read(),
    );
    let presentation = create_single_item_presentation(
        as_shown.first().unwrap_or(&selected_item),
        &default_presentation_design,
        &default_slide_settings,
        &settings.read().tag_mappings,
    );

    rsx! {
        PresentationViewer {
            presentation,
            // It shows what a slide timer does, so it has to run — but it is a
            // preview on the selection page, not the screen the audience is
            // looking at.
            role: PresentationRole::SelfRunning,
        }
    }
}

/// A translated message whose parameters are only known at runtime.
///
/// `t!` needs its parameter names spelled out at compile time, which is fine
/// for a message written next to the code that shows it — and no use at all
/// for one built somewhere that has no business knowing about languages: an
/// error from a file reader, a line of a summary. Those carry their parameters
/// as data, and this is where the two meet.
pub fn translate(key: &str, parameters: &[(&str, String)]) -> String {
    let mut message = rust_i18n::t!(key).to_string();
    for (name, value) in parameters {
        message = message.replace(&format!("%{{{name}}}"), value);
    }
    message
}

/// A length: a number with a stepper, and the unit it is in.
///
/// The number is an ordinary `type="number"` field, which is where its up and
/// down arrows come from — the same field, and so the same arrows, as
/// "maximum lines per slide" and every other number in the settings. A pair of
/// buttons of its own was tried and looked exactly like what it was: a control
/// this program does not otherwise have.
///
/// `min` is what keeps the arrows from running past nothing. There is no type
/// of a negative size and no margin that pushes text off its own slide, and an
/// arrow that produces one has to be undone by hand.
///
/// The value is read straight from the prop rather than copied into a signal
/// on the first render. A copy would freeze at whatever the design said when
/// the field first appeared, so anything that changed the length elsewhere —
/// importing a design, an edit to another block — would leave this showing the
/// old number. It is the same mistake that stopped the design preview
/// following the font settings; see the note in
/// [`crate::components::presentation_components`].
#[component]
pub fn NumberedValidatedLengthInput(
    value: CssSize,
    placeholder: String,
    onchange: EventHandler<CssSize>,
) -> Element {
    // Each handler needs its own, since a closure cannot borrow from the render.
    let for_input = value.clone();
    let for_unit = value.clone();

    rsx! {
        input {
            r#type: "number",
            min: "0",
            // One press, one point or one pixel.
            step: "1",
            placeholder,
            value: length_as_text(&value),
            onchange: move |event: Event<FormData>| {
                let mut updated = for_input.clone();
                updated.set_float(event.value().parse().unwrap_or(0.0));
                onchange.call(updated);
            }
        }

        select {
            name: "unit",
            required: true,
            onchange: move |event: Event<FormData>| {
                let number = for_unit.get_float();
                onchange.call(match event.value().as_str() {
                    "pt" => CssSize::Pt(number),
                    "em" => CssSize::Em(number),
                    "%" => CssSize::Percentage(number),
                    // `px` and anything unrecognised.
                    _ => CssSize::Px(number),
                });
            },
            option {
                key: "px",
                selected: matches!(value, CssSize::Px(_)) || value == CssSize::Null,
                "px"
            }
            option {
                key: "pt",
                selected: matches!(value, CssSize::Pt(_)),
                "pt"
            }
            option {
                key: "em",
                selected: matches!(value, CssSize::Em(_)),
                "em"
            }
            option {
                key: "%",
                selected: matches!(value, CssSize::Percentage(_)),
                "%"
            }
        }
    }
}

/// The number of a length as a person would write it.
///
/// Sizes are kept as `f32`, and one that was calculated — 70 percent of
/// another — was shown with every digit the conversion to `f64` makes up:
/// 22.399999618530273 for 22.4.
fn length_as_text(length: &CssSize) -> String {
    ((f64::from(length.get_float()) * 100.0).round() / 100.0).to_string()
}

#[cfg(test)]
mod length_field_tests {
    use super::*;

    #[test]
    fn a_calculated_size_is_shown_without_made_up_digits() {
        assert_eq!(length_as_text(&CssSize::Pt(32.0 * 0.7)), "22.4");
        assert_eq!(length_as_text(&CssSize::Px(20.0)), "20");
        assert_eq!(length_as_text(&CssSize::Em(1.25)), "1.25");
        assert_eq!(length_as_text(&CssSize::Null), "0");
    }

    /// The number is a `type="number"` field that steps by one and stops at
    /// nothing — which is where its up and down arrows come from, and why they
    /// are the same arrows as everywhere else in the settings rather than a
    /// pair of buttons this program has nowhere else.
    #[test]
    fn the_field_is_an_ordinary_number_field_with_a_step_of_one() {
        #[component]
        fn Harness() -> Element {
            rsx! {
                NumberedValidatedLengthInput {
                    value: CssSize::Pt(31.5),
                    placeholder: "",
                    onchange: |_| {},
                }
            }
        }

        let mut dom = VirtualDom::new(Harness);
        dom.rebuild_in_place();
        let html = dioxus_ssr::render(&dom);

        assert!(html.contains(r#"type="number""#), "got {html}");
        assert!(
            html.contains(r#"step="1""#),
            "one press is one unit: {html}"
        );
        // No arrow may take a size below nothing.
        assert!(html.contains(r#"min="0""#), "got {html}");
        assert!(html.contains("31.5"), "the number is not shown: {html}");
        // The unit it is in is the one that comes up selected.
        assert!(html.contains("<option selected=true>pt"), "got {html}");
    }

    /// The field follows the value it is given rather than the one it was
    /// first given. A field that copies the prop into a signal on the first
    /// render is frozen: editing one font block leaves every other field
    /// showing its original number until the page is left and reopened.
    #[test]
    fn the_field_follows_a_value_that_changes_underneath_it() {
        use std::cell::RefCell;

        thread_local! {
            static VALUE: RefCell<CssSize> = const { RefCell::new(CssSize::Pt(31.5)) };
        }

        #[component]
        fn Harness() -> Element {
            rsx! {
                NumberedValidatedLengthInput {
                    value: VALUE.with(|value| value.borrow().clone()),
                    placeholder: "",
                    onchange: |_| {},
                }
            }
        }

        let mut dom = VirtualDom::new(Harness);
        dom.rebuild_in_place();
        assert!(dioxus_ssr::render(&dom).contains("31.5"));

        VALUE.with(|value| *value.borrow_mut() = CssSize::Px(32.5));
        dom.mark_dirty(ScopeId::APP);
        dom.render_immediate(&mut dioxus::dioxus_vdom::NoOpMutations);

        let html = dioxus_ssr::render(&dom);
        assert!(
            html.contains("32.5") && !html.contains("31.5"),
            "the field kept the number it was first given: {html}"
        );
        // …and the unit follows with it.
        assert!(html.contains("<option selected=true>px"), "got {html}");
    }
}

#[cfg(test)]
mod design_selector_tests {
    use super::*;

    /// Three designs, the second one chosen, as the settings page draws them.
    fn rendered() -> String {
        #[component]
        fn Harness() -> Element {
            let designs = use_signal(|| {
                (0..3)
                    .map(|number| PresentationDesign {
                        name: format!("design {number}"),
                        ..PresentationDesign::default()
                    })
                    .collect::<Vec<_>>()
            });
            let active = use_signal(|| Some(1));
            rsx! {
                PresentationDesignSelector {
                    presentation_designs: designs,
                    active_item: active,
                    on_move: move |_| {},
                }
            }
        }

        let mut dom = VirtualDom::new(Harness);
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    /// The tiles one after another, each with its position, and each a single
    /// stop in the order of the page. Every tile after the first used to carry
    /// its position as a *positive* tab index, which put it before everything
    /// else on the page.
    #[test]
    fn test_every_tile_is_one_stop_in_the_order_of_the_page() {
        let html = rendered();

        assert!(html.contains(r#"id="presentation-design-list""#), "{html}");
        for index in 0..3 {
            assert!(
                html.contains(&format!(r#"data-reorder-index="{index}""#)),
                "{html}"
            );
        }
        assert!(!html.contains(r#"tabindex="1""#), "{html}");
        assert!(!html.contains(r#"tabindex="2""#), "{html}");
    }

    /// Every tile has a grip that a finger can drag it by, and it is the one
    /// part of the tile that claims a touch — the rest of the page must
    /// scroll under a finger on a tile.
    #[test]
    fn test_every_tile_has_a_grip() {
        let html = rendered();

        assert_eq!(
            html.matches("presentation-design-grip").count(),
            3,
            "{html}"
        );
        assert_eq!(html.matches("touch-action: none").count(), 3, "{html}");
    }

    /// The chosen design is marked, and only that one.
    #[test]
    fn test_the_chosen_tile_is_marked() {
        let html = rendered();

        assert_eq!(
            html.matches("presentation-design-selector-item active")
                .count(),
            1,
            "{html}"
        );
    }

    /// Outside a drag there is nothing to show for one.
    #[test]
    fn test_no_drag_is_drawn_when_none_is_under_way() {
        let html = rendered();

        assert!(!html.contains("reorder-marker"), "{html}");
        assert!(!html.contains("reorder-dragging"), "{html}");
        assert!(!html.contains("reorder-active"), "{html}");
        assert!(!html.contains("translate("), "{html}");
        // Said outright, not left out — see `ReorderDrag::item_style`.
        assert_eq!(html.matches("transform: none").count(), 3, "{html}");
    }
}
