//! Services to test against.
//!
//! Every test that renders something needs a presentation to render, and a
//! presentation is not a one-liner: slides, a chapter, a source file, and a
//! position to be at. Written out at each call site it is fifteen lines of
//! noise around one line of assertion, and — worse — fifteen lines that drift.
//! The moment two tests build "a song" slightly differently, a failure in one
//! stops meaning anything about the other.
//!
//! So the services live here, once. A test says which shape of service it
//! wants and gets a presentation standing on its first slide.
//!
//! # Why a module and not a `mod tests` helper
//!
//! The markup tests in `components::slide_markup` and the rendering tests in
//! [`crate::components::stream_render`] need the same songs, and
//! [`crate::logic::network_host`] wants them too. (The first is a test-only
//! module, so it is named rather than linked — there is no page to link to.)
//! A helper inside one test module can be reached from nowhere else, which is
//! how the same fixture came to be written twice before this existed.
//!
//! It is also compiled — outside `cfg(test)` — into the build the browser
//! tests drive; see [`crate::logic::harness`]. A Playwright test asking for
//! "the service with a video in it" and a Rust test asserting on one have to
//! mean the same service, or a browser failure says nothing about the markup
//! test that passed.
//!
//! # Why the values are what they are
//!
//! Nothing here is arbitrary, and where something looks it, it is not:
//!
//! * The song is **Amazing Grace**, two slides, because a service with one
//!   slide cannot tell "shows the current slide" from "shows every slide" —
//!   which is exactly what a slide list has to be distinguishable by.
//! * A picture and a PDF name **files that exist**, under `testfiles/`. That
//!   looks like unnecessary care until you see what a made-up path renders as:
//!   a picture is inlined by reading it, so a slide naming a file that is not
//!   there comes out as `<div style="width: 100%; height: 100%;"></div>` — an
//!   empty box with nothing in the markup to say what it was meant to hold. A
//!   test written against that fixture would pass while asserting nothing.
//! * A **video** names a file that does not exist, and that is correct: a
//!   video slide renders to a `<source>` pointing at Cantara's asset handler
//!   and never opens the file. Giving it a real one would say the test needed
//!   something it does not.
//! * The ids are fixed ([`uuid::Uuid::from_u128`]) rather than fresh. A test
//!   that names a view has to be able to name the same view twice.

// A library of fixtures, not a set of call sites. Which of these is used
// depends on the build: the browser harness wants the services and none of the
// marks, the markup matrix wants both, and a test added tomorrow will want
// something that nothing uses today. Warning about the rest would mean either
// deleting fixtures that are about to be needed or annotating them one at a
// time, and neither is worth doing to a file whose whole job is to offer more
// than any one caller uses.
#![allow(
    dead_code,
    reason = "a fixture library is used differently by each build"
)]
// The rule against `expect` outside tests is right and this is the one place
// it should not apply. These functions build the *fixtures themselves*: a
// failure means the song this file contains no longer parses, or the picture
// beside it is not a picture. There is nothing to recover to — a test that
// carried on with no slides would assert against an empty stage and pass, and
// the browser harness must not serve a service it could not build. Failing
// loudly, at the first call, naming the fixture, is the behaviour wanted.
//
// The module was `cfg(test)` when this was written, so the lint did not see
// it; it does now that the harness build compiles it too. The reasoning has
// not changed, only who can read it.
#![allow(
    clippy::expect_used,
    reason = "a fixture that cannot be built has no fallback worth having"
)]

use crate::logic::bible::{Bible, Display, Layout, Passage, Stretch};
use crate::logic::settings::SlideSettings;
use cantara_songlib::slides::{SimplePictureSlide, Slide, SlideContent, SlideRow};
use uuid::Uuid;

use crate::logic::settings::{
    ContentBox, CssSize, HorizontalAlign, MonitorDesign, MonitorLayout, MonitorWidget,
    PresentationDesign, PresentationDesignSettings, PresentationDesignTemplate,
    SpeakerNextPosition, TopBottomLeftRight, WidgetKind, WidgetPlacement,
};
use crate::logic::sourcefiles::{SourceFile, SourceFileType};
use crate::logic::states::{RunningPresentation, SlideChapter};

