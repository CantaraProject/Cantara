#![allow(
    clippy::field_reassign_with_default,
    reason = "these design structs keep private fields, so `..Default::default()` is not available outside the module that defines them"
)]

use super::*;

fn template_with_language(code: &str) -> PresentationDesignTemplate {
    let mut template = PresentationDesignTemplate::default();
    template.fonts.push(FontRepresentation {
        language: Some(code.to_string()),
        font_size: CssSize::Pt(11.0),
        ..FontRepresentation::default()
    });
    template
}

/// A row is drawn with the block that claims its language.
#[test]
fn test_a_row_takes_the_block_for_its_language() {
    let template = template_with_language("de");

    let font = template.font_for_row(Some("de"));

    assert_eq!(font.font_size, CssSize::Pt(11.0));
}

/// A song in a language the design was never set up for still has to be
/// drawn, so it falls back to the main block.
#[test]
fn test_an_unclaimed_language_falls_back_to_the_main_block() {
    let template = template_with_language("de");

    let font = template.font_for_row(Some("fi"));

    assert_eq!(font.font_size, template.get_default_font().font_size);
}

/// The classic `.song` format carries no language at all.
#[test]
fn test_a_row_without_a_language_uses_the_main_block() {
    let template = template_with_language("de");

    assert_eq!(
        template.font_for_row(None).font_size,
        template.get_default_font().font_size
    );
}

/// A language code is a label a user types, so matching must not hinge on
/// how they typed it.
#[test]
fn test_language_matching_ignores_case_and_space() {
    let template = template_with_language(" DE ");

    assert_eq!(
        template.font_for_row(Some("de")).font_size,
        CssSize::Pt(11.0)
    );
    assert_eq!(
        template.font_for_row(Some("De")).font_size,
        CssSize::Pt(11.0)
    );
}

/// An empty code claims nothing — otherwise a half-filled block would
/// silently capture every row.
#[test]
fn test_an_empty_code_claims_nothing() {
    let mut template = PresentationDesignTemplate::default();
    template.fonts.push(FontRepresentation {
        language: Some("  ".to_string()),
        font_size: CssSize::Pt(11.0),
        ..FontRepresentation::default()
    });

    assert_ne!(
        template.font_for_row(Some("de")).font_size,
        CssSize::Pt(11.0)
    );
}

/// Settings written before these fields existed have to keep loading.
#[test]
fn test_an_old_font_block_still_loads() {
    let json = r#"{
        "font_family": null,
        "font_size": {"Pt": 40.0},
        "shadow": false,
        "line_height": 1.2,
        "color": {"r": 255, "g": 255, "b": 255, "a": 255},
        "horizontal_alignment": "Centered"
    }"#;

    let font: FontRepresentation = serde_json::from_str(json).expect("old settings must load");

    assert_eq!(font.weight, 400);
    assert!(!font.italic);
    assert!(font.outline.is_none());
    assert!(font.language.is_none());
}

/// The bold switch in the settings is a view of the weight, so that there
/// is one thing stored and not two that can disagree.
#[test]
fn test_bold_is_the_weight_read_as_a_switch() {
    let mut font = FontRepresentation::default();
    assert!(!font.is_bold(), "regular type is not bold");

    font.set_bold(true);
    assert_eq!(font.weight, BOLD_WEIGHT);
    assert!(font.is_bold());

    font.set_bold(false);
    assert_eq!(font.weight, 400);
    assert!(!font.is_bold());

    // Semibold reads as bold: a switch that is off while the text on the
    // slide is plainly heavy is the more surprising answer.
    font.weight = 600;
    assert!(font.is_bold());
    font.weight = 500;
    assert!(!font.is_bold());

    // Turning it off from light lands on regular. The weight list beside
    // the switch is there for anyone who wants light back.
    font.weight = 300;
    assert!(!font.is_bold());
    font.set_bold(false);
    assert_eq!(font.weight, 400);
}

