# Contributing to Cantara

How the code is written, and what has to pass before a change is merged.
The README says how to build and run Cantara. This file is about changing it.

## Before you push

CI runs all of these, and so can you:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --target wasm32-unknown-unknown --no-default-features --features web,server-client -- -D warnings
cargo test
cargo deny --workspace --all-features check
```

The Playwright suites (`npx playwright test`, and
`npx playwright test -c playwright.server.config.js` against a PostgreSQL) are
described in [0004](docs/specs/0004-testing-playwright.md).

Playwright reaches no desktop window. Seven checks open one, under a display
(`xvfb-run` on Linux), from a build with `--features test-harness`:

```sh
cargo build --features test-harness
./target/debug/cantara --test-harness measure   # the projection's geometry
./target/debug/cantara --test-harness slides    # console ⇄ presentation
./target/debug/cantara --test-harness scroll    # a Markdown slide's scroll position
./target/debug/cantara --test-harness timer     # the slides move on by themselves
./target/debug/cantara --test-harness timer-alone   # … with only the console on a screen
./target/debug/cantara --test-harness library   # converting and deleting songs in a folder
./target/debug/cantara --test-harness responsive   # a large library, read and searched while the window goes on answering
./target/debug/cantara --test-harness pdf       # how a PDF gets into the window (needs `dx build`)
./target/debug/cantara --test-harness office    # a PowerPoint file and its effects (needs `dx build`)
```

Run them whenever you touch a window, the presentation page, the presenter
console, or the way they share the running presentation.

`npm run test:stress` does the same with everything at once, for as long as you
like: monitors, clients and the network come and go while a presentation is
operated. See [0012](docs/specs/0012-stress-test.md).

## Conventions

**Files, settings and the server's API stay compatible** from 3.0 on, in both
directions. Add optional fields; do not rename any, and do not give a stored
enum a new value. The rules are in [0017](docs/specs/0017-compatibility.md).

**No `unwrap` or `expect` outside tests.** `main.rs` denies both. A
presentation in front of a congregation must not end in a panic. Say what
happens instead: a default, a log line, or an error the caller shows.

**Errors are types.** A function that can fail for reasons the caller tells
apart returns an enum deriving `thiserror::Error`, not a `String`. Its
`Display` is the message shown or logged. Examples:
`sourcefiles::SourceReadError`, `settings::SaveError`, `export::ExportError`.

**A context has a type of its own.** Dioxus finds a context by its type, so
two contexts of the same `Signal<…>` type would be confused. Provide and use
them through the newtypes and hooks in [`logic::contexts`](src/logic/contexts.rs)
and `settings::use_settings`.

**Platform differences stay out of components where possible.** A `cfg`
inside a component should choose between two calls, not contain two
implementations. Put the implementations behind a function in `logic`.

**React to changes, do not poll them.** Every window is a component of one
`VirtualDom`, so a signal written in one window is seen by an effect in any
other. A loop that checks a signal on a timer is never needed for that. A
timer is right for time itself (a clock, a debounce, a retry). It is also
needed where no event exists, such as state held by another thread.

**Values go into scripts as JSON.** Anything put into a `document::eval`
script is serialised with `serde_json`, never formatted into the source.

**Files the user cannot lose are written atomically.** Use
[`logic::atomic_file::write`](src/logic/atomic_file.rs) for settings and for
anything else that a cut-short write would destroy.

## Comments

A comment says why the code is as it is: the constraint it meets, the
failure it prevents, the reason the obvious alternative is wrong.

The history of how the code got there belongs in the commit message, where
`git log -L` and `git blame` find it. Do not write "this used to…" or "this
was once…" only to record a change.

There is one exception. If the code once did the obvious thing and that broke,
say what broke, so that nobody goes back to it. Write it as a warning about
the alternative, not as a story: "Not `zoom`: it rescales the fonts as well,
and…", not "This used to be `zoom`, until…".

Specs in `docs/specs` keep their history. A spec records a decision and how
it was reached.

## Commits

One change per commit. The subject says what it does, in the imperative.
The body says why, and what was checked.
