# 0017 — What stays compatible from 3.0 on

Status: **built**, as far as it concerns 3.0. Plugins are planned for 3.1. Much
will change inside the program for them, and nothing of what other people's
files, servers and devices rely on may break. This says what that is, and the
rules that make it possible.

## What is promised

| Contract | Where it is described |
|---|---|
| Running orders: `.cantara.zip` and the manifest a server keeps | [`cantara-zip.md`](../formats/cantara-zip.md) |
| Designs and slide divisions | [`cantara-design.md`](../formats/cantara-design.md) |
| The settings file | `Settings`, `fixtures/settings/` |
| The server's HTTP API, `/api/v1` | `crates/cantara-server/openapi.json` |
| A shared presentation: the messages on its socket and the state in them | `cantara-api`, `RunningPresentation` |

It is promised in both directions, for every 3.x:

- **Older to newer:** a later Cantara reads and understands all of it.
- **Newer to older:** Cantara 3.0 opens what a later 3.x wrote, shows as much of
  it as it can, and does not destroy the rest by saving it.

Not promised: the types and functions of the Rust crates, and what Cantara says
to its own helper processes and browser tabs, which are always of the same
version.

## The rules for a change

1. **Add fields, and make them optional.** A field has a default that means what
   its absence has meant so far. Nothing is renamed, removed or given another
   type.
2. **No new values for what is an enum already.** An older Cantara cannot read
   a `SlideContent`, `SourceFileType`, `WidgetKind`, `SlideTransition` or
   `ViewOutput` it does not know. What is new goes into a field of its own
   beside it. The exceptions are types that say what an unknown value is read
   as, like `ItemKind`, which reads it as `other`.
3. **What an older Cantara cannot show has a stand-in** it can, in the fields it
   knows.
4. **A version number goes up only when an older reader would do harm.** It then
   refuses the file, so this is the last resort.
5. **A new endpoint rather than another meaning for an old one.** Clients may
   ignore what they do not know in an answer.

## What plugins do with this

- An **element** of a plugin is stored as an ordinary one, typed text
  (`inline_markdown`) or a picture, with a field `plugin` beside it: which
  plugin, and its data. 3.0 shows the text. Somebody may edit that text there,
  so the plugin's data has to say what text it belongs to (a fingerprint), and
  the newer Cantara has to ask when the two no longer match.
- Its **slides** in a running presentation are ordinary slides as well, as many
  as the plugin has, and a field `plugin` on the chapter says what is shown in
  their place.
- **Widgets** of a plugin are a list of their own in the design, not a new
  `WidgetKind`.
- Whatever a file brings along for a plugin is data from somebody else. That
  3.0 has kept it says nothing about whether it may be run.

## What 3.0 does for it

**It keeps what it does not know.** `Settings`, a `View`, a design with its
template and its monitor view, a slide division and an element of a running
order have a field `unknown` that takes up every field without a name here, and
is written back with the rest. See [`logic::unknown`](../../src/logic/unknown.rs).

**A controller sends back only what was changed on it.** A change is measured
against what was understood of the shared state, so that turning a slide with an
older Cantara does not take out what it does not know.

**What it cannot read costs only itself:**

| Unreadable | What happens |
|---|---|
| A slide of a shared presentation | It is empty. The count stays right, so everybody is still on the same slide. |
| A field of a chapter | The chapter does without it. |
| A design or division in a running order | The elements are shown in the general one. |
| A field of an element in a running order | The element does without it. |
| A setting | It comes from the backup, and the original is put aside (`settings/safety.rs`). |

This is the safety net, not a way around rule 2: a value that could not be read
is not written back either.

Not kept: unknown fields at the top of a `selection.json` or a `design.json`,
beside the running order or the design, and those of smaller things such as a
font or a widget. Something new belongs on one of the types above.

## What watches over it

- `src/logic/compatibility.rs` reads the documents in `fixtures/contracts/3.0/`
  and holds what is written again against them: nothing may be missing. It also
  puts fields and values of a later Cantara into them.
- `src/logic/settings_migration.rs` does the same for the settings in
  `fixtures/settings/`.
- `crates/cantara-server/tests/compatibility.rs` compares the API with
  `tests/contracts/openapi-v1.json` and allows additions only.

The documents in both `contracts` folders are what was released. **Until 3.0 is
out they may be written anew** (`UPDATE_CONTRACTS=1 cargo test compatibility`
and `UPDATE_API_CONTRACT=1 cargo test -p cantara-server --test compatibility`);
this has to be done one last time right before the release. After that they stay
as they are, and a later version adds a folder of its own.
