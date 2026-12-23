//! The `uuid` tag inside a song's file.
//!
//! A server gives a song without such a tag one when it is stored, and writes
//! it into the file (Q6 of `docs/specs/0008-server-version.md`). The song that
//! comes back from a server is therefore not byte for byte the one that was
//! put there, although nobody would call it another song. Both sides need to
//! know exactly what was written: the server to write it, the program to tell
//! that two files are the same but for it.
//!
//! This works on the text and not on the parsed song, so that nothing else in
//! a hand-written file changes.

use uuid::Uuid;

#[derive(Clone, Copy, PartialEq)]
enum Format {
    /// `#tag: value` lines.
    Classic,
    /// A `tags:` mapping.
    Yaml,
}

fn format_of(file_name: &str) -> Option<Format> {
    let lower = file_name.to_lowercase();
    if lower.ends_with(".song.yml") || lower.ends_with(".song.yaml") {
        Some(Format::Yaml)
    } else if lower.ends_with(".song") {
        Some(Format::Classic)
    } else {
        None
    }
}

/// Whether a song in this format can carry the tag at all.
pub fn can_carry(file_name: &str) -> bool {
    format_of(file_name).is_some()
}

/// `content` with a `uuid` tag in it. The content must not have one yet.
///
/// `None` if the format cannot carry one, or it cannot be written safely.
pub fn insert(file_name: &str, content: &str, uuid: Uuid) -> Option<String> {
    match format_of(file_name)? {
        Format::Classic => Some(insert_classic(content, uuid)),
        Format::Yaml => insert_yaml(content, uuid),
    }
}

/// A classic song keeps its tags in a block of `#tag: value` lines. If the
/// file opens with such a block the tag joins it; otherwise it gets one.
fn insert_classic(content: &str, uuid: Uuid) -> String {
    let opens_with_tags = content
        .lines()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| line.trim_start().starts_with('#'));
    let rest = content.trim_start();
    if opens_with_tags {
        format!("#uuid: {uuid}\n{rest}")
    } else {
        format!("#uuid: {uuid}\n\n{rest}")
    }
}

/// A YAML song keeps its tags in a `tags:` mapping. The tag is put on the line
/// after `tags:` with the indentation of the line that follows; a file without
/// the mapping gets one at its end.
fn insert_yaml(content: &str, uuid: Uuid) -> Option<String> {
    let lines: Vec<&str> = content.lines().collect();
    let Some(position) = lines.iter().position(|line| line.trim_end() == "tags:") else {
        if lines.iter().any(|line| line.starts_with("tags:")) {
            // `tags: {…}` written inline. Rewriting flow style by hand is not
            // worth the risk.
            return None;
        }
        let separator = if content.ends_with('\n') { "" } else { "\n" };
        return Some(format!("{content}{separator}tags:\n  uuid: {uuid}\n"));
    };

    let indent = lines
        .get(position + 1)
        .map(|line| &line[..line.len() - line.trim_start().len()])
        .filter(|indent| !indent.is_empty())
        .unwrap_or("  ");

    let mut out: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
    out.insert(position + 1, format!("{indent}uuid: {uuid}"));
    let mut text = out.join("\n");
    if content.ends_with('\n') {
        text.push('\n');
    }
    Some(text)
}

/// Takes the tag out of a song: what is left of it, and the uuid it had.
///
/// The exact reverse of [`insert`] but for blank lines around the text and
/// the kind of line ending, neither of which means anything in a song.
/// `None` if the format cannot carry the tag.
pub fn split(file_name: &str, content: &str) -> Option<(String, Option<Uuid>)> {
    let format = format_of(file_name)?;
    let mut lines: Vec<&str> = content.lines().collect();

    let tag = match format {
        Format::Classic => lines.iter().enumerate().find_map(|(index, line)| {
            let uuid = uuid_of(line.trim_start().strip_prefix('#')?)?;
            Some((index, uuid))
        }),
        Format::Yaml => tags_of(&lines).and_then(|(start, end)| {
            (start + 1..end).find_map(|index| Some((index, uuid_of(lines[index])?)))
        }),
    };
    if let Some((index, _)) = tag {
        lines.remove(index);
    }
    // The mapping may have been there for the uuid alone.
    if format == Format::Yaml
        && let Some((start, end)) = tags_of(&lines)
        && end == start + 1
    {
        lines.remove(start);
    }

    let rest = lines.join("\n");
    let rest = rest.trim_start_matches('\n').trim_end();
    Some((format!("{rest}\n"), tag.map(|(_, uuid)| uuid)))
}

/// The line of the `tags:` mapping, and the one after its last.
fn tags_of(lines: &[&str]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|line| line.trim_end() == "tags:")?;
    let length = lines[start + 1..]
        .iter()
        .take_while(|line| line.starts_with([' ', '\t']))
        .count();
    Some((start, start + 1 + length))
}

/// The value of a line that says `uuid: …`, however the value is quoted.
fn uuid_of(line: &str) -> Option<Uuid> {
    let (key, value) = line.split_once(':')?;
    if !key.trim().eq_ignore_ascii_case("uuid") {
        return None;
    }
    Uuid::parse_str(value.trim().trim_matches(['"', '\''])).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Uuid = Uuid::from_u128(0x0192_f1e2_7c1a_7b3e_9d2a_3f4e_5a6b_7c8d);

    /// The point of the module: whatever a server does to a song can be told
    /// from a change to it.
    #[test]
    fn a_tag_that_was_put_in_can_be_taken_out_again() {
        for (name, content) in [
            ("A.song", "#title: A\n#author: B\n\nLa la\n"),
            ("A.song", "La la\nla\n"),
            ("A.song", "\nLa la\r\nla"),
            ("A.song.yml", "title: A\ntags:\n  author: B\nparts: []\n"),
            ("A.song.yml", "title: A\ntags:\n    author: B\n"),
            ("A.song.yaml", "title: A\nparts: []\n"),
            ("A.song.yml", "title: A\nparts: []"),
        ] {
            let tagged = insert(name, content, ONE).unwrap();
            let (rest, uuid) = split(name, &tagged).unwrap();

            assert_eq!(uuid, Some(ONE), "{content:?}");
            assert_eq!(rest, split(name, content).unwrap().0, "{content:?}");
        }
    }

    #[test]
    fn a_real_change_is_still_there() {
        let (one, _) = split("A.song", "#title: A\n\nLa").unwrap();
        let (other, _) = split("A.song", "#title: A\n\nLala").unwrap();

        assert_ne!(one, other);
    }

    /// Only in the tags is it one. A part may have a field called the same.
    #[test]
    fn a_uuid_elsewhere_in_the_file_is_left_alone() {
        let content = format!("title: A\nparts:\n  - uuid: {ONE}\n");

        assert_eq!(split("A.song.yml", &content), Some((content.clone(), None)));
    }

    #[test]
    fn a_quoted_uuid_is_recognised() {
        let content = format!("title: A\ntags:\n  author: B\n  uuid: '{ONE}'\n");

        assert_eq!(split("A.song.yml", &content).unwrap().1, Some(ONE));
    }

    #[test]
    fn other_formats_have_no_tag() {
        assert_eq!(insert("A.sng", "x", ONE), None);
        assert_eq!(split("A.md", "x"), None);
    }
}
