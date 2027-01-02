//! Whether what Cantara 3.0 promised still holds.
//!
//! `docs/specs/0017-compatibility.md` says what was promised. The documents in
//! `fixtures/contracts/3.0/` are what 3.0 wrote, with something in every field,
//! and are not to be changed once it is released. Until then
//! `UPDATE_CONTRACTS=1 cargo test compatibility` writes them anew.
//!
//! Two questions are asked of each: is anything missing once it has been read
//! and written again, and what happens to it when a later Cantara has put
//! something in that is not known here.

#![allow(
    clippy::field_reassign_with_default,
    reason = "a design's template keeps a field private, so `..Default::default()` is not available"
)]

use crate::logic::bible::Passage;
use crate::logic::presentation::{build_presentation, create_amazing_grace_presentation};
use crate::logic::selection_io::{
    AssetOrigin, MANIFEST_NAME, ResolvedItem, SelectionDocument, SelectionFormat, SelectionIoError,
    read_selection, selected_item_of, write_selection,
};
use crate::logic::settings::{
    MonitorDesign, MonitorWidget, PresentationDesign, PresentationDesignSettings,
    PresentationDesignTemplate, Settings, SlideSettings, SlideTimerSettings, SlideTransition,
    SongSlideSettings, WidgetKind, WidgetPlacement,
};
use crate::logic::settings_io::{
    DESIGN_MANIFEST, ImportedFile, read_design, read_import, write_design, write_slide_settings,
};
use crate::logic::song_options::{SongContent, SongOrder};
use crate::logic::sourcefiles::{SourceFile, SourceFileType, SourceReadError};
use crate::logic::states::{
    RunningPresentation, SelectedItemRepresentation, SlideChapter, VideoSettings, ViewDivision,
};
use cantara_songlib::slides::{Slide, SlideContent};
use serde_json::{Value, json};
use std::path::PathBuf;
use uuid::Uuid;

// ── The documents ────────────────────────────────────────────────────────────

/// The document of that name, or `current` where they are written anew.
fn contract(name: &str, current: impl FnOnce() -> Value) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/contracts/3.0")
        .join(name);
    if std::env::var("UPDATE_CONTRACTS").is_ok() {
        let text = serde_json::to_string_pretty(&current()).expect("JSON") + "\n";
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(&path, text).expect("written");
    }
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
    serde_json::from_str(&text).expect("JSON")
}

/// Everything `before` says, `after` has to say as well. It may say more.
fn nothing_is_missing(before: &Value, after: &Value, at: &str) {
    match (before, after) {
        (Value::Object(before), Value::Object(after)) => {
            for (name, value) in before {
                let at = format!("{at}/{name}");
                let now = after.get(name).unwrap_or_else(|| panic!("{at} is gone"));
                nothing_is_missing(value, now, &at);
            }
        }
        (Value::Array(before), Value::Array(after)) => {
            assert_eq!(before.len(), after.len(), "{at}");
            for (index, (before, after)) in before.iter().zip(after).enumerate() {
                nothing_is_missing(before, after, &format!("{at}/{index}"));
            }
        }
        _ => assert_eq!(before, after, "{at}"),
    }
}

/// What a plugin might have to say, in a place that has no name for it.
fn plugin() -> Value {
    json!({ "id": "org.example.liturgy", "version": "1.2", "data": { "psalm": 23, "size": 1.5 } })
}

fn archive(manifest_name: &str, manifest: &Value) -> Vec<u8> {
    use std::io::Write;

    let mut files = vec![(manifest_name.to_string(), manifest.to_string().into_bytes())];
    for item in manifest["items"].as_array().into_iter().flatten() {
        if let Some(file) = item["file"].as_str()
            && !files.iter().any(|(name, _)| name == file)
        {
            files.push((file.to_string(), content_of(file)));
        }
    }
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        archive
            .start_file(name, zip::write::SimpleFileOptions::default())
            .expect("started");
        archive.write_all(&bytes).expect("written");
    }
    archive.finish().expect("finished").into_inner()
}

