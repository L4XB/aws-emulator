// SPDX-License-Identifier: CC0-1.0

//! What a refusal states for a constraint broken by one scalar ELEMENT of a list or one
//! scalar VALUE of a map, and in which order it states the clauses of one member.
//!
//! Every assertion goes through `MultiServiceRouter::dispatch`, so it exercises the same
//! awsJson1_1 path a real SDK takes.
//!
//! The rules under test:
//!
//! 1. such a violation is stated at the COLLECTION MEMBER — no element position, no entry
//!    key — with the WHOLE constraint set the element (or value) shape declares, nested
//!    inside `Member must satisfy constraint: [ … ]` for a list and `Map value must satisfy
//!    constraint: [ … ]` for a map; so one element breaking one of those constraints, and
//!    several elements breaking several, are each ONE validation error about one member. A
//!    constraint the COLLECTION ITSELF broke — its own `@length` — is not that, and keeps the
//!    clause naming only the requirement it failed.
//! 2. within one member, the clauses run the EXPRESSION that member must match first and
//!    the bounds on it after, so a value that breaks both is reported as the wrong shape
//!    before it is reported as the wrong size.
//!
//! The rows span both collections of scalars this service declares (`tagKeys`, and the
//! `kmsEncryptionContext` map nested inside `encryptionConfiguration`), every constraint
//! class those element shapes carry, several positions and entry keys, and the operations
//! that carry them — the rules are the service's, not one operation's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    call, tag_key_constraint_set, tag_key_router, tag_keys_refusal_message, PROFILE_ARN,
    PROJECT_ARN,
};

/// The declared `EncryptionContextValue` bounds (`smithy_query` shape
/// `EncryptionContextValue`: `@length(min: 1, max: 2000)`).
const CONTEXT_VALUE_MAX_LENGTH: usize = 2000;

/// The declared `EncryptionContextMap` entry ceiling (`smithy_query` shape
/// `EncryptionContextMap`: `@length(min: 1, max: 10)`).
const CONTEXT_MAP_MAX_ENTRIES: usize = 10;

/// The declared `TagKey` length ceiling (`smithy_query` shape `TagKey`).
const TAG_KEY_MAX_LENGTH: usize = 128;

/// The input path the nested encryption-context map occupies: the member of the input, then
/// the member within the structure it targets.
const CONTEXT_MEMBER: &str = "encryptionConfiguration.kmsEncryptionContext";

/// Every requirement the modelled `EncryptionContextValue` shape declares, in the order a
/// grouped clause states them — the length ceiling, its floor, then the expression with the
/// outer anchors a Smithy `@pattern` does not need dropped (`smithy_query` shape
/// `EncryptionContextValue`, whose pattern is `^.*\S.*$`).
fn context_value_constraint_set() -> String {
    format!(
        "Member must have length less than or equal to {CONTEXT_VALUE_MAX_LENGTH}, \
         Member must have length greater than or equal to 1, \
         Member must satisfy regular expression pattern: .*\\S.*"
    )
}

/// The whole refusal message an offending VALUE of the encryption-context map earns: the
/// envelope around one clause stated at the MAP member, whose requirement is the value
/// shape's whole declared set.
fn context_value_refusal() -> String {
    format!(
        "1 validation error detected: Value at '{CONTEXT_MEMBER}' failed to satisfy \
         constraint: Map value must satisfy constraint: [{}]",
        context_value_constraint_set()
    )
}

/// The whole refusal message an offending KEY of the encryption-context map earns: the
/// envelope around one clause stated at the MAP member, whose requirement is the whole set a
/// key of that map has to satisfy (`smithy_query` shape `EncryptionContextKey`:
/// `@length(min: 1, max: 2000)` and `^.*\S.*$`) — the key itself never appears.
fn context_key_refusal() -> String {
    format!(
        "1 validation error detected: Value at '{CONTEXT_MEMBER}' failed to satisfy \
         constraint: Map keys must satisfy constraint: [Member must have length less than or \
         equal to {CONTEXT_VALUE_MAX_LENGTH}, Member must have length greater than or equal \
         to 1, Member must satisfy regular expression pattern: .*\\S.*]"
    )
}

/// The refusal message the MAP's own entry ceiling earns: the same envelope, around a clause
/// naming the map member and the one requirement IT failed — no nested set, because no entry
/// is at fault.
fn context_map_length_refusal() -> String {
    format!(
        "1 validation error detected: Value at '{CONTEXT_MEMBER}' failed to satisfy \
         constraint: Member must have length less than or equal to {CONTEXT_MAP_MAX_ENTRIES}"
    )
}

