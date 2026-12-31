//! The team view: the presentation for those who play and sing from it.
//!
//! One component for every place it is shown: a window of its own on the
//! desktop, a page elsewhere, a browser in the local network (see
//! [`super::remote_console`]) and the link of a Cantara server (see
//! [`super::server_components`]). It draws what it finds in the shared
//! presentations and never writes to them, so nobody can move the slides in
//! the room from here.

use crate::components::detail_components::{SongStaff, SongText, Staff};
use crate::components::icons::{FaArrowsLeftRight, FaChevronLeft, FaChevronRight, FaXmark, Icon};
use crate::components::jump_sidebar::{JumpSidebar, JumpTarget};
use crate::components::presentation_components::{SlideStep, StaticSlideRendererComponent};
use crate::components::presenter_console_components::{Tiles, slide_tiles};
use crate::components::swipe::{SwipeArea, use_swipe};
use crate::logic::contexts::{use_selected_items, use_shared_presentations};
use crate::logic::jianpu::{marked, octave_of};
use crate::logic::presentation::PresentationPlan;
use crate::logic::settings::{try_settings, use_settings};
use crate::logic::song_notation::{WordLines, lines_of_part, staff_of, staff_of_part};
use crate::logic::states::{RunningPresentation, SlideChapter};
use crate::logic::team_view::{
    NotesLayout, Place, Step, TeamMode, TeamPreferences, TeamReader, TeamSizes, TeamWidths,
    part_being_sung,
};
use cantara_songlib::exporter::slides::lyrics_for_reading;
use cantara_songlib::song::Song;
use dioxus::prelude::*;
use rust_i18n::t;

/// The stylesheet of the team view, registered by [`App`](crate::App) and by
/// the window it has on the desktop.
pub const TEAM_VIEW_CSS: Asset = asset!("/assets/team_view.css");

/// Where a browser or web view keeps the [`TeamPreferences`].
const PREFERENCES_KEY: &str = "cantara_team_view";

/// How wide a slide in the overview is at 100 percent, in pixels.
const TILE_WIDTH: u32 = 250;

/// See the file itself.
const FOLLOW_JS: &str = include_str!("../../assets/team_follow_inline.js");

/// Opens the team view: in a window of its own where there are windows, in
/// place of this page otherwise.
#[component]
pub fn OpenTeamView() -> Element {
    rsx! {
        section { class: "team-open",
            button {
                class: "outline smaller-buttons",
                onclick: move |_| {
                    #[cfg(feature = "desktop")]
                    super::window_host::open_team_window();
                    #[cfg(not(feature = "desktop"))]
                    navigator().push(crate::Route::TeamViewPage {});
                },
                { t!("team.open").to_string() }
            }
            small { class: "muted", { t!("team.description").to_string() } }
        }
    }
}

/// The team view of this computer's presentation. Before one is running it
/// shows what has been selected for it.
#[component]
pub fn TeamViewPage() -> Element {
    let running = use_shared_presentations();
    let selected_items = use_selected_items();
    let settings = use_settings();

    let is_running = use_memo(move || !running.read().is_empty());
    // Read in the background, like the presentation itself: a selection of
    // some size takes seconds, and is read again when it changes.
    let plan = use_memo(move || {
        (!is_running()).then(|| PresentationPlan {
            views: Vec::new(),
            ..PresentationPlan::of(&selected_items.read(), &settings.read())
        })
    });
    let mut prepared: Signal<Option<RunningPresentation>> = use_signal(|| None);
    let mut preparing = use_signal(|| true);
    let mut round = use_signal(|| 0_u64);
    use_effect(move || {
        let plan = plan.read().clone();
        round += 1;
        let this_round = *round.peek();
        let Some(plan) = plan else {
            prepared.set(None);
            preparing.set(false);
            return;
        };
        preparing.set(true);
        spawn(async move {
            let built = crate::logic::parallel::in_background(move || plan.build()).await;
            // What was changed in the meantime is being read already.
            if *round.peek() == this_round {
                prepared.set(built.flatten());
                preparing.set(false);
            }
        });
    });

    // A window is closed by its frame.
    #[cfg(feature = "desktop")]
    let on_leave = None;
    #[cfg(not(feature = "desktop"))]
    let on_leave = {
        let nav = navigator();
        Some(EventHandler::new(move |()| {
            nav.replace(crate::Route::Selection {});
        }))
    };

    rsx! {
        TeamView { prepared: Some(prepared.into()), preparing: preparing(), on_leave }
    }
}

