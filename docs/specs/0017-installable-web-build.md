# 0017 — The web build as an installed program, with folders of this computer

Status: **built**, but for what is listed under "What is left".

## What was asked for

The web version as a Progressive Web App that can do more than a page: be
installed, read a folder of songs on the computer, log in to a server.

## Installing

`public/manifest.webmanifest` names the program and its icons, and the service
worker there already was starts it without a network. Chrome and Edge offer
the installation in the address bar; the settings have a button for it under
*Interface*, for as long as the browser would do it.

The same manifest serves GitHub Pages (`/Cantara/`) and a Cantara server (`/`),
because its addresses are relative. It has no `id`: that is resolved against
the host and not against the manifest, and would be the same for everything the
project has on GitHub Pages. The address of the start page stands in for it.

The Chrome Web Store takes no web apps. An installation comes from the page.

## Folders

`RepositoryType::WebFolder` is a folder picked through the File System Access
API. `logic::web_folder` keeps its handle in the browser's database, lists it
with every look at the library and reads what has changed into the in-memory
file system, where the files of every other repository of this build are.

- **Chrome, Edge and their relatives only**, over HTTPS or on `localhost`.
  Elsewhere the button is disabled and says so.
- **Access is the browser's to give.** On a later visit it may want a click
  first. A notice names the folders and asks; until then they are empty. An
  installed program can be given access for good.
- **Videos are not read.** They play from an address that leads to the file.
- **Above 300 MB**, pictures and documents are listed only and read when they
  are used, as with a large library on a server.
- **Read only.** The page asks for no more than that.
- **Not in a private window of an older Chrome.** Chrome 153 crashes there when
  a page reads the handle of a folder back from its database, whatever the page
  is. Chrome 159 does not, and neither does 153 with an ordinary profile, which
  is what the tests use.

## What the presentation tab is given

The presentation runs in a tab of its own with an empty file system. Its files
went there through local storage, base64-encoded, which holds five megabytes: a
larger PDF was lost without a word. Now the tab is given addresses (`blob:`)
and fetches the files from them, and draws nothing before it has them. Pictures
and videos go the same way.

## Logging in to a server

Unchanged. The web build a server serves is logged in to that server, and that
is the one a congregation installs. Logging in from GitHub Pages to any server
stays out, as decided in [0008](0008-server-version.md), Q14.

## What is left

- Writing to a folder: editing songs, new elements, converting.
- Opening the presentation on the projector by itself (the Window Management
  API).
- The browser's own dialogs, for the folder and for the access, are not in any
  automatic test. The tests use a folder from the browser's private file
  system.
