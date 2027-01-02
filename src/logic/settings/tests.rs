use super::*;

/// Build a settings document in the shape Cantara 0.3 wrote: everything as
/// it is today, but `show_meta_information` back as a plain string.
fn settings_json_with_old_meta(name: &str) -> String {
    let mut document = serde_json::to_value(Settings::default()).unwrap();

    let slide_settings = document
        .get_mut("song_slide_settings")
        .and_then(|value| value.as_array_mut())
        .expect("the default settings carry slide settings");
    assert!(
        !slide_settings.is_empty(),
        "the fixture needs at least one slide setting"
    );

    for entry in slide_settings.iter_mut() {
        entry
            .as_object_mut()
            .unwrap()
            .insert("show_meta_information".to_string(), serde_json::json!(name));
        entry
            .as_object_mut()
            .unwrap()
            .insert("meta_syntax".to_string(), serde_json::json!("{{title}}"));
    }

    serde_json::to_string(&document).unwrap()
}

/// A settings file written before streaming existed has no `stream`
/// section, and must still load with everything else in it intact — the
/// alternative is a user losing their repositories to an upgrade.
#[test]
fn test_settings_without_a_stream_section_still_load() {
    let mut document = serde_json::to_value(Settings::default()).expect("serialises");
    document
        .as_object_mut()
        .expect("an object")
        .remove("stream")
        .expect("the section is written");

    let settings: Settings = serde_json::from_value(document).expect("loads without it");

    assert_eq!(settings.stream, StreamSettings::default());
    assert_eq!(settings.stream.port, default_stream_port());
    assert!(
        settings.stream.password.is_empty(),
        "no password means anyone on the network can watch, which is the default"
    );
}

/// Settings written by Cantara 0.3 and earlier stored
/// `show_meta_information` as a plain string, because the song library's
/// `ShowMetaInformation` was an enum. It is a struct of three flags now.
///
/// Deserialising the whole settings file fails on the old shape, and
/// `Settings::load` then falls back to the defaults — which would throw
/// away every repository, design and font the user had configured, not
/// just this one field.
#[test]
fn test_settings_from_an_older_version_still_load() {
    let old = settings_json_with_old_meta("FirstSlideAndLastSlide");

    // Without the migration the whole document is rejected …
    assert!(
        serde_json::from_str::<Settings>(&old).is_err(),
        "the fixture no longer reproduces the old shape"
    );

    // … and with it, everything survives.
    let settings: Settings =
        serde_json::from_str(&migrate_settings_json(&old)).expect("old settings should load");

    let slide_settings = &settings
        .song_slide_settings
        .first()
        .expect("the slide settings survived")
        .settings;

    assert!(slide_settings.show_meta_information.first_slide);
    assert!(slide_settings.show_meta_information.last_slide);
    assert!(!slide_settings.show_meta_information.title_slide);
    assert_eq!(slide_settings.meta_syntax, "{{title}}");
}

#[test]
fn test_every_old_meta_name_is_understood() {
    let cases = [
        ("None", (false, false, false)),
        ("FirstSlide", (false, true, false)),
        ("LastSlide", (false, false, true)),
        ("FirstSlideAndLastSlide", (false, true, true)),
    ];

    for (name, expected) in cases {
        let json = migrate_settings_json(&settings_json_with_old_meta(name));
        let settings: Settings =
            serde_json::from_str(&json).unwrap_or_else(|error| panic!("{name}: {error}"));

        let show = settings.song_slide_settings[0]
            .settings
            .show_meta_information;
        assert_eq!(
            (show.title_slide, show.first_slide, show.last_slide),
            expected,
            "for {name}"
        );
    }
}

/// Settings already in the new shape must pass through untouched.
#[test]
fn test_current_settings_are_left_alone() {
    let current = serde_json::to_string(&Settings::default()).unwrap();
    let migrated = migrate_settings_json(&current);

    // Compared as documents rather than as text. The migration reads the
    // settings into a `serde_json::Value` and writes them back out, and a
    // `Value` holds its keys sorted while `Settings` writes them in the
    // order it declares them — so the two strings differ by key order alone
    // even when not one value was touched. Comparing the strings made this
    // test depend on those two orders happening to agree, which is not
    // something either side promises and which stopped being true without
    // anything here changing.
    //
    // What the test is about is that nothing was changed, and that is a
    // statement about the documents.
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&migrated).expect("valid JSON"),
        serde_json::from_str::<serde_json::Value>(&current).expect("valid JSON"),
    );
}

#[cfg(target_os = "linux")]
#[test]
fn test_load_settings() {
    let settings = get_settings_folder().unwrap();
    dbg!(&settings);
    println!("Settings folder: {settings:?}");
}

#[test]
fn test_color_conversion() {
    let color_hex_black = "#000000";
    let color_hex_white = "#FFFFFF";
    let color_hex_red = "#ff0000";

    assert_eq!(
        RGB8::new(0, 0, 0),
        hex_string_to_rgb(color_hex_black).unwrap()
    );
    assert_eq!(
        RGB8::new(255, 255, 255),
        hex_string_to_rgb(color_hex_white).unwrap()
    );
    assert_eq!(
        RGB8::new(255, 0, 0),
        hex_string_to_rgb(color_hex_red).unwrap()
    );
}

#[test]
fn test_cors_friendly_url_github_heads() {
    assert_eq!(
        cors_friendly_url(
            "https://github.com/reckel-jm/cantara-songrepo/archive/refs/heads/master.zip"
        ),
        "https://api.github.com/repos/reckel-jm/cantara-songrepo/zipball/master"
    );
}

#[test]
fn test_cors_friendly_url_github_tags() {
    assert_eq!(
        cors_friendly_url("https://github.com/owner/repo/archive/refs/tags/v1.0.0.zip"),
        "https://api.github.com/repos/owner/repo/zipball/v1.0.0"
    );
}

#[test]
fn test_cors_friendly_url_github_short() {
    assert_eq!(
        cors_friendly_url("https://github.com/owner/repo/archive/main.zip"),
        "https://api.github.com/repos/owner/repo/zipball/main"
    );
}

#[test]
fn test_cors_friendly_url_non_github() {
    let url = "https://example.com/some/archive.zip";
    assert_eq!(cors_friendly_url(url), url);
}

