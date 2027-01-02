//! A song, read as words or as music, with its fields changed in place.

use super::editing::{OpenElement, said};
use super::inline_editable::InlineEditable;
use crate::components::chord_lines::ChordLines;
use crate::components::dialogs::confirm_box;
use crate::components::icons::{FaPlus, Icon};
use crate::components::note_size::{NoteSizeControl, TextSizeControl};
use crate::components::presentation_components::AbcNotationRenderer;
use crate::components::transposition::{TransposeControl, look_at, looked_at};
use crate::logic::chord_text;
use crate::logic::detail::DetailTab;
use crate::logic::element_files::{ElementFileError, is_editable_in_place};
use crate::logic::hymnals;
use crate::logic::jianpu::{marked, octave_of};
use crate::logic::settings::{try_settings, use_settings};
use crate::logic::song_directory;
use crate::logic::song_notation::{NotesLayout, staff_of, staff_of_part};
use crate::logic::sourcefiles::{SourceFile, read_source_file};
use cantara_songlib::exporter::slides::lyrics_for_reading;
use cantara_songlib::exporter::song_yml::song_yml_from_song;
use cantara_songlib::song::Song;
use dioxus::prelude::*;
use rust_i18n::t;

/// A song, read either as words or as music.
#[component]
pub(super) fn SongViewer(
    file: SourceFile,
    /// How songs are looked at. One without notes is shown as words all the
    /// same.
    tab: DetailTab,
    /// Told whether the song has notes, for the tabs above it.
    has_notes: Signal<bool>,
    /// The same for chords that can be written over the words.
    has_chords: Signal<bool>,
) -> Element {
    let mut song: Signal<Result<Song, String>> = use_signal(|| Err(String::new()));
    let mut status: Signal<Option<String>> = use_signal(|| None);
    let open_element: OpenElement = use_context();

    // Re-read whenever a different song is opened.
    use_effect(use_reactive!(|file| {
        let parsed = read_source_file(&file)
            .map_err(|error| error.to_string())
            .and_then(|content| {
                crate::logic::export::song_from_content(file.file_name(), &content)
                    .map_err(|error| format!("{error:?}"))
            });
        song.set(parsed);
        status.set(None);
    }));
    use_effect(move || {
        let found = song.read().as_ref().is_ok_and(Song::has_voice_content);
        if *has_notes.peek() != found {
            has_notes.set(found);
        }
        let found = song.read().as_ref().is_ok_and(chord_text::has_chords);
        if *has_chords.peek() != found {
            has_chords.set(found);
        }
    });

    let editable = is_editable_in_place(&file);

    // One place decides what a change means: apply it, write the file, and say
    // so if the write fails. Every editable field routes through here rather
    // than saving on its own.
    let shown = file.clone();
    let on_changed = {
        let file = file;
        move |updated: Song| {
            let file = file.clone();
            async move {
                let written = match song_yml_from_song(&updated) {
                    Ok(yml) => open_element.write(&file, &yml).await,
                    Err(error) => Err(ElementFileError::Export(error)),
                };
                match written {
                    // Nothing was written, so nothing has changed.
                    Ok(false) => return,
                    Ok(true) => status.set(None),
                    Err(error) => status.set(Some(said(&error))),
                }
                song.set(Ok(updated));
            }
        }
    };

    let mut settings = use_settings();
    let text_size = settings.read().song_text_size;

    rsx! {
        if !editable {
            p { class: "detail-hint", {t!("detail.only_yml_editable").to_string()} }
        }
        if let Some(message) = status() {
            p { class: "detail-error", role: "alert", "{message}" }
        }

        // In an element of its own, see `SongNotation`.
        div {
            match &*song.read() {
                Err(error) if error.is_empty() => rsx! {},
                Err(error) => rsx! { p { class: "detail-error", "{error}" } },
                Ok(current) if tab == DetailTab::Notation && current.has_voice_content() => rsx! {
                    SongNotation { file: shown, song: current.clone() }
                },
                Ok(current) if tab == DetailTab::Chords && chord_text::has_chords(current) => rsx! {
                    SongChords { file: shown, song: current.clone() }
                },
                Ok(current) => rsx! {
                    TextSizeControl {
                        size: text_size,
                        onchange: move |size: u16| {
                            settings.write().song_text_size = size;
                            settings.peek().save();
                        },
                    }
                    div { style: "font-size: {text_size}%;",
                        SongText {
                            song: current.clone(),
                            editable,
                            on_changed,
                        }
                    }
                },
            }
        }
    }
}

