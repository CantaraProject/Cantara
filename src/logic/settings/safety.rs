//! What happens when the stored settings cannot be read.
//!
//! They hold everything somebody has set up over the years: libraries,
//! designs, divisions, views. A file that is damaged, or that another version
//! of Cantara wrote, must not cost all of that. So
//!
//! - after every start on which they could be read, they are kept a second
//!   time, as the backup;
//! - what can still be understood is taken, setting by setting, and only the
//!   rest comes from the backup or, without one, from the defaults;
//! - the original is put aside before anything is written over it;
//! - the user is told, once, by
//!   [`crate::components::settings_notice::SettingsNotice`].

use super::Settings;
use std::sync::Mutex;

/// Where the settings that are not the user's own words come from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Substitute {
    Backup,
    Defaults,
}

/// What had to be done to come up with settings at all.
#[derive(Clone, PartialEq, Debug)]
pub struct Recovery {
    pub substitute: Substitute,
    /// The settings that could not be understood, by their names in the file.
    /// `None` if that is all of them.
    pub lost: Option<Vec<String>>,
    /// Where the original is now, if it was put aside and that is a file.
    pub kept_at: Option<String>,
}

/// Makes settings of a document that [`Settings::from_stored`] does not
/// understand. `None` for a document that could not even be read.
fn recover(stored: Option<&str>, backup: Option<&str>) -> (Settings, Recovery) {
    let (base, substitute) = match backup.and_then(Settings::from_stored) {
        Some(settings) => (settings, Substitute::Backup),
        None => (Settings::started_fresh(), Substitute::Defaults),
    };
    let (settings, lost) = match stored.and_then(|stored| salvage(stored, &base)) {
        Some((settings, lost)) => (settings, Some(lost)),
        None => (base, None),
    };
    let recovery = Recovery {
        substitute,
        lost,
        kept_at: None,
    };
    (settings, recovery)
}

/// `base` with everything in it replaced that `stored` says in a way that can
/// be understood, and the names of what cannot.
fn salvage(stored: &str, base: &Settings) -> Option<(Settings, Vec<String>)> {
    use crate::logic::unknown::readable_part;
    use serde_json::{Map, Value};

    let document = serde_json::from_str(&super::migrate_settings_json(stored)).ok()?;
    let Value::Object(document) = document else {
        return None;
    };
    let Ok(Value::Object(mut settings)) = serde_json::to_value(base) else {
        return None;
    };
    let mut lost = Vec::new();
    let mut taken = false;
    for (name, value) in document {
        // What this version does not know is taken along, but is no sign that
        // these are settings at all.
        let known = settings.contains_key(&name);
        let one = Map::from_iter([(name, value)]);
        let (now, not_understood) = readable_part::<Settings>(settings, one);
        settings = now;
        taken |= known && not_understood.is_empty();
        lost.extend(not_understood);
    }
    if !taken {
        return None;
    }
    let mut settings: Settings = serde_json::from_value(Value::Object(settings)).ok()?;
    settings.bring_up_to_date();
    Some((settings, lost))
}

/// The notice waiting to be shown. A letterbox that is emptied once, like that
/// of [`crate::logic::legacy_import`].
static PENDING_NOTICE: Mutex<Option<Recovery>> = Mutex::new(None);

fn leave_notice(recovery: Recovery) {
    log::error!("the settings could not be read as they are: {recovery:?}");
    if let Ok(mut pending) = PENDING_NOTICE.lock() {
        *pending = Some(recovery);
    }
}

/// Takes the notice, if there is one.
pub fn take_notice() -> Option<Recovery> {
    PENDING_NOTICE.lock().ok()?.take()
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) use files::{load, make_way};

