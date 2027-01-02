//! The Bible in the program's own windows: choosing a passage for the running
//! order, reading in one or several translations, and the list of the
//! translations in the settings.
//!
//! How a passage looks in the presentation is in
//! [`presentation_components`](super::presentation_components).

use crate::Route;
use crate::components::dialogs::confirm_box;
use crate::components::file_input::FileInput;
use crate::components::icons::{FaChevronLeft, FaChevronRight, Icon};
use crate::components::note_size::TextSizeControl;
use crate::logic::bible::{
    self, Display, Layout, Module, Passage, PassageVerse, Stretch, between_verses, catalogue,
    reference,
};
use crate::logic::contexts::{use_library_loading, use_source_files};
use crate::logic::language;
use crate::logic::library_target::{self, ServerLibrary};
use crate::logic::settings::{Settings, use_settings};
use crate::logic::sourcefiles::{SourceFile, SourceFileType};
use crate::logic::states::{LibraryRefresh, SelectedItemRepresentation};
use crate::logic::translations::is_right_to_left;
use dioxus::prelude::*;
use rust_i18n::t;

/// The passage chosen last, for as long as the program runs: the list of
/// another kind may be looked at in between.
static CHOSEN: GlobalSignal<Stretch> = Signal::global(|| Stretch {
    book: 43,
    from: (3, 16),
    to: (3, 16),
});

/// Which way a text is written, as the `dir` attribute wants it.
pub(crate) fn direction_of(language: &str) -> &'static str {
    let code = language.split('-').next().unwrap_or(language);
    if is_right_to_left(code) { "rtl" } else { "ltr" }
}

/// The translations in the library, once they have been read.
pub(crate) fn use_modules() -> Memo<Option<Vec<Module>>> {
    let source_files = use_source_files();
    let loading = use_library_loading();
    // The files alone, so that a change to the rest of the library does not
    // ask again.
    let files = use_memo(move || {
        source_files
            .read()
            .iter()
            .filter(|file| file.file_type == SourceFileType::Bible)
            .cloned()
            .collect::<Vec<SourceFile>>()
    });
    let modules = use_resource(move || async move { bible::modules_of(&files()).await });
    use_memo(move || {
        let found = modules.read().clone();
        // Before the library has been read, none is not an answer.
        found.filter(|modules| !modules.is_empty() || !loading())
    })
}

/// Said instead of a list where there is no translation yet.
#[component]
fn NoBible() -> Element {
    let nav = navigator();
    rsx! {
        div { class: "bible-none",
            p { {t!("bible.none").to_string()} }
            button {
                class: "outline smaller-buttons",
                onclick: move |_| {
                    nav.push(Route::SettingsPage {});
                },
                {t!("settings.settings_button").to_string()}
            }
        }
    }
}

// ── Choosing a passage ───────────────────────────────────────────────────────