/// The same for a design written before the notation had settings.
#[test]
fn test_an_old_template_gets_default_notation_settings() {
    let template = PresentationDesignTemplate::default();
    let mut value = serde_json::to_value(&template).unwrap();
    value.as_object_mut().unwrap().remove("notation");
    value.as_object_mut().unwrap().remove("title_bold");
    value.as_object_mut().unwrap().remove("content_box");
    value.as_object_mut().unwrap().remove("balance_lines");

    let loaded: PresentationDesignTemplate =
        serde_json::from_value(value).expect("old settings must load");

    assert_eq!(loaded.notation.width_percent, 100.0);
    assert!(!loaded.title_bold);
    assert_eq!(loaded.content_box, None);
    assert!(!loaded.balance_lines);
}

/// The same for notation settings written before the notes had a size.
#[test]
fn test_old_notation_settings_keep_the_size_of_the_notes() {
    let mut value = serde_json::to_value(NotationSettings::default()).unwrap();
    value.as_object_mut().unwrap().remove("scale");
    value.as_object_mut().unwrap().remove("limit_width");

    let loaded: NotationSettings = serde_json::from_value(value).expect("old settings must load");
    assert_eq!(loaded, NotationSettings::default());
}

#[test]
fn test_the_opacity_of_the_box_survives_being_set() {
    let mut content_box = ContentBox::default();
    for percent in [0.0, 1.0, 55.0, 99.0, 100.0] {
        content_box.set_opacity_percent(percent);
        assert_eq!(content_box.opacity_percent(), percent);
    }
}

/// A design deleted from the middle must not drag every later choice onto
/// its neighbour.
///
/// This is the case that has no symptom until someone notices the wrong
/// design on the wall: the stored position stays perfectly valid, it just
/// means something else afterwards.
#[test]
fn deleting_a_design_keeps_the_later_choices_pointing_at_the_same_thing() {
    let mut settings = Settings::default();
    settings.presentation_designs = (0..4)
        .map(|number| PresentationDesign {
            name: format!("design {number}"),
            ..PresentationDesign::default()
        })
        .collect();
    settings.song_slide_settings = vec![SongSlideSettings::default(); 4];
    // Everything points at the third design.
    settings.stream.design_index = Some(2);
    settings.stream.slide_settings_index = Some(2);
    settings.default_design_index = 2;
    settings.default_slide_settings_index = 2;

    settings.delete_presentation_design(0);

    assert_eq!(settings.presentation_designs[1].name, "design 2");
    assert_eq!(settings.stream.design_index, Some(1), "still design 2");
    assert_eq!(settings.default_design_index, 1);
    // The slide divisions are a list of their own, and a design going
    // does not take one with it.
    assert_eq!(settings.song_slide_settings.len(), 4);
    assert_eq!(settings.stream.slide_settings_index, Some(2));
    assert_eq!(settings.default_slide_settings_index, 2);
}

/// The choice for a kind of element goes with its design, and the others stay
/// with theirs.
#[test]
fn deleting_a_design_leaves_the_kinds_with_the_designs_they_had() {
    let mut settings = Settings::default();
    settings.presentation_designs = (0..3)
        .map(|number| PresentationDesign {
            name: format!("design {number}"),
            ..PresentationDesign::default()
        })
        .collect();
    settings.set_design_of_type(SourceFileType::Pdf, Some(1));
    settings.set_design_of_type(SourceFileType::Presentation, Some(2));

    settings.delete_presentation_design(1);

    let name = |kind| settings.design_of_type(kind).map(|design| design.name);
    assert_eq!(name(SourceFileType::Pdf), None);
    assert_eq!(
        name(SourceFileType::Presentation).as_deref(),
        Some("design 2")
    );

    let stored = serde_json::to_string(&settings).expect("the settings can be written");
    let read = Settings::from_stored(&stored).expect("and read again");
    assert_eq!(read.design_by_type, settings.design_by_type);
}

/// Deleting the very design a choice names leaves no choice — rather than a
/// position that springs back to life pointing at something else once the
/// list grows again.
#[test]
fn deleting_the_chosen_design_is_no_choice_and_stays_that_way() {
    let mut settings = Settings::default();
    settings.presentation_designs = vec![PresentationDesign::default(); 3];
    settings.song_slide_settings = vec![SongSlideSettings::default(); 3];
    settings.stream.design_index = Some(2);
    settings.stream.slide_settings_index = Some(2);
    settings.default_design_index = 2;

    settings.delete_presentation_design(2);

    assert_eq!(settings.stream.design_index, None);
    assert_eq!(
        settings.stream.slide_settings_index,
        Some(2),
        "the division chosen beside it is not the design's to delete"
    );
    assert_eq!(settings.default_design_index, 0, "falls back to the first");

    // The list grows past where the old choice pointed. Nothing may come
    // back.
    settings.presentation_designs = vec![PresentationDesign::default(); 5];
    assert_eq!(settings.stream.design_index, None);
}

