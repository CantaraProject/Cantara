//! Slides of PowerPoint and OpenDocument presentations.
//!
//! A page is a stack of canvases, one for each of its layers, and everything
//! that happens on it is CSS — see [`crate::logic::office`]. The element of a
//! page is kept from one step to the next, so that an effect starts from what
//! is on screen, and the page before stays under the new one until that has
//! been drawn and has arrived.
//!
//! The styles are written into the markup rather than into the stylesheet: the
//! same markup is what a viewer on the network is sent.

use super::*;
use crate::logic::office::timeline::Page;
use crate::logic::office::{Place, deck, layer_address};
use std::cell::RefCell;
use std::rc::Rc;

/// What the box around a slide needs, so that the slide can be as large as the
/// box allows in either direction and keep its shape.
const FRAME_STYLE: &str = "container-type: size; width: 100%; height: 100%; display: flex; \
     align-items: center; justify-content: center; z-index: 2;";

const LAYER_STYLE: &str = "position: absolute; left: 0; top: 0; width: 100%; height: 100%;";

/// Everything a step can do to a layer, undone. Comes before what the step
/// says, which therefore only has to say what is different.
///
/// It has to be written out: when a `style` changes, Dioxus keeps whatever the
/// new one does not mention. A layer that was hidden stayed hidden on the step
/// that shows it, and one that had come in kept its animation on the way back.
const UNTOUCHED: &str = "visibility: inherit; opacity: 1; translate: none; rotate: none; \
     scale: none; transform-origin: 50% 50%; animation: none;";

/// Until all of it has been drawn, a page is not to be seen, and what happens
/// on it does not begin — nor does the page before it, which comes after it in
/// the markup, begin to leave.
const WAIT_RULES: &str = ".office-page:not([data-drawn]) { opacity: 0 !important; } \
     .office-page:not([data-drawn]), .office-page:not([data-drawn]) *, \
     .office-page:not([data-drawn]) ~ .office-page \
     { animation-play-state: paused !important; } ";

/// How long the longest of Cantara's own transitions takes, in seconds.
const OWN_TRANSITION: f64 = 0.4;

fn slide_style(width: f64, height: f64) -> String {
    format!(
        "position: relative; overflow: hidden; \
         width: min(100cqw, calc(100cqh * {width} / {height})); aspect-ratio: {width} / {height};"
    )
}

/// How a page got to where it is.
#[derive(Clone, PartialEq, Debug)]
struct Shown {
    place: Place,
    /// Whether the effects of its step are played, or have already happened.
    animated: bool,
    /// Whether it was turned to on the way forward. That is what the file's own
    /// transitions are made for; the way back has the service's.
    onwards: bool,
    /// Whether it comes in with a transition. Not if it was still on screen
    /// when it was turned back to.
    arrives: bool,
    /// Whether it can be seen: all of its layers have been drawn.
    drawn: bool,
}

/// What is on the stage: the page that is up, and the one it replaces for as
/// long as that can still be seen.
///
/// Somebody may go on faster than a large window can be drawn. The page that
/// is replaced is therefore the last one that could be *seen*, and not one
/// that was passed over: with that one under it, there would be nothing on
/// screen until the page that is up has been drawn.
#[derive(Clone, PartialEq, Debug)]
struct OnStage {
    up: Shown,
    leaving: Option<Shown>,
}

impl OnStage {
    fn new(place: Place) -> OnStage {
        OnStage {
            up: Shown {
                animated: place.step == 0,
                onwards: true,
                arrives: true,
                drawn: false,
                place,
            },
            leaving: None,
        }
    }

