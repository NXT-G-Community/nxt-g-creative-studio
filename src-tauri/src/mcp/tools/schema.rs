//! Tool schemas: shortens what schemars generates, and checks arguments against it.
//!
//! One source for both: the limits that a model reads are the limits that are enforced, and an error
//! names the exact argument. Covers the keywords that occur in `args.rs`; a test keeps it that way.
use rmcp::model::JsonObject;
use serde_json::Value;
use uuid::Uuid;

use super::args::{COLOR_PATTERN, Color, NODE_PATTERN, NodeRef};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
}

/// Removes noise that costs a model tokens on every request, without changing what is accepted.
pub fn tidy(schema: &JsonObject, direction: Direction) -> JsonObject {
    let mut value = Value::Object(schema.clone());
    tidy_value(&mut value, direction);
    match value {
        Value::Object(mut object) => {
            object.remove("$schema");
            object
        }
        _ => schema.clone(),
    }
}

fn is_null_type(schema: &Value) -> bool {
    schema.get("type").is_some_and(|t| t == "null")
}

fn tidy_value(value: &mut Value, direction: Direction) {
    let Value::Object(schema) = value else {
        if let Value::Array(items) = value {
            items.iter_mut().for_each(|item| tidy_value(item, direction));
        }
        return;
    };
    // "double" or "uint8" are not JSON Schema formats; some validators warn about them.
    if schema.get("format").is_some_and(|f| f != "uuid" && f.is_string()) {
        schema.remove("format");
    }
    if direction == Direction::Input {
        schema.remove("writeOnly");
        // An optional argument is left out. `null` stays accepted, see `check`.
        if let Some(Value::Array(types)) = schema.get_mut("type") {
            types.retain(|t| t != "null");
            if let [only] = &types[..] {
                let only = only.clone();
                schema.insert("type".into(), only);
            }
        }
        if let Some(Value::Array(choices)) = schema.get_mut("enum") {
            choices.retain(|c| !c.is_null());
        }
        if schema.get("default").is_some_and(Value::is_null) {
            schema.remove("default");
        }
        if let Some(Value::Array(options)) = schema.get_mut("anyOf") {
            options.retain(|o| !is_null_type(o));
            if options.len() == 1
                && let Some(Value::Object(only)) = options.pop()
            {
                schema.remove("anyOf");
                only.into_iter().for_each(|(key, part)| {
                    schema.entry(key).or_insert(part);
                });
            }
        }
        if schema.contains_key("properties") {
            schema.insert("additionalProperties".into(), Value::Bool(false));
        }
    }
    for (key, part) in schema.iter_mut() {
        match (key.as_str(), part) {
            // The keys below are names, not keywords.
            ("properties" | "$defs", Value::Object(named)) => named.values_mut().for_each(|p| tidy_value(p, direction)),
            ("enum" | "const" | "default" | "required" | "examples", _) => {}
            (_, part) => tidy_value(part, direction),
        }
    }
}

/// `Err`: what is wrong, starting with the name of the argument.
pub fn check(root: &JsonObject, arguments: &Value) -> Result<(), String> {
    object(root, root, arguments, "")
}

fn at(path: &str, problem: impl std::fmt::Display) -> String {
    if path.is_empty() { format!("the arguments {problem}") } else { format!("{path} {problem}") }
}

fn visit(root: &JsonObject, schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    match schema {
        Value::Object(schema) => object(root, schema, value, path),
        _ => Ok(()),
    }
}

fn object(root: &JsonObject, schema: &JsonObject, value: &Value, path: &str) -> Result<(), String> {
    if let Some(name) = schema.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix("#/$defs/"))
        && let Some(target) = root.get("$defs").and_then(|d| d.get(name))
    {
        visit(root, target, value, path)?;
    }
    if let Some(expected) = schema.get("type").and_then(Value::as_str) {
        check_type(expected, value, path)?;
    }
    if let Some(expected) = schema.get("const").filter(|c| *c != value) {
        return Err(at(path, format!("must be {expected}")));
    }
    if let Some(choices) = schema.get("enum").and_then(Value::as_array).filter(|c| !c.contains(value)) {
        return Err(at(path, format!("must be one of {}", list(choices.iter()))));
    }
    if let Some(options) = schema.get("oneOf").or_else(|| schema.get("anyOf")).and_then(Value::as_array) {
        check_options(root, options, value, path)?;
    }
    match value {
        Value::Number(number) => check_number(schema, number.as_f64().unwrap_or_default(), path),
        Value::String(text) => check_string(schema, text, path),
        Value::Array(items) => check_array(root, schema, items, path),
        Value::Object(fields) => check_fields(root, schema, fields, path),
        Value::Null | Value::Bool(_) => Ok(()),
    }
}

