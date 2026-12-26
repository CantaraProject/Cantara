# 0012 — A stress test of the whole program

A presentation runs for an hour and a half. In that time phones come and go,
the wi-fi drops out, somebody trips over the cable of the beamer. The other
suites check each surface for a few seconds with nothing wrong around it. This
one operates a presentation for as long as it is told to, disturbs everything
around it, and demands after every disturbance that everybody is on the same
slide.

```sh
npm run test:stress                                           # a round, one to two minutes
CANTARA_STRESS_MINUTES=30 npm run test:stress                 # longer
CANTARA_STRESS_SEED=2026 npm run test:stress                  # a particular run again
```

It runs on Linux and needs a build with `--features test-harness` (the npm
script makes one), Playwright's Chromium, and these packages:

```sh
sudo apt install xserver-xorg-core xserver-xorg-video-dummy openbox x11-utils x11-xserver-utils
```

No display is needed: it starts its own, on a free number, and leaves the
settings of whoever runs it alone.

| Variable | Default | |
| --- | --- | --- |
| `CANTARA_STRESS_MINUTES` | 1 | how long; a whole round is always made |
| `CANTARA_STRESS_SEED` | the time | which run |
| `CANTARA_STRESS_HASTY` | off | `1` presses again without waiting for the last press to show |
| `CANTARA_STRESS_STRICT` | off | `1` lets the known defects below end the run |
| `CANTARA_STRESS_XORG` | `/usr/lib/xorg/Xorg` | the X server |

In CI it runs every night for 20 minutes, and by hand with a length and a seed
(`.github/workflows/stress.yml`). Not on every push: a run that is long enough
to be worth anything is too long for that.

## What is real

| | |
| --- | --- |
| The program | `App` itself, two projection windows and the console ([`stress.rs`](../../src/logic/stress.rs)) |
| The monitors | Outputs of an X server with the dummy driver, switched off and on with `xrandr`; GTK and the program see monitors go and come ([`display.js`](../../tests/stress/display.js)) |
| The network | The helper process, reached through a TCP proxy that breaks things ([`network.js`](../../tests/stress/network.js)) |
| The clients | Chromium on the two stream addresses and on the console, and up to forty bare event streams ([`clients.js`](../../tests/stress/clients.js)) |

Xvfb will not do: it has one output, and GTK ignores a monitor without one.

## What happens

Every round shuffles all of the events and goes through them: operating it in
the program, in a browser, and in turns; phones, a crowd and a console coming
and going; one monitor unplugged, all but one, and a loose cable; connections
cut, refused, silent, silent and then dead, slow, and broken in the middle of a
message; sharing switched off and on; the helper killed; the presentation ended
and begun again; and several of these at once. The presentation is operated
during each of them.

The operator presses again once the program's windows show the last press, and
so does the browser it was made in. Nobody else is waited for.

## What has to hold

Where the presentation should be is counted by the test itself
([`service.js`](../../tests/stress/service.js)), from the buttons it pressed.
The surfaces are compared with that and not with one another, which makes a
difference: when a press is lost, everybody agrees — on the wrong slide.

After every event, within 10 seconds, or 25 after the network was disturbed,
and still a moment later:

- the program stands on that slide, with that black screen;
- both projections show its words, and the console its number;
- so do every phone, console and listener;
- the program sees the monitors that are plugged in, and has all its windows;
- it counts as many consoles as there are.

And also: "apply now" puts every window exactly on a screen that exists; no
listener is ever told an older revision after a newer one on one connection;
nothing panics; and when everybody has left, the helper holds no connections.
The memory of both processes and the number of web processes are reported but
not judged.

## When it fails

The message names every surface that was wrong, and the seed. Beside the
journal of what was pressed and disturbed lie the program's output and pictures
of the browsers, in `test-results/stress/`. The seed repeats the events and
presses in their order. It does not repeat the timing of threads, processes and
sockets, so a race may need several runs with it.

## What it found

Five defects on its first day, all of them still open. The test knows the first
four: it puts them right the way a person would, counts them and reports them,
so that they do not hide whatever comes next. When one is fixed, take its
exception (`knownDefect`) out of `stress.spec.js`.

1. **A press is lost.** Everybody agrees afterwards, on the slide before. Four
   presses of "next" without a pause ended on the wrong slide in 9 of 24
   bursts. The test therefore waits for each press to show, but on a busy
   machine one is lost now and then even so: 9 of 1830 with three runs at once. It presses again when nothing has
   moved for four seconds, and fails when more than one in twenty is lost.
   `CANTARA_STRESS_HASTY=1` does not wait, and shows it at once.

   The cause is `use_kept_in_step`, whose two directions are two effects. A page
   takes a slide over from the shared presentation, and its other effect, which
   that sets off, runs later and writes the slide back as if it had been changed
   here. When somebody has pressed in between, the older slide overwrites the
   newer one. From a trace of both, on a busy machine:

   ```text
   …532939  page 4 takes 6 from the shared presentation
   …533008  page 4 gives 6 back, over 18, which had come in between
   ```

2. **A console that breaks off while it is loading stays dead.** The script
   that loads the page again is at the end of a page of 260 KB. When the
   connection breaks before it, there is nothing left that would try.
3. **A projection can be left on the wrong screen.** When a screen goes, the
   window manager moves its window to another. When it comes back, the program
   goes by the screen it *put* the window on (`live_windows`), finds everything
   in order, and "apply now" does nothing. Starting the presentation anew helps.
4. **The start button does nothing.** After a presentation has ended, about one
   new start in thirty opens no window. Pressing it again helped in five cases
   out of five, but only the third time. The cause is not known.
5. **Every closed window leaves a process behind.** WebKit's network process of
   a window goes on running when the window has closed, so a presentation with
   three windows leaves three, until Cantara is closed. The test only counts
   them (`processes` in its summary). Seen on Linux.

## What it does not cover

- **Windows, macOS and Wayland.** Monitors go and come differently there.
- **Two operators at the same moment.** A console sends where it stands and not
  what was pressed, so one of the two wins, by design.
- **A connection that dies without either end hearing of it.** The proxy always
  ends it eventually. A viewer's page has no way of noticing on its own.
- **The sharing through a Cantara server**, and the team view.
- **What it looks like.** A build without `dx` has no stylesheets in its
  windows; words and geometry are checked, not the picture.
