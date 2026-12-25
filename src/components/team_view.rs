//! The team view: the presentation for those who play and sing from it.
//!
//! One component for every place it is shown: a window of its own on the
//! desktop, a page elsewhere, a browser in the local network (see
//! [`super::remote_console`]) and the link of a Cantara server (see
//! [`super::server_components`]). It draws what it finds in the shared
//! presentations and never writes to them, so nobody can move the slides in
//! the room from here.

use crate::components::detail_components::{SongStaff, SongText};
use crate::components::icons::{FaChevronLeft, FaChevronRight, FaMusic, FaXmark, Icon};
use crate::components::jump_sidebar::{JumpSidebar, JumpTarget};
use crate::components::presentation_components::StaticSlideRendererComponent;
use crate::logic::contexts::{use_selected_items, use_shared_presentations};
use crate::logic::settings::use_settings;
use crate::logic::states::{RunningPresentation, SlideChapter};
use crate::logic::team_view::{Place, Step, TeamMode, TeamPreferences, TeamReader, TeamSizes};
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// The stylesheet of the team view, registered by [`App`](crate::App) and by
/// the window it has on the desktop.
pub const TEAM_VIEW_CSS: Asset = asset!("/assets/team_view.css");

/// Where a browser or web view keeps the [`TeamPreferences`].
const PREFERENCES_KEY: &str = "cantara_team_view";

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
                Icon { icon: FaMusic, width: 14, height: 14 }
                " "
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
    let prepared = use_memo(move || {
        if is_running() {
            return None;
        }
        let settings = settings.read();
        crate::logic::presentation::build_presentation(
            &crate::logic::transposition::with_saved(&selected_items.read(), &settings),
            &settings.default_presentation_design(),
            &settings.default_song_slide_settings(),
            &[],
            &settings.tag_mappings,
        )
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
        TeamView { prepared: Some(prepared.into()), on_leave }
    }
}

/// See the module's documentation.
#[component]
pub fn TeamView(
    /// What to show while no presentation is running, where that is known.
    #[props(default)]
    prepared: Option<ReadSignal<Option<RunningPresentation>>>,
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

    let place = reader.read().place();
    let shown = chapters.read();
    let Some(chapter) = shown.get(place.chapter) else {
        return rsx! {
            main { class: "container team-empty",
                p {
                    if prepared.is_some() {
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
    // A song is read in one piece, so the next page is the next element.
    let (back, forth) = match mode {
        TeamMode::Slides => (Step::PreviousSlide, Step::NextSlide),
        TeamMode::Notes | TeamMode::Text => (Step::PreviousElement, Step::NextElement),
    };
    let mut go_to = move |place: Place| {
        reader.write().go_to(place, &chapters.peek(), *live.peek());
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
    let live_label = t!("team.live").to_string();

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
                label { class: "team-sync", title: t!("team.sync_help").to_string(),
                    input {
                        r#type: "checkbox",
                        role: "switch",
                        checked: reader.read().synced,
                        onchange: move |event| reader.write().synced = event.checked(),
                    }
                    { t!("team.sync").to_string() }
                }
                div { role: "group", class: "detail-tabs team-modes",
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
                LeaveButton { on_leave }
            }

            div { class: "team-body",
                JumpSidebar {
                    targets: names.iter().map(|name| JumpTarget::section("", name)).collect::<Vec<_>>(),
                    active: Some(place.chapter),
                    marked: live_chapter.map(|chapter| (chapter, live_label.clone())),
                    title: t!("presenter.chapters").to_string(),
                    on_select: move |chapter| go_to(Place { chapter, slide: 0 }),
                }
                // A place of its own for every page, so that each one is read
                // from its beginning.
                main {
                    key: "{place.chapter}-{mode:?}",
                    class: "team-stage",
                    match (mode, chapter.song.as_ref()) {
                        (TeamMode::Notes, Some(song)) => rsx! {
                            h3 { "{song.title}" }
                            SongStaff { song: (**song).clone(), size: f32::from(size) / 100.0 }
                        },
                        (TeamMode::Text, Some(song)) => rsx! {
                            div { style: "font-size: {size}%;",
                                SongText { song: (**song).clone(), editable: false }
                            }
                        },
                        _ => rsx! {
                            TeamSlide {
                                key: "{place.slide}-{media_generation}",
                                chapter: chapter.clone(),
                                slide: place.slide,
                                layout: layout_size(&running.read()),
                                size,
                            }
                        },
                    }
                }
            }

            footer { class: "bottom-bar team-bar team-paging",
                button {
                    r#type: "button",
                    class: "secondary",
                    aria_label: t!("presenter.previous").to_string(),
                    disabled: place.after(back, &shown).is_none(),
                    onclick: move |_| step(back),
                    Icon { icon: FaChevronLeft }
                }
                span { aria_live: "polite",
                    strong { "{place.chapter + 1} / {shown.len()}" }
                    if mode == TeamMode::Slides && chapter.slides.len() > 1 {
                        { format!(" · {}", t!("team.slide_of", slide = place.slide + 1, count = chapter.slides.len())) }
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
fn TeamSlide(chapter: SlideChapter, slide: usize, layout: (f64, f64), size: u16) -> Element {
    let Some(shown) = chapter.slides.get(slide) else {
        return rsx! {
            p { class: "muted", { t!("team.empty_element").to_string() } }
        };
    };
    let (width, height) = layout;
    rsx! {
        div {
            class: "team-slide slide-scale",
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
}
