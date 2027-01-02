//! What a client of Cantara 3.0 relies on is still there.
//!
//! `tests/contracts/openapi-v1.json` is the API as it was promised; the
//! comparison with it allows what `docs/specs/0017-compatibility.md` allows:
//! new paths, new answers, new fields that need not be sent. Needs no
//! database.

use std::collections::BTreeSet;

use serde_json::Value;

const METHODS: [&str; 5] = ["get", "put", "post", "patch", "delete"];

/// The names of the schemas a value refers to, directly.
fn referred_to(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(name) = map.get("$ref").and_then(Value::as_str) {
                found.insert(name.rsplit('/').next().unwrap_or(name).to_string());
            }
            map.values().for_each(|value| referred_to(value, found));
        }
        Value::Array(items) => items.iter().for_each(|item| referred_to(item, found)),
        _ => {}
    }
}

/// The schemas that are part of what a client sends.
fn sent_by_clients(document: &Value) -> BTreeSet<String> {
    let mut open = BTreeSet::new();
    for path in document["paths"].as_object().into_iter().flatten() {
        for operation in METHODS.iter().filter_map(|method| path.1.get(method)) {
            referred_to(&operation["requestBody"], &mut open);
        }
    }
    let mut all = BTreeSet::new();
    while let Some(name) = open.pop_first() {
        if all.insert(name.clone()) {
            referred_to(&document["components"]["schemas"][&name], &mut open);
        }
    }
    all
}

fn names(value: &Value) -> BTreeSet<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// Holds one schema against what was promised of it. `sent` and `received`
/// say which way it goes: a client must not have to send more than it knew of,
/// and has to be given what it was always given.
fn compare(promised: &Value, now: &Value, at: &str, sent: bool, broken: &mut Vec<String>) {
    let (Value::Object(was), Value::Object(is)) = (promised, now) else {
        if promised != now {
            broken.push(format!("{at}: was {promised}, is {now}"));
        }
        return;
    };
    for (key, value) in was {
        let at = format!("{at}/{key}");
        let Some(new) = is.get(key) else {
            if !matches!(key.as_str(), "description" | "required") {
                broken.push(format!("{at} is gone"));
            } else if key == "required" {
                broken.push(format!("{at}: no longer certain to be there: {value}"));
            }
            continue;
        };
        match key.as_str() {
            "description" => {}
            "properties" => {
                for (name, property) in value.as_object().into_iter().flatten() {
                    match new.get(name) {
                        Some(new) => compare(property, new, &format!("{at}/{name}"), sent, broken),
                        None => broken.push(format!("{at}/{name} is gone")),
                    }
                }
            }
            "required" => {
                for name in names(value).difference(&names(new)) {
                    broken.push(format!("{at}: {name} is no longer certain to be there"));
                }
                if sent {
                    for name in names(new).difference(&names(value)) {
                        broken.push(format!("{at}: {name} now has to be sent"));
                    }
                }
            }
            // A new value is one an old client cannot read, unless the type
            // says what an unknown one is read as; that is for a person to
            // decide, so it is reported like one that has gone.
            "enum" if names(value) != names(new) => {
                broken.push(format!("{at}: was {value}, is {new}"));
            }
            _ => match (value, new) {
                (Value::Array(was), Value::Array(is)) if was.len() == is.len() => {
                    for (index, (was, is)) in was.iter().zip(is).enumerate() {
                        compare(was, is, &format!("{at}/{index}"), sent, broken);
                    }
                }
                _ => compare(value, new, &at, sent, broken),
            },
        }
    }
    if sent && !was.contains_key("required") && is.contains_key("required") {
        broken.push(format!("{at}: now has to be sent: {}", is["required"]));
    }
}

