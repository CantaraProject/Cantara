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

It runs on Linux, Windows and macOS, and on Android in an emulator. It needs a
build with `--features test-harness` (the npm script makes one) and Playwright's
Chromium, and leaves the settings of whoever runs it alone. What it takes to
have three monitors is different everywhere:

- **Linux:** `sudo apt install xserver-xorg-core xserver-xorg-video-dummy
  openbox x11-utils x11-xserver-utils`. No display is needed: it starts its own,
  on a free number.
- **Windows:** two virtual monitors, which
  [`install-monitors.ps1`](../../tests/stress/install-monitors.ps1) installs. It
  is a display driver and wants an administrator, so it is made for a machine
  that is thrown away.
- **macOS:** the compiler of the command line tools. The monitors belong to the
  test and go with it.
- **Android:** an emulator that is running and allows `adb root`, and the app:

  ```sh
  ANDROID_ABIS=x86_64 ANDROID_FEATURES=test-harness \
    packaging/scripts/build-android-apk.sh out/cantara.apk
  CANTARA_STRESS_APK=out/cantara.apk npx playwright test -c playwright.stress.config.js
  ```

| Variable | Default | |
| --- | --- | --- |
| `CANTARA_STRESS_MINUTES` | 1 | how long; a whole round is always made |
| `CANTARA_STRESS_SEED` | the time | which run |
| `CANTARA_STRESS_XORG` | `/usr/lib/xorg/Xorg` | the X server, on Linux |
| `CANTARA_STRESS_APK` | none | the app to run on the emulator, instead of the program |

In CI it runs every night for 20 minutes on each of the four, and by hand with a length and a seed
(`.github/workflows/stress.yml`). A pull request that changes the test itself
gets one round. Others do not: a run that is long enough to be worth anything is
too long for that.

## What is real

| | |
| --- | --- |
| The program | `App` itself, two projection windows and the console ([`stress.rs`](../../src/logic/stress.rs)) |
| The monitors | Outputs of an X server with the dummy driver, switched off and on with `xrandr`; GTK and the program see monitors go and come ([`display-linux.js`](../../tests/stress/display-linux.js)) |
| … on Windows | Two of the Virtual Display Driver, attached to the desktop and detached ([`monitors.ps1`](../../tests/stress/monitors.ps1)) |
| … on macOS | Two virtual displays of the window server ([`monitors.m`](../../tests/stress/monitors.m)) |
| … on Android | One screen, which turns, goes dark, and is taken by another app ([`emulator.js`](../../tests/stress/emulator.js)) |
| The network | The helper process, which is a thread of the app on Android, reached through a TCP proxy that breaks things ([`network.js`](../../tests/stress/network.js)) |
| The clients | Chromium on the two stream addresses and on the console, and up to forty bare event streams ([`clients.js`](../../tests/stress/clients.js)) |

Xvfb will not do: it has one output, and GTK ignores a monitor without one.

## What happens

Every round shuffles all of the events and goes through them: operating it in
the program, in a browser, and in turns; phones, a crowd and a console coming
and going; one monitor unplugged, all but one, and a loose cable; connections
cut, refused, silent, silent and then dead, slow, and broken in the middle of a
message; sharing switched off and on; the helper killed; the presentation ended
and begun again, also while it is still opening; and several of these at once. The presentation is operated
during each of them.

A phone has no monitors to unplug and no helper to kill. There it is turned,
left for another app, put to sleep, and taken off the wi-fi. While it is out of
sight only the browsers are compared: the room must not notice.

The operator does not wait for a press to show before the next one, and often
presses again at once.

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
nothing panics; and when everybody has left, the helper holds no connections
and no process of a closed window is left. The memory of both processes is
reported but not judged.

One thing is put right for the browsers, and counted in the summary
(`reloadedByHand`): a page of which not even the first packet arrived is loaded
again, as a person would.

## When it fails

The message names every surface that was wrong, and the seed. Beside the
journal of what was pressed and disturbed lie the program's output and pictures
of the browsers, in `test-results/stress/`. The seed repeats the events and
presses in their order. It does not repeat the timing of threads, processes and
sockets, so a race may need several runs with it.

## What it found

Five defects on its first day. All of them are fixed.

