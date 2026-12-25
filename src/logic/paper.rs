//! The paper an export is made for, and how large the notes on it are.

use serde::{Deserialize, Serialize};

/// The formats offered.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Paper {
    A3,
    #[default]
    A4,
    A5,
    Letter,
}

impl Paper {
    pub const ALL: &'static [Paper] = &[Paper::A3, Paper::A4, Paper::A5, Paper::Letter];

    /// Names it in the page and to LilyPond.
    pub fn id(self) -> &'static str {
        match self {
            Paper::A3 => "a3",
            Paper::A4 => "a4",
            Paper::A5 => "a5",
            Paper::Letter => "letter",
        }
    }

    pub fn of_id(id: &str) -> Option<Paper> {
        Self::ALL.iter().copied().find(|paper| paper.id() == id)
    }

    /// A name that is the same in every language.
    pub fn label(self) -> &'static str {
        match self {
            Paper::A3 => "A3",
            Paper::A4 => "A4",
            Paper::A5 => "A5",
            Paper::Letter => "Letter",
        }
    }

    /// Width and height in millimetres, upright.
    fn upright(self) -> (f64, f64) {
        match self {
            Paper::A3 => (297.0, 420.0),
            Paper::A4 => (210.0, 297.0),
            Paper::A5 => (148.0, 210.0),
            Paper::Letter => (215.9, 279.4),
        }
    }

    /// Width and height in points, of which an inch has 72.
    pub fn points(self, landscape: bool) -> (f64, f64) {
        let (width, height) = self.upright();
        let (width, height) = (width * 72.0 / 25.4, height * 72.0 / 25.4);
        if landscape {
            (height, width)
        } else {
            (width, height)
        }
    }
}

/// What was last chosen for a sheet of a song and for the slides, offered
/// again the next time.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintSettings {
    pub paper: Paper,
    pub landscape: bool,
    /// How large the notes are printed, in percent. See [`resized`].
    pub notes: u16,
    /// The paper the slides are put on, lying. `None` for pages as large as
    /// the slides.
    pub slides: Option<Paper>,
}

impl Default for PrintSettings {
    fn default() -> Self {
        PrintSettings {
            paper: Paper::default(),
            landscape: false,
            notes: NORMAL,
            slides: None,
        }
    }
}

/// Notes in the size they have when nobody has chosen one.
pub const NORMAL: u16 = 100;

/// The sizes of notes there are, in percent.
const SIZES: [u16; 11] = [50, 60, 70, 80, 90, 100, 120, 140, 170, 200, 250];

/// The next size up or down from `size`, or `None` at the end.
pub fn resized(size: u16, larger: bool) -> Option<u16> {
    match larger {
        true => SIZES.into_iter().find(|step| *step > size),
        false => SIZES.into_iter().rev().find(|step| *step < size),
    }
}

/// `size` as a factor, whatever a settings file says.
pub fn factor(size: u16) -> f64 {
    f64::from(size.clamp(SIZES[0], SIZES[SIZES.len() - 1])) / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_can_be_turned() {
        let (width, height) = Paper::A4.points(false);
        assert_eq!((width.round(), height.round()), (595.0, 842.0));
        assert_eq!(Paper::A4.points(true), (height, width));
        for paper in Paper::ALL {
            assert_eq!(Paper::of_id(paper.id()), Some(*paper));
        }
    }

    #[test]
    fn the_sizes_have_two_ends_and_a_middle() {
        assert_eq!(resized(NORMAL, true), Some(120));
        assert_eq!(resized(NORMAL, false), Some(90));
        // One that is none of the steps, as after an update.
        assert_eq!(resized(130, true), Some(140));
        assert_eq!(resized(250, true), None);
        assert_eq!(resized(50, false), None);
        assert_eq!(factor(NORMAL), 1.0);
        assert_eq!(factor(9000), 2.5);
    }
}