fn check_type(expected: &str, value: &Value, path: &str) -> Result<(), String> {
    let fits = match expected {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        "null" => value.is_null(),
        _ => true,
    };
    if fits { Ok(()) } else { Err(at(path, format!("must be of type {expected}"))) }
}

/// Follows the option that the caller meant, so that the error is about its content.
fn check_options(root: &JsonObject, options: &[Value], value: &Value, path: &str) -> Result<(), String> {
    let errors: Vec<_> = options.iter().map(|option| (option, visit(root, option, value, path))).collect();
    if errors.iter().any(|(_, result)| result.is_ok()) {
        return Ok(());
    }
    let tags: Vec<(&String, &Value)> = options
        .iter()
        .filter_map(|o| o.get("properties")?.as_object())
        .filter_map(|p| p.iter().find_map(|(name, s)| Some((name, s.get("const")?))))
        .collect();
    if let Some((tag, _)) = tags.first() {
        let Some(chosen) = tags.iter().position(|(name, tag)| value.get(name.as_str()) == Some(tag)) else {
            return Err(at(path, format!("needs the field {tag} with one of {}", list(tags.iter().map(|t| t.1)))));
        };
        if let Some((_, result)) = errors.into_iter().nth(chosen) {
            return result;
        }
    }
    Err(at(path, "has a form that is not allowed here"))
}

fn check_number(schema: &JsonObject, number: f64, path: &str) -> Result<(), String> {
    let limit = |key| schema.get(key).and_then(Value::as_f64);
    match (limit("minimum"), limit("maximum")) {
        (Some(minimum), _) if number < minimum => Err(at(path, format!("must be at least {minimum}"))),
        (_, Some(maximum)) if number > maximum => Err(at(path, format!("must be at most {maximum}"))),
        _ => Ok(()),
    }
}

fn check_length(schema: &JsonObject, keys: [&str; 2], length: usize, unit: &str, path: &str) -> Result<(), String> {
    let limit = |key: &str| schema.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
    match keys.map(limit) {
        [Some(minimum), _] if length < minimum => Err(at(path, format!("needs at least {minimum} {unit}, not {length}"))),
        [_, Some(maximum)] if length > maximum => Err(at(path, format!("may have at most {maximum} {unit}, not {length}"))),
        _ => Ok(()),
    }
}

fn check_string(schema: &JsonObject, text: &str, path: &str) -> Result<(), String> {
    if schema.get("format").is_some_and(|f| f == "uuid") && Uuid::parse_str(text).is_err() {
        return Err(at(path, "must be an id (UUID)"));
    }
    let value = match schema.get("pattern").and_then(Value::as_str) {
        Some(COLOR_PATTERN) => Color::try_from(text.to_owned()).map(drop),
        Some(NODE_PATTERN) => NodeRef::try_from(text.to_owned()).map(drop),
        _ => Ok(()),
    };
    value.map_err(|problem| format!("{path}: {problem}"))?;
    check_length(schema, ["minLength", "maxLength"], text.chars().count(), "characters", path)
}

fn check_array(root: &JsonObject, schema: &JsonObject, items: &[Value], path: &str) -> Result<(), String> {
    check_length(schema, ["minItems", "maxItems"], items.len(), "items", path)?;
    let Some(schema) = schema.get("items") else { return Ok(()) };
    items.iter().enumerate().try_for_each(|(index, item)| visit(root, schema, item, &format!("{path}[{index}]")))
}

fn check_fields(root: &JsonObject, schema: &JsonObject, fields: &JsonObject, path: &str) -> Result<(), String> {
    let Some(known) = schema.get("properties").and_then(Value::as_object) else { return Ok(()) };
    let name = |field: &str| if path.is_empty() { field.to_owned() } else { format!("{path}.{field}") };
    let required = |field: &str| schema.get("required").and_then(Value::as_array).is_some_and(|r| r.iter().any(|f| f == field));

    for (field, value) in fields {
        match known.get(field) {
            Some(_) if value.is_null() && !required(field) => {}
            Some(schema) => visit(root, schema, value, &name(field))?,
            None => {
                let snake = snake_case(field);
                let advice =
                    if known.contains_key(&snake) { format!("use {snake}") } else { format!("known arguments: {}", keys(known.keys())) };
                return Err(format!("{} is unknown; {advice}", name(field)));
            }
        }
    }
    if let Some(missing) = known.keys().find(|f| required(f) && !fields.contains_key(*f)) {
        return Err(format!("{} is required", name(missing)));
    }
    let given = fields.values().filter(|v| !v.is_null()).count();
    check_length(schema, ["minProperties", "maxProperties"], given, "properties", path)
}