/// A synchronous submission whose encryption configuration carries `context`, with every
/// other member a value the model admits so that nothing but the context can be at fault.
fn sync_submission(context: Value) -> Value {
    json!({
        "inputConfiguration": {"s3Uri": "s3://in-bucket/assets/receipt.pdf"},
        "dataAutomationProfileArn": PROFILE_ARN,
        "dataAutomationConfiguration": {"dataAutomationProjectArn": PROJECT_ARN},
        "encryptionConfiguration": {
            "kmsKeyId": "1234abcd-12ab-34cd-56ef-1234567890ab",
            "kmsEncryptionContext": context,
        },
    })
}

/// The asynchronous submission of the same shape: the same nested map, reached through
/// another operation's input.
fn async_submission(context: Value) -> Value {
    let mut body = sync_submission(context);
    body["outputConfiguration"] = json!({"s3Uri": "s3://out-bucket/collection-sets/"});
    body
}

/// A map of `entries` well-formed context entries, for the rows about the map's own bound.
fn context_entries(entries: usize) -> Value {
    Value::Object(
        (1..=entries)
            .map(|slot| (format!("key-{slot}"), json!("value")))
            .collect(),
    )
}

/// A context map of exactly `entries`, each spelled out — a key a `json!` literal cannot
/// carry (an empty one, one that is only whitespace) is built here instead.
fn context_of(entries: &[(&str, &str)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), json!(value)))
            .collect(),
    )
}

#[tokio::test]
async fn a_constraint_one_map_entry_broke_is_stated_at_the_map_member() {
    let router = tag_key_router("collection-set-receipts");

    // Rows differ along WHICH SIDE of the entry is at fault (its value, its key), WHICH
    // constraint of that shape is broken (the expression, the length floor, the length
    // ceiling), along the ENTRY KEY the offending value sits under
    // — including one spelled like a list's element step, which is the shape a path would
    // take if the key leaked into it — along HOW MANY entries offend, and along the
    // operation that carries the map. Every one of them is one validation error about the
    // map member.
    //
    // (case, the operation, the context map, the refusal it earns)
    let too_long = "v".repeat(CONTEXT_VALUE_MAX_LENGTH + 1);
    let rows: [(&str, &str, Value, String); 13] = [
        (
            "a whitespace-only value, outside the expression",
            "InvokeDataAutomation",
            json!({"purpose": " "}),
            context_value_refusal(),
        ),
        (
            "an empty value, under the length floor",
            "InvokeDataAutomation",
            json!({"purpose": ""}),
            context_value_refusal(),
        ),
        (
            "a value one character past the length ceiling",
            "InvokeDataAutomation",
            json!({"purpose": too_long}),
            context_value_refusal(),
        ),
        (
            "an offending value under a key carrying a dot",
            "InvokeDataAutomation",
            json!({"team.cost": "\t"}),
            context_value_refusal(),
        ),
        (
            "an offending value under a key spelled like an element step",
            "InvokeDataAutomation",
            json!({"1.member": "  "}),
            context_value_refusal(),
        ),
        (
            "two offending values of one map",
            "InvokeDataAutomation",
            json!({"purpose": " ", "owner": ""}),
            context_value_refusal(),
        ),
        (
            "the same map through the asynchronous submission",
            "InvokeDataAutomationAsync",
            json!({"purpose": " "}),
            context_value_refusal(),
        ),
        (
            "one entry past the map's own entry ceiling",
            "InvokeDataAutomation",
            context_entries(CONTEXT_MAP_MAX_ENTRIES + 1),
            context_map_length_refusal(),
        ),
        (
            "a whitespace-only KEY, outside the key shape's expression",
            "InvokeDataAutomation",
            context_of(&[(" ", "audit")]),
            context_key_refusal(),
        ),
        (
            "an empty KEY, under the key shape's length floor",
            "InvokeDataAutomation",
            context_of(&[("", "audit")]),
            context_key_refusal(),
        ),
        (
            "a KEY one character past the key shape's length ceiling",
            "InvokeDataAutomation",
            context_of(&[(too_long.as_str(), "audit")]),
            context_key_refusal(),
        ),
        (
            "two offending KEYS of one map",
            "InvokeDataAutomation",
            context_of(&[(" ", "audit"), ("\t", "audit")]),
            context_key_refusal(),
        ),
        (
            "the same offending KEY through the asynchronous submission",
            "InvokeDataAutomationAsync",
            context_of(&[(" ", "audit")]),
            context_key_refusal(),
        ),
    ];

    for (case, operation, context, expected) in rows {
        let body = if operation == "InvokeDataAutomationAsync" {
            async_submission(context)
        } else {
            sync_submission(context)
        };
        let answer = call(&router, operation, body).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.message()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} on {operation}: expected {:?}, got {} / {}",
            (400, "ValidationException", &expected),
            answer.status,
            answer.body
        );
    }
}