#[test]
fn test_cors_friendly_url_codeload_legacy_zip_heads() {
    assert_eq!(
        cors_friendly_url(
            "https://codeload.github.com/reckel-jm/cantara-songrepo/legacy.zip/refs/heads/master"
        ),
        "https://api.github.com/repos/reckel-jm/cantara-songrepo/zipball/master"
    );
}

#[test]
fn test_cors_friendly_url_codeload_legacy_zip_tags() {
    assert_eq!(
        cors_friendly_url("https://codeload.github.com/owner/repo/legacy.zip/refs/tags/v1.0.0"),
        "https://api.github.com/repos/owner/repo/zipball/v1.0.0"
    );
}

#[test]
fn test_cors_friendly_url_codeload_zip_heads() {
    assert_eq!(
        cors_friendly_url("https://codeload.github.com/owner/repo/zip/refs/heads/main"),
        "https://api.github.com/repos/owner/repo/zipball/main"
    );
}

#[test]
fn test_ensure_default_presentation_design_when_empty() {
    let mut settings = Settings {
        presentation_designs: vec![],
        ..Default::default()
    };
    assert!(settings.presentation_designs.is_empty());
    settings.ensure_default_presentation_design();
    assert_eq!(settings.presentation_designs.len(), 1);
    assert_eq!(settings.presentation_designs[0].name, "Default");
}

/// The general half of the presentation options picks which of the
/// configured designs "Default" means, and that is what everything
/// showing an element without one of its own has to use.
#[test]
fn the_chosen_design_is_what_default_means() {
    let second = PresentationDesign {
        name: "Dark".to_string(),
        ..PresentationDesign::default()
    };
    let settings = Settings {
        presentation_designs: vec![PresentationDesign::default(), second],
        default_design_index: 1,
        ..Default::default()
    };

    assert_eq!(settings.default_presentation_design().name, "Dark");
}

/// A design deleted since it was chosen must not leave a service without
/// one in the middle of it.
#[test]
fn a_default_that_is_no_longer_there_falls_back_to_the_first() {
    let settings = Settings {
        presentation_designs: vec![PresentationDesign::default()],
        default_design_index: 7,
        default_slide_settings_index: 7,
        ..Default::default()
    };

    assert_eq!(
        settings.default_presentation_design().name,
        settings.presentation_designs[0].name
    );
    assert_eq!(
        settings.default_song_slide_settings(),
        settings.song_slide_settings[0].settings
    );
}

/// An import has to go into a folder on this computer. A downloaded
/// repository is replaced with every update, so a song written into
/// one would be gone after the next — it is not offered.
#[test]
fn only_a_folder_on_this_computer_can_be_imported_into() {
    let settings = Settings {
        repositories: vec![
            Repository::new_remote_zip(
                "Shared".to_string(),
                "https://example.org/songs.zip".to_string(),
            ),
            Repository::new_local_folder("Mine".to_string(), "/songs".to_string()),
        ],
        ..Default::default()
    };

    let writable: Vec<usize> = settings
        .writable_repositories()
        .iter()
        .map(|(index, _)| *index)
        .collect();
    assert_eq!(writable, vec![1]);
    assert_eq!(settings.repository_folder(1), Some(PathBuf::from("/songs")));
    assert_eq!(settings.repository_folder(0), None);
    assert_eq!(settings.repository_folder(9), None);
}

/// A settings file written before the choice existed reads as the first
/// entry, which is what it did back then.
#[test]
fn an_older_settings_file_keeps_the_first_entry_as_its_default() {
    let json = r#"{"repositories":[],"wizard_completed":true}"#;
    let settings: Settings =
        serde_json::from_str(json).expect("an older settings file still reads");

    assert_eq!(settings.default_design_index, 0);
    assert_eq!(settings.default_slide_settings_index, 0);
}

// -------------------------------------------------------------------------
// Views, and the migration from the two outputs Cantara used to have.
// See docs/specs/0003-add-monitor-view.md.
// -------------------------------------------------------------------------

// What the helper is told to serve. See `Settings::served_views` and
// stage 3 of docs/specs/0004-testing-playwright.md.

/// The ordinary case: a network view's address is served, a screen view's
/// is not.
#[cfg(feature = "network")]
#[test]
fn only_the_network_views_are_offered_to_the_helper() {
    let mut settings = Settings::default();
    settings.ensure_views();
    // `ensure_views` makes a projection and a stream; give the stream a
    // name of its own so the assertion is about which was chosen.
    settings.views[1].output = ViewOutput::Network {
        path: "/buehne".to_string(),
    };

    let served = settings.served_views();

    assert_eq!(served.len(), 1, "the projection was offered as an address");
    assert_eq!(served[0].path, "/buehne");
    assert_eq!(served[0].id, settings.views[1].id);
}

/// Sharing needs a view for the network, and makes itself one that shows what
/// the projection shows.
#[test]
fn a_view_for_the_network_is_added_only_where_there_is_none() {
    let mut settings = Settings::default();
    settings.ensure_views();
    assert!(
        !settings.ensure_network_view(),
        "the stream is there already"
    );

    settings.views[1].output = ViewOutput::Screen { monitor_name: None };
    assert!(settings.ensure_network_view());
    assert!(!settings.ensure_network_view(), "once is enough");

    let views = settings.network_views();
    assert_eq!(views.len(), 1);
    let (view, path) = views[0];
    assert_eq!(path, "/");
    assert_eq!((view.design_index, view.slide_settings_index), (None, None));

    // One at an address of its own is one the user chose.
    settings.views.pop();
    settings.views[1].output = ViewOutput::Network {
        path: "/stage".to_string(),
    };
    assert!(!settings.ensure_network_view());
}

/// An address the editor would refuse never reaches the helper.
///
/// The settings are a file, and the editor is not the only way a value
/// gets into one. What makes this worth a test rather than a shrug is how
/// it fails: a reserved address does not error, it is *shadowed* by the
/// route that owns it, so the view exists, the switch says the stream is
/// on, and whoever opens that address is shown somebody else's page.
#[cfg(feature = "network")]
#[test]
fn an_address_the_editor_would_refuse_is_not_served() {
    for bad in [
        CONSOLE_PATH,
        ASSETS_PREFIX,
        "/state",
        "not-absolute",
        "",
        "/hat räume",
        "/../etc",
        "/a?b=c",
    ] {
        let mut settings = Settings::default();
        settings.ensure_views();
        settings.views[1].output = ViewOutput::Network {
            path: bad.to_string(),
        };

        assert!(
            settings.served_views().is_empty(),
            "{bad:?} was handed to the helper, and check_network_path says                  {:?}",
            check_network_path(bad)
        );
    }
}

