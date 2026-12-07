// SPDX-License-Identifier: CC0-1.0

//! WHERE a constraint broken by one of the TAGS a write of the newer delivery and
//! scheduled-query families carries is reported, and what it states.
//!
//! The rule under test: the tags of such a request are the ENTRIES of the resource's tag set,
//! carried inside the request's content, so a value of one of them outside its constraints is
//! refused AT THAT ENTRY —
//! `content.<the map member>.<the entry's 1-based position>.member.value` — with the value the
//! request submitted quoted and the ONE constraint that value broke named. The key the caller
//! chose reaches the message nowhere, and the position is the entry's place among the entries of
//! that same map.
//!
//! WHICH of the two renderings of a map-value violation a refusal carries is a property of the
//! OPERATION: the older operations that answer `InvalidParameterException` state one clause at
//! the map MEMBER with the value shape's whole declared set (`crate::collection_constraint_set_clauses`
//! and `crate::container_member_constraint_clauses` pin that form), and the entry form above
//! belongs to the operations whose refusal error is the modelled `ValidationException`. The last
//! test below pins the split itself: the same tag value on an older create keeps the map-member
//! form.
//!
//! The rows span what the rule generalises over: every operation of those families that carries
//! a tag map, a tag map nested inside two structures, both constraints a tag value can break
//! (its length bound and its character class), a value LONGER than the echo ceiling the
//! validating walk stores a value at (so the clause can only pass by quoting what the caller
//! sent), the first, second and third entry of one map, a key carrying the dots a member path is
//! spelled with, and two offending entries in one request.
//!
//! Every expected message is BUILT from the rule rather than transcribed, and the constraint
//! sentences are those of the model's `TagValue` shape (`@length` 0..256,
//! `@pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`).

use serde_json::{json, Map, Value};

use crate::harness::Logs;

/// The code the delivery and scheduled-query families answer a refusal with.
const VALIDATION: &str = "ValidationException";

/// The code every older operation answers one with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// An ARN-typed member this service declares no constraint on, so a row is refused for the tag
/// value alone.
const SOME_ARN: &str = "arn:aws:logs:eu-west-2:000000000000:delivery-destination:probe";

/// A bucket a delivery source may represent.
const BUCKET_ARN: &str = "arn:aws:s3:::vended-logs-source";

/// An IAM role ARN a scheduled query executes under.
const ROLE: &str = "arn:aws:iam::000000000000:role/scheduled-query-execution";

/// The `@length` maximum the model declares on `TagValue`.
const LONGEST_TAG_VALUE: usize = 256;

/// The requirement a tag value longer than the bound failed.
fn max_length() -> String {
    format!("Member must have length less than or equal to {LONGEST_TAG_VALUE}")
}

/// The requirement a tag value outside the character class failed, with the expression as the
/// model declares it for `TagValue`.
fn pattern() -> String {
    r"Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$".to_string()
}

