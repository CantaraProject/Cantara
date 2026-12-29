//! The number a song has in a hymnal.
//!
//! A song notes it in a tag, `reference.de-eg: "258"`. Which hymnal `de-eg`
//! is, and that people call it "EG", is in the list
//! [`song_directory`](crate::logic::song_directory) keeps.

use cantara_songlib::song::Song;

use super::song_directory::Hymnary;

const PREFIX: &str = "reference.";

/// A place in a hymnal.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    /// The key of the hymnal, in lower case.
    pub hymnary: String,
    /// The number as the song states it, or as it was searched for.
    pub number: String,
}

/// The hymnal a tag of a song speaks of, if it speaks of one.
pub fn hymnary_key(tag: &str) -> Option<&str> {
    let prefix = tag.get(..PREFIX.len())?;
    let key = tag[PREFIX.len()..].trim();
    (prefix.eq_ignore_ascii_case(PREFIX) && !key.is_empty()).then_some(key)
}

/// Everything a song says about the hymnals it is in.
pub fn references_of(song: &Song) -> Vec<Reference> {
    song.tags()
        .iter()
        .filter_map(|(tag, number)| {
            Some(Reference {
                hymnary: hymnary_key(tag)?.to_lowercase(),
                number: number.trim().to_string(),
            })
        })
        .collect()
}

/// The hymnal with this key.
pub fn hymnary<'a>(hymnaries: &'a [Hymnary], key: &str) -> Option<&'a Hymnary> {
    hymnaries
        .iter()
        .find(|hymnary| hymnary.key.eq_ignore_ascii_case(key))
}

/// How a hymnal is called in short: "EG". One nobody has listed is called what
/// the song calls it.
pub fn short_name(hymnaries: &[Hymnary], key: &str) -> String {
    match hymnary(hymnaries, key) {
        Some(hymnary) => hymnary.abbreviations.first().unwrap_or(&hymnary.name),
        None => key,
    }
    .to_string()
}

/// The places a query names, such as "EG 1", "eg1" or "Evangelisches
/// Gesangbuch Nr. 1". None if it is an ordinary query.
///
/// More than one where two hymnals share an abbreviation.
pub fn places_named_by(query: &str, hymnaries: &[Hymnary]) -> Vec<Reference> {
    let query = normalised(query);
    let mut places: Vec<Reference> = Vec::new();
    let mut add = |key: &str, number: Option<String>| {
        if let Some(number) = number {
            let place = Reference {
                hymnary: key.to_lowercase(),
                number,
            };
            if !places.contains(&place) {
                places.push(place);
            }
        }
    };

    for hymnary in hymnaries {
        let names = hymnary
            .abbreviations
            .iter()
            .chain([&hymnary.name, &hymnary.key]);
        for name in names.map(|name| normalised(name)) {
            if !name.is_empty()
                && let Some(rest) = query.strip_prefix(&name)
            {
                // "Songs 1" and "23" are not "Songs 123".
                let joined = name.ends_with(|c: char| c.is_ascii_digit())
                    && rest.starts_with(|c: char| c.is_ascii_digit());
                if !joined {
                    add(&hymnary.key, number_in(rest));
                }
            }
        }
    }
    // A hymnal that is in the songs but not in the list, by its key.
    if let Some((key, rest)) = query.split_once(' ') {
        add(key, number_in(rest));
    }
    places
}

/// The first of a song's references that is at one of these places.
pub fn at_one_of<'a>(references: &'a [Reference], places: &[Reference]) -> Option<&'a Reference> {
    references.iter().find(|reference| {
        places.iter().any(|place| {
            place.hymnary == reference.hymnary
                && reference
                    .number
                    // A song can be in a hymnal twice.
                    .split([',', ';', '/'])
                    .any(|number| comparable(number) == comparable(&place.number))
        })
    })
}

/// In lower case, with single spaces.
fn normalised(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
}

/// The number in what follows a hymnal's name.
fn number_in(rest: &str) -> Option<String> {
    let rest = rest.trim_start_matches([' ', '.', ',', ':', '#']);
    let rest = ["nr", "no"]
        .iter()
        .find_map(|word| rest.strip_prefix(word))
        .unwrap_or(rest)
        .trim_start_matches([' ', '.']);
    let is_number = rest.starts_with(|c: char| c.is_ascii_digit())
        // "EG 258", or "258b", but not the beginning of a sentence.
        && rest.chars().filter(|c| c.is_alphabetic()).count() <= 1;
    is_number.then(|| rest.to_string())
}