/// A choice sitting before the deleted design is not affected by it.
#[test]
fn deleting_a_later_design_leaves_an_earlier_choice_alone() {
    let mut settings = Settings::default();
    settings.presentation_designs = vec![PresentationDesign::default(); 3];
    settings.song_slide_settings = vec![SongSlideSettings::default(); 3];
    settings.stream.design_index = Some(0);
    settings.default_design_index = 0;

    settings.delete_presentation_design(2);

    assert_eq!(settings.stream.design_index, Some(0));
    assert_eq!(settings.default_design_index, 0);
}

/// Asking to delete something that is not there changes nothing.
#[test]
fn deleting_past_the_end_does_nothing() {
    let mut settings = Settings::default();
    settings.presentation_designs = vec![PresentationDesign::default(); 2];
    settings.song_slide_settings = vec![SongSlideSettings::default(); 2];
    settings.stream.design_index = Some(1);

    settings.delete_presentation_design(9);

    assert_eq!(settings.presentation_designs.len(), 2);
    assert_eq!(settings.stream.design_index, Some(1));
}

/// Four designs with names, four divisions with names, and a choice of
/// each spread over every place a choice is kept — so that a move that
/// forgets one of them is caught.
fn settings_with_choices_everywhere() -> Settings {
    let mut settings = Settings::default();
    settings.presentation_designs = (0..4)
        .map(|number| PresentationDesign {
            name: format!("design {number}"),
            ..PresentationDesign::default()
        })
        .collect();
    settings.song_slide_settings = (0..4)
        .map(|number| SongSlideSettings {
            name: format!("division {number}"),
            ..SongSlideSettings::default()
        })
        .collect();
    settings.default_design_index = 1;
    settings.default_slide_settings_index = 2;
    settings.design_by_type = [
        (SourceFileType::Pdf, 0),
        (SourceFileType::Presentation, 2),
        (SourceFileType::Image, 3),
    ]
    .into();
    settings.stream.design_index = Some(3);
    settings.stream.slide_settings_index = Some(0);
    settings.views = (0..5)
        .map(|number| View {
            id: uuid::Uuid::new_v4(),
            name: format!("view {number}"),
            // One view of each design, and one that follows the reference.
            design_index: (number < 4).then_some(number),
            slide_settings_index: (number > 0).then_some(4 - number),
            output: ViewOutput::Screen { monitor_name: None },
            enabled: true,
            focus: ViewFocus::Follow,
            unknown: Default::default(),
        })
        .collect();
    settings
}

/// Every choice, by the *name* of what it chooses. Comparing names rather
/// than positions is the point: a move changes the positions, and what
/// must not change is what they mean.
fn chosen_names(settings: &Settings) -> Vec<Option<String>> {
    let design =
        |index: Option<usize>| index.map(|index| settings.presentation_designs[index].name.clone());
    let division =
        |index: Option<usize>| index.map(|index| settings.song_slide_settings[index].name.clone());

    let mut names = vec![
        design(Some(settings.default_design_index)),
        division(Some(settings.default_slide_settings_index)),
        design(settings.stream.design_index),
        division(settings.stream.slide_settings_index),
    ];
    names.extend(
        settings
            .design_by_type
            .values()
            .map(|index| design(Some(*index))),
    );
    for view in &settings.views {
        names.push(design(view.design_index));
        names.push(division(view.slide_settings_index));
    }
    names
}

/// Moving a design carries every choice of it along — for every move
/// there is in a list of four.
///
/// This is the defect deleting used to have, in the form a move would
/// have it: the default dragged to the end of the list, and whatever slid
/// into its place quietly becoming the default.
#[test]
fn moving_a_design_keeps_every_choice_pointing_at_the_same_design() {
    for from in 0..4 {
        for to in 0..=4 {
            let mut settings = settings_with_choices_everywhere();
            let before = chosen_names(&settings);

            let landed = settings.move_presentation_design(from, to);

            assert_eq!(
                chosen_names(&settings),
                before,
                "moving design {from} into gap {to}"
            );
            if let Some(landed) = landed {
                assert_eq!(
                    settings.presentation_designs[landed].name,
                    format!("design {from}")
                );
            }
        }
    }
}