    /// Goes to another place. Effects are played on the way forward; going
    /// back shows the page as it was, which is what somebody going back is
    /// looking for.
    fn go_to(&mut self, place: Place) {
        let before = &self.up.place;
        if *before == place {
            return;
        }
        if place.same_page(before) {
            self.up.animated = place.step == before.step + 1;
            self.up.place = place;
            return;
        }
        let onwards = place.page > before.page || place.path != before.path;
        let mut up = Shown {
            animated: onwards && place.step == 0,
            onwards,
            arrives: true,
            drawn: false,
            place,
        };
        if self.up.drawn || self.leaving.is_none() {
            self.leaving = Some(std::mem::replace(&mut self.up, up));
            return;
        }
        // The page that was up has not been seen, and the one before it still
        // is.
        if self
            .leaving
            .as_ref()
            .is_some_and(|seen| seen.place.same_page(&up.place))
        {
            up.arrives = false;
            up.drawn = self.leaving.take().is_some_and(|seen| seen.drawn);
        }
        self.up = up;
    }
}

/// Makes the names of a page's keyframe rules its own among everything that
/// may be in the same document.
fn name_of(place: &Place) -> String {
    let digest = format!("{:x}", md5::compute(place.path.as_bytes()));
    format!("office-{}-{}", &digest[..8], place.page)
}

/// A page as the markup needs it.
#[derive(Clone, PartialEq, Debug, Default)]
struct Painted {
    class: String,
    style: String,
    /// The rules that `style` and `layers` refer to.
    rules: String,
    /// The style of every layer, with the number of the slide that draws it.
    layers: Vec<(usize, String)>,
    /// How long the page takes to arrive, in seconds.
    arrives_in: f64,
    /// The animation with which the page before it has to leave, if it does
    /// not just stay where it is until it is covered.
    sends_away: Option<String>,
}

impl Painted {
    fn of(page: &Page, shown: &Shown, transition: &str) -> Painted {
        let name = name_of(&shown.place);
        let mut painted = Painted::standing(page, shown, shown.animated);
        if !shown.arrives {
            return painted;
        }
        match page.turn {
            Some(turn) if shown.onwards => {
                if let Some((arriving, leaving)) = turn.keyframes(&name) {
                    painted.rules.push_str(&arriving);
                    if let Some(leaving) = leaving {
                        painted.rules.push_str(&leaving);
                        painted.sends_away = Some(format!(
                            "animation: {name}-out {}s ease-in-out both;",
                            turn.duration
                        ));
                    }
                    painted.style =
                        format!("animation: {name}-in {}s ease-in-out both;", turn.duration);
                    painted.arrives_in = turn.duration;
                }
            }
            _ if transition.is_empty() => {}
            _ => {
                // The morph looks for the same words on both slides, and there
                // are no words in a picture of them.
                painted.class = match transition {
                    "presentation-morph" => "presentation-fade-in",
                    other => other,
                }
                .to_string();
                painted.arrives_in = OWN_TRANSITION;
            }
        }
        painted
    }

    fn standing(page: &Page, shown: &Shown, animated: bool) -> Painted {
        let mut painted = Painted::default();
        let name = name_of(&shown.place);
        for (layer, drawn) in page
            .layers
            .iter()
            .zip(page.drawn(shown.place.step, animated, &name))
        {
            painted.layers.push((
                layer.index,
                format!("{LAYER_STYLE} {UNTOUCHED} {}", drawn.style),
            ));
            painted.rules.push_str(&drawn.keyframes);
        }
        painted
    }
}

/// How often a page that could not be drawn is tried again, and after how many
/// milliseconds. It stays empty otherwise until somebody turns to it again.
const MORE_TRIES: usize = 5;
const TRY_AGAIN_AFTER: u64 = 300;

/// Waits, on a clock the page has on every platform.
async fn pause(milliseconds: u64) {
    let _ = document::eval(&format!(
        "await new Promise(r => setTimeout(r, {milliseconds})); return null;"
    ))
    .await;
}