/// The lyrics, with the parts in the order they are sung and every language of
/// a part side by side.
#[component]
pub(crate) fn SongText(
    song: Song,
    /// Whether the song's file can be written back.
    editable: bool,
    /// Whether the chords are over the words, where the song has some.
    #[props(default)]
    chords: bool,
    /// The part to mark as the one being sung, as its position in the order.
    #[props(default)]
    current: Option<usize>,
    /// Called with the changed song; the caller saves it.
    #[props(default)]
    on_changed: EventHandler<Song>,
) -> Element {
    let default_language = song.default_language.clone();

    // Which hymnals the song is in stands apart from what else is known of it.
    let (hymnals, tags): (Vec<_>, Vec<_>) = song
        .tags()
        .iter()
        // What a SongBeamer file says of its chords in numbers. They are over
        // the words.
        .filter(|(key, _)| *key != "songbeamer_chords")
        .map(|(key, value)| (key.clone(), value.clone()))
        .partition(|(key, _)| hymnals::hymnary_key(key).is_some());

    rsx! {
        div { class: "detail-song-text",
            h4 {
                InlineEditable {
                    value: song.title.clone(),
                    editable,
                    on_commit: {
                        let song = song.clone();
                        move |title: String| {
                            let mut updated = song.clone();
                            updated.title = title;
                            on_changed.call(updated);
                        }
                    },
                }
            }

            // What the file records about the song — author, copyright, CCLI
            // number and whatever else it carries.
            dl { class: "detail-song-tags",
                for (key , value) in tags {
                    dt { {tag_label(&key)} }
                    dd {
                        InlineEditable {
                            key: "{key}",
                            value: value,
                            editable,
                            on_commit: {
                                let song = song.clone();
                                let key = key.clone();
                                move |new_value: String| {
                                    let mut updated = song.clone();
                                    updated.set_tag(&key, &new_value);
                                    on_changed.call(updated);
                                }
                            },
                        }
                        if editable {
                            RemoveButton {
                                label: t!("detail.remove_tag").to_string(),
                                name: tag_label(&key),
                                onremove: {
                                    let song = song.clone();
                                    move |()| {
                                        let mut updated = song.clone();
                                        updated.remove_tag(&key);
                                        on_changed.call(updated);
                                    }
                                },
                            }
                        }
                    }
                }
            }

            if !hymnals.is_empty() {
                ul { class: "detail-song-hymnals", aria_label: t!("detail.hymnals").to_string(),
                    for (tag , number) in hymnals {
                        HymnalPlace {
                            key: "{tag}",
                            hymnary: hymnals::hymnary_key(&tag).unwrap_or_default().to_string(),
                            number,
                            editable,
                            on_remove: {
                                let song = song.clone();
                                let tag = tag.clone();
                                move |()| {
                                    let mut updated = song.clone();
                                    updated.remove_tag(&tag);
                                    on_changed.call(updated);
                                }
                            },
                            on_commit: {
                                let song = song.clone();
                                move |number: String| {
                                    let mut updated = song.clone();
                                    updated.set_tag(&tag, &number);
                                    on_changed.call(updated);
                                }
                            },
                        }
                    }
                }
            }

            if editable {
                AddTagButton {
                    song: song.clone(),
                    on_changed,
                }
            }

            for (index , part) in song.ordered_parts().into_iter().enumerate() {
                div {
                    key: "{index}",
                    class: "detail-song-part",
                    "data-current": (current == Some(index)).then_some("true"),
                    div { class: "detail-song-part-header",
                        div { class: "detail-song-part-label", {crate::logic::detail::part_label(&song, part)} }

                        if editable {
                            PartControls {
                                song: song.clone(),
                                part_id: part.id(),
                                on_changed,
                            }
                        }
                    }

                    div { class: "detail-song-languages",
                        for (language , content) in part.all_lyrics() {
                            div { class: "detail-song-language",
                                span { class: "detail-song-language-code",
                                    {language_label(language, default_language.as_deref())}
                                }
                                if let Some(lines) = chord_text::lines_of(&song, part, content).filter(|_| chords) {
                                    div { class: "detail-song-chords", ChordLines { lines } }
                                } else {
                                    InlineEditable {
                                        // As it is stored while it is being
                                        // edited. Until then without the marks for
                                        // the notes: people sing from this page.
                                        value: content.content.clone(),
                                        shown: lyrics_for_reading(&content.content),
                                        multiline: true,
                                        editable,
                                        on_commit: {
                                            let song = song.clone();
                                            let part_id = part.id();
                                            let language = language.clone();
                                            move |text: String| {
                                                let mut updated = song.clone();
                                                // Addressed by part id, not by
                                                // position: a refrain appears
                                                // several times in the sung order
                                                // but is stored once, so editing
                                                // any occurrence changes that one.
                                                if let Some(part) = updated.part_mut(&part_id) {
                                                    let wanted =
                                                        cantara_songlib::song::SongPartContentType::Lyrics {
                                                            language: language.clone(),
                                                        };
                                                    for content in part.contents.iter_mut() {
                                                        if content.content_type == wanted {
                                                            chord_text::change_words(content, &text);
                                                        }
                                                    }
                                                }
                                                on_changed.call(updated);
                                            }
                                        },
                                    }
                                }
                            }
                        }
                    }

                    // A part may carry a melody without any words of its own.
                    if part.all_lyrics().next().is_none() {
                        p { class: "detail-song-empty", {t!("detail.no_lyrics").to_string()} }
                    }
                }
            }

            if editable {
                AddPartButton {
                    song: song.clone(),
                    on_changed,
                }

                OrderList {
                    song: song,
                    on_changed,
                }
            }
        }
    }
}

