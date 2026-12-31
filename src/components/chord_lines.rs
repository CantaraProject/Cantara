//! Words with the chords over them, on slides and on pages alike.

use cantara_songlib::chord_text::{ChordLine, ChordPiece};
use dioxus::prelude::*;

use crate::logic::chord_text::{SetWord, words_to_set};

/// Each line as a block. The font and the sizes are those of the element
/// around it, and the rest is `.chord-line` in `presentation.css`.
///
/// The chords are attributes that the stylesheet draws, and so no part of the
/// text: a word that is searched, copied or recognised is still a word.
#[component]
pub(crate) fn ChordLines(
    lines: Vec<ChordLine>,
    /// Whether a line that wraps is divided evenly.
    #[props(default)]
    balanced: bool,
) -> Element {
    rsx! {
        for line in lines.iter() {
            // The chords of a line go where its words go, from the right in
            // Hebrew or Arabic.
            span { class: if balanced { "chord-line verse-line" } else { "chord-line" }, dir: "auto",
                if line.chords.is_empty() {
                    {line.text.clone()}
                } else {
                    for (number , word) in words_to_set(line).into_iter().enumerate() {
                        if number > 0 {
                            " "
                        }
                        match word {
                            SetWord::Whole(pieces) => rsx! {
                                span { class: "chord-word",
                                    for piece in pieces {
                                        Piece { piece }
                                    }
                                }
                            },
                            SetWord::Loose(pieces) => rsx! {
                                for (piece , rest) in pieces {
                                    Piece { piece }
                                    {rest}
                                }
                            },
                        }
                    }
                }
            }
        }
    }
}

/// With the room for a chord even where there is none: a browser rounds the
/// height of each box by itself, and words of two heights end up a pixel apart.
#[component]
fn Piece(piece: ChordPiece) -> Element {
    rsx! {
        span {
            class: if piece.word_continues { "chord-piece chord-piece-joined" } else { "chord-piece" },
            "data-chord": piece.chord,
            span { class: "chord-syllable", {piece.text} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cantara_songlib::chord_text::TextChord;

    fn line(text: &str, chords: &[(usize, &str)]) -> ChordLine {
        ChordLine {
            text: text.to_string(),
            chords: chords
                .iter()
                .map(|(position, symbol)| TextChord {
                    position: *position,
                    symbol: symbol.to_string(),
                    held: false,
                })
                .collect(),
            sounding: None,
        }
    }

    /// Without the markers Dioxus leaves in the page.
    fn drawn(lines: Vec<ChordLine>) -> String {
        let mut dom = VirtualDom::new_with_props(
            ChordLines,
            ChordLinesProps {
                lines,
                balanced: false,
            },
        );
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    #[test]
    fn a_chord_is_on_the_syllable_it_stands_over() {
        let html = drawn(vec![line("Amazing grace", &[(0, "C"), (3, "G7")])]);
        assert_eq!(
            html,
            "<span dir=\"auto\" class=\"chord-line\"><span class=\"chord-word\">\
             <span class=\"chord-piece chord-piece-joined\" data-chord=\"C\">\
             <span class=\"chord-syllable\">Ama</span></span>\
             <span class=\"chord-piece\" data-chord=\"G7\">\
             <span class=\"chord-syllable\">zing</span></span></span> \
             <span class=\"chord-word\"><span class=\"chord-piece\">\
             <span class=\"chord-syllable\">grace</span></span></span></span>"
        );
    }

    #[test]
    fn what_a_song_says_is_not_markup() {
        let html = drawn(vec![line("a <b>", &[(2, "\"><i>")])]);
        assert!(!html.contains("<b>") && !html.contains("<i>"), "{html}");
    }
}
