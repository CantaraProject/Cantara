# 0014 — Presentations of other computers

Status: **built.** Showing a presentation that runs on another computer, and
finding it: by its address in the search field, or from the running order it
belongs to.

## What was asked for

- Typing the address of a shared presentation into the search field offers it,
  as presentation, presenter console and team view, as far as each is there.
- On the desktop a click opens it in a new window, drawn by this computer. As
  little as possible crosses the network, and it still looks right.
- On a server, a presentation can be assigned to a running order. Whoever opens
  the running order sees that it is being presented, and can join it, control
  it or open the team view, depending on their permissions.
- Whoever shares a presentation decides on the permissions. An organisation has
  defaults.

## The address

| Typed | What is asked |
| --- | --- |
| `https://…/s/{token}` | the server, about the link |
| the address of a server the program is logged in at | the server, for the presentations running there |
| `http://192.168.1.5:8420/console`, `laptop.local:8420` | the Cantara at that address, for what it shares |

A search must not turn into network traffic. Without `http://` in front, only a
name or number with a port, a complete IP address, or a name followed by
`/s/…` counts as an address (`logic::remote::address_of`). It is asked about
once nothing has been typed for 400 ms. A login is only ever sent to the server
it belongs to.

What the address itself leads to is the first hit, so Enter opens it.

## One protocol for both places

A server already sends a shared presentation as state: all of it once, and
after that the top-level fields that changed. A Cantara in the local network
sent finished pages, which is right for a browser and wasteful for a program
that can draw. It now speaks the server's protocol as well
(`logic::network_session`):

| Path | |
| --- | --- |
| `GET /cantara/offers` | what is shared, and what needs a password |
| `GET /cantara/session?page=…` | the socket: `SessionServerMessage`, `SessionClientMessage` |
| `GET /cantara/media?page=…&path=…` | a file the presentation shows |

These paths open no door of their own. Each is behind the switch and the
password of the page it stands for, and the session is the browser's cookie. A
view is sent only what that view shows. When a password changes, whoever is
connected is asked again.

## What is transferred

- The chapters once. Changing the slide is a message of some hundred bytes.
- Every picture, document and film once. It is kept for a week after the
  presentation was last opened, and after that time only its version is asked
  for (`ETag`). Pictures and documents come before films, in the order of the
  slides.
- Nothing is drawn again except when a file arrives late for the slide that is
  up.

## Files

The slides name their files by where they lie on the other computer. Read here,
such a path would name one of *this* computer's files. So every name is
replaced by a place in the program's own cache before anything looks at it, and
put back in what is sent (`logic::remote::files`). A name that belongs to no
file of the slides leads to a place where nothing is. In the other direction the
rule of the servers holds: a controller cannot name a file that the presentation
did not contain.

## The window

There is no second presentation, console or team view. The window provides a
presentation of its own to the components that exist and tells them where they
are (`ConsoleHost::RemoteWindow`, `WatchOnly`, `VideoElsewhere`). Closing it
ends nothing, neither here nor there, and it can be open next to a presentation
of this computer.

When the connection breaks, the last slide stays and the connection is made
again. The console and the team view say so; a window with the presentation does
not, because it may be on a wall.

On a phone and in a browser the address is opened as a page. So is one that
needs a login the program does not have.

## Permissions

`Watch` < `Team` < `Control`, for all members, a group or a member; whoever is
named more than once may do the most of it. Whoever shares the presentation and
the administrators always control it. The defaults of the organisation are
copied when a presentation is shared, so changing them later does not change
one that is running.

Members use an address of their own, `…/s/{id of the session}`. It needs a login
and lets everybody do what they may; to somebody without permission it does not
exist. The two links remain for people without an account and do what they always
did.

**`Team` is not a secret kept from those who may only watch.** Both are sent the
same presentation. The level decides what is offered.

A running order also names presentations the user may not join, so that nobody
starts a second one by mistake.

## Limits

- A film that is already playing starts at the beginning when somebody joins and
  is put right with the next position heard, usually within a second.
- The program of the other computer needs this version or a later one in the
  local network. An older one is found by a browser only.
- A page in a browser finds presentations on its own server, not in the local
  network: browsers do not let a page with HTTPS ask a computer without.