/// One bad address does not cost the good ones.
///
/// A service with three views, one of them mis-addressed by a hand edit,
/// must still stream the other two. Refusing the whole list would turn a
/// typo into no stream at all.
#[cfg(feature = "network")]
#[test]
fn a_single_bad_address_does_not_silence_the_others() {
    let settings = Settings {
        views: vec![
            View {
                id: uuid::Uuid::from_u128(1),
                name: "Gemeinde".to_string(),
                design_index: None,
                slide_settings_index: None,
                output: ViewOutput::Network {
                    path: "/".to_string(),
                },
                enabled: true,
                focus: ViewFocus::Follow,
                unknown: Default::default(),
            },
            View {
                id: uuid::Uuid::from_u128(2),
                name: "Vertippt".to_string(),
                design_index: None,
                slide_settings_index: None,
                output: ViewOutput::Network {
                    path: CONSOLE_PATH.to_string(),
                },
                enabled: true,
                focus: ViewFocus::Follow,
                unknown: Default::default(),
            },
            View {
                id: uuid::Uuid::from_u128(3),
                name: "Buehne".to_string(),
                design_index: None,
                slide_settings_index: None,
                output: ViewOutput::Network {
                    path: "/buehne".to_string(),
                },
                enabled: true,
                focus: ViewFocus::Follow,
                unknown: Default::default(),
            },
        ],
        ..Settings::default()
    };

    let served = settings.served_views();

    assert_eq!(served.len(), 2);
    assert!(served.iter().all(|view| view.path != CONSOLE_PATH));
}

/// Two views set to the same address: the second is not served, and says
/// so.
///
/// The helper keeps one view per path, so without this the second view
/// vanished — present in the settings, absent from the network, and
/// nothing anywhere saying which of the two the address was showing.
#[cfg(feature = "network")]
#[test]
fn two_views_at_one_address_do_not_both_claim_it() {
    let at = |id: u128, path: &str| View {
        id: uuid::Uuid::from_u128(id),
        name: format!("View {id}"),
        design_index: None,
        slide_settings_index: None,
        output: ViewOutput::Network {
            path: path.to_string(),
        },
        enabled: true,
        focus: ViewFocus::Follow,
        unknown: Default::default(),
    };

    let settings = Settings {
        views: vec![at(1, "/stage"), at(2, "/stage"), at(3, "/buehne")],
        ..Settings::default()
    };

    let served = settings.served_views();

    assert_eq!(served.len(), 2, "the duplicate was served as well");
    assert_eq!(served[0].id, uuid::Uuid::from_u128(1), "the first keeps it");
    assert_eq!(served[1].path, "/buehne", "the unrelated view still works");
}

/// Addresses differing only in case are the same address.
///
/// A browser will not distinguish them, so neither may this — the same
/// reasoning `check_network_path` uses for its reserved paths.
#[test]
#[cfg(feature = "network")]
fn two_addresses_differing_only_in_case_are_one_address() {
    let at = |id: u128, path: &str| View {
        id: uuid::Uuid::from_u128(id),
        name: format!("View {id}"),
        design_index: None,
        slide_settings_index: None,
        output: ViewOutput::Network {
            path: path.to_string(),
        },
        enabled: true,
        focus: ViewFocus::Follow,
        unknown: Default::default(),
    };

    let settings = Settings {
        views: vec![at(1, "/Stage"), at(2, "/stage")],
        ..Settings::default()
    };

    assert_eq!(settings.served_views().len(), 1);
}

/// A settings file from before views existed gets the two it always had,
/// in the order the reference view is first.
#[test]
fn a_configuration_without_views_gets_the_two_outputs_it_always_had() {
    let json = r#"{"repositories":[],"wizard_completed":true}"#;
    let mut settings: Settings =
        serde_json::from_str(json).expect("an older settings file still reads");
    assert!(settings.views.is_empty(), "nothing to start from");

    settings.ensure_views();

    assert_eq!(settings.views.len(), 2);
    assert!(matches!(
        settings.views[0].output,
        ViewOutput::Screen { .. }
    ));
    assert!(matches!(
        settings.views[1].output,
        ViewOutput::Network { .. }
    ));
    assert_eq!(
        settings.reference_view().map(|view| &view.output),
        Some(&settings.views[0].output),
        "the projection is the reference"
    );
}

/// The projection was on and the stream was not, and that is what the
/// migrated configuration has to do. Whether streaming is on has never
/// been remembered between sessions — a migration that enabled the stream
/// view would start putting services on the network for people who had
/// never switched it on.
#[test]
fn the_migrated_stream_view_is_switched_off() {
    let mut settings = Settings::default();
    settings.ensure_views();

    assert!(settings.views[0].enabled, "the projection projects");
    assert!(
        !settings.views[1].enabled,
        "the migration switched streaming on by itself"
    );
}

/// The screen the projection was set to is the screen its view uses.
#[test]
fn the_projections_screen_is_carried_into_its_view() {
    let mut settings = Settings {
        presentation_screen: Some("HDMI-2".to_string()),
        ..Settings::default()
    };

    settings.ensure_views();

    assert_eq!(
        settings.views[0].output,
        ViewOutput::Screen {
            monitor_name: Some("HDMI-2".to_string())
        }
    );
}

/// What the user had chosen for the phones — a lighter design, a different
/// slide division — is what their stream view is set to. Losing these in
/// the migration would be losing a setting somebody made deliberately.
#[test]
fn the_streams_own_design_and_division_are_carried_into_its_view() {
    let mut settings = Settings::default();
    settings
        .presentation_designs
        .push(PresentationDesign::default());
    settings
        .song_slide_settings
        .push(SongSlideSettings::default());
    settings.stream.design_index = Some(1);
    settings.stream.slide_settings_index = Some(1);

    settings.ensure_views();

    assert_eq!(settings.views[1].design_index, Some(1));
    assert_eq!(settings.views[1].slide_settings_index, Some(1));
}

