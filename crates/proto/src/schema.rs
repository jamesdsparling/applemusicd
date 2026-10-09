use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use crate::{PROTOCOL_VERSION, error_codes, for_each_method, for_each_notification};

pub fn protocol_schema() -> Value {
    let mut generator = SchemaSettings::draft2020_12().into_generator();

    let mut methods = Map::new();
    for_each_method(|name, description, schemas| {
        let (params, result) = schemas(&mut generator);
        methods.insert(
            name.into(),
            json!({ "description": description, "params": params, "result": result }),
        );
    });

    let mut notifications = Map::new();
    for_each_notification(|name, description, schema| {
        notifications.insert(
            name.into(),
            json!({ "description": description, "params": schema(&mut generator) }),
        );
    });

    let defs: Map<String, Value> = generator.take_definitions(true).into_iter().collect();

    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "applemusicd protocol",
        "protocol": PROTOCOL_VERSION,
        "errors": {
            "parse_error": error_codes::PARSE_ERROR,
            "invalid_request": error_codes::INVALID_REQUEST,
            "method_not_found": error_codes::METHOD_NOT_FOUND,
            "invalid_params": error_codes::INVALID_PARAMS,
            "internal_error": error_codes::INTERNAL_ERROR,
            "not_found": error_codes::NOT_FOUND,
            "not_authorized": error_codes::NOT_AUTHORIZED,
            "upstream": error_codes::UPSTREAM,
            "playback": error_codes::PLAYBACK,
        },
        "methods": methods,
        "notifications": notifications,
        "$defs": defs,
    })
}

pub fn protocol_schema_string() -> String {
    let mut s = serde_json::to_string_pretty(&protocol_schema()).expect("schema serializes");
    s.push('\n');
    s
}
