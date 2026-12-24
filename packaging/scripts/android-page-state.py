#!/usr/bin/env python3
"""Says what a UI tree of an Android device shows of an app's page.

    packaging/scripts/android-page-state.py <ui.xml> <package>

Prints one of:

* `drawn`: there is text in the app's web view,
* `blank`: the web view is there, with nothing in it,
* `wait <x> <y>`: another app's "isn't responding" dialog is in front, and its
  "Wait" button is at that place,
* `none`: no web view of the app.
"""

import re
import sys
import xml.etree.ElementTree as ElementTree

WEB_VIEW = "android.webkit.WebView"


def text(node):
    return (node.get("text") or node.get("content-desc") or "").strip()


def state(tree, package):
    nodes = list(tree.iter("node"))
    web_views = [
        node
        for node in nodes
        if node.get("class") == WEB_VIEW and node.get("package") == package
    ]
    # A web view's own text is the title of the page, which a blank one has
    # too. It is often a web view within a web view, hence the class.
    for web_view in web_views:
        if any(node.get("class") != WEB_VIEW and text(node) for node in web_view.iter("node")):
            return "drawn"
    if web_views:
        return "blank"
    titles = [text(node) for node in nodes if "isn't responding" in text(node)]
    if titles and not any(name in titles[0] for name in ("Cantara", "Dioxus")):
        for node in nodes:
            if text(node) == "Wait":
                left, top, right, bottom = map(int, re.findall(r"-?\d+", node.get("bounds")))
                return f"wait {(left + right) // 2} {(top + bottom) // 2}"
    return "none"


if __name__ == "__main__":
    try:
        print(state(ElementTree.parse(sys.argv[1]), sys.argv[2]))
    except (OSError, ElementTree.ParseError):
        print("none")
