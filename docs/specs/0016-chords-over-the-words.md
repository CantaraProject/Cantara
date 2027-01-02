# 0016 — Chords over the words

Status: **built.** The lyrics of a song with the chords over the syllables they
are played on, for a band that needs no staff.

## What was asked for

- Chords stand over the text, each at the place that follows *exactly* from the
  notes.
- The view can be shown everywhere, for every song that has chords: the
  presentation, the presenter console, the team view, the detail view.
- Tests make sure it is right.

## Where a chord belongs

The song library knows (`cantara_songlib::chord_text`, from 0.9.0). A chord has
a length and no syllable; the melody runs beside it, and the note that sounds
when the chord starts is sung on one syllable. Upbeats, ties, slurs, rests and
`ignoreMelismata` are read by the code that puts the words under the notes.

A song whose melody is not written down gets no chords over its words. Nothing
in it says where they belong, and a chord over the wrong word is worse than
none. The view is not offered for it. Files of SongBeamer say themselves where
their chords belong, see [0017](0017-songbeamer-chords.md).

A chord that comes while a syllable is held stands after that syllable, with a
dash if the word goes on: `Frie - dens`.

## Where it is shown

| Place | How it is chosen |
| --- | --- |
| Slides, wherever they appear: projection, stream, monitor views, previews | `SlideSettings::chords_over_text` in the song slide settings, or *Specific* for one song in the running order |
| Presenter console | the button *Text with chords*, whatever is projected |
| Team view | a mode of its own, with a size of its own |
| Detail view | a tab, in the key chosen there |

As part of the slide settings it can differ between views: words on the wall
and chords on the monitor of the band.

## How it is made

**A slide with chords is a slide with words.** The library puts the chords
beside the text of a row and leaves the text as it is. Search, the exports and
the recognition of languages read the words and need not know about chords.
The slides are divided as they are without them.

**The console adds them itself** where the slides have none
(`logic::chord_text::slides_with_chords`). It finds the lines of a slide in the
part it is from; if the words differ, there are no chords.

**The stylesheet draws them.** `ChordLines` writes a chord as an attribute of
its syllable, and `presentation.css` puts it on top. A word on the page stays
one word. Each piece is as wide as the wider of chord and syllable, so two
chords never run into each other. A word goes into the next line as a whole;
Chinese and Japanese lines may be divided anywhere.

**A chord is nearer to its own words than to the line above**, whatever line
height a design has. The room between two lines goes above the chord, and the
distance below it is always the same.

## Not done

- PowerPoint and the PDF of the slides have the words without the chords. A
  text box cannot place anything over a syllable; it would take a picture, as
  the staff has.
- The PDF of a song can be made with notes and chords or with the words, not
  with chords over the words.
- Words are not hyphenated on a line with chords, whatever the design says.

## Tests

- In the song library: places written by hand from the notes, and every verse
  of a whole song in three keys compared with the ABC export.
- `logic::chord_text`: what the console adds is what the library would have
  put on the slide, in every layout.
- `tests/browser/chords.spec.js`: every chord is above its syllable, begins
  where it begins, is nearer to it than to the line above, has room beside the
  next one, and all words of a line stand on one line. On the slide, in the console, the team
  view, the detail view and the stream.
