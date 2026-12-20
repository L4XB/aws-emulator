// SPDX-License-Identifier: CC0-1.0

//! A transformer belongs to exactly one log group. Only the Logs service stores
//! and executes the processors. CloudFormation owns their ordered declaration.
//! https://docs.aws.amazon.com/AWSCloudFormation/latest/TemplateReference/aws-resource-logs-transformer.html

use super::{
    call_logs, missing, refuse_unapplied_properties, Created, Kind, Refusal, StoredResource,
    NOT_FOUND,
};
use crate::state::provisioning::{lower_camel, upper_camel};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

const GROUP: &str = "LogGroupIdentifier";
const CONFIG: &str = "TransformerConfig";

fn invalid(reason: &str) -> Refusal {
    Refusal {
        code: "InvalidRequest".to_string(),
        message: reason.to_string(),
    }
}

pub(super) fn group(properties: &Value) -> Result<&str, Refusal> {
    properties
        .get(GROUP)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("A Logs transformer requires a LogGroupIdentifier"))
}

// These are structures, not free-form maps. Refuse unrecognised properties at
// each level instead of letting the HTTP deserializer silently discard them.
fn members(kind: &str) -> Result<&'static [&'static str], Refusal> {
    Ok(match kind {
        "ParseJSON" => &["Source", "Destination"],
        "ParseCloudfront" | "ParseWAF" | "ParseVPC" | "ParseRoute53" | "ParsePostgres" => {
            &["Source"]
        }
        "ParseToOCSF" => &["Source", "EventSource", "OcsfVersion", "MappingVersion"],
        "ParseKeyValue" => &[
            "Source",
            "Destination",
            "FieldDelimiter",
            "KeyValueDelimiter",
            "KeyPrefix",
            "NonMatchValue",
            "OverwriteIfExists",
        ],
        "Csv" => &[
            "Source",
            "Destination",
            "Columns",
            "Delimiter",
            "QuoteCharacter",
        ],
        "DateTimeConverter" => &[
            "Source",
            "Target",
            "TargetFormat",
            "MatchPatterns",
            "SourceTimezone",
            "TargetTimezone",
            "Locale",
        ],
        "Grok" => &["Source", "Match"],
        "ListToMap" => &[
            "Source",
            "Key",
            "ValueKey",
            "Target",
            "Flatten",
            "FlattenedElement",
        ],
        "DeleteKeys" | "TrimString" | "LowerCaseString" | "UpperCaseString" => &["WithKeys"],
        "AddKeys" | "CopyValue" | "MoveKeys" | "RenameKeys" | "SplitString"
        | "SubstituteString" | "TypeConverter" => &["Entries"],
        "AddKeysEntry" => &["Key", "Value", "OverwriteIfExists"],
        "CopyValueEntry" | "MoveKeysEntry" => &["Source", "Target", "OverwriteIfExists"],
        "RenameKeysEntry" => &["Key", "RenameTo", "OverwriteIfExists"],
        "SplitStringEntry" => &["Source", "Delimiter"],
        "SubstituteStringEntry" => &["Source", "From", "To"],
        "TypeConverterEntry" => &["Key", "Type"],
        _ => return Err(invalid("Unsupported Logs transformer processor")),
    })
}

fn fields(kind: &str, body: &Value, writing: bool) -> Result<Value, Refusal> {
    let source = body
        .as_object()
        .ok_or_else(|| invalid("Expected processor properties"))?;
    let allowed = members(kind)?;
    let mut result = Map::new();
    for (name, value) in source {
        let property = if writing {
            name.clone()
        } else {
            upper_camel(name)
        };
        if !allowed.contains(&property.as_str()) {
            return Err(invalid(&format!("Unsupported {kind} property {name}")));
        }
        let converted = if property == "Entries" {
            let entries = value
                .as_array()
                .ok_or_else(|| invalid("Expected an Entries array"))?;
            Value::Array(
                entries
                    .iter()
                    .map(|entry| fields(&format!("{kind}Entry"), entry, writing))
                    .collect::<Result<_, _>>()?,
            )
        } else {
            value.clone()
        };
        result.insert(
            if writing { lower_camel(name) } else { property },
            converted,
        );
    }
    Ok(Value::Object(result))
}

/// Change structure member spelling only. Preserve field names, patterns,
/// scalar values and the order of processors and entries.
fn processors(config: &[Value], writing: bool) -> Result<Vec<Value>, Refusal> {
    config
        .iter()
        .map(|step| {
            let processor = step
                .as_object()
                .filter(|o| o.len() == 1)
                .ok_or_else(|| invalid("Specify exactly one processor in each transformer step"))?;
            let (name, body) = processor
                .iter()
                .next()
                .ok_or_else(|| invalid("Missing processor"))?;
            let kind = if writing {
                name.clone()
            } else {
                upper_camel(name)
            };
            if kind.ends_with("Entry") {
                return Err(invalid("Expected a processor, not an entry"));
            }
            let key = if writing {
                lower_camel(name)
            } else {
                kind.clone()
            };
            Ok(json!({(key): fields(&kind,body,writing)?}))
        })
        .collect()
}

pub(super) async fn put(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(declared, &resource.resource_type, &[GROUP, CONFIG])?;
    let config = declared
        .get(CONFIG)
        .and_then(Value::as_array)
        .filter(|steps| (1..=20).contains(&steps.len()))
        .ok_or_else(|| missing(resource, CONFIG))?;
    let request = json!({"logGroupIdentifier":group(declared)?, "transformerConfig":processors(config,true)?});
    call_logs(ctx, region, Kind::Transformer, "PutTransformer", &request).await?;
    Ok(Created::attributes(BTreeMap::new()))
}

pub(super) async fn actual(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let identifier = group(&resource.properties)?;
    let request = json!({"logGroupIdentifier":identifier});
    let answer = match call_logs(ctx, region, Kind::Transformer, "GetTransformer", &request).await {
        Ok(value) => value,
        Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let config = answer
        .get("transformerConfig")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("Missing transformerConfig in GetTransformer"))?;
    if config.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        json!({"LogGroupIdentifier":identifier, "TransformerConfig":processors(config,false)?}),
    ))
}