/// The same for the slide divisions.
#[test]
fn moving_a_division_keeps_every_choice_pointing_at_the_same_division() {
    for from in 0..4 {
        for to in 0..=4 {
            let mut settings = settings_with_choices_everywhere();
            let before = chosen_names(&settings);

            let landed = settings.move_song_slide_settings(from, to);

            assert_eq!(
                chosen_names(&settings),
                before,
                "moving division {from} into gap {to}"
            );
            if let Some(landed) = landed {
                assert_eq!(
                    settings.song_slide_settings[landed].name,
                    format!("division {from}")
                );
            }
        }
    }
}

/// Moving one list leaves the other exactly as it was. They used to be
/// treated as pairs; they are not.
#[test]
fn moving_a_design_leaves_the_divisions_alone() {
    let mut settings = settings_with_choices_everywhere();
    let divisions = settings.song_slide_settings.clone();

    assert_eq!(settings.move_presentation_design(0, 4), Some(3));

    assert_eq!(settings.song_slide_settings, divisions);
}

#[test]
fn moving_a_division_leaves_the_designs_alone() {
    let mut settings = settings_with_choices_everywhere();
    let designs = settings.presentation_designs.clone();

    assert_eq!(settings.move_song_slide_settings(3, 0), Some(0));

    assert_eq!(settings.presentation_designs, designs);
}

/// A move that is no move, or is out of range, changes nothing at all.
/// The positions come from a pointer and the list may have changed under
/// it, so neither is trusted.
#[test]
fn an_impossible_move_changes_nothing() {
    for (from, to) in [(1, 1), (1, 2), (9, 0), (0, 9)] {
        let mut settings = settings_with_choices_everywhere();
        let before = settings.clone();

        assert_eq!(settings.move_presentation_design(from, to), None);
        assert_eq!(settings.move_song_slide_settings(from, to), None);

        assert!(settings == before, "{from} → {to} changed the settings");
    }
}

/// A choice of nothing — "follow the reference view" — stays a choice of
/// nothing, rather than becoming a choice of whatever moved.
#[test]
fn moving_leaves_no_choice_as_no_choice() {
    let mut settings = settings_with_choices_everywhere();
    assert_eq!(settings.views[4].design_index, None);
    assert_eq!(settings.views[0].slide_settings_index, None);

    settings.move_presentation_design(0, 4);
    settings.move_song_slide_settings(0, 4);

    assert_eq!(settings.views[4].design_index, None);
    assert_eq!(settings.views[0].slide_settings_index, None);
}

/// An unnamed division is called by its position, and is still called by
/// its position after it has moved — the name goes with the place, not
/// with the division. That is what `0006` decided.
#[test]
fn an_unnamed_division_is_named_by_where_it_now_is() {
    let mut settings = Settings::default();
    let four_lines = SlideSettings {
        max_lines: Some(4),
        ..SlideSettings::default()
    };
    settings.song_slide_settings = vec![
        SongSlideSettings::default(),
        SongSlideSettings::from(four_lines.clone()),
    ];
    let first_name = settings.song_slide_settings[0].display_name(0);

    settings.move_song_slide_settings(1, 0);

    assert_eq!(settings.song_slide_settings[0].settings, four_lines);
    assert_eq!(settings.song_slide_settings[0].display_name(0), first_name);
    assert!(
        settings.song_slide_settings[0].name.is_empty(),
        "nothing was named"
    );
}