/// Whether what is being drawn is markup for a viewer on the network, which
/// has a picture for each layer and nothing that could draw one.
fn drawn_for_network() -> bool {
    #[cfg(feature = "network")]
    {
        try_consume_context::<crate::logic::contexts::PicturesByName>().is_some()
    }
    #[cfg(not(feature = "network"))]
    {
        false
    }
}

/// A slide of a presentation, wherever a slide is shown.
///
/// `live` is the slide of a presentation that is running, with everything that
/// happens on it. Anything else — a thumbnail, what comes next — is a picture
/// of it.
#[component]
pub(super) fn OfficeSlide(place: Place, transition: String, live: bool) -> Element {
    let for_network = use_hook(drawn_for_network);
    if live || for_network {
        rsx! {
            OfficePages { place, transition, live, for_network }
        }
    } else {
        rsx! {
            OfficeStill { place }
        }
    }
}

/// A page on one canvas, as it stands after its step.
#[component]
pub(crate) fn OfficeStill(place: Place) -> Element {
    let id = use_hook(|| format!("office-still-{}", scope_handle()));
    {
        let id = id.clone();
        let place = place.clone();
        use_effect(use_reactive!(|(place,)| {
            let id = id.clone();
            spawn(async move {
                crate::logic::office::viewer::still(&id, &place.path, place.page, place.step).await;
            });
        }));
    }
    let Some(deck) = deck(&place.path) else {
        return rsx! {
            div { style: FRAME_STYLE }
        };
    };

    rsx! {
        div { style: FRAME_STYLE,
            div { class: "office-slide", style: slide_style(deck.width, deck.height),
                canvas {
                    id: "{id}",
                    "data-still": "{place.address()}",
                    style: LAYER_STYLE,
                }
            }
        }
    }
}