#[tokio::test]
async fn a_constraint_one_list_element_broke_is_stated_at_the_list_member() {
    let router = tag_key_router("collection-set-list-receipts");
    let arn = {
        let answer = call(
            &router,
            "InvokeDataAutomationAsync",
            crate::support::tag_key_submission("s3://out-bucket/collection-sets-list/", None),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "a well-formed submission must be accepted, got {} / {}",
            answer.status, answer.body
        );
        answer.body["invocationArn"]
            .as_str()
            .expect("the submission must answer with an ARN")
            .to_string()
    };

    // Rows differ along WHICH constraint of the element shape is broken (the expression, the
    // length floor, the length ceiling), WHERE the offender sits and HOW MANY offend. Each
    // is one validation error about `tagKeys`, carrying the element shape's whole set.
    let past_ceiling = "k".repeat(TAG_KEY_MAX_LENGTH + 1);
    let rows: [(&str, Vec<Value>); 6] = [
        (
            "the only key is past the length ceiling",
            vec![json!(past_ceiling)],
        ),
        (
            "the second of three keys is past the length ceiling",
            vec![json!("owner"), json!(past_ceiling), json!("team")],
        ),
        ("an empty key, under the length floor", vec![json!("")]),
        (
            "a key outside the expression",
            vec![json!("owner"), json!("aws:reserved")],
        ),
        (
            "two keys outside the expression",
            vec![json!("aws:one"), json!("100%two")],
        ),
        (
            "one key past the ceiling and one outside the expression",
            vec![json!(past_ceiling.clone()), json!("aws:reserved")],
        ),
    ];

    let expected = tag_keys_refusal_message();
    for (case, keys) in rows {
        let answer = call(
            &router,
            "UntagResource",
            json!({"resourceARN": arn, "tagKeys": keys}),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.message()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {:?}, got {} / {}",
            (400, "ValidationException", &expected),
            answer.status,
            answer.body
        );
    }

    // The set the clause nests is the element shape's whole declared set, not the one
    // constraint that happened to fail: every requirement is named whichever one was broken.
    assert!(
        expected.contains(&tag_key_constraint_set()),
        "the clause must nest the element shape's whole declared set, got {expected:?}"
    );
}

/// How one member's clauses are ordered when one value breaks two of its constraints.
struct Ordered {
    case: &'static str,
    operation: &'static str,
    body: fn() -> Value,
    /// The member the clauses name.
    member: &'static str,
    /// The expression the member must match, as a clause prints it: without the outer
    /// anchors a Smithy `@pattern` does not need.
    pattern: &'static str,
    /// The declared `@length` minimum the value is under.
    minimum: usize,
}

/// A value under the length floor of a member that also has to match an expression: every
/// such member of this service is a constrained string, so the empty value (or one far too
/// short for the expression) breaks both at once.
fn ordered_rows() -> [Ordered; 3] {
    [
        Ordered {
            case: "an empty invocation ARN",
            operation: "GetDataAutomationStatus",
            body: || json!({"invocationArn": ""}),
            member: "invocationArn",
            pattern: "arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:\
                      data-automation-invocation/[a-zA-Z0-9-_]+",
            minimum: 1,
        },
        Ordered {
            case: "a taggable resource ARN far under its length floor",
            operation: "UntagResource",
            body: || json!({"resourceARN": "arn:aws:x", "tagKeys": ["team"]}),
            member: "resourceARN",
            pattern: "arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:\
                      data-automation-invocation/[a-zA-Z0-9-_]+",
            minimum: 20,
        },
        Ordered {
            case: "an empty data-automation profile ARN",
            operation: "InvokeDataAutomation",
            body: || {
                json!({
                    "inputConfiguration": {"s3Uri": "s3://in-bucket/assets/receipt.pdf"},
                    "dataAutomationProfileArn": "",
                    "dataAutomationConfiguration": {"dataAutomationProjectArn": PROJECT_ARN},
                })
            },
            member: "dataAutomationProfileArn",
            pattern: "arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:\
                      (aws|[0-9]{12}):data-automation-profile/[a-zA-Z0-9-_.]+",
            minimum: 1,
        },
    ]
}

#[tokio::test]
async fn one_members_clauses_state_the_expression_before_the_bound() {
    let router: MultiServiceRouter = tag_key_router("clause-order-receipts");

    for row in ordered_rows() {
        let expected = format!(
            "2 validation errors detected: Value at '{member}' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: {pattern}; Value at '{member}' \
             failed to satisfy constraint: Member must have length greater than or equal to \
             {minimum}",
            member = row.member,
            pattern = row.pattern,
            minimum = row.minimum,
        );
        let answer = call(&router, row.operation, (row.body)()).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.message()),
            (400, "ValidationException", expected.as_str()),
            "case {:?} on {}: expected {:?}, got {} / {}",
            row.case,
            row.operation,
            expected,
            answer.status,
            answer.body
        );
    }
}
