# 0015 — Passages of the Bible

Status: **built.** Passages as elements of the running order, in one or
several translations, and the Bible to read in the detail view.

## What was asked for

- Under a tab of its own, a passage is chosen by book, chapter and verse, from
  and to, and the translations it is shown in. Several stand side by side or
  one below the other.
- The text is divided so that it fits, and may be divided differently for each
  view, as songs are.
- It is set well, the verse numbers raised.
- Translations come from the repositories, or are added in the settings. An
  organisation adds them on its server.
- The reference and the translation can be shown on the slide, as each
  language writes them. The verses are not counted alike everywhere.
- In the detail view, the Bible is read, with an adjustable size of the text.

## Where the code comes from

`crates/cantara-bible` has everything that does not need the program: reading
USFM, OSIS and JSON, the numbering, passages, and their division into slides.
Names of books, their languages and the parsing of what is typed are
`bibleref`'s. The readers and the idea of aligning translations by the numbers
of the King James Version were taken over from Logosia.

## A translation is a file of the library

| Ending | Format |
| --- | --- |
| `.bible.json` | Cantara's own, which is also what Logosia exports |
| `.osis`, `.osis.xml` | OSIS |
| `.usfm`, `.sfm` | USFM, one file |
| `_usfm.zip`, `.usfm.zip` | USFM, a file for each book, as eBible.org offers them |

Any other `.json` or `.zip` stays what it was. What is found in a repository or
in a library on a server is there without any setting. What is added by hand
lies in `bibles` beside the settings, in a browser in its database, or, where
chosen, in a local repository or in a library on a server, where everybody has
it who may read that library. Nothing that lies in a repository is replaced: a
different file of the same name gets a number, and the same one is not added
twice. It is stored as `.bible.json`: an archive of USFM files does not say
what the translation is called.

The administration of a server takes files of every kind. There a translation
is recognised by what is in the file, because tools call them just `.json`,
`.xml` or `.zip`, and is stored the same way. Otherwise the server would refuse
the first two, and unpack an archive into a translation for each book. What was
uploaded is in the library at once.

A whole Bible is not an element of a running order. So a dropped one is added
to the library and not to the order, and the search finds none.

## The catalogue

The settings list translations that eBible.org offers and that may be passed
on: public domain, or a Creative Commons licence. A browser may not read files
from there, so the web build only links to them, and the file is added by hand.

## Numbering

German Bibles count a long title of a psalm as a verse, and in four psalms as
two. Malachi has three chapters there, and four in English. The Greek, Latin
and Russian Bibles count the psalms themselves differently. No translation
says what it does, and some mix. So the number of verses its chapters have is
compared with what is known, place by place.

A passage is chosen in the numbering of the first translation. The others show
the same text, and each says in its own caption what the passage is called
there: *Psalm 51,3* beside *Psalm 51:1*.

Files of eBible.org often number the verses as English Bibles do and write the
translation's own number into the text: *[3:20]* before Malachi 4:2 in Luther's
Bible. Where a file does that throughout, the verse gets its own number back
and the mark is left out, and so are references and notes among the words. In
Luther's Bible of 1912 the psalms are not marked. Their titles are counted
there all the same, as in print; because the file does not say where a title
ends, the first verse is then *1–3* in Psalm 51. All 32 entries of the
catalogue were read and compared this way.

What is typed as a passage is understood without regard to capitals, spaces
and dots: *rom3* is *Rom 3*. The names of the books are looked for in the
language of the first translation, then in all others.

## The element holds its text

A passage in a running order is saved with its verses (`bible` in the
[format](../formats/cantara-zip.md)). It is shown the same on a computer without
the translation, and after the translation has been removed. For a slide, it
is a text slide whose text is a mark and JSON, like a Markdown slide, because
the slides of the song library know no columns.

Square brackets, which mark words the translators added, can be left out. They
are so when the slides are made, not when the passage is added: its text keeps
them, and they can be shown again in the running order.

## Fonts, title and heading

The text has the main font of the design. Below each other, the translations
after the first have the font for their language, or else the design's
secondary fonts in turn; without any, the main font again. A secondary font is
one that is not the main font, the spoiler's, the meta line's or the
headline's. The caption has the font of the meta line. Side by side, all
columns have the main font, so that they can be compared.

A passage can have a title, which is a slide of its own before it, and a
heading, which stands above the text on every slide. Both are optional and
belong to the passage in the running order. They have the headline font.

## Division

What fits is estimated from the design: size and line height of each font,
margins, the heading, and the average width of the letters of each script. The breaks are chosen all at once,
so that the slides are filled evenly, preferring in this order the end of a
paragraph, a sentence, a clause. Translations break at the same verse. Only a
verse that is longer than a slide is divided, after a sentence or a clause if
possible.

The renderer checks the estimate. A slide that comes out too tall is set
smaller, in five steps down to half the size (`assets/slide_fit.js`).

In columns the text is smaller, 85 % for two and 72 % from three on, because
lines get too short otherwise.

A view with a design of its own joins slides of the projection where its size
leaves room, so that it always shows at least what is on the wall. It never
divides further. A design with larger type than the projection's is therefore
fitted by the last step above.

## Left out

- PowerPoint export shows translations below each other as text.
- A passage in the running order is not changed to another one; it is removed
  and added again. How it is shown can be changed.
- Notes, cross references and the words of Jesus in red.
- The apocryphal books.