#[component]
fn OfficePages(place: Place, transition: String, live: bool, for_network: bool) -> Element {
    let scope = use_hook(scope_handle);
    // What is on the stage follows from the slides that were shown, and is
    // worked out while drawing. Not a signal: writing to one here would draw
    // everything a second time.
    let stage = use_hook(|| Rc::new(RefCell::new(OnStage::new(place.clone()))));
    stage.borrow_mut().go_to(place.clone());
    // Counts up when a page that was leaving is gone.
    let mut left = use_signal(|| 0u64);
    let _ = left();

    let page_id = format!("office-page-{scope}-{}", place.page);
    let page_number = place.page;
    {
        let stage = stage.clone();
        let path = place.path.clone();
        let transition = transition.clone();
        let page_id = page_id.clone();
        use_effect(use_reactive!(|(path, page_number)| {
            let stage = stage.clone();
            let page_id = page_id.clone();
            let transition = transition.clone();
            spawn(async move {
                let Some(deck) = deck(&path) else { return };
                let layers = |number: usize| {
                    deck.pages.get(number).map(|page| {
                        page.layers
                            .iter()
                            .map(|layer| layer.index)
                            .collect::<Vec<usize>>()
                    })
                };
                // The two pages after this one, and the one before it.
                let next: Vec<Vec<usize>> = [
                    Some(page_number),
                    Some(page_number + 1),
                    page_number.checked_sub(2),
                ]
                .into_iter()
                .flatten()
                .filter_map(layers)
                .collect();
                let is_up = || stage.borrow().up.place.page == page_number;
                let mut drawn = false;
                for attempt in 0..=MORE_TRIES {
                    if attempt > 0 {
                        pause(TRY_AGAIN_AFTER).await;
                    }
                    if !is_up() {
                        return;
                    }
                    drawn = crate::logic::office::viewer::draw(&page_id, &path, &next).await;
                    if drawn {
                        break;
                    }
                }
                // What is on screen stays there rather than make way for an
                // empty page.
                if !drawn {
                    return;
                }

                let arrives_in = {
                    let mut stage = stage.borrow_mut();
                    if stage.up.place.page != page_number {
                        return;
                    }
                    stage.up.drawn = true;
                    if stage.leaving.is_none() {
                        return;
                    }
                    deck.pages
                        .get(page_number.saturating_sub(1))
                        .map_or(0.0, |page| {
                            Painted::of(page, &stage.up, &transition).arrives_in
                        })
                };
                let milliseconds = (arrives_in * 1000.0) as u64 + 50;
                pause(milliseconds).await;
                let mut stage = stage.borrow_mut();
                if stage.up.place.page == page_number && stage.leaving.take().is_some() {
                    drop(stage);
                    left += 1;
                }
            });
        }));
    }

    let Some(deck) = deck(&place.path) else {
        return rsx! {
            div { style: FRAME_STYLE }
        };
    };
    let on_stage = stage.borrow().clone();
    let page_of = |shown: &Shown| deck.pages.get(shown.place.page.saturating_sub(1));
    let Some(up) = page_of(&on_stage.up) else {
        return rsx! {
            div { style: FRAME_STYLE }
        };
    };

    let mut shown = on_stage.up.clone();
    // A viewer is sent the page with the effects of the step it is at, and
    // knows by itself what it has already shown. A picture of a slide that is
    // not running has none.
    if for_network {
        shown.animated = live;
    }
    let arriving = if live {
        Painted::of(up, &shown, &transition)
    } else {
        Painted::standing(up, &shown, false)
    };
    let sends_away = arriving.sends_away.clone().unwrap_or_default();
    let mut pages = vec![(shown.place.clone(), arriving, 1)];
    if let Some(leaving) = &on_stage.leaving
        && let Some(page) = page_of(leaving)
    {
        let mut painted = Painted::standing(page, leaving, false);
        painted.style = sends_away;
        pages.push((leaving.place.clone(), painted, 0));
    }

    rsx! {
        div { style: FRAME_STYLE,
            div { class: "office-slide", style: slide_style(deck.width, deck.height),
                style { dangerous_inner_html: WAIT_RULES }
                for (place , painted , above) in pages {
                    div {
                        key: "{place.page}",
                        id: "office-page-{scope}-{place.page}",
                        class: "office-page {painted.class}",
                        "data-office": "{place.path}",
                        "data-page": "{place.page}",
                        "data-step": "{place.step}",
                        // For a viewer on the network, who has the page before
                        // this one on screen and does not hear of it again.
                        "data-sends-away": painted.sends_away,
                        style: "position: absolute; inset: 0; z-index: {above}; {painted.style}",
                        style { dangerous_inner_html: painted.rules }
                        for (number , (index , style)) in painted.layers.into_iter().enumerate() {
                            canvas {
                                key: "{number}",
                                "data-layer": "{layer_address(&place.path, place.page, number)}",
                                "data-index": "{index}",
                                style,
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A presentation as a document to read: every page under the last, in a
/// column that scrolls.
#[component]
pub(crate) fn OfficeScrollView(path: String) -> Element {
    let Some(deck) = deck(&path) else {
        return rsx! {
            p { {t!("detail.presentation_unreadable").to_string()} }
        };
    };
    let ratio = format!("{} / {}", deck.width, deck.height);
    rsx! {
        div { class: "office-scroll",
            for (index , page) in deck.pages.iter().enumerate() {
                div {
                    key: "{path}-{index}",
                    class: "office-scroll-page",
                    style: "aspect-ratio: {ratio};",
                    OfficeStill {
                        place: Place {
                            path: path.clone(),
                            page: index + 1,
                            step: page.last_step(),
                        },
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(page: usize, step: usize) -> Place {
        Place {
            path: "testfiles/Animated.pptx".to_string(),
            page,
            step,
        }
    }

    #[test]
    fn effects_are_played_on_the_way_forward_only() {
        let mut stage = OnStage::new(at(2, 0));
        assert!(stage.up.animated);
        stage.go_to(at(2, 1));
        assert!(stage.up.animated, "the next effect has to be seen");
        stage.go_to(at(2, 3));
        assert!(!stage.up.animated, "two at once is a jump");
        stage.go_to(at(2, 2));
        assert!(!stage.up.animated, "a step back undoes, and plays nothing");
        assert!(
            stage.leaving.is_none(),
            "the page has been the same all along"
        );
    }

    #[test]
    fn the_page_before_stays_until_the_next_is_there() {
        let mut stage = OnStage::new(at(2, 3));
        stage.up.drawn = true;
        stage.go_to(at(3, 0));
        assert!(stage.up.animated && stage.up.onwards);
        assert_eq!(
            stage.leaving.as_ref().map(|shown| shown.place.clone()),
            Some(at(2, 3))
        );

        stage.up.drawn = true;
        stage.go_to(at(2, 3));
        assert!(!stage.up.animated && !stage.up.onwards);
        assert_eq!(stage.leaving.map(|shown| shown.place), Some(at(3, 0)));
    }

    /// On a large screen a page takes longer to draw than a key to press.
    #[test]
    fn what_can_be_seen_stays_while_pages_are_passed_over() {
        let leaving = |stage: &OnStage| stage.leaving.as_ref().map(|shown| shown.place.clone());
        let mut stage = OnStage::new(at(1, 0));
        stage.up.drawn = true;
        stage.go_to(at(2, 0));
        stage.go_to(at(2, 1));
        stage.go_to(at(3, 0));
        stage.go_to(at(4, 0));
        assert_eq!(leaving(&stage), Some(at(1, 0)));

        stage.up.drawn = true;
        stage.go_to(at(3, 3));
        assert_eq!(leaving(&stage), Some(at(4, 0)));

        // Back to what is still on screen: it is there, and does not fade in
        // over nothing.
        stage.go_to(at(4, 0));
        assert!(stage.up.drawn && stage.leaving.is_none());
        let deck = deck("testfiles/Animated.pptx").expect("the file can be read");
        let painted = Painted::of(&deck.pages[3], &stage.up, "presentation-fade-in");
        assert_eq!((painted.class.as_str(), painted.style.as_str()), ("", ""));
    }

    /// What one step says and the next does not would stay, see [`UNTOUCHED`].
    #[test]
    fn every_step_says_all_that_any_step_does() {
        let names = |style: &str| -> std::collections::BTreeSet<String> {
            style
                .split(';')
                .filter_map(|part| Some(part.split_once(':')?.0.trim().to_string()))
                // Only read by the animation that comes with it.
                .filter(|name| name != "--office-centre")
                .collect()
        };
        for file in ["testfiles/Animated.pptx", "testfiles/Animated.odp"] {
            let deck = deck(file).expect("the file can be read");
            let all = names(&format!("{LAYER_STYLE} {UNTOUCHED}"));
            for (index, page) in deck.pages.iter().enumerate() {
                for step in 0..=page.last_step() {
                    let shown = OnStage::new(at(index + 1, step)).up;
                    for animated in [true, false] {
                        for (_, style) in Painted::standing(page, &shown, animated).layers {
                            assert_eq!(names(&style), all, "{style}");
                        }
                    }
                }
            }
        }
    }

    /// The page's element is kept from step to step. Another animation on it
    /// would make it arrive again.
    #[test]
    fn a_page_arrives_once() {
        let deck = deck("testfiles/Animated.pptx").expect("the file can be read");
        for (from, transition) in [(at(1, 0), "presentation-fade-in"), (at(3, 0), "")] {
            let mut stage = OnStage::new(from);
            stage.go_to(at(2, 0));
            let page = &deck.pages[1];
            let first = Painted::of(page, &stage.up, transition);
            for step in 1..=page.last_step() {
                stage.go_to(at(2, step));
                let later = Painted::of(page, &stage.up, transition);
                assert_eq!((&later.style, &later.class), (&first.style, &first.class));
            }
        }
    }
}