/// See the module's documentation.
#[component]
pub fn TeamView(
    /// What to show while no presentation is running, where that is known.
    #[props(default)]
    prepared: Option<ReadSignal<Option<RunningPresentation>>>,
    /// Whether that is still being read.
    #[props(default)]
    preparing: bool,
    /// Counts up when a picture has arrived after the slide it is on was
    /// drawn, which then has to be drawn again.
    #[props(default)]
    media_generation: u32,
    /// Leaves the view, where there is somewhere to go.
    #[props(default)]
    on_leave: Option<EventHandler<()>>,
) -> Element {
    let running = use_shared_presentations();

    // Taken apart, so that what changes several times a second in a running
    // presentation, such as the position of a video, does not redraw notes.
    let chapters: Memo<Vec<SlideChapter>> = use_memo(move || {
        if let Some(running) = running.read().first() {
            return running.presentation.clone();
        }
        prepared
            .and_then(|prepared| Some(prepared.read().as_ref()?.presentation.clone()))
            .unwrap_or_default()
    });
    let live: Memo<Option<Place>> = use_memo(move || {
        let running = running.read();
        let position = running.first()?.position.as_ref()?;
        Some(Place {
            chapter: position.chapter(),
            slide: position.chapter_slide(),
        })
    });

    let mut reader = use_signal(|| TeamReader::default().settled(&chapters.peek(), *live.peek()));
    use_effect(move || {
        let settled = reader.read().clone().settled(&chapters.read(), live());
        if *reader.peek() != settled {
            reader.set(settled);
        }
    });

    let mut preferences = use_preferences();
    use_following(chapters, live, reader, preferences);
    let swipe = use_swipe();
    // Whether the slider for the width is out, where the bar has only a button
    // for it.
    let mut choosing_width = use_signal(|| false);

    let place = reader.read().place();
    let shown = chapters.read();
    let Some(chapter) = shown.get(place.chapter) else {
        return rsx! {
            main { class: "container team-empty",
                if preparing {
                    progress {}
                }
                p { role: "status",
                    if preparing {
                        { t!("team.preparing").to_string() }
                    } else if prepared.is_some() {
                        { t!("team.nothing_selected").to_string() }
                    } else {
                        { t!("team.waiting").to_string() }
                    }
                }
                LeaveButton { on_leave }
            }
        };
    };

    let mode = preferences.read().mode.for_chapter(chapter);
    let size = preferences.read().sizes.of(mode);
    let width = preferences.read().widths.of(mode);
    let column = f64::from(width.unwrap_or(TeamWidths::WIDEST)) / 100.0;
    // A song is read in one piece, so the next page is the next element.
    let (back, forth) = match mode {
        TeamMode::Slides => (Step::PreviousSlide, Step::NextSlide),
        _ => (Step::PreviousElement, Step::NextElement),
    };
    let mut go_to = move |place: Place| {
        reader.write().go_to(place, &chapters.peek(), *live.peek());
        // All elements are on this page already.
        if mode == TeamMode::Overview {
            document::eval(&format!(
                r#"document.querySelector('.team-stage [data-chapter="{}"]')
                       ?.scrollIntoView({{ block: "start" }});"#,
                place.chapter
            ));
        }
    };
    let mut step = move |step: Step| {
        let next = reader.peek().place().after(step, &chapters.peek());
        if let Some(next) = next {
            go_to(next);
        }
    };
    let mut resize = move |larger: bool| {
        let step = TeamSizes::STEP;
        let size = if larger { size + step } else { size - step };
        preferences.write().sizes.set(mode, size);
    };

    let names: Vec<String> = shown
        .iter()
        .map(|chapter| chapter.source_file.name.clone())
        .collect();
    let live_chapter = live().map(|live| live.chapter);
    let sung = part_being_sung(&shown, place.chapter, live());
    let notes = preferences.read().notes;
    let choices: Vec<(TeamMode, Option<NotesLayout>)> = TeamMode::available_for(chapter)
        .into_iter()
        .flat_map(|offered| match offered {
            TeamMode::Notes => NotesLayout::ALL
                .map(|layout| (offered, Some(layout)))
                .to_vec(),
            _ => vec![(offered, None)],
        })
        .collect();
    let live_label = t!("team.live").to_string();
    let page = match mode {
        TeamMode::Overview => "overview".to_string(),
        _ => format!("{}-{mode:?}-{notes:?}", place.chapter),
    };

    rsx! {
        // The slides may hold any of these; see the presenter console.
        super::video_host::VideoAssetHost {}
        document::Script { src: crate::logic::pdf::PDF_VIEWER_JS }
        document::Script { src: crate::logic::office::viewer::OFFICE_VIEWER_JS }

        div {
            class: "wrapper team-view",
            tabindex: 0,
            onkeydown: move |event: Event<KeyboardData>| {
                match event.key() {
                    Key::Named(NamedKey::ArrowRight | NamedKey::PageDown) => step(forth),
                    Key::Named(NamedKey::ArrowLeft | NamedKey::PageUp) => step(back),
                    Key::Character(key) if key == "+" => resize(true),
                    Key::Character(key) if key == "-" => resize(false),
                    _ => {}
                }
            },

            header { class: "top-bar team-bar",
                div { class: "team-paging",
                    button {
                        r#type: "button",
                        class: "secondary",
                        aria_label: t!("presenter.previous").to_string(),
                        disabled: place.after(back, &shown).is_none(),
                        onclick: move |_| step(back),
                        Icon { icon: FaChevronLeft }
                    }
                    // The list beside the page, where there is no room for one.
                    select {
                        class: "team-elements",
                        aria_label: t!("presenter.chapters").to_string(),
                        // Its own arrow keys choose an element.
                        onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                        onchange: move |event| {
                            if let Ok(chapter) = event.value().parse() {
                                go_to(Place { chapter, slide: 0 });
                            }
                        },
                        for (index , name) in names.iter().enumerate() {
                            option {
                                key: "{index}",
                                value: "{index}",
                                selected: index == place.chapter,
                                if live_chapter == Some(index) { "● {name}" } else { "{name}" }
                            }
                        }
                    }
                    span { class: "team-position", aria_live: "polite",
                        strong { "{place.chapter + 1} / {shown.len()}" }
                        if mode == TeamMode::Slides && chapter.slides.len() > 1 {
                            span { class: "team-position-dot", " · " }
                            { t!("team.slide_of", slide = place.slide + 1, count = chapter.slides.len()).to_string() }
                        }
                    }
                    button {
                        r#type: "button",
                        class: "secondary",
                        aria_label: t!("presenter.next").to_string(),
                        disabled: place.after(forth, &shown).is_none(),
                        onclick: move |_| step(forth),
                        Icon { icon: FaChevronRight }
                    }
                }
                LeaveButton { on_leave }
                div { class: "team-options",
                    label { class: "team-sync", title: t!("team.sync_help").to_string(),
                        input {
                            r#type: "checkbox",
                            role: "switch",
                            aria_label: t!("team.sync").to_string(),
                            checked: reader.read().synced,
                            onchange: move |event| reader.write().synced = event.checked(),
                        }
                        span { class: "team-wide", { t!("team.sync").to_string() } }
                        span { class: "team-narrow", { t!("team.sync_short").to_string() } }
                    }
                    div { role: "group", class: "detail-tabs team-wide team-modes",
                        for offered in TeamMode::available_for(chapter) {
                            button {
                                key: "{offered.label_key()}",
                                r#type: "button",
                                class: if offered != mode { "outline" },
                                aria_pressed: if offered == mode { "true" } else { "false" },
                                onclick: move |_| preferences.write().mode = offered,
                                { t!(offered.label_key()).to_string() }
                            }
                        }
                    }
                    if mode == TeamMode::Notes {
                        div { role: "group", class: "detail-tabs team-wide team-notes-layout",
                            for offered in NotesLayout::ALL {
                                button {
                                    key: "{offered.label_key()}",
                                    r#type: "button",
                                    class: if offered != notes { "outline" },
                                    aria_pressed: if offered == notes { "true" } else { "false" },
                                    title: t!(offered.help_key()).to_string(),
                                    onclick: move |_| preferences.write().notes = offered,
                                    { t!(offered.label_key()).to_string() }
                                }
                            }
                        }
                    }
                    // Both groups of buttons in one list, where they have no
                    // room beside each other.
                    select {
                        class: "team-narrow team-mode-choice",
                        aria_label: t!("team.view_as").to_string(),
                        onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                        onchange: {
                            let choices = choices.clone();
                            move |event: Event<FormData>| {
                                let chosen = event.value().parse().ok();
                                let Some(&(mode, notes)) =
                                    chosen.and_then(|index: usize| choices.get(index))
                                else {
                                    return;
                                };
                                let mut preferences = preferences.write();
                                preferences.mode = mode;
                                preferences.notes = notes.unwrap_or(preferences.notes);
                            }
                        },
                        for (index , (offered , written)) in choices.iter().copied().enumerate() {
                            option {
                                key: "{offered.label_key()}-{written:?}",
                                value: "{index}",
                                selected: offered == mode && written.is_none_or(|written| written == notes),
                                { t!(offered.label_key()).to_string() }
                                if let Some(written) = written {
                                    { format!(" · {}", t!(written.label_key())) }
                                }
                            }
                        }
                    }
                    if let Some(width) = width {
                        div {
                            class: "team-width",
                            "data-open": choosing_width().then_some("true"),
                            // The arrow keys move the slider.
                            onkeydown: move |event: Event<KeyboardData>| {
                                event.stop_propagation();
                                if event.key() == Key::Named(NamedKey::Escape) {
                                    choosing_width.set(false);
                                }
                            },
                            button {
                                r#type: "button",
                                class: "outline secondary",
                                title: t!("team.width").to_string(),
                                aria_label: t!("team.width").to_string(),
                                aria_expanded: if choosing_width() { "true" } else { "false" },
                                onclick: move |_| choosing_width.toggle(),
                                Icon { icon: FaArrowsLeftRight, width: 16, height: 16 }
                            }
                            div { class: "team-width-choice",
                                input {
                                    r#type: "range",
                                    min: "{TeamWidths::NARROWEST}",
                                    max: "{TeamWidths::WIDEST}",
                                    value: "{width}",
                                    title: t!("team.width").to_string(),
                                    aria_label: t!("team.width").to_string(),
                                    oninput: move |event| {
                                        if let Ok(width) = event.value().parse() {
                                            preferences.write().widths.set(mode, width);
                                        }
                                    },
                                }
                                span { class: "team-width-now", "{width} %" }
                            }
                        }
                    }
                    div { class: "team-size", role: "group", aria_label: t!("team.size").to_string(),
                        button {
                            r#type: "button",
                            class: "outline secondary",
                            title: t!("team.smaller").to_string(),
                            aria_label: t!("team.smaller").to_string(),
                            disabled: size <= TeamSizes::SMALLEST,
                            onclick: move |_| resize(false),
                            "−"
                        }
                        // The number in the middle is also the way back.
                        button {
                            r#type: "button",
                            class: "outline secondary team-size-now",
                            title: t!("team.size_reset").to_string(),
                            onclick: move |_| {
                                let normal = TeamSizes::default().of(mode);
                                preferences.write().sizes.set(mode, normal);
                            },
                            "{size} %"
                        }
                        button {
                            r#type: "button",
                            class: "outline secondary",
                            title: t!("team.larger").to_string(),
                            aria_label: t!("team.larger").to_string(),
                            disabled: size >= TeamSizes::LARGEST,
                            onclick: move |_| resize(true),
                            "+"
                        }
                    }
                }
            }

            div {
                class: "team-body",
                onpointerdown: move |_| {
                    if choosing_width() {
                        choosing_width.set(false);
                    }
                },
                JumpSidebar {
                    targets: names.iter().map(|name| JumpTarget::section("", name)).collect::<Vec<_>>(),
                    active: Some(place.chapter),
                    marked: live_chapter.map(|chapter| (chapter, live_label.clone())),
                    title: t!("presenter.chapters").to_string(),
                    on_select: move |chapter| go_to(Place { chapter, slide: 0 }),
                }
                // To the next element whatever is shown of it; the slides of
                // one have the buttons and the keys.
                SwipeArea {
                    class: "team-pages",
                    swipe,
                    scrolls_first: true,
                    onswipe: move |to| step(match to {
                        SlideStep::Next => Step::NextElement,
                        SlideStep::Previous => Step::PreviousElement,
                    }),
                    // A place of its own for every page, so that each one is read
                    // from its beginning. In a list, because Dioxus looks at the
                    // key of nothing else.
                    for page in [page] {
                        main {
                            key: "{page}",
                            class: "team-stage",
                            match (mode, chapter.song.as_ref()) {
                                (TeamMode::Overview, _) => rsx! {
                                    { slide_tiles(&shown, Tiles {
                                        layout: layout_size(&running.read()),
                                        width: TILE_WIDTH * u32::from(size) / 100,
                                        current: live().map(|live| (live.chapter, live.slide)),
                                        mirrors: false,
                                        centered_in: None,
                                        on_select: Callback::new(move |(chapter, slide)| {
                                            if swipe.swallows_click() {
                                                return;
                                            }
                                            go_to(Place { chapter, slide });
                                            preferences.write().mode = TeamMode::Slides;
                                        }),
                                    }) }
                                },
                                (TeamMode::Notes, Some(song)) => rsx! {
                                    h3 { "{song.title}" }
                                    match notes {
                                        NotesLayout::Whole => rsx! {
                                            SongStaff {
                                                song: (**song).clone(),
                                                size: f32::from(size) / 100.0,
                                                column,
                                            }
                                        },
                                        NotesLayout::AsSung => rsx! {
                                            div { class: "team-columns", style: "--column: {column};",
                                                SungStaffs { song: (**song).clone(), size, current: sung }
                                            }
                                        },
                                    }
                                },
                                (TeamMode::Text | TeamMode::Chords, Some(song)) => rsx! {
                                    div { class: "team-text", style: "font-size: {size}%; --column: {column};",
                                        SongText {
                                            song: (**song).clone(),
                                            editable: false,
                                            chords: mode == TeamMode::Chords,
                                            current: sung,
                                        }
                                    }
                                },
                                _ => rsx! {
                                    TeamSlide {
                                        key: "{place.slide}-{media_generation}",
                                        chapter: chapter.clone(),
                                        slide: place.slide,
                                        is_live: live() == Some(place),
                                        layout: layout_size(&running.read()),
                                        size,
                                    }
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Marks what is being sung under the notes and, while the reader goes along
/// with the presentation, scrolls to it. See `team_follow_inline.js`.
fn use_following(
    chapters: Memo<Vec<SlideChapter>>,
    live: Memo<Option<Place>>,
    reader: Signal<TeamReader>,
    preferences: Signal<TeamPreferences>,
) {
    // Everything that is a reason to look again, and what the script is told.
    type Following = (
        bool,
        Vec<WordLines>,
        (Option<usize>, Option<Place>, usize, TeamMode, NotesLayout),
    );
    let following: Memo<Following> = use_memo(move || {
        let chapters = chapters.read();
        let shown = reader.read().place().chapter;
        let synced = reader.read().synced;
        let TeamPreferences { mode, notes, .. } = preferences();
        let sung = part_being_sung(&chapters, shown, live());
        let Some(chapter) = chapters.get(shown) else {
            return (false, Vec::new(), (sung, None, shown, mode, notes));
        };

        let mode = mode.for_chapter(chapter);
        let mut lines = Vec::new();
        if mode == TeamMode::Notes
            && notes == NotesLayout::Whole
            && let (Some(song), Some(sung)) = (&chapter.song, sung)
            && let Some(part) = song.ordered_parts().get(sung)
            && let Ok(abc) = staff_of(song)
        {
            lines = lines_of_part(song, &abc, part.id());
        }
        // Only the overview is moved by every slide: it is one page for all.
        let slide = live().filter(|_| mode == TeamMode::Overview);
        let follow = synced && (sung.is_some() || slide.is_some());
        (follow, lines, (sung, slide, shown, mode, notes))
    });

    use_effect(move || {
        let (follow, lines, _) = &*following.read();
        let script = FOLLOW_JS
            .replace(
                "__LINES__",
                &serde_json::to_string(lines).unwrap_or_default(),
            )
            .replace("__FOLLOW__", &follow.to_string());
        document::eval(&script);
    });
}

/// The notes of a song written out: every part as often and in the order it is
/// sung, each with its own words.
#[component]
fn SungStaffs(song: Song, size: u16, current: Option<usize>) -> Element {
    let settings = use_hook(try_settings);
    let jianpu = use_memo(move || settings.is_some_and(|settings| settings.read().jianpu));
    let parts = use_memo(use_reactive!(|song| {
        // Of the whole song, so that a digit is the same note in every part.
        let octave = jianpu().then(|| octave_of(&song)).flatten();
        song.ordered_parts()
            .into_iter()
            .map(|part| {
                let words: Vec<String> = part
                    .all_lyrics()
                    .map(|(_, words)| lyrics_for_reading(&words.content))
                    .collect();
                (
                    crate::logic::detail::part_label(&song, part),
                    staff_of_part(&song, part).map(|staff| staff.map(|abc| marked(&abc, octave))),
                    words,
                )
            })
            .collect::<Vec<_>>()
    }));

    rsx! {
        for (index , (label , staff , words)) in parts.read().iter().cloned().enumerate() {
            section {
                key: "{index}",
                class: "team-part",
                "data-current": (current == Some(index)).then_some("true"),
                div { class: "detail-song-part-label", "{label}" }
                match staff {
                    Some(abc) => rsx! {
                        Staff { abc, size: f32::from(size) / 100.0 }
                    },
                    // Spoken, or sung to a melody that nobody wrote down.
                    None => rsx! {
                        for text in words {
                            pre { style: "font-size: {size}%;", "{text}" }
                        }
                    },
                }
            }
        }
    }
}

/// The size slides are laid out at, which is the room's while there is one.
fn layout_size(running: &[RunningPresentation]) -> (f64, f64) {
    running
        .first()
        .map(RunningPresentation::layout_size)
        .unwrap_or_else(|| RunningPresentation::new(Vec::new()).layout_size())
}

#[component]
fn LeaveButton(on_leave: Option<EventHandler<()>>) -> Element {
    let Some(on_leave) = on_leave else {
        return rsx! {};
    };
    rsx! {
        button {
            r#type: "button",
            class: "outline secondary team-leave",
            title: t!("team.leave").to_string(),
            aria_label: t!("team.leave").to_string(),
            onclick: move |_| on_leave.call(()),
            Icon { icon: FaXmark, width: 16, height: 16 }
        }
    }
}

/// One slide as the room sees it, as large as the page allows at 100 percent.
///
/// The size is worked out in the stylesheet, which knows the page's; see
/// `.team-slide`.
#[component]
fn TeamSlide(
    chapter: SlideChapter,
    slide: usize,
    /// Whether it is the one the room sees now, and is marked as that.
    is_live: bool,
    layout: (f64, f64),
    size: u16,
) -> Element {
    let Some(shown) = chapter.slides.get(slide) else {
        return rsx! {
            p { class: "muted", { t!("team.empty_element").to_string() } }
        };
    };
    let (width, height) = layout;
    rsx! {
        div {
            class: "team-slide slide-scale slide-fitted",
            "data-current": is_live.then_some("true"),
            style: "--slide-width: {width}; --slide-height: {height}; --size: {f64::from(size) / 100.0};",
            div {
                class: "slide-scale-inner",
                StaticSlideRendererComponent {
                    slide: shown.clone(),
                    languages: chapter.languages.get(slide).cloned().unwrap_or_default(),
                    presentation_design: chapter.presentation_design_option.clone().unwrap_or_default(),
                }
            }
        }
    }
}

/// The preferences of this device: read from its browser when the view opens,
/// and kept there with every change.
///
/// On the device and not in the settings, because the settings are those of
/// the computer at the front, and everybody has a screen of their own.
fn use_preferences() -> Signal<TeamPreferences> {
    let mut preferences = use_signal(TeamPreferences::default);
    // What the device has, so that opening the view does not write the
    // default over it.
    let mut kept: Signal<Option<TeamPreferences>> = use_signal(|| None);

    use_future(move || async move {
        let read = document::eval(&format!(
            r#"try {{ return window.localStorage.getItem("{PREFERENCES_KEY}"); }}
               catch (error) {{ return null; }}"#
        ))
        .await;
        let found = read
            .ok()
            .and_then(|value| serde_json::from_str(value.as_str()?).ok())
            .unwrap_or_default();
        kept.set(Some(found));
        preferences.set(found);
    });

    use_effect(move || {
        let now = preferences();
        if kept.read().is_none_or(|kept| kept == now) {
            return;
        }
        kept.set(Some(now));
        // Once as JSON, and once more as the string that holds it.
        if let Ok(value) = serde_json::to_string(&now).and_then(|json| serde_json::to_string(&json))
        {
            document::eval(&format!(
                r#"try {{ window.localStorage.setItem("{PREFERENCES_KEY}", {value}); }}
                   catch (error) {{}}"#
            ));
        }
    });

    preferences
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::contexts::SharedPresentations;
    use crate::logic::fixtures;

    /// The team view of a presentation that is running, as HTML.
    fn drawn(running: Option<RunningPresentation>) -> String {
        #[component]
        fn Harness(running: ReadSignal<Vec<RunningPresentation>>) -> Element {
            use_context_provider(|| SharedPresentations(Signal::new(running.peek().clone())));
            use_context_provider(|| {
                crate::logic::settings::SettingsContext(Signal::new(
                    crate::logic::settings::Settings::default(),
                ))
            });
            rsx! { TeamView {} }
        }
        #[component]
        fn Root(running: Vec<RunningPresentation>) -> Element {
            rsx! { Harness { running } }
        }
        rust_i18n::set_locale("en");
        let running: Vec<_> = running.into_iter().collect();
        let mut dom = VirtualDom::new_with_props(Root, RootProps { running });
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    #[test]
    fn a_song_with_notes_opens_with_its_notes() {
        let html = drawn(Some(fixtures::team_service()));
        assert!(html.contains("data-abc"), "no staff in {html}");
        assert!(html.contains("w:3.~"), "the third verse is sung: {html}");
        assert!(!html.contains("w:2.~"), "the second verse is left out");
        for element in ["Amazing Grace", "Weiß ich den Weg auch nicht", "Banner"] {
            assert!(html.contains(element), "{element} cannot be chosen");
        }
    }

    #[test]
    fn it_opens_where_the_presentation_is() {
        let mut running = fixtures::team_service();
        running.jump_to(1, 0);
        let html = drawn(Some(running.clone()));
        assert!(html.contains("detail-song-text"), "a song without notes");
        assert!(!html.contains("data-abc"));

        running.jump_to(2, 0);
        assert!(drawn(Some(running)).contains("team-slide"), "a picture");
    }

    #[test]
    fn it_waits_while_nothing_is_running() {
        assert!(drawn(None).contains("No presentation is running"));
    }

    /// On a page without chords the words are as they were, and with them every
    /// language has them over its own syllables.
    #[test]
    fn a_song_is_written_with_its_chords_if_asked() {
        #[component]
        fn Root(song: Song, chords: bool) -> Element {
            rsx! { SongText { song, editable: false, chords } }
        }
        let drawn = |chords| {
            let song = fixtures::song_with_chords();
            let mut dom = VirtualDom::new_with_props(Root, RootProps { song, chords });
            dom.rebuild_in_place();
            dioxus_ssr::render(&dom)
        };
        assert!(!drawn(false).contains("data-chord"));
        let html = drawn(true);
        for (chord, syllable) in [("C", "Ei"), ("G", "le"), ("C", "En"), ("G", "line")] {
            let over = format!("data-chord=\"{chord}\"><span class=\"chord-syllable\">{syllable}");
            // A language or a verse may have more after that syllable.
            assert!(html.contains(&over), "{over} in {html}");
        }
        // Three chords for each of two verses in two languages.
        assert_eq!(html.matches("data-chord").count(), 12);
    }

    #[test]
    fn the_verse_being_sung_is_marked() {
        #[component]
        fn Root(song: Song, current: Option<usize>) -> Element {
            rsx! {
                SungStaffs { song: song.clone(), size: 100, current }
                SongText { song, editable: false, current }
            }
        }
        let running = fixtures::team_service();
        let song = running.presentation[0].song.as_ref().unwrap();
        let marked = |current| {
            let song = (**song).clone();
            let mut dom = VirtualDom::new_with_props(Root, RootProps { song, current });
            dom.rebuild_in_place();
            let html = dioxus_ssr::render(&dom);
            assert_eq!(html.matches("data-abc=").count(), 2, "a staff per verse");
            html.matches("data-current=\"true\"").count()
        };
        // Once in the notes and once in the text.
        assert_eq!(marked(Some(1)), 2);
        assert_eq!(marked(None), 0);
    }
}