/// The projection follows the service's default design rather than being
/// pinned to whichever design happened to be the default at the moment of
/// migration. A copied index would freeze the wall onto one design, and
/// changing the default afterwards would silently stop reaching it.
#[test]
fn the_projection_view_names_no_design_of_its_own() {
    let mut settings = Settings {
        default_design_index: 1,
        ..Settings::default()
    };
    settings
        .presentation_designs
        .push(PresentationDesign::default());

    settings.ensure_views();

    assert_eq!(settings.views[0].design_index, None);
}

/// A migration, not a repair. Somebody who has arranged their views — and
/// deleted one they do not want — must not find it back on the next start.
#[test]
fn views_that_exist_are_left_alone() {
    let mut settings = Settings::default();
    settings.views.push(View {
        id: uuid::Uuid::new_v4(),
        name: "Only this one".to_string(),
        design_index: None,
        slide_settings_index: None,
        output: ViewOutput::Screen { monitor_name: None },
        enabled: true,
        focus: ViewFocus::Follow,
        unknown: Default::default(),
    });

    settings.ensure_views();

    assert_eq!(settings.views.len(), 1, "the migration ran a second time");
    assert_eq!(settings.views[0].name, "Only this one");
}

/// Running it twice is running it once. `bring_up_to_date` is called on
/// every load, including loads of a file it has already migrated.
#[test]
fn migrating_twice_changes_nothing_the_second_time() {
    let mut settings = Settings::default();
    settings.ensure_views();
    let after_first = settings.views.clone();

    settings.ensure_views();

    assert_eq!(settings.views, after_first);
}

/// A stored reference position naming a view that is no longer there
/// falls back to the first view. Nothing about a service should turn on
/// an index being current.
#[test]
fn a_reference_position_past_the_end_reads_as_the_first_view() {
    let mut settings = Settings::default();
    settings.ensure_views();
    settings.reference_view_index = 17;

    assert_eq!(
        settings.reference_view().map(|view| view.name.clone()),
        Some(settings.views[0].name.clone())
    );
}

/// The position and the view are the same answer. An editor writing to
/// the position must not reach a different view than the one the rest of
/// the program reads.
#[test]
fn the_reference_position_names_the_reference_view() {
    let mut settings = Settings::default();
    settings.ensure_views();

    for stored in [0, 1, 17] {
        settings.reference_view_index = stored;
        let by_position = settings
            .reference_view_position()
            .and_then(|index| settings.views.get(index));

        assert_eq!(
            by_position,
            settings.reference_view(),
            "the position and the view disagreed with {stored} stored"
        );
    }
}

/// With no views at all there is no reference to write to, and the
/// caller is told so rather than handed a zero that names nothing.
#[test]
fn there_is_no_reference_position_without_views() {
    let settings = Settings {
        views: Vec::new(),
        ..Default::default()
    };

    assert_eq!(settings.reference_view_position(), None);
}

/// And with no views at all there is no reference, rather than a panic.
#[test]
fn a_configuration_with_no_views_has_no_reference_view() {
    let settings = Settings::default();

    assert!(settings.views.is_empty());
    assert!(settings.reference_view().is_none());
}

/// Deleting a design moves every view's choice along with it, exactly as
/// it moves the stream's and the service default. A view left pointing at
/// the position of a deleted design would quietly start showing its
/// neighbour — valid, and wrong.
#[test]
fn deleting_a_design_moves_the_views_that_named_one() {
    let mut settings = Settings::default();
    for _ in 0..3 {
        settings
            .presentation_designs
            .push(PresentationDesign::default());
        settings
            .song_slide_settings
            .push(SongSlideSettings::default());
    }
    settings.views = vec![
        View {
            id: uuid::Uuid::new_v4(),
            name: "Points at the one being deleted".to_string(),
            design_index: Some(1),
            slide_settings_index: None,
            output: ViewOutput::Screen { monitor_name: None },
            enabled: true,
            focus: ViewFocus::Follow,
            unknown: Default::default(),
        },
        View {
            id: uuid::Uuid::new_v4(),
            name: "Points after it".to_string(),
            design_index: Some(3),
            slide_settings_index: None,
            output: ViewOutput::Network {
                path: "/".to_string(),
            },
            enabled: false,
            focus: ViewFocus::Follow,
            unknown: Default::default(),
        },
    ];

    settings.delete_presentation_design(1);

    assert_eq!(
        settings.views[0].design_index, None,
        "a view whose design was deleted should fall back, not point at its neighbour"
    );
    assert_eq!(
        settings.views[1].design_index,
        Some(2),
        "a view pointing after the hole should move down with it"
    );
}

/// Every view has an identity of its own, and two views never share one.
///
/// This is what a running order will name when an element says "on the
/// stage monitor, use this design". A position would not do: reordering
/// or deleting a view above it would silently point the element at its
/// neighbour, and a selection carried to another computer would mean
/// something else entirely there.
#[test]
fn every_view_has_an_identity_of_its_own() {
    let mut settings = Settings::default();
    settings.ensure_views();
    settings.add_view("Bühne".to_string());

    let ids: std::collections::HashSet<Uuid> = settings.views.iter().map(|view| view.id).collect();

    assert_eq!(
        ids.len(),
        settings.views.len(),
        "two views were given the same identity"
    );
}

/// And it survives being written out and read back, which is the whole
/// point of it being an identity rather than a position.
#[test]
fn a_views_identity_survives_the_settings_file() {
    let mut settings = Settings::default();
    settings.ensure_views();
    let before: Vec<Uuid> = settings.views.iter().map(|view| view.id).collect();

    let written = serde_json::to_string(&settings).expect("serialisable");
    let read: Settings = serde_json::from_str(&written).expect("readable back");

    let after: Vec<Uuid> = read.views.iter().map(|view| view.id).collect();
    assert_eq!(after, before);
}

/// A settings file written before views had identities gets one per view
/// rather than failing to load — the field defaults to a fresh identity.
#[test]
fn views_written_before_identities_existed_are_given_them() {
    let json = r#"{
        "repositories": [],
        "wizard_completed": true,
        "views": [
            {
                "name": "Projection",
                "output": { "Screen": { "monitor_name": null } },
                "enabled": true
            }
        ]
    }"#;

    let settings: Settings =
        serde_json::from_str(json).expect("a view without an identity still reads");

    assert_eq!(settings.views.len(), 1);
    assert_ne!(
        settings.views[0].id,
        Uuid::nil(),
        "the view was given no identity at all"
    );
}

