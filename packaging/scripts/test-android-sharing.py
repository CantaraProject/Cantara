#!/usr/bin/env python3
"""Shares from Cantara on a running emulator and watches from outside.

    packaging/scripts/test-android-sharing.py <cantara.apk> <output dir>

Goes through the first start like somebody would, throws the switch that
shares the presentation in the local network, and checks what has kept viewers
from a presentation before:

* the address shown is the one in the wi-fi, not that of the mobile network,
* the server goes on answering with another app in front and the screen dark,
* switched off and on again, it is at the same address,
* the presenter console opens at `/console` and is drawn, with the app's own
  window still working afterwards.

Leaves a screenshot, the UI tree and the log in the output dir.
"""

import re
import socket
import subprocess
import sys
import time
import urllib.error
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
    # An old tree would be taken for what is there now.
    adb("shell", "rm", "-f", "/sdcard/ui.xml", check=False)
    said = adb("shell", "uiautomator dump /sdcard/ui.xml 2>&1", check=False)
    tree = adb("shell", "cat", "/sdcard/ui.xml", check=False)
    try:
        root = ElementTree.fromstring(tree)
    except ElementTree.ParseError:
        # Not an empty screen: Android did not say what is on it.
        on_screen.failure = " ".join(said.split())[:200] or "uiautomator said nothing"
        return []
    on_screen.failure = None
    found = []
    for node in root.iter("node"):
        text = (node.get("text") or node.get("content-desc") or "").strip()
        left, top, right, bottom = map(int, re.findall(r"-?\d+", node.get("bounds")))
        if text and right - left > 4 and bottom - top > 4:
            found.append((text, (left + right) // 2, (top + bottom) // 2))
    return found


on_screen.failure = None


def size():
    return tuple(map(int, re.findall(r"(\d+)x(\d+)", adb("shell", "wm", "size"))[-1]))


def dismiss_foreign_dialog(elements):
    """A slow emulator reports its own launcher as not responding, over
    whatever is on the screen. Not so if it is Cantara that is reported.

    Says whether there was one."""
    titles = [text for text, _, _ in elements if "isn't responding" in text]
    if not titles or any(name in titles[0] for name in ("Cantara", "Dioxus")):
        return False
    for text, x, y in elements:
        if text == "Wait":
            print(f"dismissed: {titles[0]}")
            adb("shell", "input", "tap", str(x), str(y))
            return True
    return False


def wait_for(wanted, seconds=60, between=lambda: None, above=1.0):
    """Waits until an element's text is `wanted`, and says where it is.

    `above` is the part of the screen it has to be in, from the top. What has
    scrolled behind the bar at the bottom is reported as if it were in view,
    and a tap there goes to the bar."""
    width, height = size()
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        elements = on_screen()
        dismiss_foreign_dialog(elements)
        for text, x, y in elements:
            if re.fullmatch(wanted, text) and 0 < x < width and 0 < y < height * above:
                return text, x, y
        between()
        time.sleep(1)
    texts = sorted({text for text, _, _ in on_screen()})
    there = f"There is: {texts}"
    if on_screen.failure:
        there = f"Android does not say what is: {on_screen.failure}"
    process = adb("shell", "pidof", PACKAGE, check=False).strip() or "gone"
    raise RuntimeError(f"“{wanted}” is not on the screen. {there}. Process: {process}")


def tap(wanted, seconds=60, between=lambda: None, above=1.0):
    _, x, y = wait_for(wanted, seconds, between, above)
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


def wifi_is_in_use():
    """Whether Android sends what goes to the internet over the wi-fi."""
    # Reserved for documentation, and nothing is sent to it.
    route = adb("shell", "ip", "route", "get", "203.0.113.1", check=False)
    return re.search(r"\bdev wlan0\b", route) is not None


def bring_up_wifi():
    """Waits for the wi-fi, and switches it off and on if it does not come.

    That is the emulator's own doing and happens before Cantara is started, so
    a second try hides nothing about Cantara."""
    for attempt in range(3):
        try:
            wait_until(wifi_is_in_use, "the wi-fi is in use", 60)
            return
        except RuntimeError:
            if attempt == 2:
                route = adb("shell", "ip", "route", "get", "203.0.113.1", check=False)
                raise RuntimeError(
                    "the emulator's wi-fi did not come up, Cantara was not started. "
                    f"Route: {' '.join(route.split()) or 'none'}"
                ) from None
        print("the wi-fi is not in use, switching it off and on")
        adb("shell", "svc", "wifi", "disable", check=False)
        time.sleep(3)
        adb("shell", "svc", "wifi", "enable", check=False)


def console_status():
    try:
        address = f"http://127.0.0.1:{FORWARDED}/console"
        with urllib.request.urlopen(address, timeout=5) as answer:
            return answer.status
    except urllib.error.HTTPError as refused:
        return refused.code
    except OSError:
        return None


def switch_console(status):
    """Taps the console's switch until `/console` answers with `status`.

    Again only if a foreign dialog was in front, which takes the tap. A tap
    that reaches Cantara has to work the first time."""
    for _ in range(4):
        tap(r"For controlling \(console\)", 60, between=scroll_down, above=0.8)
        end = time.monotonic() + 30
        while time.monotonic() < end:
            if console_status() == status:
                print(f"ok: the console answers with {status}")
                return
            time.sleep(1)
        if not dismiss_foreign_dialog(on_screen()):
            break
        time.sleep(2)
        if console_status() == status:
            return
    raise RuntimeError(f"not so: the console answers with {status}")


def console_draws():
    """Whether the console sends its page over its socket. By hand, because
    Python brings no client for it: the server's first frame is enough."""
    with socket.create_connection(("127.0.0.1", FORWARDED), timeout=20) as connection:
        connection.sendall(
            b"GET /console/ws HTTP/1.1\r\n"
            b"Host: 127.0.0.1\r\n"
            b"Upgrade: websocket\r\n"
            b"Connection: Upgrade\r\n"
            b"Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
            b"Sec-WebSocket-Version: 13\r\n\r\n"
        )
        received = b""
        while len(received.partition(b"\r\n\r\n")[2]) < 100:
            piece = connection.recv(4096)
            if not piece:
                return False
            received += piece
        return received.startswith(b"HTTP/1.1 101")


def say_what_is_there():
    """Into the log of the run, where it can be read without the artifact."""
    print(f"process: {adb('shell', 'pidof', PACKAGE, check=False).strip() or 'gone'}")
    print(f"screen: {size()}, console: {console_status()}")
    elements = on_screen()
    if dismiss_foreign_dialog(elements):
        time.sleep(2)
        elements = on_screen()
    for text, x, y in elements:
        print(f"  {x:5} {y:5} {text[:80]}")
    trouble = re.compile(r"panicked|FATAL|Fatal signal|Abort message", re.I)
    lines = adb("logcat", "-d", check=False).splitlines()
    print("\n".join([line for line in lines if trouble.search(line)][-40:]))


def shown_address():
    text, _, _ = wait_for(r"http://\S+.*", 30, between=scroll_down)
    return text.split()[0]


def test(apk):
    adb("wait-for-device")
    adb("install", "-r", apk)
    # Access to the songs is asked for on a page of Android's own, and nothing
    # here is about it.
    adb("shell", "appops", "set", PACKAGE, "MANAGE_EXTERNAL_STORAGE", "allow")
    # The launcher of a slow emulator is reported as not responding again and
    # again, and each dialog takes the tap meant for Cantara. Android reads the
    # setting when the configuration changes, hence the dark mode on and off.
    adb("shell", "settings", "put", "global", "hide_error_dialogs", "1")
    adb("shell", "cmd", "uimode", "night", "yes", check=False)
    adb("shell", "cmd", "uimode", "night", "no", check=False)
    # Of several networks Cantara shows the one with internet first. The
    # emulator's mobile network is called `eth0` like a cable, and is that one
    # until the wi-fi is up.
    bring_up_wifi()
    adb("logcat", "-c")
    adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    adb("shell", "wm", "dismiss-keyguard")
    adb("shell", "am", "start", "-W", "-n", f"{PACKAGE}/dev.dioxus.main.MainActivity")

    # The first start, without choosing a folder.
    tap("Next", 120)
    tap("Choose a folder")
    tap("Cancel", between=scroll_down)
    tap("Next")
    # The public song repositories, and the last page.
    tap("Next")
    tap("Next")

    # The options are the last of three panels, and sharing is at their end.
    tap("Section 3")
    tap("Show and control on other devices", 60, between=scroll_down, above=0.8)
    tap("For watching", 60, between=scroll_down, above=0.8)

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

    if console_status() != 404:
        raise RuntimeError("the console is there without having been switched on")
    switch_console(200)
    if not console_draws():
        raise RuntimeError("the console was not drawn")
    print("ok: the console is drawn")
    # The window and the console share a process. This tap is an event of the
    # window, which the console's own way to read events would abort on.
    switch_console(404)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    try:
        test(sys.argv[1])
    except (RuntimeError, subprocess.TimeoutExpired) as problem:
        print(f"::error::{problem}")
        say_what_is_there()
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