/// The song every text fixture is built from.
///
/// Two slides, so that a layout showing the whole service can be told apart
/// from one showing the slide that is up.
const AMAZING_GRACE: &str = "#title: Amazing Grace\n\nAmazing grace how sweet the sound\nThat saved a wretch like me\n\n---\n\nI once was lost but now am found\nWas blind but now I see\n";

/// A line from the first slide, for asserting that the current slide is drawn.
pub const FIRST_LINE: &str = "Amazing grace how sweet the sound";

/// A line from the *second* slide, for asserting that a layout shows more than
/// the slide that is up.
pub const SECOND_LINE: &str = "I once was lost but now am found";

/// A file under `testfiles/`, named absolutely.
///
/// Absolute because a slide carries the path it was built from and nothing
/// resolves it again later — a relative one would be read against whatever
/// directory the test runner happened to start in.
fn testfile(name: &str) -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("testfiles")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// A real PDF of one page.
pub fn pdf_path() -> String {
    testfile("Example.pdf")
}

/// A real picture, small enough to inline without making a test slow.
pub fn picture_path() -> String {
    testfile("Banner.png")
}

/// A video that does not exist, and does not need to — see the module
/// documentation.
pub const VIDEO_PATH: &str = "/srv/fixtures/Clip.mp4";

/// A library entry naming `name`, of the kind given.
///
/// The path is `testfiles/<name>`, relative, because that is what a running
/// order built by [`crate::logic::presentation::build_presentation`] is handed
/// and it reads the file from there.
pub fn source_file(name: &str, kind: SourceFileType) -> SourceFile {
    SourceFile {
        name: name
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(name)
            .to_string(),
        path: std::path::PathBuf::from("testfiles").join(name),
        file_type: kind,
        md5_hash: None,
        relative_path: None,
    }
}

/// A running order of one chapter, standing on its first slide.
///
/// `kind` decides what the chapter is said to have come from, which is not
/// cosmetic: a source file's type is what the console and the jump sidebar
/// read to decide how to describe it.
pub fn service_of(slides: Vec<Slide>, name: &str, kind: SourceFileType) -> RunningPresentation {
    let chapter = SlideChapter::new(
        slides,
        SourceFile {
            name: name.to_string(),
            path: std::path::PathBuf::from(name),
            file_type: kind,
            md5_hash: None,
            relative_path: None,
        },
        None,
        None,
    );

    let mut running = RunningPresentation::new(vec![chapter]);
    // On the first slide rather than before it. A presentation that has not
    // started renders nothing much, and a test asserting on a slide would be
    // asserting on an empty stage without saying so.
    running.jump_to(0, 0);
    running
}

/// The ordinary service: one song, standing on its **title** slide.
///
/// The title is where a song begins, so this is where a presentation of one
/// stands when it starts. A test that wants the words has to move on — see
/// [`song_service_on_the_words`], and note that the difference is easy to miss:
/// a rendering standing on the title contains "Amazing Grace" and none of the
/// verse, which reads like a rendering that lost its text.
pub fn song_service() -> RunningPresentation {
    let slides = crate::logic::presentation::slides_from_song_content(
        AMAZING_GRACE,
        "Amazing Grace.song",
        &SlideSettings::default(),
        "Amazing Grace",
        &[],
    )
    .expect("the fixture song builds into slides");

    service_of(slides, "Amazing Grace.song", SourceFileType::Song)
}

