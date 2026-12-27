# 0013 — Numbered notation (jianpu)

Status: **built.** Notes as the digits of the scale (jianpu, 简谱), which is
what congregations in mainland China read instead of a staff.

## What was asked for

- The slides of a presentation show digits if the song slide settings say so.
- Every other place with notes shows them if the general settings say so.
- Transposing and exporting work as they do with a staff.
- It is light, and it is set correctly.

## Two switches

| Switch | Where | What it is for |
| --- | --- | --- |
| `SlideSettings::jianpu` | song slide settings | the slides, wherever they appear: projection, stream, monitor views, previews, PowerPoint and PDF of the slides |
| `Settings::jianpu` | *Notes* in the settings | the detail view, the notes in the presenter console, the team view, the PDF of a song |

As part of the slide settings the first one can differ between songs and
between views: a staff on the wall and digits on the phones is possible.
`SlideSettings` was the song library's until now. It is Cantara's own type
with the same fields and the same JSON, and `for_songlib` makes the other.

A file in LilyPond or ABC is for another program and stays a staff.

## A tune says itself how it is drawn

A tune is handed around as ABC. The line `%%jianpu 4` in front of it says that
it is to be drawn as digits, and that is the only difference: slides, stream,
exports and the team view pass on what they are given. For every other reader
of ABC the line is a comment. `logic::jianpu` writes it, `assets/engrave.js`
looks for it, and `assets/jianpu.js` draws.

**Transposing** needs nothing of its own. The song library moves the notes and
the key; what comes out are the same digits after another `1=`.

**The number** is the octave whose digits have no dots. It is the one in which
the melody of the *whole song* has the fewest dots. Taken from each slide, a
digit would mean different notes on two slides. Taken from the key, the dots
would jump when a song is moved from G to A flat. This way both stay as they
are, which a test holds for every distance.

## Why not something that exists

abcjs cannot do it. The other engravers bring a music font or half a megabyte
of script. The rules are few, so the drawing is a script of its own, without a
dependency:

- abcjs is not loaded where only digits are shown. A phone in the network does
  not fetch it.
- The digits are ordinary text and the signs are outlines, so no music font is
  needed.
- A system is one text element for all its digits and one path for each kind of
  line, dot or arc, besides the words.

## The rules

- **Key.** `1=♭B` with the sign before the letter, then the time as one number
  over the other. A minor key or an old mode is written from the 1 of the major
  key with the same signs: D minor is `1=F` and ends on 6.
- **Signs** say how far a note is from the scale, not what the staff writes: a
  B natural in F major is ♯4. They hold to the end of the bar, in their octave.
- **Length.** A plain digit is a quarter. Each line under it halves it, each
  dash behind it adds a quarter, and a dot adds half. A length that no single
  digit has is written as tied ones.
- **Rests** are a 0 for every beat, never a dash.
- **Lines are joined within a beat**, also under a rest. In 3/8, 6/8, 9/8 and
  12/8 a beat is a dotted quarter, and one that is held is a dotted digit tied
  to the next. An upbeat is counted from the end of its bar.
- **Octave dots** are above the digit, or below all of its lines.
- **Bar lines** end a system and do not begin one, except for the beginning of
  a repeat.
- **Ties and slurs** are above the dots, one around another where they nest,
  and go on in the next system.
- **Words** are centred under their digit. The number of a verse and a Chinese
  stop after a character do not count, and Chinese syllables get no hyphen.

Every system is as wide as the page, as with a staff, and the design's settings
for the notes (width, size, distance) apply. Digits are read like letters, so
their size follows that of the words: a little larger, times the scale.

## What is not there

Triplets, ornaments, dynamics and more than one voice are not written by the
song library's ABC, so they are not drawn. Neither is a change of key or time
within a song.

## Tests

`tests/browser/jianpu.spec.js` has three parts: which digits are written, which
needs no browser; where they are, measured on the page for three tunes in five
sizes; and the switches in the program. What goes on in Rust is tested in
`logic::jianpu` and beside the code that uses it.