/// The number of a song in one hymnal, and which hymnal that is.
#[component]
fn HymnalPlace(
    /// The key of the hymnal.
    hymnary: String,
    number: String,
    editable: bool,
    on_commit: EventHandler<String>,
    on_remove: EventHandler<()>,
) -> Element {
    let directory = song_directory::current();
    let known = hymnals::hymnary(&directory.hymnaries, &hymnary);
    let short = hymnals::short_name(&directory.hymnaries, &hymnary);

    rsx! {
        li { title: known.map(|known| known.description.clone()),
            span { class: "hymnal-badge", "{short}" }
            strong {
                InlineEditable { value: number, editable, on_commit }
            }
            if let Some(known) = known {
                span { class: "detail-song-hymnal-name",
                    "{known.name}"
                    if let Some(year) = known.year {
                        " ({year})"
                    }
                }
            }
            if editable {
                RemoveButton {
                    label: t!("detail.remove_tag").to_string(),
                    name: "{short}",
                    onremove: on_remove,
                }
            }
        }
    }
}

/// Takes something out of the song, once the user has said yes: the file is
/// written at once, and a click that went wrong is not to cost a verse.
#[component]
fn RemoveButton(
    /// What the button does.
    label: String,
    /// What is about to go, as the question names it.
    name: String,
    onremove: EventHandler<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "outline secondary detail-remove",
            title: "{label}",
            aria_label: "{label}",
            onclick: move |_| {
                let question = t!("detail.confirm_remove", name = name).to_string();
                async move {
                    if confirm_box(question).await {
                        onremove.call(());
                    }
                }
            },
            "✕"
        }
    }
}

/// Moving, removing and translating one part.
#[component]
fn PartControls(
    song: Song,
    part_id: cantara_songlib::song::SongPartId,
    on_changed: EventHandler<Song>,
) -> Element {
    use crate::logic::detail::editing;

    let mut language = use_signal(String::new);
    let index = song.parts().iter().position(|part| part.id() == part_id);
    let last = song.parts().len().saturating_sub(1);
    let part_name = song
        .part(&part_id)
        .map(|part| crate::logic::detail::part_label(&song, part))
        .unwrap_or_default();

    rsx! {
        div { class: "detail-part-controls",
            button {
                r#type: "button",
                class: "outline secondary",
                disabled: index == Some(0),
                title: t!("detail.move_up").to_string(),
                aria_label: t!("detail.move_up").to_string(),
                onclick: {
                    let song = song.clone();
                    move |_| on_changed.call(editing::move_part(&song, &part_id, false))
                },
                "↑"
            }
            button {
                r#type: "button",
                class: "outline secondary",
                disabled: index == Some(last),
                title: t!("detail.move_down").to_string(),
                aria_label: t!("detail.move_down").to_string(),
                onclick: {
                    let song = song.clone();
                    move |_| on_changed.call(editing::move_part(&song, &part_id, true))
                },
                "↓"
            }

            input {
                r#type: "text",
                class: "detail-language-input",
                placeholder: t!("detail.language_placeholder").to_string(),
                value: "{language}",
                oninput: move |event| language.set(event.value()),
            }
            button {
                r#type: "button",
                class: "outline",
                disabled: language.read().trim().is_empty(),
                title: t!("detail.add_language").to_string(),
                onclick: {
                    let song = song.clone();
                    move |_| {
                        let code = language.read().trim().to_string();
                        language.set(String::new());
                        on_changed.call(editing::add_language(&song, &part_id, &code));
                    }
                },
                Icon { icon: FaPlus }
            }

            RemoveButton {
                label: t!("detail.remove_part").to_string(),
                name: part_name,
                onremove: {
                    let song = song.clone();
                    move |()| on_changed.call(editing::remove_part(&song, &part_id))
                },
            }
        }
    }
}

