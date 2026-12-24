//! The two test presentations, read from end to end. `testfiles/Animated.odp`
//! is `testfiles/Animated.pptx` as LibreOffice has saved it, so nearly
//! everything has to hold for both.

use super::timeline::{Action, Property, Reveal, Side, TurnKind};
use super::*;

const DECKS: [(&str, &[u8]); 2] = [
    (
        "Animated.pptx",
        include_bytes!("../../../testfiles/Animated.pptx"),
    ),
    (
        "Animated.odp",
        include_bytes!("../../../testfiles/Animated.odp"),
    ),
];

fn read(name: &str, bytes: &[u8]) -> Deck {
    let format = Format::of(name).expect("a presentation");
    Deck::read(bytes, format).unwrap_or_else(|why| panic!("{name}: {why}"))
}

#[test]
fn the_pages_and_their_steps() {
    for (name, bytes) in DECKS {
        let deck = read(name, bytes);
        assert!((deck.width / deck.height - 16.0 / 9.0).abs() < 0.01);
        // Five slides, of which the fourth is hidden.
        let numbers: Vec<usize> = deck.pages.iter().map(|page| page.number).collect();
        assert_eq!(numbers, [1, 2, 3, 5], "{name}");
        let steps: Vec<usize> = deck.pages.iter().map(Page::last_step).collect();
        assert_eq!(steps, [0, 3, 3, 0], "{name}");
        assert_eq!(deck.pages[0].text, "Harvest Festival");
        assert_eq!(
            deck.pages[1].text,
            "Order of service\nOpening hymn\nBible reading\nThanksgiving"
        );
    }
}

#[test]
fn every_layer_is_a_slide_of_the_layered_package() {
    for (name, bytes) in DECKS {
        let deck = read(name, bytes);
        let indices: Vec<usize> = deck
            .pages
            .iter()
            .flat_map(|page| page.layers.iter().map(|layer| layer.index))
            .collect();
        assert_eq!(indices, (0..indices.len()).collect::<Vec<_>>(), "{name}");
        // Read again, it has nothing left to happen, and that many pages.
        let format = Format::of(name).expect("a presentation");
        let layered = Deck::read(&deck.layered, format).expect("the package holds");
        assert_eq!(layered.pages.len(), indices.len(), "{name}");
        assert!(layered.pages.iter().all(|page| page.last_step() == 0));
    }
}

#[test]
fn the_effects_are_what_the_program_shows() {
    for (name, bytes) in DECKS {
        let deck = read(name, bytes);
        let bullets = &deck.pages[1];
        let shown: Vec<bool> = bullets.layers.iter().map(|layer| layer.shown).collect();
        assert_eq!(shown, [true, false, false, false], "{name}");
        let reveals = |step: usize| {
            bullets.steps[step]
                .iter()
                .find_map(|effect| match effect.action {
                    Action::Reveal { reveal, .. } => Some(reveal),
                    _ => None,
                })
        };
        assert_eq!(reveals(1), Some(Reveal::Fade), "{name}");
        assert_eq!(reveals(3), Some(Reveal::Wipe(Side::Left)), "{name}");
        assert!(bullets.steps[2].iter().any(|effect| matches!(
            effect.action,
            Action::Property {
                property: Property::Y,
                ..
            }
        )));

        let shapes = &deck.pages[2];
        // One comes in after the other, on the same click.
        assert!(shapes.steps[1].iter().any(|effect| effect.start == 0.5));
        // Something goes, and something turns.
        assert!(
            shapes.steps[2]
                .iter()
                .any(|effect| effect.action == Action::Show(false))
        );
        assert!(
            shapes.steps[2]
                .iter()
                .any(|effect| effect.action == Action::Turn(90.0)),
            "{name}"
        );
        assert!(
            shapes.steps[3]
                .iter()
                .any(|effect| { effect.action == Action::Move(vec![(0.0, 0.0), (0.25, 0.0)]) })
        );

        assert_eq!(
            deck.pages[0].turn.map(|turn| turn.kind),
            Some(TurnKind::Reveal(Reveal::Fade))
        );
        assert!(matches!(
            deck.pages[1].turn.map(|turn| turn.kind),
            Some(TurnKind::Push(_))
        ));
        assert_eq!(deck.pages[2].turn, None);
    }
}

#[test]
fn what_is_no_presentation_is_turned_away() {
    for format in [Format::Ooxml, Format::Odf] {
        assert!(Deck::read(b"nothing of the kind", format).is_err());
        assert!(Deck::read(&[], format).is_err());
    }
    // The one under the other's name.
    assert!(Deck::read(DECKS[0].1, Format::Odf).is_err());
    assert!(Deck::read(DECKS[1].1, Format::Ooxml).is_err());
}

#[test]
fn places_are_written_and_read() {
    let place = Place {
        path: "/songs/a #1.pptx".into(),
        page: 3,
        step: 2,
    };
    assert_eq!(place.address(), "/songs/a #1.pptx#page=3&step=2");
    assert_eq!(Place::of(&place.address()), Some(place));
    assert_eq!(Place::of("a.pdf#page=1"), None);
    assert_eq!(Place::of("a.pptx"), None);
    assert_eq!(
        layer_of(&layer_address("a.odp", 2, 5)),
        Some(("a.odp".into(), 2, 5))
    );
    assert_eq!(layer_of("a.odp#page=2&step=5"), None);
}

#[test]
fn a_file_that_has_changed_is_read_again() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("a.pptx");
    let path = path.to_str().expect("a name").to_string();
    std::fs::write(&path, b"not yet").expect("written");
    assert!(deck(&path).is_none());
    std::fs::write(&path, DECKS[0].1).expect("written");
    let first = deck(&path).expect("read");
    assert!(Arc::ptr_eq(&first, &deck(&path).expect("known")));
}