/// What a file holds does not matter here, as long as it is always the same
/// and another for every file.
fn content_of(path: &str) -> Vec<u8> {
    let name = path.rsplit('/').next().unwrap_or(path);
    format!("the content of {name}").into_bytes()
}

fn read_asset(file: &SourceFile) -> Result<Vec<u8>, SourceReadError> {
    Ok(content_of(file.file_name()))
}

fn manifest_in(bytes: &[u8], name: &str) -> Value {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).expect("an archive");
    serde_json::from_reader(archive.by_name(name).expect("a manifest")).expect("JSON")
}

// ── What 3.0 has in them ─────────────────────────────────────────────────────

fn design(name: &str) -> PresentationDesign {
    let mut template = PresentationDesignTemplate::default();
    template.title_bold = true;
    template.content_box = Some(Default::default());
    PresentationDesign {
        name: name.to_string(),
        description: "For the evening".to_string(),
        presentation_design_settings: PresentationDesignSettings::Template(template),
        unknown: Default::default(),
    }
}

fn monitor_design() -> PresentationDesign {
    PresentationDesign {
        presentation_design_settings: PresentationDesignSettings::Monitor(MonitorDesign {
            widgets: vec![
                MonitorWidget {
                    kind: WidgetKind::Clock { with_date: true },
                    placement: WidgetPlacement::TopLeft,
                },
                MonitorWidget {
                    kind: WidgetKind::ChapterTimer {
                        warn_after_seconds: Some(1200),
                    },
                    placement: WidgetPlacement::BottomRight,
                },
            ],
            ..MonitorDesign::default()
        }),
        ..design("Stage")
    }
}

fn division() -> SlideSettings {
    SlideSettings {
        max_lines: Some(4),
        jianpu: true,
        ..SlideSettings::default()
    }
}

fn items() -> Vec<SelectedItemRepresentation> {
    let item = |name: &str| {
        let kind = SourceFileType::of(name).expect("a kind of file");
        let title = SourceFileType::display_name(name);
        SelectedItemRepresentation::for_test(&title, &format!("/library/{name}"), kind)
    };

    let mut song = item("Amazing Grace.song");
    song.presentation_design_option = Some(design("Dark"));
    song.slide_settings_option = Some(division());
    song.stream_design_option = Some(monitor_design());
    song.stream_slide_settings_option = Some(SlideSettings::default());
    song.timer_settings_option = Some(SlideTimerSettings::default());
    song.transition_effect = SlideTransition::Morph;
    song.song_options.order = Some(SongOrder::Custom(vec!["verse.1".to_string()]));
    song.song_options.languages = vec!["en".to_string()];
    song.song_options.content = Some(SongContent::NotesAndChords);
    song.song_options.transpose = Some(-2);

    let mut document = item("Handout.pdf");
    document.pdf_pages = "1-3+6".to_string();

    let mut video = item("Welcome.mp4");
    video.video_settings = VideoSettings {
        autostart: false,
        looping: true,
    };

    let mut text = item("Notices.md");
    text.inline_markdown = Some("# Notices".to_string());

    let passage = crate::logic::bible::item_of(Passage {
        title: "Reading".to_string(),
        heading: "John 3:16".to_string(),
        ..Passage::default()
    });

    vec![song, document, video, text, passage, item("Banner.png")]
}

fn written(items: &[SelectedItemRepresentation]) -> Value {
    let file = write_selection(items, SelectionFormat::CantaraZip, "Service", &read_asset)
        .expect("written");
    manifest_in(&file.bytes, MANIFEST_NAME)
}

fn selection() -> Value {
    contract("selection.json", || written(&items()))
}

fn read(manifest: &Value) -> Result<SelectionDocument, SelectionIoError> {
    read_selection(&archive(MANIFEST_NAME, manifest), "Service.cantara.zip")
}