/// The ways this song can be sung.
///
/// The first entry is the song's default and stays; the others are the
/// alternatives — a short version for a service, say.
#[component]
fn OrderList(song: Song, on_changed: EventHandler<Song>) -> Element {
    use crate::logic::detail::{editing, order_label};
    use cantara_songlib::song::PartOrderRule;

    let mut name = use_signal(String::new);
    let mut error: Signal<Option<String>> = use_signal(|| None);

    let rules: [(&str, PartOrderRule); 2] = [
        (
            "detail.order_verse_first",
            PartOrderRule::VerseRefrainBridgeRefrain,
        ),
        (
            "detail.order_refrain_first",
            PartOrderRule::RefrainVerseBridgeRefrain,
        ),
    ];

    rsx! {
        div { class: "detail-orders",
            h5 { {t!("detail.orders").to_string()} }

            ul {
                for (index , order) in song.part_orders.iter().enumerate() {
                    li { key: "{index}",
                        span { {order_label(order)} }
                        if index > 0 {
                            RemoveButton {
                                label: t!("detail.remove_order").to_string(),
                                name: order_label(order),
                                onremove: {
                                    let song = song.clone();
                                    move |()| on_changed.call(editing::remove_order(&song, index))
                                },
                            }
                        }
                    }
                }
            }

            if let Some(message) = error() {
                p { class: "detail-error", "{message}" }
            }

            div { class: "detail-add-row",
                input {
                    r#type: "text",
                    placeholder: t!("detail.order_name_placeholder").to_string(),
                    value: "{name}",
                    oninput: move |event| name.set(event.value()),
                }
                for (key , rule) in rules {
                    button {
                        key: "{key}",
                        r#type: "button",
                        class: "outline",
                        disabled: name.read().trim().is_empty(),
                        onclick: {
                            let song = song.clone();
                            move |_| {
                                let wanted = name.read().clone();
                                match editing::add_order(&song, &wanted, rule.clone()) {
                                    Ok(updated) => {
                                        name.set(String::new());
                                        error.set(None);
                                        on_changed.call(updated);
                                    }
                                    Err(message) => error.set(Some(message)),
                                }
                            }
                        },
                        Icon { icon: FaPlus }
                        { t!(key).to_string() }
                    }
                }
            }
        }
    }
}

/// Adds a tag to the song.
#[component]
fn AddTagButton(song: Song, on_changed: EventHandler<Song>) -> Element {
    let mut key = use_signal(String::new);
    let mut value = use_signal(String::new);

    rsx! {
        div { class: "detail-add-row",
            input {
                r#type: "text",
                placeholder: t!("detail.new_tag_placeholder").to_string(),
                value: "{key}",
                oninput: move |event| key.set(event.value()),
            }
            input {
                r#type: "text",
                placeholder: t!("detail.new_tag_value_placeholder").to_string(),
                value: "{value}",
                oninput: move |event| value.set(event.value()),
            }
            button {
                r#type: "button",
                class: "outline",
                disabled: key.read().trim().is_empty(),
                onclick: {
                    let song = song;
                    move |_| {
                        let name = key.read().trim().to_string();
                        if name.is_empty() {
                            return;
                        }
                        let tag_value = value.read().trim().to_string();
                        let mut updated = song.clone();
                        updated.set_tag(&name, &tag_value);
                        key.set(String::new());
                        value.set(String::new());
                        on_changed.call(updated);
                    }
                },
                Icon { icon: FaPlus }
                { t!("detail.add_tag").to_string() }
            }
        }
    }
}

/// Adds a part to the song.
///
/// Adds it to the *stored* parts. The sung order is derived from those, so a
/// refrain that recurs after every stanza still appears once here — adding a
/// stanza does not mean inserting it into the sequence by hand.
#[component]
fn AddPartButton(song: Song, on_changed: EventHandler<Song>) -> Element {
    use cantara_songlib::song::SongPartType;

    let choices: [(&str, SongPartType); 4] = [
        ("song_part.verse", SongPartType::Verse),
        ("song_part.chorus", SongPartType::Chorus),
        ("song_part.bridge", SongPartType::Bridge),
        ("song_part.prechorus", SongPartType::PreChorus),
    ];

    rsx! {
        div { class: "detail-add-row",
            span { { t!("detail.add_part").to_string() } }
            for (key , part_type) in choices {
                button {
                    key: "{key}",
                    r#type: "button",
                    class: "outline",
                    onclick: {
                        let song = song.clone();
                        move |_| {
                            let mut updated = song.clone();
                            updated.add_part_of_type(part_type, None);
                            on_changed.call(updated);
                        }
                    },
                    Icon { icon: FaPlus }
                    { t!(key).to_string() }
                }
            }
        }
    }
}