/// Two verses in two languages with a melody and chords. The second line of
/// each begins with the chord the first one ended with.
pub fn song_with_chords() -> cantara_songlib::song::Song {
    let song = r#"
version: 0.1
title: Zwei Sprachen
default_language: de
score:
  key: c major
  time: 4/4
parts:
- type: verse
  contents:
  - {type: voice, number: 1, content: "c4 d e f | g a b c"}
  - {type: chords, number: 1, content: "c2. g4 | g2 c2"}
  - {type: lyrics, number: 1, language: de, content: "Ei -- ne Zei -- le\ngeht zu En -- de"}
  - {type: lyrics, number: 1, language: en, content: "One lit -- tle line\ngoes to its end"}
  - {type: lyrics, number: 2, language: de, content: "Nun noch ein -- mal\ngeht zu En -- de"}
  - {type: lyrics, number: 2, language: en, content: "Yet a -- no -- ther\ngoes to its end"}
"#;
    crate::logic::export::song_from_content("Zwei Sprachen.song.yml", song).expect("a song")
}

/// A whole running order, built the way the program builds one: a song with
/// notes whose second verse is left out, one with words only, and a picture.
pub fn team_service() -> RunningPresentation {
    let item = |name: &str, kind| {
        crate::logic::states::SelectedItemRepresentation::new_with_sourcefile(source_file(
            name, kind,
        ))
    };
    let mut notes = item("Amazing Grace.song.yml", SourceFileType::Song);
    notes.source_file.name = "Amazing Grace".to_string();
    notes.song_options.hidden_parts = ["verse.2".to_string()].into();
    crate::logic::presentation::build_presentation(
        &[
            notes,
            item("Weiß ich den Weg auch nicht.ccli", SourceFileType::Song),
            item("Banner.png", SourceFileType::Image),
        ],
        &PresentationDesign::default(),
        &SlideSettings::default(),
        &[],
        &[],
    )
    .expect("the fixtures build into a presentation")
}

/// The same song, moved on to the first slide of words.
pub fn song_service_on_the_words() -> RunningPresentation {
    let mut running = song_service();
    running.jump_to(0, 1);
    running
}

/// A service of one PDF page.
pub fn pdf_service() -> RunningPresentation {
    service_of(
        vec![Slide::new_pdf_page_slide(pdf_path(), 1)],
        "Example.pdf",
        SourceFileType::Pdf,
    )
}

/// The presentation the fixtures show: its second page has three effects that
/// wait for the operator.
pub fn presentation_path() -> String {
    testfile("Animated.pptx")
}

/// A service of a PowerPoint presentation, on its second page.
pub fn presentation_service() -> RunningPresentation {
    let mut running = service_of_presentation(&presentation_path());
    running.jump_to(0, 1);
    running
}

/// A service of a presentation, from its first page: every page, and
/// everything that happens on it, is a slide.
pub fn service_of_presentation(path: &str) -> RunningPresentation {
    let deck = crate::logic::office::deck(path).expect("the fixture is readable");
    let mut slides = Vec::new();
    for (index, page) in deck.pages.iter().enumerate() {
        for step in 0..=page.last_step() {
            let place = crate::logic::office::Place {
                path: path.to_string(),
                page: index + 1,
                step,
            };
            let picture: SimplePictureSlide =
                serde_json::from_value(serde_json::json!({ "picture_path": place.address() }))
                    .expect("a picture slide is buildable from its own serialisation");
            slides.push(Slide {
                slide_content: SlideContent::SimplePicture(picture),
                linked_file: None,
            });
        }
    }
    service_of(slides, "Animated.pptx", SourceFileType::Presentation)
}

/// A service of one video, set to start by itself.
pub fn video_service() -> RunningPresentation {
    service_of(
        vec![Slide::new_video_slide(VIDEO_PATH.to_string(), true, false)],
        "Clip.mp4",
        SourceFileType::Video,
    )
}

/// A video that exists and can be played: twenty seconds of a moving test
/// picture with a tone. WebM, because the Chromium of the browser tests plays
/// nothing that needs a licence.
pub fn film_path(name: &str) -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/video")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// A service that is about playing: a film that starts by itself, another one
/// right after it, and the first again, which waits to be started.
pub fn film_service() -> RunningPresentation {
    service_of(
        vec![
            Slide::new_video_slide(film_path("Clip.webm"), true, false),
            Slide::new_video_slide(film_path("Other.webm"), true, false),
            Slide::new_video_slide(film_path("Clip.webm"), false, false),
        ],
        "Clip.webm",
        SourceFileType::Video,
    )
}