/// A number without what people write differently: "012 A" is "12a".
fn comparable(number: &str) -> String {
    let number: String = number
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    number.trim_start_matches('0').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::song_directory::tests::directory;

    fn place(hymnary: &str, number: &str) -> Reference {
        Reference {
            hymnary: hymnary.to_string(),
            number: number.to_string(),
        }
    }

    fn named(query: &str) -> Vec<Reference> {
        places_named_by(query, &directory().hymnaries)
    }

    #[test]
    fn a_song_says_which_hymnals_it_is_in() {
        let mut song = Song::new("Zieht in Frieden eure Pfade");
        song.set_tag("author", "Gustav Knak");
        song.set_tag("reference.de-eg", "258");
        song.set_tag("Reference.DE-GL", " 245 ");
        let mut references = references_of(&song);
        references.sort_by(|a, b| a.hymnary.cmp(&b.hymnary));
        assert_eq!(references, [place("de-eg", "258"), place("de-gl", "245")]);
    }

    #[test]
    fn only_a_reference_names_a_hymnal() {
        assert_eq!(hymnary_key("reference.de-eg"), Some("de-eg"));
        for tag in [
            "reference",
            "reference.",
            "referenced.by",
            "author",
            "übergabe",
        ] {
            assert_eq!(hymnary_key(tag), None, "{tag}");
        }
    }

    #[test]
    fn a_hymnal_is_called_by_its_abbreviation() {
        let mut hymnaries = directory().hymnaries;
        assert_eq!(short_name(&hymnaries, "DE-EG"), "EG");
        assert_eq!(short_name(&hymnaries, "de-xy"), "de-xy");
        hymnaries[0].abbreviations.clear();
        assert_eq!(short_name(&hymnaries, "de-eg"), "Evangelisches Gesangbuch");
    }

    #[test]
    fn a_place_can_be_named_in_many_ways() {
        for query in [
            "EG 1",
            "eg 1",
            " EG   1 ",
            "EG1",
            "EG Nr. 1",
            "EG, Nr 1",
            "de-eg 1",
            "Evangelisches Gesangbuch 1",
        ] {
            assert!(named(query).contains(&place("de-eg", "1")), "{query:?}");
        }
        assert!(named("EG 195b").contains(&place("de-eg", "195b")));
    }

    #[test]
    fn an_abbreviation_may_be_the_beginning_of_another() {
        for query in ["GL 245", "GL I 245"] {
            assert!(named(query).contains(&place("de-gl", "245")), "{query:?}");
        }
    }

    #[test]
    fn a_name_ending_in_a_number_is_not_run_into_the_next() {
        let mut hymnaries = directory().hymnaries;
        hymnaries[0].abbreviations = vec!["Songs 1".to_string()];
        assert!(
            places_named_by("Songs 123", &hymnaries)
                .iter()
                .all(|it| it.hymnary != "de-eg")
        );
        assert!(places_named_by("Songs 1 23", &hymnaries).contains(&place("de-eg", "23")));
    }

    #[test]
    fn an_ordinary_query_names_no_place() {
        for query in [
            "",
            "EG",
            "EG ",
            "Egal was kommt",
            "1",
            "Amazing Grace",
            "EG 1 ist schön",
        ] {
            assert_eq!(named(query), [], "{query:?}");
        }
    }

    #[test]
    fn a_number_is_met_exactly() {
        let song = [place("de-eg", "258, 012a")];
        let meets = |query| at_one_of(&song, &named(query)).is_some();
        assert!(meets("EG 258") && meets("EG 12A") && meets("EG 0258"));
        assert!(!meets("EG 25") && !meets("EG 2581") && !meets("EG 12") && !meets("GL 258"));
    }

    #[test]
    fn a_hymnal_nobody_has_listed_is_found_by_its_key() {
        let song = [place("fr-ats", "7")];
        assert!(at_one_of(&song, &named("fr-ats 7")).is_some());
    }
}