/// How a tag is headed.
///
/// The common ones get a translated name; anything else keeps the key the file
/// used, because a song may carry tags Cantara knows nothing about and dropping
/// them would lose information the author put there on purpose.
pub fn tag_label(key: &str) -> String {
    if let Some(hymnary) = hymnals::hymnary_key(key) {
        return hymnals::hymnary(&song_directory::current().hymnaries, hymnary)
            .map_or_else(|| hymnary.to_string(), |known| known.name.clone());
    }
    let translated = match key.to_lowercase().as_str() {
        "author" => Some("detail.tag_author"),
        "composer" => Some("detail.tag_composer"),
        "copyright" => Some("detail.tag_copyright"),
        "ccli" | "ccli_number" | "ccli-number" => Some("detail.tag_ccli"),
        "publisher" => Some("detail.tag_publisher"),
        "year" => Some("detail.tag_year"),
        "melody" => Some("detail.tag_melody"),
        "translation" | "translator" => Some("detail.tag_translation"),
        _ => None,
    };

    match translated {
        Some(key) => t!(key).to_string(),
        None => key.to_string(),
    }
}

/// How a part's language is labelled in the text view.
fn language_label(
    language: &cantara_songlib::song::LyricLanguage,
    default_language: Option<&str>,
) -> String {
    match language {
        cantara_songlib::song::LyricLanguage::Specific(code) => code.clone(),
        cantara_songlib::song::LyricLanguage::Default => default_language
            .map(|code| code.to_string())
            .unwrap_or_else(|| t!("detail.default_language").to_string()),
    }
}

/// The words with the chords over them, in the key the notes are looked at in.
///
/// To read and to play from. What a file has are chords beside a melody, and
/// not the places this shows them at, so nothing is changed here.
#[component]
fn SongChords(file: SourceFile, song: Song) -> Element {
    let mut settings = use_settings();
    let chosen = looked_at(&file);
    let semitones =
        chosen.unwrap_or_else(|| crate::logic::transposition::saved(&settings.read(), &file));
    let size = settings.read().song_text_size;
    let mut transposed = song.clone();
    crate::logic::transposition::apply(&mut transposed, semitones);

    rsx! {
        TransposeControl {
            file: file.clone(),
            song,
            chosen,
            onchange: move |chosen: Option<i8>| look_at(&file, chosen),
        }
        TextSizeControl {
            size,
            onchange: move |size: u16| {
                settings.write().song_text_size = size;
                settings.peek().save();
            },
        }
        div { style: "font-size: {size}%;",
            SongText { song: transposed, editable: false, chords: true }
        }
    }
}

/// The melody, engraved so it can be played from the screen.
#[component]
pub(super) fn SongNotation(file: SourceFile, song: Song) -> Element {
    let mut settings = use_settings();
    let chosen = looked_at(&file);
    let semitones =
        chosen.unwrap_or_else(|| crate::logic::transposition::saved(&settings.read(), &file));
    let size = settings.read().notation_size;
    let layout = settings.read().notation_layout;
    let zoom = crate::logic::paper::factor(size);

    rsx! {
        TransposeControl {
            file: file.clone(),
            song: song.clone(),
            chosen,
            onchange: move |chosen: Option<i8>| look_at(&file, chosen),
        }
        if song.has_voice_content() {
            NotesLayoutChoice {
                layout,
                onchange: move |layout| {
                    settings.write().notation_layout = layout;
                    settings.peek().save();
                },
            }
            NoteSizeControl {
                size,
                onchange: move |size: u16| {
                    settings.write().notation_size = size;
                    settings.peek().save();
                },
            }
        }
        div {
            if settings.read().notation_title {
                h4 { class: "detail-notation-title", "{song.title}" }
            }
        }
        // In an element of its own: Dioxus 0.8.0-alpha.4 panics when an `if`
        // comes to be empty and a component right after it changes what it
        // consists of in the same step.
        div {
            match layout {
                NotesLayout::Whole => rsx! {
                    SongStaff { song, semitones, zoom }
                },
                NotesLayout::AsSung => rsx! {
                    SungStaffs { song, semitones, zoom }
                },
            }
        }
    }
}