/// Where a viewer on the network fetches [`picture_path`].
pub fn picture_address() -> String {
    // Not `media_id`, which a build without the network does not have.
    format!("media/{:x}", md5::compute(picture_path().as_bytes()))
}

/// A service of one picture.
///
/// `SimplePictureSlide`'s field is private and the song library offers no
/// constructor, so it is built through serde — the same way
/// [`crate::logic::presentation`] builds one.
pub fn picture_service() -> RunningPresentation {
    let picture: SimplePictureSlide =
        serde_json::from_value(serde_json::json!({ "picture_path": picture_path() }))
            .expect("a picture slide is buildable from its own serialisation");

    service_of(
        vec![Slide {
            slide_content: SlideContent::SimplePicture(picture),
            linked_file: None,
        }],
        "Banner.png",
        SourceFileType::Image,
    )
}

/// A service of one blacked-out slide.
pub fn empty_service() -> RunningPresentation {
    service_of(
        vec![Slide::new_empty_slide(true)],
        "Empty",
        SourceFileType::Song,
    )
}

/// A service of one title slide.
pub fn title_service() -> RunningPresentation {
    service_of(
        vec![Slide::new_title_slide(
            "Amazing Grace".to_string(),
            Some("John Newton".to_string()),
        )],
        "Amazing Grace.song",
        SourceFileType::Song,
    )
}

/// A service of one slide carrying the same verse in two languages.
pub fn multi_language_service() -> RunningPresentation {
    service_of(
        vec![Slide::new_multi_language_content_slide(
            vec![
                FIRST_LINE.to_string(),
                "Oh teure Gnade wunderbar".to_string(),
            ],
            Vec::new(),
            None,
        )],
        "Amazing Grace.song",
        SourceFileType::Song,
    )
}

/// A service of one slide with notation over its words.
///
/// The notation is a complete ABC tune, because that is what the engraver in
/// the page is handed — a fragment renders as nothing, and a fixture that
/// rendered as nothing would make the notation tests pass for the wrong
/// reason.
pub fn notation_service() -> RunningPresentation {
    service_of(
        vec![Slide::new_complex_slide(
            vec![
                SlideRow::notation("X:1\nM:3/4\nL:1/4\nK:F\nC | F2 (A/F/) | A2 G |", 8),
                SlideRow::lyrics(Some("en".to_string()), FIRST_LINE),
            ],
            Vec::new(),
            None,
            1,
        )],
        "Amazing Grace.song",
        SourceFileType::Song,
    )
}

/// [`song_with_chords`] with the chords over its words.
pub fn chord_service() -> RunningPresentation {
    let settings = SlideSettings {
        chords_over_text: true,
        title_slide: false,
        ..SlideSettings::default()
    };
    service_of(
        cantara_songlib::exporter::slides::slides_from_song(
            &song_with_chords(),
            &settings.for_songlib(),
        ),
        "Zwei Sprachen.song.yml",
        SourceFileType::Song,
    )
}