/// The running order a document opens as.
fn opened(document: &SelectionDocument) -> Vec<SelectedItemRepresentation> {
    let element = |item: &crate::logic::selection_io::DocumentItem| {
        let path = item
            .content
            .is_some()
            .then(|| PathBuf::from("/library").join(&item.file_name));
        let resolved = ResolvedItem {
            item: item.clone(),
            origin: AssetOrigin::New,
        };
        selected_item_of(&resolved, path).expect("an element")
    };
    document.items.iter().map(element).collect()
}

fn presentation() -> Value {
    contract("presentation.json", || {
        let mut presentation =
            create_amazing_grace_presentation(&design("Dark"), &SlideSettings::default());
        let chapter = &mut presentation.presentation[0];
        chapter.id = Uuid::from_u128(1);
        chapter.timer_settings_option = Some(SlideTimerSettings::default());
        chapter.view_slides.insert(
            Uuid::from_u128(2),
            ViewDivision {
                design: Some(monitor_design()),
                slides: chapter.slides.clone(),
                map: (0..chapter.slides.len()).collect(),
            },
        );
        let media = SourceFile {
            name: "Media".to_string(),
            path: PathBuf::from("/library/Welcome.mp4"),
            file_type: SourceFileType::Video,
            md5_hash: None,
            relative_path: Some("Videos/Welcome.mp4".to_string()),
        };
        let picture = json!({
            "slide_content": { "SimplePicture": { "picture_path": "/library/Banner.png" } },
            "linked_file": null,
        });
        let slides = vec![
            Slide::new_video_slide("/library/Welcome.mp4".to_string(), true, false),
            Slide::new_pdf_page_slide("/library/Handout.pdf".to_string(), 2),
            serde_json::from_value(picture).expect("a picture"),
            Slide::new_empty_slide(true),
        ];
        let mut media = SlideChapter::new(slides, media, None, None);
        media.id = Uuid::from_u128(3);
        presentation.presentation.push(media);
        serde_json::to_value(presentation).expect("JSON")
    })
}

// ── Nothing is missing ───────────────────────────────────────────────────────

/// What the writing Cantara says about itself changes with every version.
fn without_writer(mut document: Value) -> Value {
    if let Value::Object(fields) = &mut document {
        fields.remove("created_by");
    }
    document
}

#[test]
fn a_running_order_of_3_0_is_written_as_it_was_read() {
    let selection = without_writer(selection());
    let document = read(&selection).expect("reads");
    assert_eq!(document.items.len(), 6);
    nothing_is_missing(&selection, &written(&opened(&document)), "");
}

#[test]
fn a_design_of_3_0_is_written_as_it_was_read() {
    let written = |design: &PresentationDesign| {
        let (_, bytes) = write_design(design, &read_asset).expect("written");
        manifest_in(&bytes, DESIGN_MANIFEST)
    };
    for (name, current) in [
        ("design.json", design("Dark")),
        ("monitor-design.json", monitor_design()),
    ] {
        let stored = without_writer(contract(name, || written(&current)));
        let package = read_design(&archive(DESIGN_MANIFEST, &stored)).expect("reads");
        nothing_is_missing(&stored, &written(&package.design), name);
    }
}

#[test]
fn a_division_of_3_0_is_written_as_it_was_read() {
    let written = |division: &SongSlideSettings| -> Value {
        let (_, bytes) = write_slide_settings(division, 0).expect("written");
        serde_json::from_slice(&bytes).expect("JSON")
    };
    let current = || {
        written(&SongSlideSettings {
            name: "Four lines".to_string(),
            description: "For the small hall".to_string(),
            settings: division(),
        })
    };
    let mut stored = without_writer(contract("slide-settings.json", current));
    stored["slide_settings"]["plugin"] = plugin();
    let text = stored.to_string();
    let Ok(ImportedFile::SlideSettings(read)) = read_import(text.as_bytes(), "x.json") else {
        panic!("not read as a division");
    };
    assert_eq!(
        read.settings.unknown.len(),
        1,
        "{:?}",
        read.settings.unknown
    );
    nothing_is_missing(&stored, &written(&read), "");

    stored["version"] = json!(99);
    assert!(matches!(
        read_import(stored.to_string().as_bytes(), "x.json"),
        Err(SelectionIoError::TooNew { found: 99, .. })
    ));
}