/// The notes of a song, moved by `semitones`.
#[component]
pub(crate) fn SongStaff(
    song: Song,
    #[props(default)] semitones: i8,
    /// How large the notes and the words under them are drawn. Where a single
    /// bar needs more than the page, it has to be moved sideways.
    #[props(default = 1.0)]
    size: f32,
    /// The same, but nothing becomes wider than the page.
    #[props(default = 1.0)]
    zoom: f64,
    /// See [`AbcNotationRenderer`].
    #[props(default = 1.0)]
    column: f64,
) -> Element {
    let settings = use_settings();
    let jianpu = use_memo(move || settings.read().jianpu);
    let engraved = use_memo(use_reactive!(|(song, semitones)| {
        let mut song = song;
        crate::logic::transposition::apply(&mut song, semitones);
        staff_of(&song).map(|abc| crate::logic::jianpu::written(&abc, &song, jianpu()))
    }));

    rsx! {
        Staff { abc: engraved.read().clone(), size, zoom, column }
    }
}

/// The notes of a song written out: every part as often and in the order it is
/// sung, each with its own words.
#[component]
pub(crate) fn SungStaffs(
    song: Song,
    #[props(default)] semitones: i8,
    /// See [`SongStaff`] for both.
    #[props(default = 1.0)]
    size: f32,
    #[props(default = 1.0)] zoom: f64,
    /// The part to mark as the one being sung, as its position in the order.
    #[props(default)]
    current: Option<usize>,
) -> Element {
    let settings = use_hook(try_settings);
    let jianpu = use_memo(move || settings.is_some_and(|settings| settings.read().jianpu));
    let parts = use_memo(use_reactive!(|(song, semitones)| {
        let mut song = song;
        crate::logic::transposition::apply(&mut song, semitones);
        // Of the whole song, so that a digit is the same note in every part.
        let octave = jianpu().then(|| octave_of(&song)).flatten();
        song.ordered_parts()
            .into_iter()
            .map(|part| {
                let words: Vec<String> = part
                    .all_lyrics()
                    .map(|(_, words)| lyrics_for_reading(&words.content))
                    .collect();
                (
                    crate::logic::detail::part_label(&song, part),
                    staff_of_part(&song, part).map(|staff| staff.map(|abc| marked(&abc, octave))),
                    words,
                )
            })
            .collect::<Vec<_>>()
    }));

    let text_size = (f64::from(size) * zoom * 100.0).round();

    rsx! {
        for (index , (label , staff , words)) in parts.read().iter().cloned().enumerate() {
            section {
                key: "{index}",
                class: "sung-part",
                "data-current": (current == Some(index)).then_some("true"),
                div { class: "detail-song-part-label", "{label}" }
                match staff {
                    Some(abc) => rsx! {
                        Staff { abc, size, zoom }
                    },
                    // Spoken, or sung to a melody that nobody wrote down.
                    None => rsx! {
                        for text in words {
                            pre { style: "font-size: {text_size}%;", "{text}" }
                        }
                    },
                }
            }
        }
    }
}

/// Whether the notes are compact or written out as they are sung.
#[component]
pub(crate) fn NotesLayoutChoice(
    layout: NotesLayout,
    /// What the place it stands in has to say about its looks.
    #[props(default)]
    class: String,
    onchange: EventHandler<NotesLayout>,
) -> Element {
    rsx! {
        div { role: "group", class: "detail-tabs notes-layout {class}",
            for offered in NotesLayout::ALL {
                button {
                    key: "{offered.label_key()}",
                    r#type: "button",
                    class: if offered != layout { "outline" },
                    aria_pressed: if offered == layout { "true" } else { "false" },
                    title: t!(offered.help_key()).to_string(),
                    onclick: move |_| onchange.call(offered),
                    { t!(offered.label_key()).to_string() }
                }
            }
        }
    }
}

