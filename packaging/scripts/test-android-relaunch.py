#!/usr/bin/env python3
"""Changes the system while Cantara is open, on a running emulator.

    packaging/scripts/test-android-relaunch.py <cantara.apk> <output dir>

Android builds an activity anew when something changes that the activity does
not say it handles, and Cantara's page was gone after that. Two changes:

* light to dark and back,
* the colours of the system, as with another wallpaper. No emulator does this
  by itself at a time one could rely on, so an overlay does it here, which
  needs `adb root`.

After each, Cantara's page has to be on the screen, in the same process: a
presentation that is running must not end because of the wallpaper.
"""

import re
import subprocess
import sys
import time
from pathlib import Path

PACKAGE = "app.cantara.Cantara"
PAGE_STATE = Path(__file__).with_name("android-page-state.py")
# ActivityInfo.CONFIG_ASSETS_PATHS
COLOURS = 0x80000000
# Not in the shared storage, where Android's file picker would show it.
DUMP = "/data/local/tmp/cantara-ui.xml"
OVERLAY = "com.android.shell:CantaraTest"


def adb(*arguments, check=True):
    done = subprocess.run(["adb", *arguments], capture_output=True, timeout=120)
    if check and done.returncode != 0:
        raise RuntimeError(f"adb {' '.join(arguments)}: {done.stderr.decode()}")
    return done.stdout.decode(errors="replace")


def process():
    return adb("shell", "pidof", PACKAGE, check=False).strip()


def events():
    return adb("logcat", "-b", "events", "-d", check=False).splitlines()


def relaunches():
    return [line for line in events() if re.search(rf"wm_\w*relaunch\w*:.*{PACKAGE}", line)]


def colours_changed():
    """Whether Android has told of other colours since the log was cleared."""
    for line in events():
        found = re.search(r"configuration_changed\s*: \[?(-?\d+)", line)
        if found and int(found[1]) & COLOURS:
            return True
    return any(f"{COLOURS:x}" in line for line in relaunches())


def page(out):
    tree = out / "ui.xml"
    # An old tree would be taken for what is there now.
    adb("shell", "rm", "-f", DUMP, check=False)
    adb("shell", f"uiautomator dump {DUMP} 2>&1", check=False)
    tree.write_text(adb("shell", "cat", DUMP, check=False))
    said = subprocess.run(
        [sys.executable, str(PAGE_STATE), str(tree), PACKAGE],
        capture_output=True, text=True, check=True,
    )
    return said.stdout.split()


def wait_for_page(out, when, seconds=90):
    end = time.monotonic() + seconds
    while True:
        state, *place = page(out)
        if state == "drawn":
            print(f"ok: the page is there {when}")
            return
        if state == "wait":
            adb("shell", "input", "tap", *place)
        if time.monotonic() > end:
            raise RuntimeError(f"no page {when}: {state}, process {process() or 'gone'}")
        time.sleep(2)


def clear_log():
    adb("logcat", "-c")
    adb("logcat", "-b", "events", "-c", check=False)


def change_night(out, night):
    before = process()
    clear_log()
    adb("shell", "cmd", "uimode", "night", night)
    time.sleep(10)
    when = f"with the dark mode {'on' if night == 'yes' else 'off'}"
    wait_for_page(out, when)
    if process() != before or relaunches():
        raise RuntimeError(f"Cantara was started again {when}: {relaunches()}")
    print("ok: and Cantara was not started again")


def change_colours(out, action):
    before = process()
    clear_log()
    adb("shell", "cmd", "overlay", action, "--user", "0", OVERLAY)
    end = time.monotonic() + 30
    while not colours_changed():
        if time.monotonic() > end:
            raise RuntimeError("Android did not tell of other colours, so nothing was tested")
        time.sleep(1)
    # Long enough for the old page to be gone if it goes.
    time.sleep(15)
    wait_for_page(out, "with other colours")
    if process() != before or relaunches():
        raise RuntimeError(f"Cantara was started again with other colours: {relaunches()}")
    print("ok: and Cantara was not started again")


def test(apk, out):
    adb("wait-for-device")
    adb("root")
    adb("wait-for-device")
    adb("install", "-r", apk)
    adb("shell", "settings", "put", "global", "hide_error_dialogs", "1")
    adb("shell", "cmd", "uimode", "night", "no")
    adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    adb("shell", "wm", "dismiss-keyguard")
    # The type 0x1c is a colour with its transparency.
    adb("shell", "cmd", "overlay", "fabricate", "--target", "android", "--name", "CantaraTest",
        "android:color/system_accent1_500", "0x1c", "0xffaa3300")
    adb("shell", "am", "start", "-W", "-n", f"{PACKAGE}/dev.dioxus.main.MainActivity")
    wait_for_page(out, "after the start")
    # What a system that has just started still changes is over by then.
    time.sleep(20)
    wait_for_page(out, "a little later")

    change_night(out, "yes")
    change_night(out, "no")
    change_colours(out, "enable")
    change_colours(out, "disable")


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    try:
        test(sys.argv[1], out)
    except (RuntimeError, subprocess.SubprocessError) as problem:
        print(f"::error::{problem}")
        wanted = re.compile(rf"configuration_changed|wm_.*{PACKAGE}|am_(proc|kill).*{PACKAGE}")
        print("\n".join([line for line in events() if wanted.search(line)][-60:]))
        sys.exit(1)
    finally:
        log = adb("logcat", "-b", "main,system,crash,events", "-d", check=False)
        (out / "logcat.txt").write_text(log)
        picture = subprocess.run(
            ["adb", "exec-out", "screencap", "-p"], capture_output=True, check=False
        )
        (out / "screenshot.png").write_bytes(picture.stdout)


if __name__ == "__main__":
    main()