/// Models that know Penpot's JavaScript API tend to write `fillColor`.
fn snake_case(name: &str) -> String {
    let mut snake = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            snake.push('_');
        }
        snake.push(c.to_ascii_lowercase());
    }
    snake
}

fn keys<'a>(names: impl Iterator<Item = &'a String>) -> String {
    names.map(String::as_str).collect::<Vec<_>>().join(", ")
}

fn list<'a>(values: impl Iterator<Item = &'a Value>) -> String {
    values.map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// Collects keywords, and fails on anything that `check` would silently ignore.
    fn walk(schema: &Value, name: &str, found: &mut BTreeSet<String>) {
        const KNOWN: [&str; 23] = [
            "$ref", "$defs", "type", "const", "enum", "oneOf", "anyOf", "minimum", "maximum", "minLength", "maxLength", "minItems", "maxItems",
            "minProperties", "items", "properties", "required", "additionalProperties", "description", "default", "title", "format",
            "pattern",
        ];
        let Value::Object(schema) = schema else { return };
        for (key, part) in schema {
            assert!(KNOWN.contains(&key.as_str()), "{name}: {key} is not checked");
            assert!(key != "pattern" || part == COLOR_PATTERN || part == NODE_PATTERN, "{name}: {part} is not checked");
            found.insert(key.clone());
            match part {
                Value::Object(named) if key == "properties" || key == "$defs" => named.values().for_each(|p| walk(p, name, found)),
                Value::Array(parts) if key == "oneOf" || key == "anyOf" => parts.iter().for_each(|p| walk(p, name, found)),
                part if key == "items" => walk(part, name, found),
                _ => {}
            }
        }
        if let Some(format) = schema.get("format") {
            assert_eq!(format, "uuid", "{name}");
        }
        if let Some(Value::Array(required)) = schema.get("required") {
            assert!(required.iter().all(|r| schema["properties"].get(r.as_str().unwrap()).is_some()), "{name}: required without property");
        }
        if let Some(target) = schema.get("$ref") {
            assert!(target.as_str().unwrap().starts_with("#/$defs/"), "{name}");
        }
    }

    #[test]
    fn schemas_use_only_checked_keywords_and_describe_every_top_level_argument() {
        let router = super::super::router();
        let mut size = 0;
        for route in router.map.values() {
            let tool = &route.attr;
            let input = Value::Object((*tool.input_schema).clone());
            size += serde_json::to_string(tool).unwrap().len();
            assert_eq!((&input["type"], &input["additionalProperties"]), (&"object".into(), &false.into()), "{}", tool.name);
            let mut found = BTreeSet::new();
            walk(&input, &tool.name, &mut found);
            assert!(!input.to_string().contains("null"), "{}: {input}", tool.name);
            for (name, target) in input["properties"].as_object().unwrap() {
                let reference = target.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix("#/$defs/"));
                let described = target.get("description").is_some() || reference.is_some_and(|r| input["$defs"].get(r).is_some());
                let obvious = ["name", "shape", "rotation", "hidden", "width", "height", "layout", "blend_mode", "font_size", "font_weight"];
                let obvious = obvious.contains(&name.as_str()) || target.get("enum").is_some() || name == "node_ids" || name == "node_id";
                assert!(described || obvious, "{}.{name} needs a description", tool.name);
            }
            if let Some(output) = &tool.output_schema {
                assert_eq!(output["type"], "object", "{}", tool.name);
            }
        }
        println!("all tool definitions: {size} bytes");
        assert!(size < 64_000, "the tool definitions take {size} bytes of every conversation");
    }

    #[test]
    fn errors_name_the_place() {
        let router = super::super::router();
        let batch = &router.map["batch_execute_design_ops"].attr.input_schema;
        let problem = |operation: Value| check(batch, &serde_json::json!({ "operations": [operation] })).unwrap_err();
        let gradient = serde_json::json!({ "op": "create_frame", "args": { "name": "A", "fills": [{ "fill_color_gradient": { "type": "linear" } }] } });
        assert_eq!(problem(gradient), "operations[0].args.fills[0].fill_color_gradient.end_x is required");
        let color = serde_json::json!({ "op": "add_text_layer", "args": { "characters": "A", "color": "red" } });
        assert!(problem(color).starts_with("operations[0].args.color: \"red\" is not a colour; use #rrggbb"));
        let padding = serde_json::json!({ "op": "create_frame", "args": { "name": "A", "layout": { "type": "flex", "padding": [1, 2] } } });
        assert_eq!(problem(padding), "operations[0].args.layout.padding has a form that is not allowed here");
    }
}