/// Notes that have been written already, as a staff or as digits. See [`SongStaff`] for the sizes.
#[component]
pub(crate) fn Staff(
    abc: Result<String, String>,
    #[props(default = 1.0)] size: f32,
    #[props(default = 1.0)] zoom: f64,
    #[props(default = 1.0)] column: f64,
) -> Element {
    rsx! {
        match abc {
            Ok(abc) => rsx! {
                div { class: "detail-song-notation",
                    AbcNotationRenderer {
                        abc_notation: abc,
                        notation_font: crate::logic::settings::FontRepresentation::default(),
                        lyrics_font_size: crate::logic::settings::CssSize::Pt(14.0 * size),
                        staff_line_height: 1.0,
                        scale: f64::from(size),
                        zoom,
                        column,
                        is_page: true,
                        // This is a page, not a slide: the staff takes the
                        // page's text colour so it stays legible in both the
                        // light and the dark theme.
                        inherit_color: true,
                    }
                }
            },
            Err(error) => rsx! {
                p { class: "detail-error", {t!("detail.no_notation", reason = error).to_string()} }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cantara_songlib::exporter::abc::{AbcSettings, abc_from_song};
    use cantara_songlib::song::{LyricLanguage, SongPartContentType};

    /// A change has to survive the round trip through the exporter, otherwise
    /// saving would quietly drop what the user just typed.
    #[test]
    fn test_an_edit_survives_the_round_trip() {
        let content =
            std::fs::read_to_string("testfiles/Sei nicht stolz auf das, was du bist.song.yml")
                .unwrap();
        let mut song = crate::logic::export::song_from_content(
            "Sei nicht stolz auf das, was du bist.song.yml",
            &content,
        )
        .unwrap();

        song.title = "Ein anderer Titel".to_string();
        song.set_tag("composer", "J. S. Bach");

        let yml = song_yml_from_song(&song).expect("export");
        let reloaded = crate::logic::export::song_from_content("x.song.yml", &yml).unwrap();

        assert_eq!(reloaded.title, "Ein anderer Titel");
        assert_eq!(
            reloaded.tags().get("composer").map(String::as_str),
            Some("J. S. Bach")
        );
        // And nothing else was lost on the way.
        assert_eq!(reloaded.parts().len(), song.parts().len());
        assert!(
            abc_from_song(&reloaded, &AbcSettings::default()).is_ok(),
            "the melody has to survive a save"
        );
    }

    /// A refrain is stored once but sung several times. Editing it has to
    /// change that one stored part, whichever occurrence was clicked.
    #[test]
    fn test_editing_a_refrain_changes_the_single_stored_part() {
        let content =
            std::fs::read_to_string("testfiles/Sei nicht stolz auf das, was du bist.song.yml")
                .unwrap();
        let mut song = crate::logic::export::song_from_content(
            "Sei nicht stolz auf das, was du bist.song.yml",
            &content,
        )
        .unwrap();

        let refrain_id = song
            .parts()
            .iter()
            .find(|part| part.part_type == cantara_songlib::song::SongPartType::Refrain)
            .map(|part| part.id())
            .expect("the reference song has a refrain");

        let occurrences = song
            .ordered_parts()
            .iter()
            .filter(|part| part.id() == refrain_id)
            .count();
        assert!(occurrences > 1, "the refrain should recur");

        let part = song.part_mut(&refrain_id).unwrap();
        for content in part.contents.iter_mut() {
            content.content = "geändert".to_string();
        }

        let changed = song
            .ordered_parts()
            .iter()
            .filter(|part| part.id() == refrain_id)
            .count();
        assert_eq!(
            changed, occurrences,
            "every occurrence shows the one stored part"
        );
    }

    /// A song's metadata is worth reading, and a tag Cantara has no word for
    /// must keep the key the file used rather than disappear.
    #[test]
    fn test_tag_labels() {
        rust_i18n::set_locale("en");

        assert_eq!(tag_label("author"), "Author");
        assert_eq!(tag_label("CCLI"), "CCLI number");
        // Unknown to Cantara, so the author's own wording stands.
        assert_eq!(tag_label("arrangement_note"), "arrangement_note");
        assert_eq!(tag_label("reference.de-eg"), "Evangelisches Gesangbuch");
        assert_eq!(tag_label("reference.de-xy"), "de-xy");
    }

    /// Everything that can be added to a song can be taken out again, and
    /// nothing of one that is only looked at.
    #[test]
    fn test_tags_and_parts_can_be_removed_where_the_song_can_be_edited() {
        #[component]
        fn Root(song: Song, editable: bool) -> Element {
            rsx! { SongText { song, editable } }
        }
        let mut song = Song::new("Ein Lied");
        song.set_tag("author", "Somebody");
        song.set_tag("reference.de-eg", "258");
        for _ in 0..2 {
            song.add_part_of_type(cantara_songlib::song::SongPartType::Verse, None);
        }
        let buttons = |editable| {
            let song = song.clone();
            let mut dom = VirtualDom::new_with_props(Root, RootProps { song, editable });
            dom.rebuild_in_place();
            dioxus_ssr::render(&dom).matches("detail-remove").count()
        };
        // The tag, the hymnal and both verses.
        assert_eq!(buttons(true), 4);
        assert_eq!(buttons(false), 0);
    }

    /// The choice in the settings decides how the detail view writes notes, and
    /// the key they are looked at in holds for both ways.
    #[test]
    fn test_the_notes_are_compact_or_as_they_are_sung() {
        #[component]
        fn Root(layout: NotesLayout, semitones: i8) -> Element {
            use_context_provider(|| {
                let settings = crate::logic::settings::Settings {
                    notation_layout: layout,
                    ..Default::default()
                };
                crate::logic::settings::SettingsContext(Signal::new(settings))
            });
            let name = "Amazing Grace.song.yml";
            let content = std::fs::read_to_string(format!("testfiles/{name}")).unwrap();
            let song = crate::logic::export::song_from_content(name, &content).unwrap();
            let file = SourceFile {
                name: name.to_string(),
                path: format!("testfiles/{name}").into(),
                file_type: crate::logic::sourcefiles::SourceFileType::Song,
                md5_hash: None,
                relative_path: None,
            };
            rsx! {
                SongNotation { file, song: song.clone() }
                div { id: "moved", SungStaffs { song, semitones } }
            }
        }
        let drawn = |layout, semitones| {
            let mut dom = VirtualDom::new_with_props(Root, RootProps { layout, semitones });
            dom.rebuild_in_place();
            let html = dioxus_ssr::render(&dom);
            let (view, moved) = html.split_once("id=\"moved\"").unwrap();
            (view.to_string(), moved.to_string())
        };
        let (compact, as_it_is) = drawn(NotesLayout::Whole, 0);
        assert_eq!(compact.matches("data-abc=").count(), 1);
        assert!(!compact.contains("sung-part"));

        let (sung, moved) = drawn(NotesLayout::AsSung, 2);
        assert_eq!(sung.matches("data-abc=").count(), 3, "a staff per verse");
        assert_eq!(sung.matches("class=\"sung-part\"").count(), 3);
        assert_ne!(as_it_is, moved, "in another key");
    }

    /// A number means something once it says of which hymnal.
    #[test]
    fn test_the_hymnals_of_a_song_are_named() {
        #[component]
        fn Root(song: Song) -> Element {
            rsx! { SongText { song, editable: false } }
        }
        let drawn = |tags: &[(&str, &str)]| {
            let mut song = Song::new("Ein Lied");
            for (tag, value) in tags {
                song.set_tag(tag, value);
            }
            let mut dom = VirtualDom::new_with_props(Root, RootProps { song });
            dom.rebuild_in_place();
            dioxus_ssr::render(&dom)
        };

        let html = drawn(&[
            ("author", "Somebody"),
            ("reference.de-eg", "258"),
            ("reference.de-xy", "7"),
        ]);
        for expected in [
            r#"<span class="hymnal-badge">EG</span>"#,
            "258",
            "Evangelisches Gesangbuch",
            "(1993)",
            "Ohne Regionalteile",
            // Not in the list, and shown all the same.
            r#"<span class="hymnal-badge">de-xy</span>"#,
            "Somebody",
        ] {
            assert!(html.contains(expected), "no {expected} in {html}");
        }
        assert!(!html.contains("reference."), "a raw tag in {html}");
        assert!(!drawn(&[("author", "Somebody")]).contains("detail-song-hymnals"));
    }

    /// A part tagged with a language shows that code; one left at the song's
    /// default shows the song's own language rather than a blank chip.
    #[test]
    fn test_language_labels() {
        assert_eq!(
            language_label(&LyricLanguage::Specific("de".to_string()), Some("en")),
            "de"
        );
        assert_eq!(language_label(&LyricLanguage::Default, Some("de")), "de");
    }

    /// The example the detail view is built around has to read cleanly: parts
    /// in sung order, several languages, and a voice to engrave.
    #[test]
    fn test_the_reference_song_reads() {
        let path = "testfiles/Sei nicht stolz auf das, was du bist.song.yml";
        let content = std::fs::read_to_string(path).unwrap();

        let song = crate::logic::export::song_from_content(
            "Sei nicht stolz auf das, was du bist.song.yml",
            &content,
        )
        .expect("the reference song must parse");

        let parts = song.ordered_parts();
        assert!(parts.len() > 1, "the sung order should repeat parts");

        let has_voice = song.parts().iter().any(|part| {
            part.contents
                .iter()
                .any(|content| content.content_type == SongPartContentType::LeadVoice)
        });
        assert!(has_voice, "the reference song carries a melody");

        assert!(
            abc_from_song(&song, &AbcSettings::default()).is_ok(),
            "the melody has to engrave"
        );
    }
}
