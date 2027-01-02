# 0010 — PowerPoint and OpenDocument presentations

Status: **built.** Presentations made with PowerPoint, LibreOffice and the like
are part of a service: `.pptx`, `.ppsx`, `.pptm`, `.ppsm`, `.potx`, `.odp` and
`.otp`. This says how, what was chosen and against what, and what is not shown.

## What was asked for

- Such a presentation is treated the way a PDF is: its pages are slides.
- Effects and animations are shown. "Next" plays the next effect, and turns the
  page once there is none left.
- The PowerPoint export takes a PowerPoint presentation over as it is, rather
  than as pictures of it.
- Everything that follows a presentation follows it here as well: the console,
  the viewers on the network, and those of a server.
- On the surface PDF files and presentations are one thing in several formats,
  *presentation files*: one list in the library, one name with the format behind
  it, one default design. Underneath they stay two types of file, on a server as
  well, where each has its own upload limit.

## What draws the slides

[`@silurus/ooxml`](https://www.npmjs.com/package/@silurus/ooxml) and
`@silurus/ooxml-opendocument`: parsers in Rust, compiled to WebAssembly, and a
renderer that draws on a canvas. They are under the MIT licence, which goes
together with Cantara's AGPL-3.0-or-later, and they work wherever Cantara has a
page to draw in: the desktop, a phone, a browser. Their licences are shipped
beside them, in `LICENSES.txt`.

**Euro-Office** was the renderer that had been suggested. Its licence is the
AGPL-3.0, so that code could be combined with Cantara. It was not taken for two
other reasons:

- It is a whole office suite with a server, several hundred megabytes of it,
  and not something that draws a slide into an element of a page. Nor does it
  offer the objects of a slide one by one, which the animations need.
- ONLYOFFICE, which it was forked from, disputes that the fork may leave out
  the additional terms ONLYOFFICE ties to section 7 of the AGPL — the logo, and
  the trademark. Cantara would take that dispute on.

**LibreOffice** would have to be installed on every computer, and cannot run in
a browser or on a phone.

## How it works

The library draws still slides. Everything that moves is Cantara's own, in
[`logic::office`](../../src/logic/office/mod.rs):

1. **Reading what happens.** PowerPoint's `p:timing` and OpenDocument's `anim:`
   elements are both SMIL underneath. `ooxml.rs` and `odf.rs` read them into one
   tree, and `timing.rs` lays it out in time: which click, when, how long.
2. **Taking the page apart.** What moves by itself has to be drawn by itself.
   The page becomes a stack of *layers*, and a presentation is made in memory
   with one slide for each (`Deck::layered`). That is what the library is given.
   Put on top of each other the layers are the page again, to the pixel.
3. **Playing it.** Each step is written as CSS keyframes for the layers
   (`timeline.rs`). A page that is up keeps its canvases while its steps go by;
   only their styles change.

**The page before stays until the next can be seen.** A page of a large window
may take longer to draw than a key to press. What is left under the new page is
therefore the last one that was *drawn*, whatever was passed over in between,
and the drawing of those is given up. A page that could not be drawn is tried
again a few times.

**A step is a slide.** Every step of a page is a slide in the running
presentation, named `service.pptx#page=3&step=2`. Going on to the next effect is
going on to the next slide. So the remote control, the console, the stream and
the server session needed no new message, and a viewer cannot be at another step
than the operator. The counters count pages, and the lists show a page once.

| Where | What it draws from |
|---|---|
| Window, console, web | the file, through the library |
| Viewers on the network | a picture for each layer, and the same CSS (`assets/stream_viewer.html`) |
| Viewers of a server | the file, which the session hands them |

A viewer who joins in the middle of a page, and everybody when the operator goes
back, sees the page as it stands, without the effects that led there.

## The PowerPoint export

PptxGenJS writes a placeholder for each page that is taken over, and
[`merge.rs`](../../src/logic/office/merge.rs) puts the original in its place,
with its layouts, masters, themes, pictures, charts, notes and animations. A
page is one slide again, whatever happens on it.

The deck takes the size of the first PowerPoint presentation in the service.
Pages of another size, `.odp` files and files in the *strict* variant of the
format go in as pictures. Comments are left behind.

## What is not shown

- Changes of colour, and emphasis that depends on them.
- What starts when a particular object is clicked.
- Films and sound inside a slide; their still picture is there.
- Text that comes letter by letter: it comes by the paragraph.
- Pages that turn by themselves after a time.
- Unusual transitions and filters are played as the nearest usual one, and
  "Morph" as a fade.
- The old binary `.ppt`.

A Cantara from before this does not know the kind `presentation` in the library
of a server and may not be able to read that library. The program and the server
should be brought up to date together.

## What checks it

- `src/logic/office/tests.rs`, `merge.rs`: reading, layers, steps, and that a
  merged file holds together. The fixtures are `Animated.*` and `Paragraphs.*`
  in `testfiles/`.
- `tests/browser/presentation-viewer.spec.js`: the drawing.
- `tests/browser/presentation-web.spec.js`: presenting in two tabs, the search,
  the export.
- `tests/browser/presentation-stream.spec.js`: the viewers on the network.
- `tests/server/desktop.spec.js`: a presentation shared through a server.
- `cantara --test-harness office [file]`: the desktop window.
