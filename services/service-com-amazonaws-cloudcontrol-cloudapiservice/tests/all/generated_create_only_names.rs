// SPDX-License-Identifier: CC0-1.0

//! A create whose desired state leaves part of the resource's NAME to the service.
//!
//! The rule every case here holds the service to: **a property of the type's primary identifier
//! that the desired state does not carry, and that the type's registry schema does not declare
//! `required`, is one the service NAMES — "if you don't specify a name, CloudFormation generates
//! a unique physical ID", and Cloud Control API generates it the same way — so the create
//! succeeds, the `ProgressEvent` reports the identifier the generated name is part of, the
//! owning service holds exactly that resource, and a read reports the generated value as the
//! property it was generated for; a property the schema DOES declare required stays the
//! caller's, and a model that leaves it out is refused.**
//!
//! Omitting a name is the normal way to let a service name a resource, so a desired state
//! written against AWS has to create here too — and the name the service picked has to come
//! back, or the caller holds an identifier whose parts it cannot find on the resource.
//!
//! The rows differ along what the desired state leaves out and what it carries: a stream named
//! only by the group it is in, several such streams in one group (so the generated names are
//! per resource rather than per type), a group whose own name carries the punctuation the class
//! admits, and — the control — a stream whose name the caller supplied, which must still answer
//! to exactly that name.

use serde_json::json;

use super::emulator::{code, message, text, Emulator};

/// The type whose schema points `primaryIdentifier` at two properties, of which only the group
/// is `required`: `["/properties/LogGroupName", "/properties/LogStreamName"]`.
const LOG_STREAM: &str = "AWS::Logs::LogStream";

/// The type of the group a stream lives in.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The delimiter the values of a compound primary identifier are joined by.
const DELIMITER: char = '|';

/// The status this service answers a refusal with.
const REFUSAL_STATUS: u16 = 400;

#[tokio::test]
async fn a_create_only_name_the_desired_state_omits_is_generated() {
    let emulator = Emulator::with_cloudwatch_logs();
    // (case, the group the stream is in, the name the desired state carries)
    let rows: &[(&str, &str, Option<&str>)] = &[
        ("a stream named only by its group", "orders-v1", None),
        (
            "a second stream of the same group, named by nobody either",
            "orders-v1",
            None,
        ),
        (
            "a stream of a path-shaped group name",
            "/aws/orders.v2-a/#b",
            None,
        ),
        // The control: a name the caller supplied is the name the resource answers to.
        ("a stream the caller named", "orders-v1", Some("host-1")),
    ];

    for group in ["orders-v1", "/aws/orders.v2-a/#b"] {
        emulator
            .provision(LOG_GROUP, &json!({ "LogGroupName": group }))
            .await;
    }

    let mut generated: Vec<String> = Vec::new();
    for (case, group, named) in rows {
        let mut desired = json!({ "LogGroupName": group });
        if let Some(name) = named {
            desired["LogStreamName"] = json!(name);
        }
        let identifier = emulator.provision(LOG_STREAM, &desired).await;
        let (reported_group, stream) = identifier
            .split_once(DELIMITER)
            .unwrap_or_else(|| panic!("case {case:?}: expected a compound identifier, got {identifier:?}"));
        assert_eq!(
            reported_group, *group,
            "case {case:?}: expected the group the create named, got {reported_group:?}"
        );
        match named {
            Some(name) => assert_eq!(
                stream, *name,
                "case {case:?}: expected the name the caller supplied, got {stream:?}"
            ),
            None => {
                // The generated part is made of characters an identifier, a path and a query can
                // all carry.
                assert!(
                    !stream.is_empty()
                        && stream
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~')),
                    "case {case:?}: expected a URL-safe generated name, got {stream:?}"
                );
                assert!(
                    !generated.contains(&stream.to_string()),
                    "case {case:?}: expected each resource its own generated name, got \
                     {stream:?} twice"
                );
                generated.push(stream.to_string());
            }
        }

        // The read reports the generated value AS the property it was generated for, so every
        // segment of the identifier is findable on the resource.
        let reported = emulator.properties(LOG_STREAM, &identifier).await;
        assert_eq!(
            (
                reported["LogGroupName"].as_str(),
                reported["LogStreamName"].as_str()
            ),
            (Some(*group), Some(stream)),
            "case {case:?}: expected the model to carry both names, got {reported:?}"
        );

        // And the resource EXISTS in the service that owns it, under exactly that name.
        let described = emulator
            .logs_ok(
                "DescribeLogStreams",
                json!({ "logGroupName": group, "logStreamNamePrefix": stream }),
            )
            .await;
        let held: Vec<String> = described["logStreams"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|reported| text(reported, "logStreamName"))
            .collect();
        assert_eq!(
            held,
            vec![stream.to_string()],
            "case {case:?}: expected CloudWatch Logs to hold exactly that stream, got {held:?}"
        );
    }

    assert_eq!(
        generated.len(),
        3,
        "expected a generated name for every unnamed create, got {generated:?}"
    );
}

#[tokio::test]
async fn a_required_name_the_desired_state_omits_is_still_refused() {
    let emulator = Emulator::with_cloudwatch_logs();
    // A stream is always IN a group, which is the one property the type's schema declares
    // `required`: a desired state that leaves THAT out describes no resource of the type and is
    // refused, so the generated-name rule is about the properties the schema leaves to the
    // service and not about every absent property.
    let (status, body) = emulator
        .create(LOG_STREAM, &json!({ "LogStreamName": "host-1" }), None)
        .await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case \"a stream naming no group\": expected HTTP {REFUSAL_STATUS}, got {status} with \
         body {body:?}"
    );
    assert!(
        code(&body).contains("ValidationException"),
        "case \"a stream naming no group\": expected the front door's model validation failure, \
         got {:?}",
        code(&body)
    );
    assert!(
        message(&body).contains("required key [LogGroupName] not found"),
        "case \"a stream naming no group\": expected the validator's missing-key clause, got \
         {:?}",
        message(&body)
    );
}
