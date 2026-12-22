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
`0.8.0-alpha.4` since December 2026.

What is pinned to the alpha:

| What | Where | Pinned to |
|---|---|---|
| `dioxus` | `Cargo.toml` | `=0.8.0-alpha.4` |
| `dioxus-ssr` (network stream) | `Cargo.toml` | `=0.8.0-alpha.4` |
| `dioxus-liveview` (remote console) | `Cargo.toml` | `=0.8.0-alpha.4` |
| `dx`, the build tool | `DIOXUS_CLI_VERSION` in `.github/workflows/*.yml`, the README, the `Dockerfile` | `0.8.0-alpha.4` |
| `dioxus-free-icons` | `vendor/dioxus-free-icons`, through `[patch.crates-io]` | a copy of 0.10.0 that accepts the alpha |

The `=` pins are deliberate. An alpha is allowed to break its API between
pre-releases, and Cargo does not treat the next one as a breaking release.
`alpha.4` did break it: `dioxus::dioxus_core` became `dioxus::dioxus_vdom`, and
the desktop crate stopped switching on every format of the `image` crate, which
Cantara had been relying on without saying so. Without the pin, `cargo update`
could move Cantara to an alpha nobody has tried.

The icon copy is still needed with `alpha.4`. The published
`dioxus-free-icons` 0.10.0 asks for Dioxus 0.7; without the copy Cargo brings in
a second Dioxus beside the first, and `Icon` is not a component of the one
Cantara uses. `dioxus-icons`, which does follow the alphas, only has the Lucide
icons, so moving to it would change how Cantara looks.

`dioxus-motion` was vendored the same way at first. It is not used any more:
the route transition is a CSS animation (see
[`route_transitions`](../../src/components/route_transitions.rs)), so the copy
and the dependency are gone.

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

## The steps to a release

When Dioxus 0.8.0 (or a release candidate) is published:

1. **Read the changelog** for the three crates Cantara pins, looking for
   changes to `Window`, `document::eval`, `document::Link`, the router and
   liveview.
2. **Move the pins together.** `dioxus`, `dioxus-ssr` and `dioxus-liveview`
   to the same version, still with `=`, and `DIOXUS_CLI_VERSION` to the
   matching `dx`. A mismatched `dx` and `dioxus` produce a binary whose
   assets do not resolve, and the error only shows at run time.
3. **Replace the vendored icons.** If `dioxus-free-icons` has a release that
   accepts Dioxus 0.8, remove `vendor/dioxus-free-icons` and the
   `[patch.crates-io]` entry. If it does not, keep the copy and raise its
   requirement to the release.
   Cantara uses 29 Font Awesome icons. If the crate is not kept up, the
   alternative is to keep those 29 SVG paths in a module of our own and drop
   the 11 MB copy.
4. **Run everything the CI runs, and the window checks:**
   - `cargo test`
   - Clippy for the desktop, the web build and the server
   - the Playwright suites
   - `cantara --test-harness measure`, `… slides` and `… scroll` under a
     display. These are the only tests that reach a desktop window, and
     windows are what changed most between 0.7 and 0.8.
5. **Try the workarounds above** one at a time and remove those the release
   has made unnecessary.
6. **Look at a real service** on a second screen before a release of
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