/// A design that shows the time says so.
///
/// A window redraws its widgets on a timer of its own; a view served over
/// the network is HTML rendered when *something changes*, and a second
/// passing is not a change. So the clock on a streamed stage monitor stood
/// still between slides. `network_host` asks this and re-renders while it
/// is true — and, just as importantly, does not while it is false: an
/// ordinary service must not pay for a slide rendered every second.
#[test]
fn a_design_says_whether_anything_on_it_follows_the_clock() {
    let still = MonitorDesign::default();
    assert!(!still.has_live_widget(), "nothing here follows the clock");

    for kind in [
        WidgetKind::Clock { with_date: false },
        WidgetKind::ChapterTimer {
            warn_after_seconds: None,
        },
    ] {
        let ticking = MonitorDesign {
            widgets: vec![MonitorWidget {
                kind,
                placement: WidgetPlacement::TopRight,
            }],
            ..MonitorDesign::default()
        };
        assert!(
            ticking.has_live_widget(),
            "{kind:?} follows the clock and was not recognised"
        );
    }
}

/// A slide timer is kept inside what a browser's timer can be given.
///
/// `setTimeout` takes a *signed 32-bit* count of milliseconds. Past about
/// 24.9 days it overflows and fires **immediately** rather than never — so
/// a slide set to advance in a year would advance at once, in front of the
/// congregation. The editor's field says the same bound, but a running
/// order is a file and can say anything.
#[test]
fn a_slide_timer_cannot_be_set_past_what_a_browser_can_wait() {
    assert_eq!(SlideTimerSettings::usable_seconds(30), 30);
    assert_eq!(
        SlideTimerSettings::usable_seconds(u32::MAX),
        SlideTimerSettings::MAX_SECONDS
    );

    // The bound in milliseconds, which is the number that actually reaches
    // the browser.
    let milliseconds = u64::from(SlideTimerSettings::MAX_SECONDS) * 1000;
    assert!(
        milliseconds < i32::MAX as u64,
        "the longest wait still overflows a browser timer"
    );
}

/// Zero is not a wait. A timer of nought would advance every slide as fast
/// as the page could draw it.
#[test]
fn a_slide_timer_of_nothing_is_read_as_a_second() {
    assert_eq!(SlideTimerSettings::usable_seconds(0), 1);
}

/// A view added from the list starts as another window showing what the
/// projection shows: every part of it is one choice away from whatever the
/// user actually wants, and none of it is a surprise.
#[test]
fn a_new_view_is_another_screen_showing_the_same_thing() {
    let mut settings = Settings::default();
    settings.ensure_views();

    let index = settings.add_view("Bühne".to_string());
    let added = &settings.views[index];

    assert_eq!(added.name, "Bühne");
    assert_eq!(added.design_index, None);
    assert_eq!(added.slide_settings_index, None);
    assert_eq!(added.output, ViewOutput::Screen { monitor_name: None });
    assert!(added.enabled, "a view just added should be shown");
    assert_eq!(added.focus, ViewFocus::Follow);
}

/// The reference view cannot be removed. Slide numbers, the console's
/// counting and every other view's "same as the presentation" are
/// described against it, and a configuration without one is not one.
#[test]
fn the_reference_view_cannot_be_deleted() {
    let mut settings = Settings::default();
    settings.ensure_views();
    let before = settings.views.len();

    assert!(!settings.delete_view(settings.reference_view_index));
    assert_eq!(settings.views.len(), before);
}

/// Removing a view before the reference moves the reference with it.
/// `Vec::remove` shifts everything down by one, so a reference left where
/// it was would quietly start naming its neighbour.
#[test]
fn deleting_a_view_before_the_reference_moves_the_reference() {
    let mut settings = Settings::default();
    settings.views.extend([
        View {
            id: uuid::Uuid::new_v4(),
            name: "First".to_string(),
            design_index: None,
            slide_settings_index: None,
            output: ViewOutput::Screen { monitor_name: None },
            enabled: true,
            focus: ViewFocus::Follow,
            unknown: Default::default(),
        },
        View {
            id: uuid::Uuid::new_v4(),
            name: "The reference".to_string(),
            design_index: None,
            slide_settings_index: None,
            output: ViewOutput::Screen { monitor_name: None },
            enabled: true,
            focus: ViewFocus::Follow,
            unknown: Default::default(),
        },
    ]);
    settings.reference_view_index = 1;

    assert!(settings.delete_view(0));

    assert_eq!(settings.reference_view_index, 0);
    assert_eq!(
        settings.reference_view().map(|view| view.name.as_str()),
        Some("The reference"),
        "the reference moved to a different view"
    );
}

/// Deleting past the end changes nothing rather than panicking.
#[test]
fn deleting_a_view_that_is_not_there_does_nothing() {
    let mut settings = Settings::default();
    settings.ensure_views();
    let before = settings.views.clone();

    assert!(!settings.delete_view(17));
    assert_eq!(settings.views, before);
}

/// The stream is the network view, and that is where its design is read
/// from.
///
/// It used to be read from `StreamSettings` while the editor wrote it to
/// the view — two places holding one setting, and a design chosen in the
/// list would have quietly done nothing.
#[test]
fn the_streams_design_is_read_off_its_view() {
    let mut settings = Settings::default();
    settings.presentation_designs.push(PresentationDesign {
        name: "For phones".to_string(),
        ..PresentationDesign::default()
    });
    settings.ensure_views();

    // The projection is the first, the stream the second.
    let stream = 1;
    settings.views[stream].design_index = Some(1);

    let defaults = crate::logic::stream_view::ViewDefaults::all(&settings);
    let stream_defaults = defaults
        .iter()
        .find(|defaults| defaults.id == settings.views[stream].id)
        .expect("the stream view is among them");
    assert_eq!(
        stream_defaults
            .design
            .as_ref()
            .map(|design| design.name.clone()),
        Some("For phones".to_string())
    );
}