/// The settings in a folder: everywhere but in a browser.
#[cfg(not(target_arch = "wasm32"))]
mod files {
    use super::{Recovery, Settings, leave_notice, recover};
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};

    const BACKUP: &str = "settings.backup.json";

    /// Whether the settings file holds something that was not understood and
    /// is not kept anywhere else yet.
    static IN_THE_WAY: AtomicBool = AtomicBool::new(false);

    /// The settings of `file`, and whether this is the first start.
    ///
    /// Whether there *is* a file is a different question from whether it could
    /// be read: one that is there but unreadable is not a first start, and
    /// must not lead to a Cantara 2 configuration being imported over it.
    pub fn load(file: Option<&Path>) -> (Settings, bool) {
        let Some(file) = file else {
            // Nothing could be written afterwards either.
            return (Settings::started_fresh(), false);
        };
        let loaded = read(file);
        if let Some(recovery) = loaded.recovery {
            IN_THE_WAY.store(loaded.in_the_way, Ordering::Relaxed);
            // Otherwise the next start would find the same file again. One
            // that could not even be read may be readable then, and is left
            // alone until the user changes something.
            if !loaded.in_the_way {
                loaded.settings.save();
            }
            leave_notice(recovery);
        }
        (loaded.settings, loaded.first_start)
    }

    pub(super) struct Loaded {
        pub settings: Settings,
        pub first_start: bool,
        pub recovery: Option<Recovery>,
        pub in_the_way: bool,
    }

    pub(super) fn read(file: &Path) -> Loaded {
        let backup = file.with_file_name(BACKUP);
        let stored = match std::fs::read(file) {
            // Bytes that are no text are one more thing that is damaged, and
            // may be in a single name.
            Ok(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Loaded {
                    settings: Settings::started_fresh(),
                    first_start: true,
                    recovery: None,
                    in_the_way: false,
                };
            }
            Err(error) => {
                log::error!("{} could not be read: {error}", file.display());
                None
            }
        };
        let kept = std::fs::read_to_string(&backup).ok();

        if let Some(stored) = &stored
            && let Some(settings) = Settings::from_stored(stored)
        {
            if kept.as_ref() != Some(stored)
                && let Err(error) = crate::logic::atomic_file::write(&backup, stored)
            {
                log::warn!("the settings have no backup: {error}");
            }
            return Loaded {
                settings,
                first_start: false,
                recovery: None,
                in_the_way: false,
            };
        }

        let (settings, mut recovery) = recover(stored.as_deref(), kept.as_deref());
        if stored.is_some() {
            let aside = place_aside(file);
            match std::fs::copy(file, &aside) {
                Ok(_) => recovery.kept_at = Some(aside.display().to_string()),
                Err(error) => log::error!("{} could not be written: {error}", aside.display()),
            }
        }
        Loaded {
            settings,
            first_start: false,
            in_the_way: recovery.kept_at.is_none(),
            recovery: Some(recovery),
        }
    }

    /// Called before the settings are written. Moves a file aside that was not
    /// understood and could not be copied; if that fails as well, nothing may
    /// be written.
    pub fn make_way(file: &Path) -> io::Result<()> {
        if IN_THE_WAY.load(Ordering::Relaxed) {
            move_aside(file)?;
            IN_THE_WAY.store(false, Ordering::Relaxed);
        }
        Ok(())
    }

    pub(super) fn move_aside(file: &Path) -> io::Result<()> {
        match std::fs::rename(file, place_aside(file)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// A name beside the file that is not taken.
    fn place_aside(file: &Path) -> PathBuf {
        let now = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f");
        file.with_file_name(format!("settings-unreadable_{now}.json"))
    }
}

/// The settings in the local storage of a browser.
#[cfg(target_arch = "wasm32")]
pub(super) fn load(key: &str) -> Settings {
    use crate::logic::web_storage::{storage, text};

    let Some(stored) = text(key) else {
        return Settings::started_fresh();
    };
    let backup_key = format!("{key}-backup");
    let keep = |key: &str| storage().is_some_and(|storage| storage.set_item(key, &stored).is_ok());
    let backup = text(&backup_key);
    if let Some(settings) = Settings::from_stored(&stored) {
        if backup.as_ref() != Some(&stored) {
            keep(&backup_key);
        }
        return settings;
    }
    let (settings, recovery) = recover(Some(&stored), backup.as_deref());
    // Without room for it the stored settings stay until something is saved.
    if keep(&format!("{key}-unreadable")) {
        settings.save();
    }
    leave_notice(recovery);
    settings
}

#[cfg(test)]
mod tests {
    use super::files::{move_aside, read};
    use super::*;
    use crate::logic::settings::Repository;
    use std::path::Path;

    fn settings_of_somebody() -> Settings {
        let mut settings = Settings::started_fresh();
        settings.wizard_completed = true;
        settings.repositories = vec![Repository::new_local_folder(
            "Songs".to_string(),
            "/songs".to_string(),
        )];
        settings.presentation_designs[0].name = "Mine".to_string();
        settings
    }

    fn json(settings: &Settings) -> String {
        serde_json::to_string_pretty(settings).expect("settings are JSON")
    }

    fn put_aside(folder: &Path) -> Vec<String> {
        let mut found: Vec<String> = std::fs::read_dir(folder)
            .expect("the folder is there")
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.to_string_lossy().contains("settings-unreadable"))
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .collect();
        found.sort();
        found
    }

    #[test]
    fn no_file_is_a_first_start_and_nothing_to_tell() {
        let folder = tempfile::tempdir().expect("a folder");
        let loaded = read(&folder.path().join("settings.json"));
        assert!(loaded.first_start);
        assert_eq!(loaded.recovery, None);
    }

    /// The file is cut off in the middle: everything is back from the start
    /// before, and what was left of the file is still there.
    #[test]
    fn a_damaged_file_is_replaced_by_the_backup_and_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        let good = json(&settings_of_somebody());
        std::fs::write(&file, &good).expect("written");
        assert_eq!(read(&file).recovery, None);
        assert!(put_aside(folder.path()).is_empty());

        let damaged = &good[..good.len() / 2];
        std::fs::write(&file, damaged).expect("written");
        let loaded = read(&file);

        assert!(!loaded.first_start, "that would import Cantara 2 over it");
        assert!(!loaded.in_the_way);
        assert_eq!(loaded.settings.repositories.len(), 1);
        assert_eq!(loaded.settings.presentation_designs[0].name, "Mine");
        let recovery = loaded.recovery.expect("something to tell");
        assert_eq!(recovery.substitute, Substitute::Backup);
        assert_eq!(recovery.lost, None);
        assert!(recovery.kept_at.is_some());
        assert_eq!(put_aside(folder.path()), [damaged]);
    }

    /// The backup is of the last file that could be read, not of the damaged
    /// one.
    #[test]
    fn a_damaged_file_does_not_become_the_backup() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        std::fs::write(&file, json(&settings_of_somebody())).expect("written");
        read(&file);
        for _ in 0..2 {
            std::fs::write(&file, "{").expect("written");
            assert_eq!(read(&file).settings.repositories.len(), 1);
        }
    }

    /// One setting that is not understood, as after going back to an older
    /// version, costs that one setting.
    #[test]
    fn only_what_is_not_understood_is_lost() {
        let mut document = serde_json::to_value(settings_of_somebody()).expect("settings are JSON");
        document["presentation_designs"][0]["presentation_design_settings"] =
            serde_json::json!({ "Hologram": {} });
        document["from_the_future"] = serde_json::json!(true);
        let stored = document.to_string();
        assert!(Settings::from_stored(&stored).is_none());

        let (settings, recovery) = recover(Some(&stored), None);

        assert_eq!(
            recovery.lost,
            Some(vec!["presentation_designs".to_string()])
        );
        assert_eq!(recovery.substitute, Substitute::Defaults);
        assert_eq!(settings.repositories.len(), 1);
        assert!(settings.wizard_completed);
        assert!(!settings.presentation_designs.is_empty());
        assert_eq!(settings.unknown["from_the_future"], true);

        let backup = json(&settings_of_somebody());
        let (settings, recovery) = recover(Some(&stored), Some(&backup));
        assert_eq!(recovery.substitute, Substitute::Backup);
        assert_eq!(settings.presentation_designs[0].name, "Mine");
    }

    #[test]
    fn without_a_backup_a_damaged_file_leads_to_the_defaults() {
        for stored in [None, Some(""), Some("[]"), Some("{}"), Some("null")] {
            let (settings, recovery) = recover(stored, Some("not a backup either"));
            assert_eq!(recovery.lost, None);
            assert_eq!(recovery.substitute, Substitute::Defaults);
            assert!(!settings.views.is_empty());
        }
    }

    /// A file that cannot even be read (here: a folder of its name) is not
    /// overwritten before it is out of the way.
    #[test]
    fn what_could_not_be_read_is_moved_aside_first() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        std::fs::create_dir(&file).expect("made");
        let loaded = read(&file);
        assert!(loaded.in_the_way && !loaded.first_start);

        move_aside(&file).expect("moved");
        assert!(!file.exists());
        assert_eq!(
            std::fs::read_dir(folder.path())
                .expect("the folder")
                .count(),
            1
        );
        move_aside(&file).expect("nothing left to move");
    }
}