#[test]
fn a_shared_presentation_of_3_0_is_understood() {
    let stored = presentation();
    let read: RunningPresentation = serde_json::from_value(stored.clone()).expect("reads");
    nothing_is_missing(&stored, &serde_json::to_value(read).expect("JSON"), "");
}

// ── Something of a later Cantara in them ─────────────────────────────────────

/// 3.0 opens a running order with plugins in it and saves it. 3.1 opens it
/// again, and everything is there.
#[test]
fn what_a_later_cantara_put_into_a_running_order_stays_in_it() {
    let mut selection = without_writer(selection());
    for item in selection["items"].as_array_mut().expect("elements") {
        item["plugin"] = plugin();
    }
    selection["designs"][0]["plugin_widgets"] = json!([plugin()]);
    selection["designs"][0]["presentation_design_settings"]["Template"]["plugin"] = plugin();
    selection["designs"][1]["presentation_design_settings"]["Monitor"]["plugin"] = plugin();
    selection["designs"][1]["presentation_design_settings"]["Monitor"]["base"]["plugin"] = plugin();
    selection["slide_settings"][0]["plugin"] = plugin();

    let items = opened(&read(&selection).expect("reads"));
    nothing_is_missing(&selection, &written(&items), "");
}

#[test]
fn what_a_later_cantara_put_into_the_settings_stays_in_them() {
    let mut stored = Settings::started_fresh();
    stored.presentation_designs = vec![design("Dark"), monitor_design()];
    let mut stored = serde_json::to_value(stored).expect("JSON");
    stored["plugins"] = json!([plugin()]);
    stored["views"][0]["plugin"] = plugin();
    stored["song_slide_settings"][0]["plugin"] = plugin();
    stored["presentation_designs"][0]["plugin_widgets"] = json!([plugin()]);
    stored["presentation_designs"][1]["presentation_design_settings"]["Monitor"]["plugin"] =
        plugin();

    let read = Settings::from_stored(&stored.to_string()).expect("reads");
    assert_eq!(read.unknown.keys().collect::<Vec<_>>(), ["plugins"]);
    nothing_is_missing(&stored, &serde_json::to_value(read).expect("JSON"), "");
}

/// Not how a later 3.x is to do it, but if it does: the rest is still there,
/// and every element has the design it had.
#[test]
fn what_cannot_be_read_does_not_take_a_running_order_along() {
    let mut selection = selection();
    let hologram = json!({ "name": "New", "presentation_design_settings": { "Hologram": {} } });
    let designs = selection["designs"].as_array_mut().expect("designs");
    designs.insert(0, hologram);
    selection["items"][0]["design"] = json!(1);
    selection["items"][0]["stream_design"] = json!(2);
    selection["items"][1]["design"] = json!(0);
    selection["items"][1]["transition"] = json!("Hologram");

    let document = read(&selection).expect("reads");
    assert_eq!(document.items.len(), 6);
    assert_eq!(document.designs.len(), 2);
    let name = |design: &Option<PresentationDesign>| design.as_ref().map(|it| it.name.clone());
    assert_eq!(name(&document.items[0].design).as_deref(), Some("Dark"));
    assert_eq!(
        name(&document.items[0].stream_design).as_deref(),
        Some("Stage")
    );
    assert_eq!(document.items[1].design, None);
    assert_eq!(document.items[1].transition, SlideTransition::default());
    assert_eq!(document.items[1].pdf_pages, "1-3+6");
}