/// A configuration whose stream view has been deleted shows the phones
/// what the wall shows, rather than falling over.
#[test]
fn a_configuration_with_no_stream_view_streams_the_projection() {
    let mut settings = Settings::default();
    settings.ensure_views();
    // The projection is the first, the stream the second.
    let stream = 1;
    settings.delete_view(stream);

    let defaults = crate::logic::stream_view::ViewDefaults::all(&settings);

    assert!(
        settings.network_views().is_empty(),
        "the stream view was deleted"
    );
    assert!(
        defaults.iter().all(|view| view.design.is_none()),
        "a view names a design although none was set"
    );
}

/// An index left pointing past the end of the list — a design deleted by
/// something that did not do the bookkeeping, a file edited by hand — is
/// read as "no choice", not as a crash during a service.
#[test]
fn a_view_naming_a_design_that_is_gone_reads_as_naming_none() {
    let settings = Settings::default();
    let view = View {
        id: uuid::Uuid::new_v4(),
        name: "Stale".to_string(),
        design_index: Some(99),
        slide_settings_index: Some(99),
        output: ViewOutput::Screen { monitor_name: None },
        enabled: true,
        focus: ViewFocus::Follow,
        unknown: Default::default(),
    };

    assert!(settings.design_of_view(&view).is_none());
    assert!(settings.slide_settings_of_view(&view).is_none());
}

/// Views survive being written out and read back. They are the shape of
/// the settings file now, and a field that does not round-trip is a
/// configuration lost on the next start.
#[test]
fn views_survive_a_round_trip_through_the_settings_file() {
    let mut settings = Settings::default();
    settings.ensure_views();
    settings.views[1].focus = ViewFocus::Chapter { index: 2 };

    let written = serde_json::to_string(&settings).expect("settings are serialisable");
    let read: Settings = serde_json::from_str(&written).expect("and readable back");

    assert_eq!(read.views, settings.views);
    assert_eq!(read.reference_view_index, settings.reference_view_index);
}

// -------------------------------------------------------------------------
// The kind of view a design describes
// -------------------------------------------------------------------------

/// A design made before monitor views existed is an audience design, and
/// every stored one is: the variant did not exist to be written.
#[test]
fn a_design_is_an_audience_design_unless_it_says_otherwise() {
    assert_eq!(
        PresentationDesignSettings::default().kind(),
        DesignKind::Audience
    );
    assert_eq!(
        PresentationDesignSettings::Monitor(MonitorDesign::default()).kind(),
        DesignKind::Monitor
    );
}

/// The point of embedding the template rather than restating it: somebody
/// who has spent an evening on the fonts and colours of a design and then
/// decides it belongs on a stage monitor keeps all of it.
#[test]
fn switching_a_design_to_a_monitor_keeps_the_look_it_was_given() {
    let template = PresentationDesignTemplate {
        background_color: RGB8::new(12, 34, 56),
        title_bold: true,
        ..PresentationDesignTemplate::default()
    };
    let audience = PresentationDesignSettings::Template(template.clone());

    let monitor = audience.into_kind(DesignKind::Monitor);

    assert_eq!(monitor.kind(), DesignKind::Monitor);
    assert_eq!(monitor.template(), Some(&template));
}

/// And back again, so that changing one's mind costs nothing either.
#[test]
fn switching_back_to_an_audience_design_keeps_the_look_too() {
    let template = PresentationDesignTemplate {
        background_color: RGB8::new(12, 34, 56),
        ..PresentationDesignTemplate::default()
    };
    let monitor = PresentationDesignSettings::Monitor(MonitorDesign {
        base: template.clone(),
        ..MonitorDesign::default()
    });

    let audience = monitor.into_kind(DesignKind::Audience);

    assert_eq!(audience.kind(), DesignKind::Audience);
    assert_eq!(audience.template(), Some(&template));
}

/// Asking for the kind it already is changes nothing at all.
///
/// The selector writes on every change event, and a conversion that reset
/// the layout each time would quietly destroy a monitor design's settings
/// when the user clicked the value it was already on.
#[test]
fn asking_for_the_kind_it_already_is_leaves_the_design_untouched() {
    let monitor = PresentationDesignSettings::Monitor(MonitorDesign {
        layout: MonitorLayout::Speaker {
            next_slide_share: 0.25,
            next_position: SpeakerNextPosition::default(),
        },
        widgets: vec![MonitorWidget {
            kind: WidgetKind::Clock { with_date: true },
            placement: WidgetPlacement::TopLeft,
        }],
        ..MonitorDesign::default()
    });

    let same = monitor.clone().into_kind(DesignKind::Monitor);

    assert_eq!(same, monitor, "the layout and widgets were reset");
}

/// What a `<select>` sends back is read as what it was given, and nothing
/// else can turn a design into a monitor one.
#[test]
fn the_selectors_value_round_trips() {
    for kind in DesignKind::ALL {
        assert_eq!(DesignKind::from_value(kind.value()), kind);
    }
    assert_eq!(
        DesignKind::from_value("something else"),
        DesignKind::Audience
    );
}

/// The share the next slide takes is kept inside the range that makes the
/// layout what it is called — including for a value out of a settings file
/// edited by hand, and for a NaN, which `f64::clamp` panics on.
#[test]
fn the_speaker_layouts_share_is_kept_usable() {
    assert_eq!(MonitorLayout::speaker_share(0.25), 0.25);
    assert_eq!(MonitorLayout::speaker_share(0.9), 0.5);
    assert_eq!(MonitorLayout::speaker_share(0.0), 0.1);
    assert_eq!(MonitorLayout::speaker_share(f64::NAN), 0.1);
}

/// A monitor design survives being written out and read back, layout,
/// widgets and all.
#[test]
fn a_monitor_design_round_trips_through_the_settings_file() {
    let design = PresentationDesign {
        name: "Bühne".to_string(),
        description: String::new(),
        presentation_design_settings: PresentationDesignSettings::Monitor(MonitorDesign {
            layout: MonitorLayout::Speaker {
                next_slide_share: 0.3,
                next_position: SpeakerNextPosition::default(),
            },
            widgets: vec![
                MonitorWidget {
                    kind: WidgetKind::Clock { with_date: false },
                    placement: WidgetPlacement::TopRight,
                },
                MonitorWidget {
                    kind: WidgetKind::ChapterTimer {
                        warn_after_seconds: Some(1200),
                    },
                    placement: WidgetPlacement::BottomLeft,
                },
            ],
            ..MonitorDesign::default()
        }),
        unknown: Default::default(),
    };

    let written = serde_json::to_string(&design).expect("serialisable");
    let read: PresentationDesign = serde_json::from_str(&written).expect("readable back");

    assert_eq!(read, design);
}