/// The clause one entry of the map at `map` is refused with.
fn entry_clause(map: &str, position: usize, value: &str, requirement: &str) -> String {
    format!(
        "Value '{value}' at 'content.{map}.{position}.member.value' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The envelope the clauses of one refusal are wrapped in.
fn envelope(clauses: &[String]) -> String {
    match clauses {
        [one] => format!("1 validation error detected: {one}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// A tag map, built as a JSON object so a key carrying dots reaches the service as one key.
fn tag_map(entries: &[(&str, String)]) -> Value {
    let mut map = Map::new();
    for (key, value) in entries {
        map.insert((*key).to_string(), json!(value));
    }
    Value::Object(map)
}

/// A `CreateDelivery` body carrying `tags`.
fn delivery_create(tags: Value) -> Value {
    json!({
        "deliverySourceName": "a-source",
        "deliveryDestinationArn": SOME_ARN,
        "tags": tags,
    })
}

/// A `CreateScheduledQuery` body carrying `extras` beside the members a create must state.
fn scheduled_query_create(extras: Value) -> Value {
    let mut body = Map::new();
    body.insert("name".to_string(), json!("tagged-query"));
    body.insert("queryLanguage".to_string(), json!("CWLI"));
    body.insert(
        "queryString".to_string(),
        json!("fields @timestamp, @message"),
    );
    body.insert("scheduleExpression".to_string(), json!("cron(0 * * * ? *)"));
    body.insert("executionRoleArn".to_string(), json!(ROLE));
    if let Value::Object(extras) = extras {
        for (key, value) in extras {
            body.insert(key, value);
        }
    }
    Value::Object(body)
}

/// One refused request: the operation, the body, and the whole message the rule requires.
struct Case {
    name: &'static str,
    operation: &'static str,
    body: Value,
    message: String,
}

/// Every row.
fn cases() -> Vec<Case> {
    // A value one character past the bound, which is also longer than the 256 bytes the
    // validating walk stores a rejected value at — so a clause quoting it can only come from the
    // value the request submitted.
    let past_bound = "v".repeat(LONGEST_TAG_VALUE + 1);
    // A value far past it, for the same reason.
    let far_past_bound = "v".repeat(4 * LONGEST_TAG_VALUE);
    let outside_class = "not a tag value!".to_string();
    vec![
        Case {
            name: "the only tag of a delivery create, one character past the bound",
            operation: "CreateDelivery",
            body: delivery_create(tag_map(&[("owner", past_bound.clone())])),
            message: envelope(&[entry_clause("tags", 1, &past_bound, &max_length())]),
        },
        Case {
            name: "a tag far past the bound",
            operation: "CreateDelivery",
            body: delivery_create(tag_map(&[("owner", far_past_bound.clone())])),
            message: envelope(&[entry_clause("tags", 1, &far_past_bound, &max_length())]),
        },
        Case {
            name: "a tag outside the character class",
            operation: "CreateDelivery",
            body: delivery_create(tag_map(&[("owner", outside_class.clone())])),
            message: envelope(&[entry_clause("tags", 1, &outside_class, &pattern())]),
        },
        Case {
            name: "the SECOND entry of a delivery create's tag map",
            operation: "CreateDelivery",
            body: delivery_create(tag_map(&[
                ("alpha", "orders".to_string()),
                ("beta", outside_class.clone()),
            ])),
            message: envelope(&[entry_clause("tags", 2, &outside_class, &pattern())]),
        },
        Case {
            name: "the THIRD entry of a delivery create's tag map",
            operation: "CreateDelivery",
            body: delivery_create(tag_map(&[
                ("alpha", "orders".to_string()),
                ("beta", "payments".to_string()),
                ("zeta", past_bound.clone()),
            ])),
            message: envelope(&[entry_clause("tags", 3, &past_bound, &max_length())]),
        },
        Case {
            name: "an entry whose key carries the dots a member path is spelled with",
            operation: "CreateDelivery",
            body: delivery_create(tag_map(&[
                ("a.dotted.key", outside_class.clone()),
                ("zz", "orders".to_string()),
            ])),
            message: envelope(&[entry_clause("tags", 1, &outside_class, &pattern())]),
        },
        Case {
            name: "TWO offending entries of one tag map",
            operation: "CreateDelivery",
            body: delivery_create(tag_map(&[
                ("one", outside_class.clone()),
                ("two", past_bound.clone()),
            ])),
            message: envelope(&[
                entry_clause("tags", 1, &outside_class, &pattern()),
                entry_clause("tags", 2, &past_bound, &max_length()),
            ]),
        },
        Case {
            name: "a delivery source put",
            operation: "PutDeliverySource",
            body: json!({
                "name": "a-source",
                "resourceArn": BUCKET_ARN,
                "logType": "S3_SERVER_ACCESS_LOGS",
                "tags": tag_map(&[("owner", past_bound.clone())]),
            }),
            message: envelope(&[entry_clause("tags", 1, &past_bound, &max_length())]),
        },
        Case {
            name: "a delivery destination put",
            operation: "PutDeliveryDestination",
            body: json!({
                "name": "a-destination",
                "deliveryDestinationConfiguration": {"destinationResourceArn": BUCKET_ARN},
                "tags": tag_map(&[("owner", outside_class.clone())]),
            }),
            message: envelope(&[entry_clause("tags", 1, &outside_class, &pattern())]),
        },
        Case {
            name: "a scheduled query create, whose first entry by key is the offending one",
            operation: "CreateScheduledQuery",
            body: scheduled_query_create(json!({
                "tags": tag_map(&[
                    ("beta", "orders".to_string()),
                    ("alpha", outside_class.clone()),
                ]),
            })),
            message: envelope(&[entry_clause("tags", 1, &outside_class, &pattern())]),
        },
        Case {
            name: "a tag map nested inside two structures",
            operation: "CreateScheduledQuery",
            body: scheduled_query_create(json!({
                "destinationConfiguration": {
                    "lookupTableConfiguration": {
                        "tableName": "tagged_table",
                        "roleArn": ROLE,
                        "tags": tag_map(&[("owner", past_bound.clone())]),
                    },
                },
            })),
            message: envelope(&[entry_clause(
                "destinationConfiguration.lookupTableConfiguration.tags",
                1,
                &past_bound,
                &max_length(),
            )]),
        },
    ]
}

/// RULE: such a refusal names the entry inside the request's content, quotes the value submitted
/// there and states the one constraint it broke.
#[tokio::test]
async fn a_tag_value_is_refused_at_the_entry_it_broke_at() {
    let logs = Logs::new();
    for case in cases() {
        let (code, message) = logs.refusal(case.operation, &case.body).await;
        assert_eq!(
            code, VALIDATION,
            "case {:?}: expected {VALIDATION}, got {code} / {message:?}",
            case.name
        );
        assert_eq!(
            message, case.message,
            "case {:?}: expected {:?}, got {message:?}",
            case.name, case.message
        );
    }
}

/// RULE: the key the caller chose is no part of the position such a clause names.
#[tokio::test]
async fn the_key_the_caller_chose_reaches_the_message_nowhere() {
    let logs = Logs::new();
    let longest_key = "k".repeat(128);
    for key in ["owner", "a.dotted.key", "team/eu", longest_key.as_str()] {
        let (code, message) = logs
            .refusal(
                "CreateDelivery",
                &delivery_create(tag_map(&[(key, "not a tag value!".to_string())])),
            )
            .await;
        assert_eq!(
            code, VALIDATION,
            "case {key:?}: expected {VALIDATION}, got {code} / {message:?}"
        );
        let expected = envelope(&[entry_clause(
            "tags",
            1,
            "not a tag value!",
            &pattern(),
        )]);
        assert_eq!(
            message, expected,
            "case {key:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// A tag map whose values the `TagValue` shape ADMITS is served, so the rows above are refused
/// for what their entries held: a value at either end of the bound, and the most entries a tag
/// map may carry.
#[tokio::test]
async fn a_tag_map_inside_its_constraints_is_stored() {
    let logs = Logs::new();
    let mut entries: Vec<(&str, String)> = vec![
        ("empty", String::new()),
        ("full", "v".repeat(LONGEST_TAG_VALUE)),
    ];
    let owned: Vec<String> = (0..48).map(|index| format!("filler-{index}")).collect();
    for key in &owned {
        entries.push((key.as_str(), "orders".to_string()));
    }

    let body = json!({
        "name": "tagged-source",
        "resourceArn": BUCKET_ARN,
        "logType": "S3_SERVER_ACCESS_LOGS",
        "tags": tag_map(&entries),
    });
    let response = logs.ok("PutDeliverySource", &body).await;
    let arn = response["deliverySource"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the put reports the source's ARN, got {response}"))
        .to_string();

    // The tags it stored are the tags it was given, read back through the tagging surface.
    let read = logs
        .ok("ListTagsForResource", &json!({"resourceArn": arn}))
        .await;
    for (key, value) in &entries {
        assert_eq!(
            read["tags"].get(*key).and_then(Value::as_str),
            Some(value.as_str()),
            "case {key:?}: expected the tag stored, got {read}"
        );
    }
}

/// RULE (the split itself): the SAME tag value on an operation that answers this service's own
/// parameter error keeps the map-member form — one clause at the map, the value shape's whole
/// declared set, and nothing of the value.
#[tokio::test]
async fn an_older_create_keeps_the_map_member_form() {
    let logs = Logs::new();
    let past_bound = "v".repeat(LONGEST_TAG_VALUE + 1);
    let expected = format!(
        "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map value \
         must satisfy constraint: [{}, Member must have length greater than or equal to 0, {}]",
        max_length(),
        pattern()
    );
    // (case, operation, body) — a log-group create and the generic tagging surface.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a log group create",
            "CreateLogGroup",
            json!({
                "logGroupName": "tagged/group",
                "tags": tag_map(&[("owner", past_bound.clone())]),
            }),
        ),
        (
            "a tagging call",
            "TagResource",
            json!({
                "resourceArn": "arn:aws:logs:eu-west-2:000000000000:log-group:tagged/group",
                "tags": tag_map(&[("owner", past_bound.clone())]),
            }),
        ),
    ];
    for (case, operation, body) in rows {
        let (code, message) = logs.refusal(operation, &body).await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {code} / {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}
