# 0011 — The team view

Status: **built.** A view of the presentation for those who play and sing from
it: every element, as notes, text or slides, to page through at one's own pace
or in step with the room.

## What was asked for

- Musicians can reach every element of the presentation, and page through it
  by themselves.
- They can switch following the presentation on and off. While it is on, the
  view goes to the current element by itself.
- The size of the notes and everything else is set on the spot.
- The verses are the ones chosen for the presentation.
- It opens from "General" in the options of the presentation, and can be shared
  in the local network, with a password, and online.
- It looks like the rest of the program, dark theme included.

## One component, four places

[`TeamView`](../../src/components/team_view.rs) reads the shared presentations
and writes nothing to them. Where they come from is the only difference:

| Place | Around it |
| --- | --- |
| Desktop | a window of its own (`WindowPage::Team`) |
| Phone and browser build | the page `/teamview` |
| Local network | `RemoteTeamRoot`, `/teamview` on the helper |
| Cantara server | the link of the presentation with `?view=team` |

On the computer itself the view shows the selection while nothing is running,
so that it can be used to rehearse. Elsewhere it waits for the presentation.

Which element is shown, what paging does and when following ends is in
[`logic::team_view`](../../src/logic/team_view.rs), without any drawing:

- Paging by hand ends the synchronisation while a presentation is running;
  otherwise the next slide in the room would take the page away again.
- An update of the running presentation keeps the element that is being read,
  wherever it has moved to.
- A song shown as notes or text is one page, so paging goes to the next
  element. Slides are paged through one by one.

## The song travels with the chapter

Slides have lost what notes need: which verse belongs to which note, and the
melody of a part that is only named again. So a `SlideChapter` carries the song
as it is sung (`SongOptions::as_sung`): the chosen parts in the chosen order and
languages, already transposed. A device in the network has no library to read it
from, and this way nothing else has to be sent. An older Cantara ignores the
field, and a chapter without it is shown as slides.

The staff and the text are the ones of the detail view (`SongStaff`,
`SongText`).

## Where the presentation is

What the room is at has a red frame: the slide, the verse in the text, and the
words under the notes. The notes and the words keep their own colour. While the view follows the presentation it also scrolls
there; somebody who scrolls by hand is left alone until the next verse.

Slides do not say which verse they show. `SlideChapter::sung_parts` does, worked
out where the slides are made ([`logic::sung_parts`](../../src/logic/sung_parts.rs)).
Where it is not known, or the slide has no words, nothing is marked.

The notes are written in one of two ways, chosen in the view:

- **Compact**: every melody once, with all verses under it.
- **As sung**: every verse and refrain with its own staff, as often and in the
  order it is sung.

The detail view offers the same two, drawn by the same components (`SungStaffs`,
`NotesLayoutChoice`). There the choice is a setting of the program
(`Settings::notation_layout`), as the size of its notes is.

The notes have one size, whatever the length of the lines: a system that needs more
than the page goes on in another one, from a bar on (`renderBroken` in
[`engrave.js`](../../assets/engrave.js)). So it is wherever notes are read on a page,
in the detail view and the presenter console too. A slide cannot be scrolled, so
there a tune is drawn smaller until it fits.

The words in the compact notes are drawn by abcjs, so they are framed in the
page, by [`team_follow_inline.js`](../../assets/team_follow_inline.js).

## The controls

The page belongs to the notes, so the controls take two lines at most, on a phone
as well, and none below the page. The first is the way through the presentation:
back, the list of elements, where one is, and on. The second is what is shown:
following, the way of looking, the width and the size.

Where the bar is narrow, the way of looking and the way the notes are written are
one list ("Notes · Compact"). From 75rem on both are buttons.

## The width

Notes and text, with or without chords, can be made narrower than the page, with
a slider like the one of the overview in the presenter console. What is narrow
enough stands beside each other, in as many columns as there is room for: the
verses of the text and of the notes as they are sung, and in the compact notes the lines of the staff.
The width is a part of the page and not a number of pixels, so that half stays
half when a tablet is turned. Slides have none, and the size of the overview is
its width already.

The columns are those of a grid (`--column` in
[`team_view.css`](../../assets/team_view.css)). A tune is drawn as one picture,
so its systems are engraved for the width of a column and then taken apart
(`separateSystems` in `engrave.js`). A bar that needs more than its column makes
the columns wider.

From 90rem on the slider is in the bar. Below that there is only a button for it,
and the slider opens over the page, on a phone as wide as the screen.

## The overview

Every element can also be looked at as part of the whole: the slides of all
elements as small pictures, drawn by the same `slide_tiles` as the overview of
the presenter console. Choosing one opens it as a slide of this view. The room
does not move.

## Who may open it

In the local network the view has a switch and a password of its own, apart from
those of the presenter console: it shows what the congregation has not seen yet,
but its password does not let anybody control the presentation. The two pages
are the variants of `RemotePage`, and share the login page, the cookie, the lock
against guessing and the switch in the user interface.

Online, whoever has the link of the presentation can open the team view as well.
The link is the secret, as it is for the other views, and a server that asks for
a login asks for it here too. There is no separate password.

## What a device remembers

The way of looking, how notes are written, and the size and width of each are kept in the browser's
`localStorage`. They are not settings of Cantara: those belong to the computer
at the front, and every music stand has a screen of its own.
