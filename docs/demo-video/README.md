# The demo video

[`cantara-demo.mp4`](cantara-demo.mp4) shows Cantara at work: choosing songs and
a sermon, sharing on the local network and through a server, starting with a
design, one presentation on projector, stage monitor, phones, tablet and
laptop, and the team view for musicians and singers. It is a recording of the real program, not a mock-up, and this directory
holds everything it is made from. A later version of Cantara can be filmed again:

```bash
docs/demo-video/make.sh
```

This builds Cantara from the working tree, records it and replaces
`cantara-demo.mp4`. `make.sh build`, `make.sh record` and `make.sh render` run
the three steps one at a time. After a change to a text or a camera move,
`render` is enough. Everything on the way goes to `target/demo-video`.

The recording runs in a namespace of its own, with private screens, network,
settings, database and server. It neither shows nor changes your own Cantara,
and the addresses in the film are made up. Leave the computer alone while it
records: a busy machine makes for a jerky film.

## What it needs

Linux with unprivileged user namespaces, and besides what
[building Cantara](../../README.md#installation) takes:

- `kwin_wayland`, `Xwayland`, `xrandr`, `dbus-run-session`, `nsenter`, `ip`
- the libraries `libXtst` and `libfluidsynth`
- PostgreSQL, `ffmpeg`, `typst`, `openssl`, `curl`
- Python 3 with NumPy and Pillow
- Playwright's Chromium (`npm install`, then `npx playwright install chromium`)
- the locale `en_US.UTF-8`
- the sound font TimGM6mb (`timgm6mb-soundfont`), or another one named in `SOUNDFONT`
- the font Georgia, which the designs in the film use. It may not be
  redistributed. Without it the system picks another font.

`CRF` sets the quality of the film (default 26, lower is better and larger) and
`WORKERS` the number of browsers that draw it (default: two fewer than there are processors).

## What is where

| Path | What it is |
| --- | --- |
| `library/` | The songs in the film |
| `material/` | Sources of the sermon, the background and the music, and the font Inter |
| `stage/` | Building the programs, and the private surroundings they run in. `settings.py` holds the designs and views |
| `film/take1.py`, `film/take2.py` | What is clicked, and when |
| `film/film.html` | The film itself: captions, camera moves, devices, first and last picture |
| `film/timeline.py`, `film/render.cjs` | From the recordings to single pictures |

## When the interface has changed

The takes click at fixed coordinates in a window of 1440 × 860. If a button has
moved, change its place in `take1.py` or `take2.py`. The recordings in
`target/demo-video/cap` show where a click went. If a take gets longer or
shorter, the times in `film.html` (`T`, `C1`, `C2` and `CAPS`) have to follow.
`settings.py` writes Cantara's settings file and has to keep up with its format.

`make.sh stage` helps to find the new places: it sets the stage, starts Cantara
on it and leaves it running. In another terminal, after `source
target/demo-video/run/env`, `docs/demo-video/stage/inside.sh` runs any command
there, a take or `ffmpeg -f x11grab -i :77` for a picture of the screen.

`make.sh` cannot tell whether the film is still right. It leaves a picture for
every two seconds in `target/demo-video/overview.png`: look through it before
committing.

## Rights

- **Songs:** all in the public domain.
- **Music:** the tune is "New Britain" (1829), known as "Amazing Grace", in the
  public domain. The arrangement was made for this film. The sounds come from
  the sound font TimGM6mb by Tim Brechbill, licensed under the GPL, version 2.
  The sound font itself is not part of this repository.
- **Sermon and background:** made for this film.
- **Inter:** SIL Open Font License, see [`material/fonts/LICENSE`](material/fonts/LICENSE).