/// Lines enough to fill a phone, and the same for what comes next.
fn lines(what: &str, count: usize) -> String {
    (1..=count)
        .map(|n| format!("{what} {n}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// John 3:16-18 in public-domain translations: the language, the name, and the
/// verses.
type BibleText = (&'static str, &'static str, [&'static str; 3]);

const LUT: BibleText = (
    "de",
    "Lutherbibel 1912",
    [
        "Also hat Gott die Welt geliebt, daß er seinen eingeborenen Sohn gab, auf daß alle, die an ihn glauben, nicht verloren werden, sondern das ewige Leben haben.",
        "Denn Gott hat seinen Sohn nicht gesandt in die Welt, daß er die Welt richte, sondern daß die Welt durch ihn selig werde.",
        "Wer an ihn glaubt, der wird nicht gerichtet; wer aber nicht glaubt, der ist schon gerichtet, denn er glaubt nicht an den Namen des eingeborenen Sohnes Gottes.",
    ],
);
const KJV: BibleText = (
    "en",
    "King James Version",
    [
        "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.",
        "For God sent not his Son into the world to condemn the world; but that the world through him might be saved.",
        "He that believeth on him is not condemned: but he that believeth not is condemned already, because he hath not believed in the name of the only begotten Son of God.",
    ],
);
const CUV: BibleText = (
    "zh-Hans",
    "新标点和合本",
    [
        "神爱世人，甚至将他的独生子赐给他们，叫一切信他的，不至灭亡，反得永生。",
        "因为神差他的儿子降世，不是要定世人的罪，乃是要叫世人因他得救。",
        "信他的人，不被定罪；不信的人，罪已经定了，因为他不信神独生子的名。",
    ],
);

/// A passage in one or several translations, in the default design.
fn bible_service(layout: Layout, texts: &[BibleText]) -> RunningPresentation {
    bible_service_in(layout, texts, "", &PresentationDesign::default())
}

/// The same with a heading, in a design.
fn bible_service_in(
    layout: Layout,
    texts: &[BibleText],
    heading: &str,
    design: &PresentationDesign,
) -> RunningPresentation {
    let bibles: Vec<Bible> = texts
        .iter()
        .map(|(language, name, verses)| {
            let translation = cantara_bible::Translation {
                id: (*language).to_string(),
                name: (*name).to_string(),
                language: (*language).to_string(),
                ..Default::default()
            };
            // The first verse of the chapter as well, or it would be a whole
            // book of three verses.
            let verses = std::iter::once((1, "…"))
                .chain((16..).zip(verses.iter().copied()))
                .map(|(verse, text)| cantara_bible::Verse {
                    book: 43,
                    chapter: 3,
                    verse,
                    text: text.to_string(),
                    ..Default::default()
                })
                .collect();
            Bible::new(translation, Default::default(), verses)
        })
        .collect();
    let bibles: Vec<&Bible> = bibles.iter().collect();
    let stretch = Stretch {
        book: 43,
        from: (3, 16),
        to: (3, 18),
    };
    let display = Display {
        layout,
        ..Display::default()
    };
    let slides = Passage::of(&bibles, stretch, display)
        .map(|mut passage| {
            passage.heading = heading.to_string();
            crate::logic::bible::slides(&passage, design)
        })
        .unwrap_or_default();
    let mut running = service_of(slides, "Johannes 3,16–18", SourceFileType::Bible);
    running.presentation[0].presentation_design_option = Some(design.clone());
    running
}

/// Passages in one, two and three translations, beside and below each other.
pub fn bible_slides() -> Vec<(&'static str, RunningPresentation)> {
    // A design with a secondary font.
    let mut template = PresentationDesignTemplate::default();
    template
        .fonts
        .push(crate::logic::settings::FontRepresentation {
            font_size: CssSize::Pt(26.0),
            italic: true,
            color: rgb::Rgba::new(255, 214, 120, 255),
            ..Default::default()
        });
    let two_fonts = PresentationDesign {
        presentation_design_settings: PresentationDesignSettings::Template(template),
        ..PresentationDesign::default()
    };
    vec![
        ("bible alone", bible_service(Layout::SideBySide, &[LUT])),
        (
            "bible beside",
            bible_service(Layout::SideBySide, &[LUT, KJV]),
        ),
        ("bible stacked", bible_service(Layout::Stacked, &[LUT, KJV])),
        (
            "bible three",
            bible_service(Layout::SideBySide, &[LUT, KJV, CUV]),
        ),
        (
            "bible headed",
            bible_service_in(Layout::SideBySide, &[LUT, KJV], "Gottes Liebe", &two_fonts),
        ),
        (
            "bible fonts",
            bible_service_in(Layout::Stacked, &[LUT, KJV], "Gottes Liebe", &two_fonts),
        ),
    ]
}

/// Slides in designs that say how text and staves are set: the box behind the
/// words, how lines divide, how large the notes are.
pub fn typeset_slides() -> Vec<(&'static str, RunningPresentation)> {
    const VERSE: &str = "Barmherzigkeit und Gerechtigkeit begleiten uns auf allen unseren Wegen\n\
         Amen";
    // Two bars less than fill a line on a wide screen, words under the notes.
    const TUNE: &str = "X:1\nM:3/4\nL:1/4\nK:F\nF2 F | F E F | G2 G | A3 |\n\
         w: Gro-ßer Gott, wir lo-ben dich;\n";

    let set = |slides: Vec<Slide>, change: &dyn Fn(&mut PresentationDesignTemplate)| {
        let mut template = PresentationDesignTemplate::default();
        template.set_background_color_from_hex_str("#46759a").ok();
        change(&mut template);
        let mut running = service_of(slides, "Typeset.song", SourceFileType::Song);
        running.presentation[0].presentation_design_option = Some(PresentationDesign {
            presentation_design_settings: PresentationDesignSettings::Template(template),
            ..PresentationDesign::default()
        });
        running
    };
    let words = || {
        vec![
            Slide::new_content_slide("Amen".to_string(), Some("Halleluja".to_string()), None),
            Slide::new_content_slide(VERSE.to_string(), None, None),
        ]
    };
    let notes = |abc: &str| {
        vec![Slide::new_complex_slide(
            vec![SlideRow::notation(abc, 8)],
            Vec::new(),
            None,
            1,
        )]
    };
    let staff = || notes(TUNE);
    let markdown = (1..=60)
        .map(|n| format!("Paragraph {n}"))
        .collect::<Vec<_>>()
        .join("\n\n");

    let hymn = || {
        vec![
            Slide::new_content_slide(
                "Abba, Vater! Dir wir nahen\nin dem Namen unsers Herrn.\n\
                 Deiner Kinder Lob und Ehre\nbringen wir von Herzen gern."
                    .to_string(),
                Some("Halleluja, Amen".to_string()),
                Some("A. Author".to_string()),
            ),
            Slide::new_title_slide("Abba, Vater!".to_string(), Some("A. Author".to_string())),
        ]
    };

    vec![
        ("plain verse", set(words(), &|_| {})),
        (
            // As the designs that come with Cantara: large type, wide margins.
            "large verse",
            set(hymn(), &|template| {
                for (font, size) in template.fonts.iter_mut().zip([48.0, 30.0, 15.0]) {
                    font.font_size = CssSize::Pt(size);
                }
                template.padding = TopBottomLeftRight {
                    top: CssSize::Px(48.0),
                    bottom: CssSize::Px(48.0),
                    left: CssSize::Px(96.0),
                    right: CssSize::Px(96.0),
                };
            }),
        ),
        (
            "boxed verse",
            set(words(), &|template| {
                template.content_box = Some(ContentBox::default());
                template.balance_lines = true;
            }),
        ),
        (
            "wide boxed verse",
            set(words(), &|template| {
                template.content_box = Some(ContentBox {
                    full_width: true,
                    ..ContentBox::default()
                });
            }),
        ),
        (
            "justified verse",
            set(words(), &|template| {
                template.fonts[0].horizontal_alignment = HorizontalAlign::JustifyWithHyphenation;
            }),
        ),
        (
            "boxed document",
            set(
                crate::logic::presentation::slides_from_markdown(&markdown),
                &|template| template.content_box = Some(ContentBox::default()),
            ),
        ),
        ("plain staff", set(staff(), &|_| {})),
        (
            "plain digits",
            set(notes(&crate::logic::jianpu::marked(TUNE, Some(4))), &|_| {}),
        ),
        (
            "large staff",
            set(staff(), &|template| template.notation.scale = 1.5),
        ),
        (
            "limited staff",
            set(staff(), &|template| {
                template.notation.limit_width = true;
                template.content_box = Some(ContentBox::default());
            }),
        ),
    ]
}

/// Every kind of text slide, with more on it than a small screen has room for.
///
/// A list of its own beside [`every_slide_kind`]: these are about what gives
/// way when there is too little room, and each spoiler has several lines so
/// that "one line" and "all of it" are two different things.
pub fn crowded_slides() -> Vec<(&'static str, RunningPresentation)> {
    let song = |slide| service_of(vec![slide], "Crowded.song", SourceFileType::Song);
    let markdown = (1..=40)
        .map(|n| format!("Main {n}"))
        .collect::<Vec<_>>()
        .join("\n\n");

    vec![
        (
            "crowded words",
            song(Slide::new_content_slide(
                lines("Main", 14),
                Some(lines("Spoiler", 3)),
                None,
            )),
        ),
        (
            "crowded languages",
            song(Slide::new_multi_language_content_slide(
                vec![lines("Main", 6), lines("Haupttext", 6)],
                vec![lines("Spoiler", 2), lines("Vorschau", 2)],
                None,
            )),
        ),
        (
            "crowded notation",
            song(Slide::new_complex_slide(
                vec![
                    SlideRow::notation("X:1\nM:3/4\nL:1/4\nK:F\nC | F2 (A/F/) | A2 G |", 8),
                    SlideRow::lyrics(Some("en".to_string()), lines("Main", 12)),
                ],
                vec![
                    SlideRow::lyrics(Some("en".to_string()), "Spoiler 1"),
                    SlideRow::lyrics(Some("de".to_string()), "Vorschau 1"),
                ],
                None,
                1,
            )),
        ),
        (
            "crowded title",
            song(Slide::new_title_slide(
                "A title of very many words ".repeat(40),
                Some("John Newton".to_string()),
            )),
        ),
        (
            "crowded markdown",
            service_of(
                crate::logic::presentation::slides_from_markdown(&markdown),
                "Notes.md",
                SourceFileType::Markdown,
            ),
        ),
    ]
}

/// Cantara's own design: what the congregation is shown.
pub fn audience_design() -> PresentationDesign {
    PresentationDesign::default()
}

/// A monitor design with the layout and widgets asked for.
pub fn monitor_design(layout: MonitorLayout, widgets: Vec<MonitorWidget>) -> PresentationDesign {
    PresentationDesign {
        name: "Stage".to_string(),
        description: String::new(),
        presentation_design_settings: PresentationDesignSettings::Monitor(MonitorDesign {
            layout,
            widgets,
            ..MonitorDesign::default()
        }),
    }
}

/// A monitor showing the whole service as a list.
pub fn slide_list_design() -> PresentationDesign {
    monitor_design(MonitorLayout::SlideList { context: None }, Vec::new())
}

/// A monitor showing what is up and what comes next.
pub fn speaker_design(next_position: SpeakerNextPosition) -> PresentationDesign {
    monitor_design(
        MonitorLayout::Speaker {
            next_slide_share: 0.25,
            next_position,
        },
        Vec::new(),
    )
}

/// One of each widget, in two different corners.
///
/// Both kinds together rather than one at a time, because the thing worth
/// asserting about widgets is usually that *each* reached the corner it was
/// given — a single widget cannot show that a second one went somewhere else.
pub fn both_widgets() -> Vec<MonitorWidget> {
    vec![
        MonitorWidget {
            kind: WidgetKind::Clock { with_date: true },
            placement: WidgetPlacement::TopRight,
        },
        MonitorWidget {
            kind: WidgetKind::ChapterTimer {
                warn_after_seconds: None,
            },
            placement: WidgetPlacement::BottomLeft,
        },
    ]
}

/// Every design a presentation can be drawn in, named.
///
/// The point of a matrix test: a new layout added to [`MonitorLayout`] belongs
/// here, and then every test that walks this list covers it without being
/// touched. A list built at each call site is a list that gets one new entry
/// and not the other four.
pub fn every_design() -> Vec<(&'static str, PresentationDesign)> {
    vec![
        ("audience", audience_design()),
        ("slide list", slide_list_design()),
        (
            "speaker, next beside",
            speaker_design(SpeakerNextPosition::Right),
        ),
        (
            "speaker, next below",
            speaker_design(SpeakerNextPosition::Below),
        ),
    ]
}

/// A kind of slide, the service holding one, and how to recognise it.
pub struct SlideKind {
    /// What to call it when a test fails.
    pub name: &'static str,
    /// A service of exactly this kind of slide, standing on it.
    pub running: RunningPresentation,
    /// Something that must appear in the markup wherever this slide is
    /// **drawn** — as opposed to merely listed.
    ///
    /// This is the whole point of the matrix, so it is worth saying what makes
    /// a good one: it has to be something only a *faithful* rendering
    /// produces. `"presentation"` would be a bad mark — every rendering has
    /// that, including one that drew an empty stage. The path of the file, the
    /// words of the verse, the tune itself: those cannot appear by accident.
    pub drawn: String,
}

/// Every kind of slide a service can contain, one service each.
///
/// As [`every_design`]: a variant added to
/// [`SlideContent`] belongs here, and
/// every test that walks this list covers it without being touched.
pub fn every_slide_kind() -> Vec<SlideKind> {
    let kind = |name, running, drawn: &str| SlideKind {
        name,
        running,
        drawn: drawn.to_string(),
    };

    vec![
        kind("words", song_service_on_the_words(), FIRST_LINE),
        kind("title", title_service(), "Amazing Grace"),
        kind(
            "two languages",
            multi_language_service(),
            "Oh teure Gnade wunderbar",
        ),
        // The tune itself, not the lyrics beside it: a notation slide that
        // rendered its words and lost its notes would otherwise pass.
        kind("notation", notation_service(), "K:F"),
        // Over its syllable, and not only somewhere on the slide.
        kind(
            "chords",
            chord_service(),
            "data-chord=\"G\"><span class=\"chord-syllable\">le",
        ),
        kind("picture", picture_service(), &picture_address()),
        kind("pdf page", pdf_service(), "data-pdf="),
        kind("presentation", presentation_service(), "office-page"),
        // The file, however its address is spelled — the path is percent-
        // encoded into the handler's URL, and the name survives that.
        kind("video", video_service(), "Clip.mp4"),
        kind("empty", empty_service(), "empty-content"),
        // The raised number, and the reference as German writes it.
        kind(
            "bible",
            bible_service(Layout::SideBySide, &[LUT, KJV]),
            "Johannes\u{a0}3,16",
        ),
    ]
}

/// The designs that draw whole slides, as opposed to listing them.
///
/// The audience renderer and both speaker layouts put the slide itself on the
/// stage. [`MonitorLayout::SlideList`] does not — it shows a written account of
/// the service — so a test asserting that a picture's bytes are in the markup
/// is asking the list for something it is not for. See
/// [`every_design`] for the whole set.
pub fn designs_that_draw_slides() -> Vec<(&'static str, PresentationDesign)> {
    vec![
        ("audience", audience_design()),
        (
            "speaker, next beside",
            speaker_design(SpeakerNextPosition::Right),
        ),
        (
            "speaker, next below",
            speaker_design(SpeakerNextPosition::Below),
        ),
    ]
}

/// A fixed view id, so that a test can name the same view twice.
pub fn view_id(which: u128) -> Uuid {
    Uuid::from_u128(which)
}

/// The same service, with `view` shown in a design of its own.
///
/// This is what `StreamDefaults` puts on a chapter when a view names a design
/// — a second reading of the same service, kept beside the projection's rather
/// than replacing it. Built here rather than at each call site because
/// assembling a [`ViewDivision`](crate::logic::states::ViewDivision) by hand is
/// four lines that say nothing about the test doing it.
pub fn shown_in(
    mut running: RunningPresentation,
    view: Uuid,
    design: PresentationDesign,
) -> RunningPresentation {
    for chapter in running.presentation.iter_mut() {
        chapter.view_slides.insert(
            view,
            crate::logic::states::ViewDivision {
                design: Some(design.clone()),
                ..crate::logic::states::ViewDivision::default()
            },
        );
    }
    running
}