/// A file of a later layout is too new, and not damaged, whatever is in it.
#[test]
fn a_later_layout_is_said_to_be_one() {
    let later = json!({ "format": "cantara.selection", "version": 2, "items": { "by": "id" } });
    assert!(matches!(
        read(&later),
        Err(SelectionIoError::TooNew { found: 2, .. })
    ));
    let later = json!({ "format": "cantara.design", "version": 2 });
    assert!(matches!(
        read_design(&archive(DESIGN_MANIFEST, &later)),
        Err(SelectionIoError::TooNew { found: 2, .. })
    ));
}

/// Something in a presentation that is not known here: as many slides as
/// before, and only those empty that cannot be read.
#[test]
fn what_cannot_be_read_does_not_take_a_shared_presentation_along() {
    let mut chapters = presentation()["presentation"].take();
    let before: Vec<SlideChapter> = serde_json::from_value(chapters.clone()).expect("reads");
    chapters[0]["plugin"] = plugin();
    chapters[0]["transition_option"] = json!("Hologram");
    chapters[1]["source_file"]["file_type"] = json!("Website");
    chapters[1]["slides"][1]["slide_content"] = json!({ "Website": { "address": "x" } });
    assert!(serde_json::from_value::<Vec<SlideChapter>>(chapters.clone()).is_err());

    let read = SlideChapter::read_all(chapters).expect("reads");

    assert_eq!(read.len(), 2);
    assert_eq!(read[0].id, before[0].id);
    assert_eq!(read[0].slides, before[0].slides);
    assert!(read[0].presentation_design_option.is_some());
    assert_eq!(read[1].source_file.name, "Media");
    assert_eq!(read[1].slides.len(), 4);
    assert_eq!(read[1].slides[0], before[1].slides[0]);
    assert!(matches!(
        read[1].slides[1].slide_content,
        SlideContent::Empty(_)
    ));
    assert_eq!(read[1].slides[2..], before[1].slides[2..]);

    assert!(SlideChapter::read_all(json!("no chapters")).is_err());
}

/// Whoever controls a presentation with an older Cantara sends back what they
/// changed, and not what they did not know.
#[test]
fn turning_a_slide_does_not_take_out_what_is_not_known() {
    let mut state = presentation();
    state["plugin"] = plugin();
    state["presentation"][0]["plugin"] = plugin();

    let mut presentation = RunningPresentation::read_shared(state.clone()).expect("reads");
    let understood = serde_json::to_value(&presentation).expect("JSON");
    presentation.is_black_screen = !presentation.is_black_screen;
    let now = serde_json::to_value(&presentation).expect("JSON");
    let changes = cantara_api::diff_top_level(&understood, &now);
    assert_eq!(changes.keys().collect::<Vec<_>>(), ["is_black_screen"]);

    cantara_api::apply_patch(&mut state, &changes);
    assert_eq!(state["plugin"], plugin());
    assert_eq!(state["presentation"][0]["plugin"], plugin());
}

/// What is kept for a later Cantara is not sent to everybody a presentation
/// is shared with: it may name files, and nobody has been shown it.
#[test]
fn a_presentation_says_nothing_it_does_not_know() {
    let mut design = monitor_design();
    design.unknown.insert("plugin".to_string(), plugin());
    if let PresentationDesignSettings::Monitor(monitor) = &mut design.presentation_design_settings {
        monitor.unknown.insert("plugin".to_string(), plugin());
        monitor.base.unknown.insert("plugin".to_string(), plugin());
    }
    let mut division = division();
    division.unknown.insert("plugin".to_string(), plugin());
    let mut text = items().remove(3);
    text.presentation_design_option = Some(design);
    text.slide_settings_option = Some(division);

    let built = build_presentation(
        &[text],
        &PresentationDesign::default(),
        &SlideSettings::default(),
        &[],
        &[],
    )
    .expect("a presentation");
    let sent = serde_json::to_string(&built).expect("JSON");
    assert!(sent.contains("Stage"));
    assert!(!sent.contains("plugin"), "{sent}");
}
