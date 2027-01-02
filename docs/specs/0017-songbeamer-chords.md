# 0017 — The chords of SongBeamer songs

Status: **built.** The chords of a `.sng` file stand over its words, without a
melody.

## What was missing

[0016](0016-chords-over-the-words.md) works out from the melody where a chord
belongs. A SongBeamer file has no melody. Its chords were read and kept as a
tag, and then shown nowhere. A band that changed from SongBeamer to Cantara lost
all of them.

But the file says where they belong. `#Chords` has a record
`column,line,chord` for every chord, which is the letter it stands over. So
nothing has to be worked out, and the rule of 0016 stays: a chord over the wrong
word is worse than none.

## The plan

| Step | Where |
| --- | --- |
| 1. Read the records while the lines they count are still known | `importer::songbeamer` of the song library |
| 2. Keep the places with the lyrics, in `SongPartContent::text_chords` | song library |
| 3. Let `chords_over_lyrics` use them, before it looks for a melody | song library |
| 4. Move them when transposing; write them to `.song.yml` and `.sng` | song library |
| 5. Offer chords where a song has them, and not only where it has notes | Cantara |
| 6. Keep them over their letters when the words are corrected | Cantara |

Slides, stream, team view and console draw what the library gives them, so they
needed nothing new.

## The format

Nobody has specified it. This is from the wiki and the importer of OpenLP, and
was compared with three files that SongBeamer wrote.

- Lines are counted from 0 after the first `---`. Marks, separators and blank
  lines count.
- A column may be a half. Then the chord belongs to the letter after it, or to
  the one before if a word begins there.
- `<` is a flat and `=` a natural: `B=m7` is B minor 7, in German Hm7.

## Decisions

**The places are a field of the lyrics and not a kind of content of their
own.** An older Cantara that gets such a song over the network, or opens a
running order with it, ignores a field it does not know. It could not read a
kind it does not know.

**A turnaround stands after the last word.** SongBeamer has chords on lines
without words. A slide has no such lines, so they are put where a chord in a rest
is put: after the word before.

**Words can be corrected.** In the detail view a chord stays over its letter
when the text around it changes. If the letter is deleted, the chord stands where
it was.

## Not done

- Chords of a part without any words, such as an intro, are not shown.
- Chords cannot be added or moved in Cantara.
- `#Transpose` of SongBeamer is not applied. The chords are in the key they are
  stored in.
- A song without `#Key` cannot be transposed.
- Running orders of SongBeamer (`.col`) are not read.

## Tests

- In the song library: the numbering of lines, half columns, formatting,
  several languages, turnarounds, accidentals, and the way through `.song.yml`
  and `.sng` and back.
- `logic::chord_text`: slides, console and team view, another key, corrected
  words.
- `tests/browser/songbeamer-chords.spec.js`: choosing the chords for a song
  without notes, on the slide, in the detail view and in the console.
