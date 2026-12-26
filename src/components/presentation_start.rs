//! Building a presentation without holding up the window, and saying so while
//! it takes time.
//!
//! Reading a dozen songs, counting the pages of a document and encoding the
//! background photograph takes from a few milliseconds to several seconds,
//! depending on the files and where they lie. It is done on other threads (see
//! [`PresentationPlan`]); what cannot be made shorter — a slow network drive,
//! the start of the web view of a new window — is announced by
//! [`StartNotice`].

use crate::logic::presentation::PresentationPlan;
use crate::logic::states::SlideChapter;
use dioxus::prelude::*;
use rust_i18n::t;
use std::time::Duration;

rust_i18n::i18n!("locales", fallback = "en");

/// How long the notice waits for a window that does not come. The windows are
/// there or they are not by then, and the notice covers the page.
const LONGEST_OPENING: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Stage {
    #[default]
    Idle,
    /// The elements are being read.
    Preparing,
    /// The windows have been asked for and are not there yet.
    Opening,
}

/// Whether a presentation is being started or updated right now. Provided by
/// [`App`](crate::App).
#[derive(Clone, Copy)]
pub struct PresentationStart {
    stage: Signal<Stage>,
    /// Counts the runs, so that one that was given up is recognised when its
    /// result comes in after all.
    run: Signal<u64>,
}

impl PresentationStart {
    pub fn new() -> Self {
        PresentationStart {
            stage: Signal::new(Stage::Idle),
            run: Signal::new(0),
        }
    }

    /// Reads the elements in the background and gives them to `done`. Does
    /// nothing while another run is under way: a second click is impatience.
    ///
    /// Belongs to the component it is called from, and ends with it.
    pub fn prepare(
        mut self,
        plan: PresentationPlan,
        done: impl FnOnce(Vec<SlideChapter>) + 'static,
    ) {
        if *self.stage.peek() != Stage::Idle {
            return;
        }
        self.run += 1;
        let run = *self.run.peek();
        self.stage.set(Stage::Preparing);

        spawn(async move {
            let started = crate::logic::timer::Timestamp::now();
            let chapters = crate::logic::parallel::in_background(move || {
                let chapters = plan.chapters();
                #[cfg(not(target_arch = "wasm32"))]
                crate::logic::presentation::read_pictures_ahead(&chapters);
                chapters
            })
            .await;
            if *self.run.peek() != run {
                return;
            }
            log::info!(
                "the presentation was built in {} ms",
                started
                    .elapsed_at(crate::logic::timer::Timestamp::now())
                    .as_millis()
            );
            self.stage.set(Stage::Idle);
            match chapters {
                Some(chapters) => done(chapters),
                None => log::error!("the presentation could not be built"),
            }
        });
    }

    /// Keeps the notice up until [`opened`](Self::opened).
    #[cfg(feature = "desktop")]
    pub fn opening(mut self) {
        self.stage.set(Stage::Opening);
    }

    /// The first window is there and has drawn something, or the last one has
    /// closed.
    #[cfg(feature = "desktop")]
    pub fn opened(mut self) {
        if *self.stage.peek() == Stage::Opening {
            self.stage.set(Stage::Idle);
        }
    }

    /// Gives up what is being prepared, if anything is.
    pub fn give_up(mut self) {
        if *self.stage.peek() == Stage::Preparing {
            self.run += 1;
            self.stage.set(Stage::Idle);
        }
    }
}

/// Says over the page that the presentation is on its way. It comes up after a
/// moment only (see `.start-notice`), so that a quick start does not flicker.
#[component]
pub fn StartNotice() -> Element {
    let start = use_context::<PresentationStart>();
    let mut stage = start.stage;

    use_effect(move || {
        if stage() != Stage::Opening {
            return;
        }
        let run = *start.run.peek();
        spawn(async move {
            crate::logic::timer::sleep(LONGEST_OPENING).await;
            if *start.run.peek() == run && *stage.peek() == Stage::Opening {
                stage.set(Stage::Idle);
            }
        });
    });

    let text = match stage() {
        Stage::Idle => return rsx! {},
        Stage::Preparing => t!("selection.preparing_presentation").to_string(),
        Stage::Opening => t!("selection.opening_presentation").to_string(),
    };
    rsx! {
        div { class: "modal-overlay export-menu-overlay start-notice", role: "status",
            div { class: "export-menu-modal",
                p { "{text}" }
                progress {}
                if stage() == Stage::Preparing {
                    button {
                        r#type: "button",
                        class: "outline secondary",
                        onclick: move |_| start.give_up(),
                        { t!("general.cancel").to_string() }
                    }
                }
            }
        }
    }
}