// -------------------------------------------------------------------------
// Network paths
// -------------------------------------------------------------------------

/// What a user would actually type for a stage monitor.
#[test]
fn an_ordinary_path_is_allowed() {
    assert_eq!(check_network_path("/stage"), Ok(()));
    assert_eq!(check_network_path("/band-2"), Ok(()));
    assert_eq!(check_network_path("/buehne_links"), Ok(()));
}

/// The bare address is the stream's, and was the viewer's before views
/// existed. It has to stay usable or the migration would produce a view
/// with an invalid path.
#[test]
fn the_bare_address_is_a_path() {
    assert_eq!(check_network_path("/"), Ok(()));
}

/// The failure this is all for: a path the server already claims. Two
/// handlers on one path is a panic in the server thread, and the helper
/// goes on reporting itself as up while answering nothing — so it is
/// refused where it is typed, not where it is served.
#[test]
fn a_path_the_server_already_claims_is_refused() {
    assert_eq!(check_network_path(CONSOLE_PATH), Err(PathProblem::Reserved));
    assert_eq!(
        check_network_path(ASSETS_PREFIX),
        Err(PathProblem::Reserved)
    );
    assert_eq!(
        check_network_path(&format!("/{}", crate::logic::video::VIDEO_HANDLER)),
        Err(PathProblem::Reserved)
    );
}

/// A browser does not distinguish them, so neither does this. Allowing
/// `/Console` would make the reservation pointless.
#[test]
fn a_reserved_path_is_refused_whatever_its_case() {
    assert_eq!(check_network_path("/Console"), Err(PathProblem::Reserved));
    assert_eq!(check_network_path("/ASSETS"), Err(PathProblem::Reserved));
}

/// Nothing that could reach out of its place on the server, and nothing
/// that needs escaping to be written into a route.
#[test]
fn a_path_with_anything_unusual_in_it_is_refused() {
    for path in [
        "/../console",
        "/stage/../console",
        "/stage/deep",
        "/stage?x=1",
        "/stage#top",
        "/stage monitor",
        "/{stage}",
        "/*",
        "/bühne",
    ] {
        assert_eq!(
            check_network_path(path),
            Err(PathProblem::BadCharacter),
            "{path} should not be allowed"
        );
    }
}

/// A path has to be one, and say which one.
#[test]
fn a_path_that_is_not_a_path_is_refused() {
    assert_eq!(check_network_path(""), Err(PathProblem::Empty));
    assert_eq!(check_network_path("stage"), Err(PathProblem::NotAbsolute));
}

#[test]
fn test_ensure_default_presentation_design_when_not_empty() {
    let mut settings = Settings::default();
    let original_count = settings.presentation_designs.len();
    settings.ensure_default_presentation_design();
    assert_eq!(settings.presentation_designs.len(), original_count);
}

#[test]
fn test_deserialize_empty_presentation_designs_gets_default() {
    let json = r#"{"repositories":[],"wizard_completed":false,"presentation_designs":[],"song_slide_settings":[]}"#;
    let mut settings: Settings = serde_json::from_str(json).unwrap();
    assert!(settings.presentation_designs.is_empty());
    settings.ensure_default_presentation_design();
    assert_eq!(settings.presentation_designs.len(), 1);
}

#[test]
fn test_github_zipball_url() {
    assert_eq!(
        RepositoryType::github_zipball_url("reckel-jm", "cantara-songrepo"),
        "https://api.github.com/repos/reckel-jm/cantara-songrepo/zipball"
    );
}

#[test]
fn only_what_is_an_archive_on_the_network_is_downloaded() {
    let github = Repository::new_github("owner".into(), "repo".into(), Some("secret".into()));
    let download = github.repository_type.download().unwrap();
    // The build-time bundled repositories of the web build lie under it.
    assert_eq!(download.key, "web-github://owner/repo");
    assert_eq!(
        download.url,
        "https://api.github.com/repos/owner/repo/zipball"
    );
    assert_eq!(download.token.as_deref(), Some("secret"));

    let folder = Repository::new_local_folder("Mine".into(), "/songs".into());
    assert_eq!(folder.repository_type.download(), None);
}

#[test]
fn test_parse_github_repo_owner_repo() {
    let (owner, repo) = RepositoryType::parse_github_repo("owner/repo").unwrap();
    assert_eq!(owner, "owner");
    assert_eq!(repo, "repo");
}

#[test]
fn test_parse_github_repo_full_url() {
    let (owner, repo) =
        RepositoryType::parse_github_repo("https://github.com/reckel-jm/cantara-songrepo").unwrap();
    assert_eq!(owner, "reckel-jm");
    assert_eq!(repo, "cantara-songrepo");
}

#[test]
fn test_parse_github_repo_full_url_trailing_slash() {
    let (owner, repo) =
        RepositoryType::parse_github_repo("https://github.com/owner/repo/").unwrap();
    assert_eq!(owner, "owner");
    assert_eq!(repo, "repo");
}

#[test]
fn test_parse_github_repo_invalid() {
    assert!(RepositoryType::parse_github_repo("invalid").is_none());
    assert!(RepositoryType::parse_github_repo("").is_none());
    assert!(RepositoryType::parse_github_repo("/").is_none());
}

#[test]
fn test_repository_new_github() {
    let repo = Repository::new_github(
        "reckel-jm".to_string(),
        "cantara-songrepo".to_string(),
        None,
    );
    assert_eq!(repo.name, "reckel-jm/cantara-songrepo");
    assert!(repo.removable);
    assert!(!repo.writing_permissions);
    assert_eq!(
        repo.repository_type,
        RepositoryType::GitHub {
            owner: "reckel-jm".to_string(),
            repo: "cantara-songrepo".to_string(),
            token: None,
        }
    );
}

