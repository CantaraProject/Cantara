//! What this version of Cantara does not know.
//!
//! A file, or a presentation shared by another device, may come from a later
//! Cantara and say more than this one understands. Two rules follow, set down
//! in `docs/specs/0017-compatibility.md`:
//!
//! - **Nothing is thrown away.** A field without a name here is kept in an
//!   [`Unknown`] and written back where it was, so that opening and saving
//!   something with an older Cantara does not take out of it what a later one
//!   put in.
//! - **What cannot be read costs only itself.** [`readable_part`] takes a
//!   document field by field, so that one value of a kind this version has
//!   never heard of does not make everything around it unreadable.

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// The fields of something stored that this version has no name for.
///
/// Used as the last field of a stored type, with `#[serde(flatten)]`: serde
/// puts there whatever no other field took, and writes it back beside them.
/// Nothing in the program reads it.
pub type Unknown = Map<String, Value>;

/// `base` with every field of `stored` put over it that a `T` can be read
/// with, and the names of those it cannot.
///
/// `base` has to be something a `T` can be read from by itself, or nothing
/// will be taken over.
pub fn readable_part<T: DeserializeOwned>(
    mut base: Map<String, Value>,
    stored: Map<String, Value>,
) -> (Map<String, Value>, Vec<String>) {
    let mut lost = Vec::new();
    for (name, value) in stored {
        let before = base.insert(name.clone(), value);
        if serde_json::from_value::<T>(Value::Object(base.clone())).is_ok() {
            continue;
        }
        match before {
            Some(before) => base.insert(name.clone(), before),
            None => base.remove(&name),
        };
        lost.push(name);
    }
    (base, lost)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use serde_json::json;

    #[derive(Serialize, Deserialize)]
    struct Stored {
        name: String,
        #[serde(default)]
        size: u32,
        #[serde(flatten)]
        unknown: Unknown,
    }

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            other => panic!("{other} is no object"),
        }
    }

    #[test]
    fn a_field_without_a_name_here_is_written_back() {
        let document =
            json!({ "name": "a", "size": 1, "plugin": { "id": "snow", "flakes": [1.5] } });
        let read: Stored = serde_json::from_value(document.clone()).expect("reads");
        assert_eq!(read.unknown.len(), 1);
        assert_eq!(serde_json::to_value(read).expect("writes"), document);
    }

    #[test]
    fn only_what_cannot_be_read_is_left_out() {
        let (part, lost) = readable_part::<Stored>(
            object(json!({ "name": "base", "size": 3 })),
            object(json!({ "name": "b", "size": "huge", "plugin": true })),
        );
        assert_eq!(lost, ["size"]);
        assert_eq!(
            Value::Object(part),
            json!({ "name": "b", "size": 3, "plugin": true })
        );
    }
}