/// The order is what is stored: it survives being written and read back.
#[test]
fn a_new_order_survives_being_stored() {
    let mut settings = settings_with_choices_everywhere();
    settings.move_presentation_design(0, 4);
    settings.move_song_slide_settings(3, 1);

    let stored = serde_json::to_string(&settings).unwrap_or_default();
    let read: Settings = serde_json::from_str(&stored).unwrap_or_default();

    let names = |settings: &Settings| {
        (
            settings
                .presentation_designs
                .iter()
                .map(|design| design.name.clone())
                .collect::<Vec<_>>(),
            settings
                .song_slide_settings
                .iter()
                .map(|division| division.name.clone())
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        names(&read),
        (
            vec!["design 1", "design 2", "design 3", "design 0"]
                .into_iter()
                .map(String::from)
                .collect(),
            vec!["division 0", "division 3", "division 1", "division 2"]
                .into_iter()
                .map(String::from)
                .collect(),
        )
    );
    assert_eq!(chosen_names(&read), chosen_names(&settings));
}

/// Deleting a division moves every choice of a later one along, exactly
/// as deleting a design does. The settings page used to delete it with a
/// plain `Vec::remove`, which left them pointing at the neighbour.
#[test]
fn deleting_a_division_keeps_the_later_choices_pointing_at_the_same_thing() {
    let mut settings = settings_with_choices_everywhere();
    let before = chosen_names(&settings);

    settings.delete_song_slide_settings(1);

    let after = chosen_names(&settings);
    for (index, (was, is)) in before.iter().zip(after.iter()).enumerate() {
        if *was == Some("division 1".to_string()) {
            // The default has nothing to fall back to but the first; every
            // other choice of the deleted division becomes no choice.
            if index == 1 {
                assert_eq!(*is, Some("division 0".to_string()));
            } else {
                assert_eq!(*is, None, "choice {index}");
            }
        } else {
            assert_eq!(is, was, "choice {index}");
        }
    }
    assert_eq!(
        settings.presentation_designs.len(),
        4,
        "the designs are not touched"
    );
}

/// The last design and the last division are never deleted: a
/// presentation cannot be shown without either.
#[test]
fn the_last_design_and_the_last_division_cannot_be_deleted() {
    let mut settings = Settings::default();
    settings.presentation_designs = vec![PresentationDesign::default()];
    settings.song_slide_settings = vec![SongSlideSettings::default()];

    settings.delete_presentation_design(0);
    settings.delete_song_slide_settings(0);

    assert_eq!(settings.presentation_designs.len(), 1);
    assert_eq!(settings.song_slide_settings.len(), 1);
}

/// A configuration with no division at all — a hand-edited file — gets
/// one, and only one: there is no longer one per design.
#[test]
fn an_empty_list_of_divisions_gets_exactly_one() {
    let mut settings = Settings::default();
    settings.presentation_designs = vec![PresentationDesign::default(); 3];
    settings.song_slide_settings.clear();

    settings.ensure_default_song_slide_settings();
    settings.ensure_default_song_slide_settings();

    assert_eq!(settings.song_slide_settings.len(), 1);
}

/// PDF files had an entry of their own in the sidebar. The one entry stands
/// where the first of the two was.
#[test]
fn the_entries_for_pdfs_and_presentations_become_one() {
    use SelectionSidebarType::*;

    let mut stored =
        serde_json::to_value(Settings::default()).expect("the settings can be written");
    stored["sidebar_order"] = serde_json::json!([
        "Pdfs",
        "Songs",
        "Presentations",
        "Pictures",
        "Videos",
        "Markdown"
    ]);

    let read = Settings::from_stored(&stored.to_string()).expect("and read again");
    assert_eq!(
        read.sidebar_order,
        [Presentations, Songs, Pictures, Videos, Markdown, Bible]
    );
}

/// Both formats are given one design. Different ones from before stay until
/// one is chosen, and the settings say that they differ.
#[test]
fn pdfs_and_presentations_are_given_one_design() {
    let list = SelectionSidebarType::Presentations;
    let mut settings = Settings::default();
    assert_eq!(settings.design_choice(list), DesignChoice::Same(None));

    settings.set_design_of_type(SourceFileType::Presentation, Some(0));
    assert_eq!(settings.design_choice(list), DesignChoice::Mixed);

    settings.set_design_of_list(list, Some(0));
    assert_eq!(settings.design_choice(list), DesignChoice::Same(Some(0)));
    assert_eq!(settings.design_by_type.get(&SourceFileType::Pdf), Some(&0));

    settings.set_design_of_list(list, None);
    assert!(settings.design_by_type.is_empty());
}

/// Every file is in exactly the list that names its type.
#[test]
fn the_lists_and_the_types_of_file_agree() {
    for list in default_sidebar_order() {
        for kind in list.file_types() {
            assert_eq!(SelectionSidebarType::of(*kind), list);
        }
    }
}