/// Everything in `now` that a client written for `promised` would trip over.
fn breaks(promised: &Value, now: &Value) -> Vec<String> {
    let mut broken = Vec::new();
    for (path, was) in promised["paths"].as_object().into_iter().flatten() {
        for method in METHODS {
            let Some(was) = was.get(method) else { continue };
            let at = format!("{method} {path}");
            let Some(is) = now["paths"][path].get(method) else {
                broken.push(format!("{at} is gone"));
                continue;
            };
            let parameters = |operation: &Value| -> Vec<Value> {
                operation["parameters"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            };
            let same = |a: &Value, b: &Value| a["name"] == b["name"] && a["in"] == b["in"];
            let required = |parameter: &Value| parameter["required"] == Value::Bool(true);
            for before in parameters(was) {
                match parameters(is).iter().find(|new| same(&before, new)) {
                    Some(new) => compare(
                        &before["schema"],
                        &new["schema"],
                        &format!("{at}: {}", before["name"]),
                        true,
                        &mut broken,
                    ),
                    None => broken.push(format!("{at}: parameter {} is gone", before["name"])),
                }
            }
            for new in parameters(is).iter().filter(|new| required(new)) {
                if !parameters(was)
                    .iter()
                    .any(|before| same(before, new) && required(before))
                {
                    broken.push(format!(
                        "{at}: parameter {} now has to be sent",
                        new["name"]
                    ));
                }
            }
            match (was.get("requestBody"), is.get("requestBody")) {
                (Some(was), Some(is)) => {
                    compare(was, is, &format!("{at}: body"), true, &mut broken);
                }
                (None, Some(body)) if body["required"] == Value::Bool(true) => {
                    broken.push(format!("{at} now needs a body"));
                }
                (Some(_), None) => broken.push(format!("{at} no longer takes a body")),
                _ => {}
            }
            for (status, was) in was["responses"].as_object().into_iter().flatten() {
                match is["responses"].get(status) {
                    Some(is) => compare(was, is, &format!("{at}: {status}"), false, &mut broken),
                    None => broken.push(format!("{at}: no answer {status} any more")),
                }
            }
        }
    }
    let sent = sent_by_clients(promised);
    let schemas = |document: &Value| document["components"]["schemas"].clone();
    let now = schemas(now);
    for (name, was) in schemas(promised).as_object().into_iter().flatten() {
        match now.get(name) {
            Some(is) => compare(was, is, name, sent.contains(name), &mut broken),
            None => broken.push(format!("{name} is gone")),
        }
    }
    broken
}

fn now() -> Value {
    serde_json::to_value(cantara_server::api::openapi()).expect("the document is JSON")
}

#[test]
fn the_api_still_does_what_was_promised() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts/openapi-v1.json");
    if std::env::var("UPDATE_API_CONTRACT").is_ok() {
        let text = serde_json::to_string_pretty(&now()).expect("JSON") + "\n";
        std::fs::write(&path, text).expect("written");
        return;
    }
    let promised = std::fs::read_to_string(&path).expect("the promised API");
    let promised: Value = serde_json::from_str(&promised).expect("JSON");
    let broken = breaks(&promised, &now());
    assert!(
        broken.is_empty(),
        "clients of an earlier Cantara would not get along with this \
         (see docs/specs/0017-compatibility.md):\n{}",
        broken.join("\n")
    );
}

/// The comparison sees what it is there for, and lets through what it should.
#[test]
fn additions_are_allowed_and_changes_are_not() {
    let promised = now();
    let with = |change: &dyn Fn(&mut Value)| {
        let mut changed = promised.clone();
        change(&mut changed);
        breaks(&promised, &changed)
    };
    fn schema<'a>(document: &'a mut Value, name: &str) -> &'a mut Value {
        &mut document["components"]["schemas"][name]
    }
    let text = serde_json::json!({ "type": "string" });
    let require = |document: &mut Value, name: &str| {
        let schema = schema(document, name);
        schema["properties"]["plugin"] = text.clone();
        schema["required"]
            .as_array_mut()
            .expect("something is required")
            .push("plugin".into());
    };

    assert!(with(&|_| {}).is_empty());
    assert!(
        with(&|api| {
            schema(api, "LoginRequest")["properties"]["plugin"] = text.clone();
            api["paths"]["/plugins"] = serde_json::json!({ "get": { "responses": {} } });
            require(api, "ServerInfo");
        })
        .is_empty()
    );

    assert_eq!(with(&|api| require(api, "LoginRequest")).len(), 1);
    assert_eq!(
        with(&|api| {
            let info = schema(api, "ServerInfo");
            info["properties"]["name"] = serde_json::json!({ "type": "integer" });
        })
        .len(),
        1
    );
    assert_eq!(
        with(&|api| {
            api["paths"]
                .as_object_mut()
                .expect("paths")
                .remove("/info")
                .expect("is there");
        })
        .len(),
        1
    );
}
