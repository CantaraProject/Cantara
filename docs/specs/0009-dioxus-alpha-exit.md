# 0009 — Leaving the Dioxus alpha

Status: **plan.** Cantara builds on a pre-release of Dioxus. This says what
ties it there, what has to happen before it can move to a release, and how to
make the move without losing anything the alpha made work.

## Where Cantara stands

Cantara moved to Dioxus `0.8.0-alpha.3` in October 2026, for what 0.8 changed
about windows: every window is a component in one `VirtualDom`. That is what
lets the presentation window, the presenter console and a remote console share
the running presentation through one signal. See
[`window_host`](../../src/components/window_host.rs). It has been on
`0.8.0-alpha.4` since December 2026, which on 23 December 2026 was still the
newest version there is: no release of 0.8, and no candidate for one.

What is pinned to the alpha:

| What | Where | Pinned to |
|---|---|---|
| `dioxus` | `Cargo.toml` | `=0.8.0-alpha.4` |
| `dioxus-ssr` (network stream) | `Cargo.toml` | `=0.8.0-alpha.4` |
| `dioxus-liveview` (remote console) | `Cargo.toml` | `=0.8.0-alpha.4` |
| `dioxus-vdom`, a copy with one change (see below) | `vendor/dioxus-vdom`, `[patch.crates-io]` in `Cargo.toml` | `0.8.0-alpha.4` |
| `dx`, the build tool | `DIOXUS_CLI_VERSION` in `.github/workflows/*.yml`, the README, the `Dockerfile` | `0.8.0-alpha.4` |

The `=` pins are deliberate. An alpha is allowed to break its API between
pre-releases, and Cargo does not treat the next one as a breaking release.
`alpha.4` did break it: `dioxus::dioxus_core` became `dioxus::dioxus_vdom`, and
the desktop crate stopped switching on every format of the `image` crate, which
Cantara had been relying on without saying so. Without the pin, `cargo update`
could move Cantara to an alpha nobody has tried.

Two crates were vendored at first, because their releases only accept Dioxus
0.7, and neither is needed any more:

- `dioxus-motion`: the route transition is a CSS animation (see
  [`route_transitions`](../../src/components/route_transitions.rs)).
- `dioxus-free-icons`: the 29 Font Awesome icons Cantara draws are in
  [`icons`](../../src/components/icons.rs).

## What the alpha made Cantara do

Workarounds a release may make unnecessary. Each one is written up beside the
code it concerns.

1. **Each window puts its own stylesheets into its head.**
   `document::Link` and `document::Script` remember what they have inserted
   for the whole `VirtualDom`, not per window. A second window then came up
   without the stylesheet the main window had already loaded.
   `head_for_this_window` in
   [`window_host`](../../src/components/window_host.rs) asks the window's own
   document instead.
   Still needed with `alpha.4`, where `dioxus-document` only follows the renamed crate.
   *Check with a release:* open a view window and the console as a window of
   its own, and see that both are styled with that function removed.
2. **Canvas ids hash `ScopeId`.** `ScopeId` keeps its number private since
   0.8. The notation and PDF canvases hash it instead. See
   [`notation`](../../src/components/presentation_components/notation.rs).
   This is not a workaround to remove; it only has to keep compiling.
3. **The asset handler is registered per window.** See
   `video_host::VideoAssetHost`. This is how wry works, not a Dioxus defect,
   and it stays.
4. **`dioxus-vdom` is a copy of our own**, in
   [`vendor/dioxus-vdom`](../../vendor/dioxus-vdom). `alpha.4` panics when a
   part of a page disappears (an `if` or a `for`, say) and a component right
   after it is built differently in the same step. Unticking the first of two
   translations of the Bible was enough to end the program. Looking for the
   element to draw after, it goes through the parent's old content, but asks
   mounts that hold the new content already. The change is a single one, in
   `dynamic_node_edge_element` of `src/diff/node.rs` and marked `Cantara:`
   there: each child is looked at as its mount knows it. Only the tests, the
   benchmarks and their dependencies were left out of the copy.
   About forty places in Cantara are written in a way that can run into this,
   which is why it is mended in Dioxus rather than in each of them. On
   1 January 2027 the main branch of Dioxus still had the defect.
   *Check with a release:* remove `vendor/dioxus-vdom` and
   `[patch.crates-io]`, and run `cargo test --test dioxus_placement`. If it
   passes, they stay removed.

## The steps to a release

When Dioxus 0.8.0 (or a release candidate) is published:

1. **Read the changelog** for the three crates Cantara pins, looking for
   changes to `Window`, `document::eval`, `document::Link`, the router and
   liveview.
2. **Move the pins together**, with
   `packaging/scripts/set-dioxus-version.sh <version>`: `dioxus`, `dioxus-ssr` and `dioxus-liveview`
   to the same version, still with `=`, and `DIOXUS_CLI_VERSION` to the
   matching `dx`. A mismatched `dx` and `dioxus` produce a binary whose
   assets do not resolve, and the error only shows at run time. A test
   (`tests/dioxus_version.rs`) fails when they differ.
3. **Run everything the CI runs, and the window checks:**
   - `cargo test`
   - Clippy for the desktop, the web build and the server
   - the Playwright suites
   - `cantara --test-harness measure`, `… slides` and `… scroll` under a
     display. These are the only tests that reach a desktop window, and
     windows are what changed most between 0.7 and 0.8.
4. **Try the workarounds above** one at a time and remove those the release
   has made unnecessary.
5. **Look at a real service** on a second screen before a release of
   Cantara. The window checks measure geometry and do not show whether
   anything was painted (see [0004](0004-testing-playwright.md)).

## If Dioxus 0.8 is not released

If no release comes, or it comes without the one-`VirtualDom` windows:

- **Stay on the alpha.** It works, and every check above passes on it. The
  pins keep it from moving underneath Cantara. Security advisories for its
  dependencies are watched by `cargo deny` in CI (see `deny.toml`) and are
  fixed in `Cargo.lock` without moving Dioxus.
- **Going back to 0.7** would mean returning to one `VirtualDom` per window,
  and so to copying the running presentation between windows by hand. The
  effects that keep the presentation, the console and a Markdown slide in
  step would stop seeing each other's writes, and the window checks
  `slides` and `scroll` would fail. That is the reason they exist. It is a
  real cost, and the last option.

## Who looks

Whoever upgrades a Dioxus crate, or sees a Dioxus release announced, follows
the steps above. There is no schedule. The trigger is a release, or an
advisory that cannot be fixed without one.
