#!/usr/bin/env python3
"""Shares from Cantara on a running emulator and watches from outside.

    packaging/scripts/test-android-sharing.py <cantara.apk> <output dir>

Goes through the first start like somebody would, throws the switch that
shares the presentation in the local network, and checks what has kept viewers
from a presentation before:

* the address shown is the one in the wi-fi, not that of the mobile network,
* the server goes on answering with another app in front and the screen dark,
* switched off and on again, it is at the same address.

Leaves a screenshot, the UI tree and the log in the output dir.
"""

import re
import subprocess
import sys
import time
import urllib.request
import xml.etree.ElementTree as ElementTree
from pathlib import Path

PACKAGE = "app.cantara.Cantara"
PORT = 8420
FORWARDED = 18420
# Android freezes an app a few seconds after it has left the screen.
IN_THE_BACKGROUND = 60


def adb(*arguments, check=True):
    done = subprocess.run(["adb", *arguments], capture_output=True, timeout=120)
    if check and done.returncode != 0:
        raise RuntimeError(f"adb {' '.join(arguments)}: {done.stderr.decode()}")
    return done.stdout.decode(errors="replace")


def on_screen():
    """Every element with a text and a place on the screen."""
    adb("shell", "uiautomator", "dump", "/sdcard/ui.xml", check=False)
    tree = adb("shell", "cat", "/sdcard/ui.xml", check=False)
    try:
        root = ElementTree.fromstring(tree)
    except ElementTree.ParseError:
        return []
    found = []
    for node in root.iter("node"):
        text = (node.get("text") or node.get("content-desc") or "").strip()
        left, top, right, bottom = map(int, re.findall(r"-?\d+", node.get("bounds")))
        if text and right - left > 4 and bottom - top > 4:
            found.append((text, (left + right) // 2, (top + bottom) // 2))
    return found


def size():
    return tuple(map(int, re.findall(r"(\d+)x(\d+)", adb("shell", "wm", "size"))[-1]))


def dismiss_foreign_dialog(elements):
    """A slow emulator reports its own launcher as not responding, over
    whatever is on the screen. Not so if it is Cantara that is reported."""
    titles = [text for text, _, _ in elements if "isn't responding" in text]
    if not titles or any(name in titles[0] for name in ("Cantara", "Dioxus")):
        return
    for text, x, y in elements:
        if text == "Wait":
            print(f"dismissed: {titles[0]}")
            adb("shell", "input", "tap", str(x), str(y))


def wait_for(wanted, seconds=60, between=lambda: None):
    """Waits until an element's text is `wanted`, and says where it is."""
    width, height = size()
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        elements = on_screen()
        dismiss_foreign_dialog(elements)
        for text, x, y in elements:
            if re.fullmatch(wanted, text) and 0 < x < width and 0 < y < height:
                return text, x, y
        between()
        time.sleep(1)
    texts = sorted({text for text, _, _ in on_screen()})
    raise RuntimeError(f"“{wanted}” is not on the screen. There is: {texts}")


def tap(wanted, seconds=60, between=lambda: None):
    _, x, y = wait_for(wanted, seconds, between)
    adb("shell", "input", "tap", str(x), str(y))
    print(f"tapped “{wanted}”")
    time.sleep(1)


def swipe(from_x, from_y, to_x, to_y):
    width, height = size()
    points = (from_x * width, from_y * height, to_x * width, to_y * height)
    adb("shell", "input", "swipe", *(str(int(point)) for point in points), "300")


def scroll_down():
    swipe(0.5, 0.7, 0.5, 0.35)


def answers():
    """Whether a viewer gets an answer now. A frozen app accepts the
    connection and never says anything."""
    try:
        address = f"http://127.0.0.1:{FORWARDED}/state"
        with urllib.request.urlopen(address, timeout=5) as answer:
            return answer.status == 200
    except OSError:
        return False


def wait_until(condition, what, seconds=30):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if condition():
            print(f"ok: {what}")
            return
        time.sleep(1)
    raise RuntimeError(f"not so: {what}")


def shown_address():
    text, _, _ = wait_for(r"http://\S+.*", 30, between=scroll_down)
    return text.split()[0]


def test(apk):
    adb("wait-for-device")
    adb("install", "-r", apk)
    # Access to the songs is asked for on a page of Android's own, and nothing
    # here is about it.
    adb("shell", "appops", "set", PACKAGE, "MANAGE_EXTERNAL_STORAGE", "allow")
    adb("logcat", "-c")
    adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    adb("shell", "wm", "dismiss-keyguard")
    adb("shell", "am", "start", "-W", "-n", f"{PACKAGE}/dev.dioxus.main.MainActivity")

    # The first start, without choosing a folder.
    tap("Next", 120)
    tap("Choose a folder")
    tap("Cancel", between=scroll_down)
    tap("Next")
    tap("Next")

    # The options are the last of three panels, and sharing is at their end.
    tap("Section 3")
    tap("Show and control on other devices", 60, between=scroll_down)
    tap("For watching", 60, between=scroll_down)

    adb("forward", f"tcp:{FORWARDED}", f"tcp:{PORT}")
    wait_until(answers, "the presentation is shared")

    address = shown_address()
    print(f"shown: {address}")
    wifi = re.search(r"inet ([\d.]+)", adb("shell", "ip", "-4", "addr", "show", "wlan0"))
    if wifi is None:
        raise RuntimeError("the emulator has no wi-fi to test with")
    if address != f"http://{wifi[1]}:{PORT}":
        raise RuntimeError(f"the wi-fi is at {wifi[1]}, but {address} is shown")
    print("ok: the address is the one in the wi-fi")

    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(5)
    adb("shell", "input", "keyevent", "KEYCODE_SLEEP")
    end = time.monotonic() + IN_THE_BACKGROUND
    while time.monotonic() < end:
        if not answers():
            raise RuntimeError("no answer while Cantara was in the background")
        time.sleep(5)
    print(f"ok: it answered for {IN_THE_BACKGROUND}s in the background")

    adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    adb("shell", "wm", "dismiss-keyguard")
    adb("shell", "am", "start", "-W", "-n", f"{PACKAGE}/dev.dioxus.main.MainActivity")
    tap("For watching")
    wait_until(lambda: not answers(), "switched off, nothing is shared")
    tap("For watching")
    wait_until(answers, "switched on again, it is at the same port")
    if shown_address() != address:
        raise RuntimeError(f"the address was {address} and is {shown_address()}")
    print("ok: and at the same address")


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    try:
        test(sys.argv[1])
    except (RuntimeError, subprocess.TimeoutExpired) as problem:
        print(f"::error::{problem}")
        sys.exit(1)
    finally:
        picture = subprocess.run(
            ["adb", "exec-out", "screencap", "-p"], capture_output=True, check=False
        )
        (out / "screenshot.png").write_bytes(picture.stdout)
        (out / "ui.xml").write_text(adb("shell", "cat", "/sdcard/ui.xml", check=False))
        (out / "services.txt").write_text(
            adb("shell", "dumpsys", "activity", "services", PACKAGE, check=False)
        )
        (out / "logcat.txt").write_text(adb("logcat", "-d", check=False))


if __name__ == "__main__":
    main()
