//! The API reference as a page to read, drawn from the OpenAPI document.
//!
//! Plain HTML without a script. The usual renderers are several megabytes of
//! JavaScript, which would have to come from somewhere else and would run at
//! the address people are logged in at.

use serde_json::{Map, Value};

use crate::pages::escape;

const METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn entries<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = (&'a String, &'a Value)> {
    value
        .get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(Map::iter)
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// A type as one would say it, with a link to those described below.
fn type_of(schema: &Value) -> String {
    if let Some(name) = text(schema, "$ref").rsplit('/').next()
        && !name.is_empty()
    {
        let name = escape(name);
        return format!("<a href=\"#schema-{name}\">{name}</a>");
    }
    if text(schema, "type") == "array" {
        return format!(
            "list of {}",
            type_of(schema.get("items").unwrap_or(&Value::Null))
        );
    }
    let kind = match schema.get("type") {
        Some(Value::String(kind)) => kind.clone(),
        // `["string", "null"]`
        Some(Value::Array(kinds)) => kinds
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" or "),
        _ => "anything".to_string(),
    };
    match text(schema, "format") {
        "" => escape(&kind),
        format => format!("{} ({})", escape(&kind), escape(format)),
    }
}

/// The kinds of body a request or an answer has.
fn bodies(value: &Value) -> String {
    entries(value, "content")
        .map(|(kind, body)| {
            format!(
                "<code>{}</code> {}",
                escape(kind),
                type_of(body.get("schema").unwrap_or(&Value::Null))
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn operation(method: &str, path: &str, operation: &Value) -> String {
    let mut html = format!(
        "<details><summary><b>{}</b> <code>{}</code> {}</summary>",
        method.to_uppercase(),
        escape(path),
        escape(text(operation, "summary")),
    );
    if !text(operation, "description").is_empty() {
        html += &format!("<p>{}</p>", escape(text(operation, "description")));
    }
    html += "<ul>";
    for parameter in list(operation, "parameters") {
        html += &format!(
            "<li><code>{}</code> in the {}: {}{} {}</li>",
            escape(text(parameter, "name")),
            escape(text(parameter, "in")),
            type_of(parameter.get("schema").unwrap_or(&Value::Null)),
            if parameter.get("required") == Some(&Value::Bool(true)) {
                ", required."
            } else {
                "."
            },
            escape(text(parameter, "description")),
        );
    }
    if let Some(body) = operation.get("requestBody") {
        html += &format!("<li>Body: {}</li>", bodies(body));
    }
    for (status, answer) in entries(operation, "responses") {
        html += &format!(
            "<li>Answer {}: {} {}</li>",
            escape(status),
            bodies(answer),
            escape(text(answer, "description")),
        );
    }
    html + "</ul></details>"
}

/// The whole page.
pub fn page(document: &Value) -> String {
    let info = document.get("info").unwrap_or(&Value::Null);
    let base = list(document, "servers")
        .next()
        .map(|server| text(server, "url"))
        .unwrap_or_default();
    let mut body = format!(
        "<h1>{} {}</h1><p>{}</p><p>Every address below begins with <code>{base}</code>. \
         The same as a file for tools: <a href=\"{base}/openapi.json\">openapi.json</a>.</p>",
        escape(text(info, "title")),
        escape(text(info, "version")),
        escape(text(info, "description")),
        base = escape(base),
    );
    for tag in list(document, "tags") {
        let name = text(tag, "name");
        body += &format!(
            "<h2>{}</h2><p>{}</p>",
            escape(name),
            escape(text(tag, "description"))
        );
        for (path, item) in entries(document, "paths") {
            for method in METHODS {
                if let Some(found) = item.get(method)
                    && list(found, "tags").any(|tag| tag == name)
                {
                    body += &operation(method, path, found);
                }
            }
        }
    }
    body += "<h2>Types</h2>";
    for (name, schema) in entries(
        document.get("components").unwrap_or(&Value::Null),
        "schemas",
    ) {
        body += &format!(
            "<h3 id=\"schema-{name}\">{name}</h3><pre>{}</pre>",
            escape(&serde_json::to_string_pretty(schema).unwrap_or_default()),
            name = escape(name),
        );
    }
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Cantara API</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
:root {{ color-scheme: light dark; }}
body {{ font-family: system-ui, sans-serif; max-width: 60rem; margin: 2rem auto; padding: 0 1rem; line-height: 1.5; }}
summary {{ cursor: pointer; padding: 0.3rem 0; }}
pre {{ overflow-x: auto; padding: 0.8rem; background: light-dark(#f4f5f7, #212428); border-radius: 6px; }}
</style></head><body>{body}</body></html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_operation_and_type_is_on_the_page() {
        let document = serde_json::to_value(crate::api::openapi()).unwrap();
        let page = page(&document);
        let operations: usize = entries(&document, "paths")
            .map(|(_, item)| {
                METHODS
                    .iter()
                    .filter(|method| item.get(**method).is_some())
                    .count()
            })
            .sum();
        assert!(operations > 50);
        assert_eq!(page.matches("<details>").count(), operations);
        // Every type it links to is described.
        for (at, _) in page.match_indices("href=\"#") {
            let name = page[at + 7..].split('"').next().unwrap();
            assert!(page.contains(&format!("id=\"{name}\"")), "{name}");
        }
        assert!(!page.contains("<script"));
    }

    #[test]
    fn what_the_document_says_is_text() {
        let page = page(&serde_json::json!({ "info": { "title": "<script>" } }));
        assert!(!page.contains("<script>"));
    }
}