1. **A press was lost.** Everybody agreed afterwards, on the slide
   before: four presses of "next" without a pause ended on the wrong slide in 9
   of 24 bursts, and on a busy machine 9 presses of 1830 were lost although
   each was waited for.

   A page took a slide over from the shared presentation, and the effect that
   this set off ran later and wrote the slide back as if it had been changed
   here, over a newer one. From a trace, in milliseconds:

   ```text
   …532939  page 4 takes 6 from the shared presentation
   …533008  page 4 gives 6 back, over 18, which had come in between
   ```

   Pages now remember what they last had in common with the shared presentation
   and give only what was changed in them ([`in_step.rs`](../../src/logic/in_step.rs)).
   A console in a browser could lose a press in the same way to an answer that
   was still on its way; its changes are numbered now, and it passes over what
   the program said before it had heard the last one. Of 1776 presses made
   without waiting, in three runs at once, none was lost.
2. **A console that broke off while it was loading stayed dead**, and so did
   the page on a phone. What would have loaded it again was at the end of the
   page. Now a few lines at its very beginning notice that the end is missing
   ([`whole_page.js`](../../assets/whole_page.js)). Only a page that breaks off
   within its first packet still has to be reloaded by hand.
3. **A projection could be left on the wrong screen.** When a screen goes, the
   window manager moves its window to another. When it came back, the program
   went by the screen it had *put* the window on, found everything in order, and
   "apply now" did nothing. Now it asks the window where it is
   ([`live_windows.rs`](../../src/logic/live_windows.rs)).
4. **The start button did nothing**, after about one presentation in thirty.
   That one had ended before any of its windows had said that it was there, and
   the start went on waiting for them for 15 seconds, in which it took no other.
   Now the last window to close ends the wait. A window could also go on
   without saying it, because the first thing a new window is asked is sometimes
   lost; it is asked again now ([`window_edits.rs`](../../src/logic/window_edits.rs)).
5. **Every closed window left a process behind** on Linux, WebKit's network
   process. A handler that wry connects to the web view also holds it, so it was
   never freed. Cantara disconnects the handler when a window has closed
   ([`web_view_release.rs`](../../src/logic/web_view_release.rs)).

Six more when it came to the other systems, fixed as well.

6. **On a Mac the projections opened on the operator's screen**, and "apply now"
   took them out of full screen instead of moving them. Full screen is an
   animation there, and what a window is asked meanwhile is lost. Projections
   now fill the screen as a window without a frame, which is so at once
   ([`whole_screen.rs`](../../src/logic/whole_screen.rs)). F11 leaves it as
   before.
7. **The console took the whole app down on an Android whose web view had not
   been updated.** Chromium 113 and 116 crash over the arc tangent of a length
   in container units, with which the preview finds its scale; 120 and 126
   survive it and draw the preview at the wrong size. The same went for the
   console in any browser that old
   ([`presenter_console.css`](../../assets/presenter_console.css)).
8. **Moving a window between screens of different density** would have missed on
   a Mac: the place was worked out with the scale of the screen it was leaving.
   Found by reading, not by the test, whose monitors all have the same.

9. **"Apply now" did not always last on Windows.** After eight minutes, a
   projection that had been sent to the one screen left was on the operator's
   instead. Windows itself puts windows back to where they were when the same
   screens were last connected, and seems to have done so a moment after
   Cantara. It is looked now whether a window has stayed where it was put, and
   if not it is put there again
   ([`live_windows.rs`](../../src/logic/live_windows.rs)).

10. **A desktop portal that does not answer held up the start.** On Linux, tao
    asks the portal for the theme of every new window and waits up to five
    seconds, during which the whole program stands still: with three windows,
    a presentation took 16 seconds to open. The windows are given the theme the
    program already has
    ([`window_host.rs`](../../src/components/window_host.rs)).

11. **On a Mac, a projection filled only part of the screen that was left.**
    When a monitor is unplugged, macOS takes the window to another one and
    leaves it as large as it was. Cantara found it on the right screen and did
    not offer "apply now". A window that no longer fills its screen now counts
    as not being there.

## What it does not cover

- **Wayland, iPhones and a phone that is not an emulator.** Batteries make
  makers of phones do things to apps that no emulator does.
- **The desktop's own ways with a monitor.** On Windows it is detached as in the
  display settings, which is what a pulled cable comes to for a program.
- **Two operators at the same moment.** A console sends where it stands and not
  what was pressed, so one of the two wins, by design.
- **A connection that dies without either end hearing of it.** The proxy always
  ends it eventually. A viewer's page has no way of noticing on its own.
- **The sharing through a Cantara server**, and the team view.
- **What it looks like.** A build without `dx` has no stylesheets in its
  windows; words and geometry are checked, not the picture.