#[test]
fn test_repository_new_github_with_token() {
    let repo = Repository::new_github(
        "owner".to_string(),
        "private-repo".to_string(),
        Some("ghp_test123".to_string()),
    );
    assert_eq!(repo.name, "owner/private-repo");
    if let RepositoryType::GitHub { token, .. } = &repo.repository_type {
        assert_eq!(token.as_deref(), Some("ghp_test123"));
    } else {
        panic!("Expected GitHub repository type");
    }
}

#[test]
fn test_github_repository_type_serialization() {
    let repo_type = RepositoryType::GitHub {
        owner: "owner".to_string(),
        repo: "repo".to_string(),
        token: Some("token123".to_string()),
    };
    let json = serde_json::to_string(&repo_type).unwrap();
    let deserialized: RepositoryType = serde_json::from_str(&json).unwrap();
    assert_eq!(repo_type, deserialized);
}

#[test]
fn test_add_github_repository() {
    let mut settings = Settings::default();
    settings.add_github_repository("owner".to_string(), "repo".to_string(), None);
    assert_eq!(settings.repositories.len(), 1);
    assert_eq!(settings.repositories[0].name, "owner/repo");
}

#[test]
fn test_parse_github_from_zip_url_github_archive() {
    let (owner, repo) = RepositoryType::parse_github_from_zip_url(
        "https://github.com/reckel-jm/cantara-songrepo/archive/refs/heads/master.zip",
    )
    .unwrap();
    assert_eq!(owner, "reckel-jm");
    assert_eq!(repo, "cantara-songrepo");
}

#[test]
fn test_parse_github_from_zip_url_codeload_legacy_zip() {
    let (owner, repo) = RepositoryType::parse_github_from_zip_url(
        "https://codeload.github.com/reckel-jm/cantara-songrepo/legacy.zip/refs/heads/master",
    )
    .unwrap();
    assert_eq!(owner, "reckel-jm");
    assert_eq!(repo, "cantara-songrepo");
}

#[test]
fn test_parse_github_from_zip_url_codeload_zip() {
    let (owner, repo) = RepositoryType::parse_github_from_zip_url(
        "https://codeload.github.com/owner/repo/zip/refs/heads/main",
    )
    .unwrap();
    assert_eq!(owner, "owner");
    assert_eq!(repo, "repo");
}

#[test]
fn test_parse_github_from_zip_url_non_github() {
    assert!(RepositoryType::parse_github_from_zip_url("https://example.com/some.zip").is_none());
}

#[test]
fn test_parse_github_from_zip_url_plain_github_url() {
    // Plain github.com URL without archive path should not match
    assert!(RepositoryType::parse_github_from_zip_url("https://github.com/owner/repo").is_none());
}

#[test]
fn test_add_remote_zip_repository_url_github_archive_migrates() {
    let mut settings = Settings::default();
    settings.add_remote_zip_repository_url(
        "https://github.com/owner/repo/archive/refs/heads/main.zip".to_string(),
    );
    // Should be stored as GitHub type, not RemoteZip
    assert_eq!(settings.repositories.len(), 1);
    match &settings.repositories[0].repository_type {
        RepositoryType::GitHub { owner, repo, token } => {
            assert_eq!(owner, "owner");
            assert_eq!(repo, "repo");
            assert!(token.is_none());
        }
        other => panic!("Expected GitHub repository type, got {other:?}"),
    }
}

#[test]
fn test_add_remote_zip_repository_url_non_github_stays_remote_zip() {
    let mut settings = Settings::default();
    settings.add_remote_zip_repository_url("https://example.com/songs.zip".to_string());
    // Should remain as RemoteZip
    assert_eq!(settings.repositories.len(), 1);
    match &settings.repositories[0].repository_type {
        RepositoryType::RemoteZip(url) => {
            assert_eq!(url, "https://example.com/songs.zip");
        }
        other => panic!("Expected RemoteZip repository type, got {other:?}"),
    }
}

#[test]
fn test_migrate_github_zip_repos() {
    let mut settings = Settings::default();
    // Add a GitHub archive URL as RemoteZip
    settings.repositories.push(Repository::new_remote_zip(
        "Test".to_string(),
        "https://github.com/owner/repo/archive/refs/heads/main.zip".to_string(),
    ));
    // Add a non-GitHub RemoteZip that should not be migrated
    settings.repositories.push(Repository::new_remote_zip(
        "Other".to_string(),
        "https://example.com/songs.zip".to_string(),
    ));
    settings.migrate_github_zip_repos();

    // First repo should be migrated to GitHub type
    match &settings.repositories[0].repository_type {
        RepositoryType::GitHub { owner, repo, .. } => {
            assert_eq!(owner, "owner");
            assert_eq!(repo, "repo");
        }
        other => panic!("Expected GitHub repository type, got {other:?}"),
    }
    // Second repo should remain as RemoteZip
    match &settings.repositories[1].repository_type {
        RepositoryType::RemoteZip(url) => {
            assert_eq!(url, "https://example.com/songs.zip");
        }
        other => panic!("Expected RemoteZip repository type, got {other:?}"),
    }
}

#[test]
fn public_repositories_become_github_repositories_once() {
    let public = crate::logic::song_directory::tests::directory().repositories;
    let mut settings = Settings::default();
    settings.repositories.clear();
    settings.add_github_repository("Example".into(), "HYMNS-DE".into(), None);

    settings.add_public_repositories(&public);
    settings.add_public_repositories(&public);

    assert_eq!(settings.repositories.len(), 2, "the first was there before");
    let added = &settings.repositories[1];
    assert_eq!(added.name, "Hymns");
    assert!(added.removable && !added.writing_permissions);
    assert_eq!(
        added.repository_type,
        RepositoryType::GitHub {
            owner: "example".into(),
            repo: "hymns-en".into(),
            token: None,
        }
    );
}

/// Settings written before there was a choice open the selection, and a
/// choice is kept under the name it is stored by.
#[test]
fn the_start_view_is_the_selection_unless_chosen() {
    let mut stored = serde_json::to_value(Settings::default()).unwrap();
    assert_eq!(stored["start_view"], "Selection");
    stored.as_object_mut().unwrap().remove("start_view");
    let old = Settings::from_stored(&stored.to_string()).unwrap();
    assert_eq!(old.start_view, StartView::Selection);

    stored["start_view"] = "Detail".into();
    let chosen = Settings::from_stored(&stored.to_string()).unwrap();
    assert_eq!(chosen.start_view, StartView::Detail);
}