/// What a passage is chosen with, in the place of the list of elements.
#[component]
pub(crate) fn BiblePicker(selected_items: Signal<Vec<SelectedItemRepresentation>>) -> Element {
    let modules = use_modules();
    let mut settings = use_settings();
    // What is written in the field, until it is a passage.
    let mut typed: Signal<Option<String>> = use_signal(|| None);
    let mut title = use_signal(String::new);
    let mut heading = use_signal(String::new);

    let Some(modules) = modules() else {
        return rsx! { p { aria_busy: "true" } };
    };
    let chosen = settings.read().bible.chosen(&modules);
    let Some(first) = chosen.first().map(|module| module.bible.clone()) else {
        return rsx! { div { class: "scrollable-container", NoBible {} } };
    };

    // The last choice may be of a translation that has more.
    let stretch = CHOSEN().within(&first).or_else(|| {
        let start = first.verses().first()?;
        let place = (start.chapter, start.verse);
        Some(Stretch {
            book: start.book,
            from: place,
            to: place,
        })
    });
    let Some(stretch) = stretch else {
        return rsx! {};
    };
    let citation = reference::cite(&first, &stretch);
    let not_found = typed
        .read()
        .as_ref()
        .is_some_and(|typed| !typed.trim().is_empty() && reference::parse(typed, &first).is_none());
    let display = settings.read().bible.display;
    let bibles: Vec<&bible::Bible> = chosen.iter().map(|module| &*module.bible).collect();
    let passage = Passage::of(&bibles, stretch, display);

    // Chosen with the lists, a passage is no longer the one in the field.
    let mut choose = move |stretch: Stretch| {
        typed.set(None);
        *CHOSEN.write() = stretch;
    };
    let add = {
        let passage = passage.clone();
        move || {
            if let Some(mut passage) = passage.clone() {
                // They belong to this passage and not to the next.
                passage.title = title.take().trim().to_string();
                passage.heading = heading.take().trim().to_string();
                selected_items.write().push(bible::item_of(passage));
            }
        }
    };
    let available = passage.is_some();
    let mut add_by_key = add.clone();
    let mut add_by_click = add;

    let books: Vec<(u8, String)> = first
        .books()
        .into_iter()
        .map(|book| (book, first.book_name(book)))
        .collect();
    let numbers_of = |chapter: u8| -> Vec<u8> {
        first
            .chapter(stretch.book, chapter)
            .iter()
            .flat_map(|verse| verse.verse..=verse.last())
            .collect()
    };
    let chapters = first.chapters_of(stretch.book);
    let last_chapters: Vec<u8> = chapters
        .iter()
        .copied()
        .filter(|chapter| *chapter >= stretch.from.0)
        .collect();
    let last_verses: Vec<u8> = numbers_of(stretch.to.0)
        .into_iter()
        .filter(|verse| stretch.to.0 > stretch.from.0 || *verse >= stretch.from.1)
        .collect();
    let first_for_chapter = first.clone();
    let first_for_parsing = first.clone();

    rsx! {
        div {
            class: "scrollable-container bible-picker",
            // The view sends what is typed to the search.
            onkeydown: move |event: Event<KeyboardData>| event.stop_propagation(),

            label { r#for: "bible-reference", {t!("bible.passage").to_string()} }
            input {
                id: "bible-reference",
                r#type: "text",
                autocomplete: "off",
                spellcheck: "false",
                value: typed().unwrap_or_else(|| citation.replace('\u{a0}', " ")),
                aria_invalid: if not_found { "true" },
                onfocus: move |_| {
                    let _ = document::eval("document.getElementById('bible-reference').select();");
                },
                oninput: move |event: Event<FormData>| {
                    let text = event.value();
                    if let Some(stretch) = reference::parse(&text, &first_for_parsing) {
                        *CHOSEN.write() = stretch;
                    }
                    typed.set(Some(text));
                },
                onkeydown: move |event: Event<KeyboardData>| {
                    if event.key() == Key::Named(NamedKey::Enter) && !not_found {
                        typed.set(None);
                        add_by_key();
                    }
                },
            }
            if not_found {
                small { {t!("bible.unknown_passage").to_string()} }
            }

            select {
                aria_label: t!("bible.book").to_string(),
                onchange: move |event: Event<FormData>| {
                    if let Ok(book) = event.value().parse() {
                        choose(Stretch { book, from: (1, 1), to: (1, 1) });
                    }
                },
                for (book , name) in books {
                    option { key: "{book}", value: "{book}", selected: book == stretch.book, "{name}" }
                }
            }
            div { class: "bible-from-to",
                span { {t!("bible.from").to_string()} }
                NumberSelect {
                    label: t!("bible.chapter").to_string(),
                    numbers: chapters,
                    value: stretch.from.0,
                    // The whole chapter, which is then narrowed down.
                    onselect: move |chapter: u8| {
                        choose(Stretch {
                            book: stretch.book,
                            from: (chapter, 1),
                            to: (chapter, first_for_chapter.last_verse(stretch.book, chapter)),
                        });
                    },
                }
                NumberSelect {
                    label: t!("bible.verse").to_string(),
                    numbers: numbers_of(stretch.from.0),
                    value: stretch.from.1,
                    onselect: move |verse: u8| {
                        let from = (stretch.from.0, verse);
                        choose(Stretch { from, to: stretch.to.max(from), ..stretch });
                    },
                }
                span { {t!("bible.to").to_string()} }
                NumberSelect {
                    label: t!("bible.chapter").to_string(),
                    numbers: last_chapters,
                    value: stretch.to.0,
                    onselect: move |chapter: u8| {
                        choose(Stretch { to: (chapter, u8::MAX), ..stretch });
                    },
                }
                NumberSelect {
                    label: t!("bible.verse").to_string(),
                    numbers: last_verses,
                    value: stretch.to.1,
                    onselect: move |verse: u8| {
                        choose(Stretch { to: (stretch.to.0, verse), ..stretch });
                    },
                }
            }

            TranslationChoice { modules: modules.clone() }
            DisplayChoice {
                display,
                several: chosen.len() > 1,
                onchange: move |display: Display| {
                    settings.write().bible.display = display;
                    settings.peek().save();
                },
            }

            HeadingFields {
                title: title(),
                heading: heading(),
                onchange: move |(new_title, new_heading): (String, String)| {
                    title.set(new_title);
                    heading.set(new_heading);
                },
            }

            button {
                id: "bible-add",
                class: "width-100",
                disabled: !available,
                onclick: move |_| add_by_click(),
                {t!("bible.add").to_string()}
            }

            if let Some(passage) = passage {
                PassageText { passage, stacked: true }
            }
        }
    }
}

/// One of a list of numbers. Zero is the title of a psalm.
#[component]
fn NumberSelect(label: String, numbers: Vec<u8>, value: u8, onselect: EventHandler<u8>) -> Element {
    rsx! {
        select {
            aria_label: label,
            onchange: move |event: Event<FormData>| {
                if let Ok(number) = event.value().parse() {
                    onselect.call(number);
                }
            },
            for number in numbers {
                option { key: "{number}", value: "{number}", selected: number == value,
                    if number == 0 { {t!("general.title").to_string()} } else { "{number}" }
                }
            }
        }
    }
}

/// Which translations are taken, the first of them first.
#[component]
fn TranslationChoice(modules: Vec<Module>) -> Element {
    let mut settings = use_settings();
    let chosen: Vec<String> = settings
        .read()
        .bible
        .chosen(&modules)
        .iter()
        .map(|module| module.id().to_string())
        .collect();
    let rows: Vec<(String, String, String, Option<usize>)> = modules
        .iter()
        .map(|module| {
            (
                module.id().to_string(),
                module.name().to_string(),
                module.bible.translation.language.clone(),
                chosen.iter().position(|id| id == module.id()),
            )
        })
        .collect();
    let several = chosen.len() > 1;

    rsx! {
        fieldset { class: "bible-translations",
            legend { {t!("bible.translations").to_string()} }
            for (id , name , language , place) in rows {
                label { key: "{id}",
                    input {
                        r#type: "checkbox",
                        checked: place.is_some(),
                        // The last one stays; the box would show otherwise.
                        disabled: place.is_some() && !several,
                        onchange: {
                            let modules = modules.clone();
                            let id = id.clone();
                            move |_| {
                                settings.write().bible.toggle(&id, &modules);
                                settings.peek().save();
                            }
                        },
                    }
                    span { lang: "{language}", dir: "auto", "{name}" }
                    // In the order they were chosen in, which is the one they
                    // are shown in.
                    if let Some(place) = place.filter(|_| several) {
                        small { class: "bible-order", " {place + 1}" }
                    }
                }
            }
        }
    }
}

/// How a passage is shown.
#[component]
pub(crate) fn DisplayChoice(
    display: Display,
    /// Whether there are several translations to arrange.
    several: bool,
    onchange: EventHandler<Display>,
) -> Element {
    rsx! {
        fieldset { class: "bible-display",
            if several {
                select {
                    aria_label: t!("bible.arrangement").to_string(),
                    onchange: move |event: Event<FormData>| {
                        let layout = match event.value().as_str() {
                            "stacked" => Layout::Stacked,
                            _ => Layout::SideBySide,
                        };
                        onchange.call(Display { layout, ..display });
                    },
                    option { value: "beside", selected: display.layout == Layout::SideBySide,
                        {t!("bible.side_by_side").to_string()}
                    }
                    option { value: "stacked", selected: display.layout == Layout::Stacked,
                        {t!("bible.stacked").to_string()}
                    }
                }
            }
            Toggle {
                label: t!("bible.show_reference").to_string(),
                checked: display.reference,
                onchange: move |reference| onchange.call(Display { reference, ..display }),
            }
            Toggle {
                label: t!("bible.show_translation").to_string(),
                checked: display.translation,
                onchange: move |translation| onchange.call(Display { translation, ..display }),
            }
            Toggle {
                label: t!("bible.show_numbers").to_string(),
                checked: display.numbers,
                onchange: move |numbers| onchange.call(Display { numbers, ..display }),
            }
            Toggle {
                label: t!("bible.without_brackets").to_string(),
                checked: display.without_brackets,
                onchange: move |without_brackets| {
                    onchange.call(Display { without_brackets, ..display })
                },
            }
            label {
                {t!("bible.most_verses").to_string()}
                input {
                    r#type: "number",
                    min: "1",
                    max: "99",
                    placeholder: t!("bible.as_fits").to_string(),
                    value: display.max_verses.map(|most| most.to_string()).unwrap_or_default(),
                    onkeydown: move |event: Event<KeyboardData>| event.stop_propagation(),
                    onchange: move |event: Event<FormData>| {
                        let max_verses = event.value().parse().ok().filter(|most| *most > 0);
                        onchange.call(Display { max_verses, ..display });
                    },
                }
            }
        }
    }
}

/// The title and the heading of a passage, neither of which it needs.
#[component]
fn HeadingFields(
    title: String,
    heading: String,
    onchange: EventHandler<(String, String)>,
) -> Element {
    let (title_kept, heading_kept) = (title.clone(), heading.clone());
    rsx! {
        label {
            {t!("bible.title_slide").to_string()}
            input {
                r#type: "text",
                class: "bible-title-field",
                placeholder: t!("bible.optional").to_string(),
                value: title,
                onkeydown: move |event: Event<KeyboardData>| event.stop_propagation(),
                oninput: move |event: Event<FormData>| {
                    onchange.call((event.value(), heading_kept.clone()));
                },
            }
        }
        label {
            {t!("bible.heading").to_string()}
            input {
                r#type: "text",
                class: "bible-heading-field",
                placeholder: t!("bible.optional").to_string(),
                value: heading,
                onkeydown: move |event: Event<KeyboardData>| event.stop_propagation(),
                oninput: move |event: Event<FormData>| {
                    onchange.call((title_kept.clone(), event.value()));
                },
            }
        }
    }
}

#[component]
fn Toggle(label: String, checked: bool, onchange: EventHandler<bool>) -> Element {
    rsx! {
        label {
            input {
                r#type: "checkbox",
                role: "switch",
                checked,
                onchange: move |event: Event<FormData>| onchange.call(event.checked()),
            }
            {label}
        }
    }
}

/// How a passage of the running order is shown, changed afterwards.
#[component]
pub(crate) fn PassageOptions(
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    item_index: usize,
) -> Element {
    let passage = selected_items
        .read()
        .get(item_index)
        .and_then(|item| item.bible.clone());
    let Some(passage) = passage else {
        return rsx! {};
    };
    rsx! {
        DisplayChoice {
            display: passage.display,
            several: passage.versions.len() > 1,
            onchange: move |display: Display| {
                if let Some(passage) = selected_items
                    .write()
                    .get_mut(item_index)
                    .and_then(|item| item.bible.as_mut())
                {
                    std::sync::Arc::make_mut(passage).display = display;
                }
            },
        }
        HeadingFields {
            title: passage.title.clone(),
            heading: passage.heading.clone(),
            onchange: move |(title, heading): (String, String)| {
                if let Some(passage) = selected_items
                    .write()
                    .get_mut(item_index)
                    .and_then(|item| item.bible.as_mut())
                {
                    let passage = std::sync::Arc::make_mut(passage);
                    passage.title = title;
                    passage.heading = heading;
                }
            },
        }
    }
}

// ── Reading ──────────────────────────────────────────────────────────────────

/// Verses as running text.
#[component]
fn Verses(
    verses: Vec<PassageVerse>,
    language: String,
    #[props(default)] display: Display,
) -> Element {
    let between = between_verses(&language);
    rsx! {
        for (index , verse) in verses.iter().enumerate() {
            if index > 0 { {between} }
            if verse.verse == 0 {
                em { {display.shown(&verse.text)} }
            } else {
                // The number stays with the first word.
                sup { class: "verse-number",
                    match verse.end {
                        Some(end) => format!("{}–{end}", verse.verse),
                        None => verse.verse.to_string(),
                    }
                }
                {format!("\u{2060}{}", display.shown(&verse.text))}
            }
        }
    }
}

/// A passage to read, verse beside verse if there are several translations.
#[component]
fn PassageText(passage: Passage, stacked: bool) -> Element {
    let columns = if stacked { 1 } else { passage.versions.len() };
    let several = passage.versions.len() > 1;

    rsx! {
        div {
            class: "bible-text bible-parallel",
            style: "grid-template-columns: repeat({columns}, minmax(0, 1fr));",
            for (index , version) in passage.versions.iter().enumerate().filter(|_| !stacked && several) {
                strong { key: "name-{index}", class: "bible-version-name", lang: "{version.language}",
                    dir: "auto", "{version.name}"
                }
            }
            for (row , verses) in passage.rows.iter().enumerate() {
                for (index , version) in passage.versions.iter().enumerate() {
                    if let Some(verses) = verses.0.get(index) {
                        if !stacked || !verses.is_empty() {
                            p {
                                key: "{row}-{index}",
                                class: if stacked && several && index == 0 { "bible-row-start" },
                                lang: "{version.language}",
                                dir: direction_of(&version.language),
                                if stacked && several {
                                    small { class: "bible-abbreviation", "{version.abbreviation} " }
                                }
                                Verses {
                                    verses: verses.clone(),
                                    language: version.language.clone(),
                                    display: passage.display,
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Names one after the other, as a sentence lists them: “A, B and C”.
fn names_in_a_row(mut names: Vec<String>) -> String {
    let Some(last) = names.pop() else {
        return String::new();
    };
    if names.is_empty() {
        return last;
    }
    let names = names.join(&t!("bible.names_between"));
    t!("bible.names_and", names = names, last = last).to_string()
}

/// What a chapter is called in the translations it is shown in, each name once
/// and with its language, and what these are called.
fn heading_of(versions: &[cantara_bible::passage::Version]) -> (Vec<(String, String)>, String) {
    let mut references: Vec<(String, String)> = Vec::new();
    for version in versions {
        if !references
            .iter()
            .any(|(known, _)| *known == version.reference)
        {
            references.push((version.reference.clone(), version.language.clone()));
        }
    }
    let names = versions.iter().map(|version| version.name.clone());
    (references, names_in_a_row(names.collect()))
}

/// What one translation has in a chapter: its headings, and its paragraphs.
#[derive(Clone, PartialEq, Default)]
struct Paragraph {
    heading: Option<String>,
    verses: Vec<PassageVerse>,
}

fn paragraphs_of(verses: &[cantara_bible::Verse]) -> Vec<Paragraph> {
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    let mut after_title = false;
    for verse in verses {
        if paragraphs.is_empty() || verse.paragraph || verse.heading.is_some() || after_title {
            paragraphs.push(Paragraph {
                heading: verse.heading.clone(),
                verses: Vec::new(),
            });
        }
        after_title = verse.verse == 0;
        if let Some(paragraph) = paragraphs.last_mut() {
            paragraph.verses.push(PassageVerse {
                chapter: verse.chapter,
                verse: verse.verse,
                end: verse.end,
                text: verse.text.clone(),
                paragraph: verse.paragraph,
            });
        }
    }
    paragraphs
}

/// The Bible, a chapter at a time, in the translation that was opened and the
/// others that are chosen beside it.
#[component]
pub(crate) fn BibleReader(file: SourceFile) -> Element {
    let modules = use_modules();
    let mut settings = use_settings();

    let Some(modules) = modules() else {
        return rsx! { p { aria_busy: "true" } };
    };
    let Some(opened) = modules.iter().find(|module| module.file == file).cloned() else {
        return rsx! {
            p { class: "detail-error", role: "alert", {t!("bible.unreadable").to_string()} }
        };
    };
    let reading = settings.read().bible.clone();
    let beside: Vec<Module> = reading
        .beside
        .iter()
        .filter_map(|id| modules.iter().find(|module| module.id() == id))
        .filter(|module| module.id() != opened.id())
        .cloned()
        .collect();
    let bible = opened.bible.clone();

    let books = bible.books();
    let book = if books.contains(&reading.place.0) {
        reading.place.0
    } else {
        books.first().copied().unwrap_or(1)
    };
    let chapters = bible.chapters_of(book);
    let chapter = if chapters.contains(&reading.place.1) {
        reading.place.1
    } else {
        chapters.first().copied().unwrap_or(1)
    };
    // Every chapter there is, to go on from one book into the next.
    let all: Vec<(u8, u8)> = books
        .iter()
        .flat_map(|book| {
            bible
                .chapters_of(*book)
                .into_iter()
                .map(|chapter| (*book, chapter))
        })
        .collect();
    let here = all.iter().position(|place| *place == (book, chapter));
    let before = here.and_then(|here| all.get(here.checked_sub(1)?).copied());
    let after = here.and_then(|here| all.get(here + 1).copied());

    let mut go = move |place: (u8, u8)| {
        settings.write().bible.place = place;
        settings.peek().save();
        let _ = document::eval(
            "var pane = document.querySelector('.detail-pane'); if (pane) pane.scrollTop = 0;",
        );
    };
    let cite = move |bible: &bible::Bible, (book, chapter): (u8, u8)| {
        let whole = Stretch {
            book,
            from: (chapter, 0),
            to: (chapter, u8::MAX),
        };
        whole
            .within(bible)
            .map(|stretch| reference::cite(bible, &stretch))
            .unwrap_or_default()
    };

    let several = !beside.is_empty();
    let passage = several
        .then(|| {
            let bibles: Vec<&bible::Bible> = std::iter::once(&opened)
                .chain(&beside)
                .map(|module| &*module.bible)
                .collect();
            let whole = Stretch {
                book,
                from: (chapter, 0),
                to: (chapter, u8::MAX),
            };
            Passage::of(&bibles, whole, Display::default())
        })
        .flatten();
    let language = bible.translation.language.clone();
    // The heading names the chapter as each translation calls it — the same
    // name once — and every translation that is shown. One that does not have
    // the chapter is not, and another may count it differently.
    let (references, names) = match &passage {
        Some(passage) => heading_of(&passage.versions),
        None => (
            vec![(cite(&bible, (book, chapter)), language.clone())],
            opened.name().to_string(),
        ),
    };
    let others: Vec<(String, String)> = modules
        .iter()
        .filter(|module| module.id() != opened.id())
        .map(|module| (module.id().to_string(), module.name().to_string()))
        .collect();

    rsx! {
        div { class: "bible-reader",
            div { class: "bible-reader-tools",
                select {
                    id: "bible-reader-book",
                    aria_label: t!("bible.book").to_string(),
                    onchange: move |event: Event<FormData>| {
                        if let Ok(book) = event.value().parse() {
                            go((book, 1));
                        }
                    },
                    for number in books {
                        option { key: "{number}", value: "{number}", selected: number == book,
                            {bible.book_name(number)}
                        }
                    }
                }
                NumberSelect {
                    label: t!("bible.chapter").to_string(),
                    numbers: chapters,
                    value: chapter,
                    onselect: move |chapter: u8| go((book, chapter)),
                }
                TextSizeControl {
                    size: reading.text_size,
                    onchange: move |size: u16| {
                        settings.write().bible.text_size = size;
                        settings.peek().save();
                    },
                }
                if !others.is_empty() {
                    details { class: "dropdown bible-beside",
                        summary { {t!("bible.beside").to_string()} }
                        ul {
                            for (id , name) in others {
                                li { key: "{id}",
                                    label {
                                        input {
                                            r#type: "checkbox",
                                            checked: reading.beside.contains(&id),
                                            onchange: move |event: Event<FormData>| {
                                                {
                                                    let mut settings = settings.write();
                                                    let beside = &mut settings.bible.beside;
                                                    beside.retain(|known| *known != id);
                                                    if event.checked() {
                                                        beside.push(id.clone());
                                                    }
                                                }
                                                settings.peek().save();
                                            },
                                        }
                                        "{name}"
                                    }
                                }
                            }
                        }
                    }
                }
                if several {
                    select {
                        aria_label: t!("bible.arrangement").to_string(),
                        onchange: move |event: Event<FormData>| {
                            settings.write().bible.stacked = event.value() == "stacked";
                            settings.peek().save();
                        },
                        option { value: "beside", selected: !reading.stacked, {t!("bible.side_by_side").to_string()} }
                        option { value: "stacked", selected: reading.stacked, {t!("bible.stacked").to_string()} }
                    }
                }
            }

            article { class: "bible-page", style: "font-size: {reading.text_size}%;",
                header {
                    h2 {
                        for (index , (reference , language)) in references.into_iter().enumerate() {
                            Fragment { key: "{index}",
                                if index > 0 { " / " }
                                span { lang: "{language}", dir: "auto", "{reference}" }
                            }
                        }
                    }
                    p { class: "bible-page-translation", "{names}" }
                }
                if let Some(passage) = passage {
                    PassageText { passage, stacked: reading.stacked }
                } else {
                    div {
                        class: "bible-text",
                        lang: "{language}",
                        dir: direction_of(&language),
                        for (index , paragraph) in paragraphs_of(bible.chapter(book, chapter)).into_iter().enumerate() {
                            section { key: "{index}",
                                if let Some(heading) = paragraph.heading {
                                    h3 { "{heading}" }
                                }
                                p {
                                    Verses { verses: paragraph.verses, language: language.clone() }
                                }
                            }
                        }
                    }
                }
            }

            nav { class: "bible-reader-turn",
                if let Some(place) = before {
                    button { class: "outline secondary smaller-buttons", onclick: move |_| go(place),
                        Icon { icon: FaChevronLeft, width: 12, height: 12 }
                        " {cite(&bible, place)}"
                    }
                }
                span {}
                if let Some(place) = after {
                    button { id: "bible-next-chapter", class: "outline secondary smaller-buttons", onclick: move |_| go(place),
                        "{cite(&bible, place)} "
                        Icon { icon: FaChevronRight, width: 12, height: 12 }
                    }
                }
            }
        }
    }
}

/// What a translation is called in the list of the library, below the name of
/// its file.
#[component]
pub(crate) fn BibleName(file: SourceFile) -> Element {
    let modules = use_modules();
    let name = modules()
        .unwrap_or_default()
        .iter()
        .find(|module| module.file == file)
        .map(|module| module.name().to_string())
        .filter(|name| *name != file.name);
    rsx! {
        if let Some(name) = name {
            br {}
            small { dir: "auto", "{name}" }
        }
    }
}

/// Said in the list of the library if there is no translation in it.
#[component]
pub(crate) fn NoBibleHint() -> Element {
    let modules = use_modules();
    rsx! {
        if modules().is_some_and(|modules| modules.is_empty()) {
            NoBible {}
        }
    }
}

// ── The settings ─────────────────────────────────────────────────────────────

/// Where a new translation is kept.
#[derive(Clone, PartialEq, Debug)]
enum Place {
    /// With the program, outside of every repository.
    ThisDevice,
    /// In a repository that is a folder on this computer. A browser has none.
    #[cfg(not(target_arch = "wasm32"))]
    Folder {
        name: String,
        path: std::path::PathBuf,
    },
    /// In a library on a server, where everyone has it who may use the library.
    Server(ServerLibrary),
}

impl Place {
    fn label(&self) -> String {
        match self {
            Place::ThisDevice => t!("bible.this_device").to_string(),
            #[cfg(not(target_arch = "wasm32"))]
            Place::Folder { name, .. } => name.clone(),
            Place::Server(library) => library.label.clone(),
        }
    }
}

/// Every place there is, this device first.
fn places(settings: &Settings, libraries: Vec<ServerLibrary>) -> Vec<Place> {
    let mut places = vec![Place::ThisDevice];
    #[cfg(not(target_arch = "wasm32"))]
    places.extend(settings.writable_repositories().into_iter().filter_map(
        |(index, repository)| {
            Some(Place::Folder {
                name: repository.name.clone(),
                path: settings.repository_folder(index)?,
            })
        },
    ));
    #[cfg(target_arch = "wasm32")]
    let _ = settings;
    places.extend(libraries.into_iter().map(Place::Server));
    places
}

/// Keeps a translation. Gives back its name.
async fn keep(name: &str, bytes: &[u8], place: Place) -> Result<String, String> {
    let said = |(key, parameters): (&'static str, Vec<(&'static str, String)>)| {
        crate::components::shared_components::translate(key, &parameters)
    };
    let (file_name, bytes) = bible::prepare(name, bytes).map_err(|error| error.to_string())?;
    match place {
        Place::Server(library) => library_target::upload(&library, &file_name, bytes)
            .await
            .map_err(|error| said(error.message_key()))?,
        #[cfg(not(target_arch = "wasm32"))]
        Place::Folder { path, .. } => {
            crate::logic::repository_files::create_once(&path, &file_name, &bytes)
                .map_err(|error| said(error.message_key()))?;
        }
        Place::ThisDevice => bible::own::keep(&file_name, bytes)
            .await
            .map_err(|error| error.to_string())?,
    }
    Ok(SourceFileType::display_name(&file_name))
}

/// Takes a translation in that was dropped onto the window, or chosen like an
/// element. It is kept, but nothing is added to the running order: a whole
/// Bible is not an element.
pub(crate) async fn take_in(
    name: &str,
    bytes: &[u8],
    mut source_files: Signal<Vec<SourceFile>>,
) -> Result<(), String> {
    keep(name, bytes, Place::ThisDevice).await?;
    for copy in bible::own::copies().await {
        let mut files = source_files.write();
        files.retain(|file| file.path != copy.file.path);
        files.push(copy.file);
    }
    Ok(())
}

/// The translations there are, and where new ones come from.
#[component]
pub(crate) fn BibleSection() -> Element {
    let settings = use_settings();
    let modules = use_modules();
    let mut refresh: LibraryRefresh = use_context();
    let mut busy = use_signal(|| false);
    let mut said: Signal<Vec<Result<String, String>>> = use_signal(Vec::new);
    let mut chosen = use_signal(|| Place::ThisDevice);
    let mut entry: Signal<usize> = use_signal(|| 0);

    let libraries = use_resource(move || async move {
        library_target::server_libraries(&settings.peek().clone()).await
    });
    let places = places(
        &settings.read(),
        libraries.read().clone().unwrap_or_default(),
    );
    // A repository can be removed further up on the same page.
    let place = Some(chosen())
        .filter(|chosen| places.contains(chosen))
        .unwrap_or(Place::ThisDevice);

    let mut arrived = move |(name, kept): (String, Result<String, String>)| {
        said.write().push(match kept {
            Ok(kept) => Ok(t!("bible.added", name = kept).to_string()),
            Err(reason) => Err(t!("bible.not_added", name = name, reason = reason).to_string()),
        });
    };

    let add_files = {
        let place = place.clone();
        move |files: Vec<dioxus::html::FileData>| {
            let place = place.clone();
            if files.is_empty() {
                return;
            }
            said.write().clear();
            busy.set(true);
            spawn(async move {
                let mut any = false;
                for file in files {
                    let kept = match file.read_bytes().await {
                        Ok(bytes) => keep(&file.name(), &bytes, place.clone()).await,
                        Err(error) => Err(error.to_string()),
                    };
                    any |= kept.is_ok();
                    arrived((file.name(), kept));
                }
                if any && let Place::Server(library) = &place {
                    library_target::put_to_use(settings, library).await;
                }
                refresh.request();
                busy.set(false);
            });
        }
    };

    let present: Vec<String> = modules()
        .unwrap_or_default()
        .iter()
        .map(|module| module.id().to_string())
        .collect();
    let offered: Vec<(usize, String)> = catalogue::ENTRIES
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let there = if present.iter().any(|id| id == entry.id) {
                " ✓"
            } else {
                ""
            };
            (
                index,
                format!(
                    "{} – {}{there}",
                    language::name_of(entry.language),
                    entry.name
                ),
            )
        })
        .collect();
    let picked = catalogue::ENTRIES.get(entry());

    rsx! {
        hgroup {
            h3 { {t!("bible.title").to_string()} }
            p { {t!("bible.description").to_string()} }
        }

        match modules() {
            None => rsx! { p { aria_busy: "true" } },
            Some(modules) => rsx! {
                ul { class: "bible-modules",
                    for module in modules {
                        ModuleRow { key: "{module.id()}", module }
                    }
                }
            },
        }

        if places.len() > 1 {
            label {
                {t!("bible.where_to").to_string()}
                select {
                    id: "bible-place",
                    onchange: {
                        let places = places.clone();
                        move |event: Event<FormData>| {
                            let index = event.value().parse::<usize>().ok();
                            if let Some(place) = index.and_then(|index| places.get(index)) {
                                chosen.set(place.clone());
                            }
                        }
                    },
                    for (index , offered) in places.iter().enumerate() {
                        option { value: "{index}", selected: *offered == place, {offered.label()} }
                    }
                }
            }
        }

        label { r#for: "bible-file", {t!("bible.from_file").to_string()} }
        FileInput {
            id: "bible-file",
            accept: ".json,.osis,.xml,.usfm,.sfm,.zip",
            multiple: true,
            disabled: busy(),
            onfiles: add_files,
        }

        label { r#for: "bible-catalogue", {t!("bible.from_catalogue").to_string()} }
        div { class: "bible-catalogue",
            select {
                id: "bible-catalogue",
                onchange: move |event: Event<FormData>| {
                    if let Ok(index) = event.value().parse() {
                        entry.set(index);
                    }
                },
                for (index , name) in offered {
                    option { key: "{index}", value: "{index}", selected: index == entry(), "{name}" }
                }
            }
            if let Some(picked) = picked {
                DownloadButton { entry: *picked, place, busy, said, arrived }
            }
        }
        if let Some(license) = picked.and_then(|entry| entry.license) {
            p { small { "{license}" } }
        }
        if cfg!(target_arch = "wasm32") {
            p { small { {t!("bible.by_hand").to_string()} } }
        }

        div { role: "status",
            for (index , line) in said.read().iter().enumerate() {
                match line {
                    Ok(line) => rsx! { p { key: "{index}", "{line}" } },
                    Err(line) => rsx! { p { key: "{index}", class: "detail-error", "{line}" } },
                }
            }
        }
    }
}

/// Fetches a translation of the catalogue. A browser may only save it; it is
/// added as a file then.
#[component]
fn DownloadButton(
    entry: catalogue::Entry,
    place: Place,
    busy: Signal<bool>,
    said: Signal<Vec<Result<String, String>>>,
    arrived: Callback<(String, Result<String, String>)>,
) -> Element {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (place, busy, said, arrived);
        rsx! {
            a { role: "button", href: entry.address(), target: "_blank", rel: "noopener",
                {t!("bible.download").to_string()}
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut refresh: LibraryRefresh = use_context();
        let settings = use_settings();
        rsx! {
            button {
                id: "bible-download",
                aria_busy: busy(),
                disabled: busy(),
                onclick: move |_| {
                    let place = place.clone();
                    said.write().clear();
                    busy.set(true);
                    spawn(async move {
                        let kept = match bible::download(&entry).await {
                            Ok(bytes) => {
                                let name = entry.address();
                                let name = name.rsplit('/').next().unwrap_or(&name).to_string();
                                keep(&name, &bytes, place.clone()).await
                            }
                            Err(error) => Err(error.to_string()),
                        };
                        if kept.is_ok()
                            && let Place::Server(library) = &place
                        {
                            library_target::put_to_use(settings, library).await;
                        }
                        arrived.call((entry.name.to_string(), kept));
                        refresh.request();
                        busy.set(false);
                    });
                },
                {t!("bible.download").to_string()}
            }
        }
    }
}

/// One translation of the library.
#[component]
fn ModuleRow(module: Module) -> Element {
    let mut refresh: LibraryRefresh = use_context();
    let translation = module.bible.translation.clone();
    let about: Vec<String> = [
        Some(language::name_of(&translation.language)),
        translation.year.map(|year| year.to_string()),
        translation.license.clone(),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect();
    let name = module.name().to_string();
    let file = module.file.clone();

    rsx! {
        li {
            span {
                span { lang: "{translation.language}", dir: "auto", "{name}" }
                br {}
                small { {about.join(" · ")} }
            }
            // What came with a repository is removed there.
            if bible::own::is_own(&module.file) {
                button {
                    class: "outline secondary smaller-buttons",
                    aria_label: "{t!(\"general.delete\")}: {name}",
                    onclick: move |_| {
                        let file = file.clone();
                        let name = name.clone();
                        spawn(async move {
                            if !confirm_box(t!("detail.confirm_delete", name = name).to_string()).await {
                                return;
                            }
                            if let Err(error) = bible::own::remove(&file).await {
                                log::warn!("{name} was not removed: {error}");
                            }
                            refresh.request();
                        });
                    },
                    {t!("general.delete").to_string()}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::settings::{Repository, RepositoryType};

    /// A translation can be put into a repository that is a folder and may be
    /// written to, and lies there once, however often it is added.
    #[tokio::test]
    async fn a_translation_is_kept_in_a_local_repository() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().to_string_lossy().to_string();
        let repository = |name: &str, kind: RepositoryType, writable: bool| {
            let mut repository = Repository::new_local_folder(name.to_string(), String::new());
            repository.repository_type = kind;
            repository.writing_permissions = writable;
            repository
        };
        let settings = Settings {
            repositories: vec![
                repository(
                    "Locked",
                    RepositoryType::LocaleFilePath(path.clone()),
                    false,
                ),
                repository("Remote", RepositoryType::RemoteZip(path.clone()), true),
                repository("Church", RepositoryType::LocaleFilePath(path), true),
            ],
            ..Settings::default()
        };
        let places = places(&settings, Vec::new());
        let names: Vec<String> = places.iter().skip(1).map(Place::label).collect();
        assert_eq!(names, ["Church"]);

        let verses = br#"{"translation":{"id":"ONE","name":"Bible One","language":"en"},"verses":[{"book_num":43,"chapter":3,"verse":16,"text":"For God"}]}"#;
        let add = || keep("one.json", verses, places[1].clone());
        assert_eq!(add().await, Ok("ONE".to_string()));
        let written = folder.path().join("ONE.bible.json");
        assert!(written.is_file());

        assert!(add().await.is_err());
        assert_eq!(
            std::fs::read_dir(folder.path())
                .expect("the folder")
                .count(),
            1
        );

        // Another text under the name is not replaced.
        std::fs::write(&written, "{}").expect("a file");
        assert!(add().await.is_ok());
        assert_eq!(std::fs::read(&written).expect("the file"), b"{}");
        assert!(folder.path().join("ONE (2).bible.json").is_file());
    }

    #[test]
    fn a_psalm_title_and_a_heading_begin_paragraphs() {
        let verse = |verse: u8, paragraph: bool, heading: Option<&str>| cantara_bible::Verse {
            book: 19,
            chapter: 3,
            verse,
            end: None,
            text: format!("v{verse}"),
            paragraph,
            heading: heading.map(String::from),
        };
        let found = paragraphs_of(&[
            verse(0, false, Some("Trust")),
            verse(1, false, None),
            verse(2, false, None),
            verse(3, true, None),
        ]);
        let verses: Vec<usize> = found.iter().map(|part| part.verses.len()).collect();
        assert_eq!(verses, [1, 2, 1]);
        assert_eq!(found[0].heading.as_deref(), Some("Trust"));
    }

    /// Each as it counts, and a name two of them share only once.
    #[test]
    fn a_heading_cites_the_chapter_as_every_translation_counts_it() {
        let version =
            |name: &str, language: &str, reference: &str| cantara_bible::passage::Version {
                name: name.to_string(),
                language: language.to_string(),
                reference: reference.to_string(),
                ..Default::default()
            };
        let (references, names) = heading_of(&[
            version("One", "en", "Psalm 51"),
            version("Two", "el", "Psalm 50"),
            version("Three", "de", "Psalm 51"),
        ]);
        let both = [("Psalm 51", "en"), ("Psalm 50", "el")];
        assert_eq!(
            references,
            both.map(|(cited, language)| (cited.to_string(), language.to_string()))
        );
        for name in ["One", "Two", "Three"] {
            assert!(names.contains(name), "{name} in {names}");
        }
    }

    #[test]
    fn names_are_listed_as_in_a_sentence() {
        let names =
            |names: &[&str]| names_in_a_row(names.iter().map(|name| name.to_string()).collect());
        let between = t!("bible.names_between");
        let two = t!("bible.names_and", names = "KJV", last = "HFA").to_string();
        let three = t!(
            "bible.names_and",
            names = format!("KJV{between}HFA"),
            last = "CUVS"
        )
        .to_string();
        assert_eq!(names(&[]), "");
        assert_eq!(names(&["KJV"]), "KJV");
        assert_eq!(names(&["KJV", "HFA"]), two);
        assert_eq!(names(&["KJV", "HFA", "CUVS"]), three);
        assert!(three.contains("KJV") && three.contains("HFA") && three.contains("CUVS"));
    }

    #[test]
    fn hebrew_and_arabic_are_written_from_the_right() {
        assert_eq!(direction_of("he"), "rtl");
        assert_eq!(direction_of("ar-EG"), "rtl");
        assert_eq!(direction_of("de"), "ltr");
    }

    /// A translation with the first verses of John 3.
    fn small_bible(id: &str) -> bible::Bible {
        let verses = (1..=4).map(|verse| cantara_bible::Verse {
            book: 43,
            chapter: 3,
            verse,
            text: format!("{id} {verse}"),
            ..Default::default()
        });
        let translation = cantara_bible::Translation {
            id: id.to_string(),
            name: id.to_string(),
            language: id.to_string(),
            ..Default::default()
        };
        bible::Bible::new(translation, Default::default(), verses.collect())
    }

    /// The translations ticked in the selection, and whether they stand below
    /// each other.
    static TICKED: GlobalSignal<(Vec<&'static str>, bool)> = Signal::global(Default::default);

    /// Unticking the first of two translations panicked once, see
    /// `tests/dioxus_placement.rs`.
    #[test]
    fn translations_come_and_go_beside_a_passage() {
        fn page() -> Element {
            let (ids, stacked) = TICKED();
            let bibles: Vec<_> = ids.iter().map(|id| small_bible(id)).collect();
            let stretch = Stretch {
                book: 43,
                from: (3, 1),
                to: (3, 4),
            };
            let refs: Vec<_> = bibles.iter().collect();
            let passage = Passage::of(&refs, stretch, Display::default()).expect("John 3");
            rsx! {
                PassageText { passage, stacked }
            }
        }

        let choices: [&[&'static str]; 5] = [
            &["de"],
            &["en"],
            &["de", "en"],
            &["en", "de"],
            &["de", "en", "fr"],
        ];
        for stacked in [true, false] {
            for before in choices {
                for after in choices {
                    let tick = |dom: &VirtualDom, ids: &[&'static str]| {
                        dom.in_scope(ScopeId::ROOT, || *TICKED.write() = (ids.to_vec(), stacked));
                    };
                    let mut dom = VirtualDom::new(page);
                    tick(&dom, before);
                    dom.rebuild_in_place();
                    tick(&dom, after);
                    dom.render_immediate(&mut dioxus::dioxus_vdom::NoOpMutations);

                    let text = dioxus_ssr::render(&dom);
                    for id in ["de", "en", "fr"] {
                        assert_eq!(text.contains(&format!("{id} 4")), after.contains(&id));
                    }
                }
            }
        }
    }
}
