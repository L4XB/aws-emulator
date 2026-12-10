// SPDX-License-Identifier: CC0-1.0

//! The engine versions a create may pin a broker or a configuration to, driven over the
//! wire.
//!
//! RULE: a create whose `engineVersion` names a version the service does not offer for
//! the `engineType` the same request named is refused before anything is minted — HTTP
//! 400, `x-amzn-errortype: BadRequestException`, `errorAttribute` naming `engineVersion`
//! and Amazon MQ's own sentence "Broker engine version [<the version the request sent>]
//! is invalid for broker engine type [<the engine type the request sent>]. Valid values:
//! [<the versions the service offers for that engine, newest first, comma-space
//! separated>]." — and no resource of that name is listed afterwards; every version the
//! service does offer for that engine is accepted, as are the absent and the empty
//! member, which name no version at all.
//!
//! The offered list is the one the crate publishes to its catalog reads
//! (`published_engine_versions`, the list `DescribeBrokerEngineTypes` serves), never a
//! list written out here, and the tables span what the rule generalises over: every
//! engine type the model enumerates (`ENGINE_TYPE_VALUES`) crossed with both creates that
//! take the member (`CreateBroker`, `CreateConfiguration`), both published bounds of the
//! offered list, the absent and the empty member, and several forms of a version outside
//! the list — a patch release of an offered line, one minor above the newest offered line,
//! one minor below the oldest, a whole major above, the other engine's offered lines, and
//! a value that is not a version at all.

use serde_json::{json, Value};

use service_com_amazonaws_mq_mq::ops::types::ENGINE_TYPE_VALUES;
use service_com_amazonaws_mq_mq::state::published_engine_versions;

use crate::broker_lifecycle::{string_at, Mq};

/// The versions the service offers for `engine_type`, newest first — the order the
/// catalog publishes them in, and the order the refusal quotes them back in.
fn offered_newest_first(engine_type: &str) -> Vec<String> {
    published_engine_versions(engine_type)
        .iter()
        .rev()
        .map(|version| (*version).to_string())
        .collect()
}

/// Amazon MQ's whole sentence for a version it does not offer: fixed text around the
/// version and the engine type the request sent, and the offered list rendered from this
/// service's own catalog.
fn expected_message(engine_type: &str, version: &str) -> String {
    format!(
        "Broker engine version [{version}] is invalid for broker engine type \
         [{engine_type}]. Valid values: [{}].",
        offered_newest_first(engine_type).join(", ")
    )
}

/// The same version line with its minor component shifted by `by`, so a neighbouring
/// line is DERIVED from the catalog rather than written out.
fn shifted_minor(line: &str, by: i64) -> String {
    let (major, minor) = line.split_once('.').unwrap_or((line, "0"));
    let shifted = minor.parse::<i64>().unwrap_or(0) + by;
    format!("{major}.{shifted}")
}

/// The first line of the major release ABOVE the one `line` names.
fn next_major(line: &str) -> String {
    let (major, _) = line.split_once('.').unwrap_or((line, "0"));
    format!("{}.0", major.parse::<i64>().unwrap_or(0) + 1)
}

/// The forms of a version outside the list `engine_type` offers, each labelled and each
/// derived from the catalog (or from the other engine's catalog), never a literal from a
/// recorded request.
fn versions_outside_the_catalog(engine_type: &str) -> Vec<(String, String)> {
    let offered = offered_newest_first(engine_type);
    let newest = offered.first().cloned().unwrap_or_default();
    let oldest = offered.last().cloned().unwrap_or_default();
    let mut forms = vec![
        ("a patch release of the newest line".to_string(), format!("{newest}.0")),
        ("one minor above the newest line".to_string(), shifted_minor(&newest, 1)),
        ("one minor below the oldest line".to_string(), shifted_minor(&oldest, -1)),
        ("a whole major above".to_string(), next_major(&newest)),
        ("not a version at all".to_string(), "latest".to_string()),
    ];
    // Another engine's offered lines are versions this service really publishes — for a
    // different engine — so they are outside this engine's list.
    for other in ENGINE_TYPE_VALUES
        .iter()
        .filter(|other| **other != engine_type)
    {
        for version in offered_newest_first(other) {
            forms.push((format!("{other}'s {version} line"), version));
        }
    }
    forms
}

/// A `CreateBroker` body for `engine_type` naming `engine_version`, or naming no version
/// at all when it is `None`: the members the model requires plus the one initial user a
/// broker is created with. A RabbitMQ broker is asked for on a non-burstable size, the
/// ones that engine is offered on.
fn broker_body(name: &str, engine_type: &str, engine_version: Option<&str>) -> Value {
    let host_instance_type = if engine_type == "RABBITMQ" {
        "mq.m5.large"
    } else {
        "mq.t3.micro"
    };
    let mut body = json!({
        "brokerName": name,
        "engineType": engine_type,
        "deploymentMode": "SINGLE_INSTANCE",
        "hostInstanceType": host_instance_type,
        "publiclyAccessible": false,
        "users": [{"username": "admin", "password": "SuperSecret123"}],
    });
    if let Some(version) = engine_version {
        body["engineVersion"] = json!(version);
    }
    body
}

/// A `CreateConfiguration` body for `engine_type` naming `engine_version`, or naming no
/// version at all when it is `None`.
fn configuration_body(name: &str, engine_type: &str, engine_version: Option<&str>) -> Value {
    let mut body = json!({"name": name, "engineType": engine_type});
    if let Some(version) = engine_version {
        body["engineVersion"] = json!(version);
    }
    body
}

/// Whether `ListBrokers` reports a broker named `name`.
async fn broker_is_listed(mq: &Mq, name: &str) -> bool {
    let (status, listed) = mq.list_brokers("maxResults=100").await;
    assert_eq!(status, 200, "ListBrokers must answer 200, got {listed:?}");
    listed
        .pointer("/brokerSummaries")
        .and_then(Value::as_array)
        .is_some_and(|summaries| {
            summaries
                .iter()
                .any(|summary| string_at(summary, "/brokerName") == name)
        })
}

/// Whether `ListConfigurations` reports a configuration named `name`.
async fn configuration_is_listed(mq: &Mq, name: &str) -> bool {
    let (status, listed) = mq
        .call("GET", "/v1/configurations?maxResults=100", None)
        .await;
    assert_eq!(
        status, 200,
        "ListConfigurations must answer 200, got {listed:?}"
    );
    listed
        .pointer("/configurations")
        .and_then(Value::as_array)
        .is_some_and(|configurations| {
            configurations
                .iter()
                .any(|configuration| string_at(configuration, "/name") == name)
        })
}

/// RULE, refusal half: both creates refuse every form of a version the engine does not
/// offer with Amazon MQ's own sentence, and create nothing.
#[tokio::test]
async fn a_create_naming_a_version_the_engine_does_not_offer_is_refused() {
    let mq = Mq::new("us-east-1");
    let mut rows = 0usize;

    for engine_type in ENGINE_TYPE_VALUES {
        for (index, (what, version)) in versions_outside_the_catalog(engine_type)
            .into_iter()
            .enumerate()
        {
            let expected = expected_message(engine_type, &version);
            let name = format!("unoffered-{}-{index}", engine_type.to_lowercase());

            // Both creates that take the member, each with its own body and its own
            // listing to prove nothing was left behind.
            for operation in ["CreateBroker", "CreateConfiguration"] {
                let case = format!("{operation} {engine_type} {what}: {version:?}");
                let (path, body) = if operation == "CreateBroker" {
                    (
                        "/v1/brokers",
                        broker_body(&name, engine_type, Some(&version)),
                    )
                } else {
                    (
                        "/v1/configurations",
                        configuration_body(&name, engine_type, Some(&version)),
                    )
                };
                let (status, code, answer) =
                    mq.call_with_code("POST", path, Some(body)).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {answer:?}"
                );
                assert_eq!(
                    code, "BadRequestException",
                    "case {case:?}: expected the modelled error code, got {code:?} {answer:?}"
                );
                assert_eq!(
                    answer.get("errorAttribute").and_then(Value::as_str),
                    Some("engineVersion"),
                    "case {case:?}: the refusal must name the member at fault, got {answer:?}"
                );
                assert_eq!(
                    answer.get("message").and_then(Value::as_str),
                    Some(expected.as_str()),
                    "case {case:?}: expected {expected:?}, got {answer:?}"
                );
                rows += 1;
            }

            assert!(
                !broker_is_listed(&mq, &name).await,
                "case {what:?} {version:?}: a refused create must leave no broker named \
                 {name:?}"
            );
            assert!(
                !configuration_is_listed(&mq, &name).await,
                "case {what:?} {version:?}: a refused create must leave no configuration \
                 named {name:?}"
            );
        }
    }

    assert_eq!(
        rows,
        2 * ENGINE_TYPE_VALUES
            .iter()
            .map(|engine_type| versions_outside_the_catalog(engine_type).len())
            .sum::<usize>(),
        "the table must cover every form against both creates, covered {rows}"
    );
}

/// RULE, acceptance half: both published bounds of the offered list are versions both
/// creates take and read back, and so are the absent and the empty member — which name no
/// version and so get the documented default, the newest offered line.
#[tokio::test]
async fn the_offered_bounds_and_an_unnamed_version_are_accepted() {
    let mq = Mq::new("eu-west-1");
    let mut rows = 0usize;

    for engine_type in ENGINE_TYPE_VALUES {
        let offered = offered_newest_first(engine_type);
        let newest = offered.first().expect("an offered version").clone();
        let oldest = offered.last().expect("an offered version").clone();
        // Each published bound of the list, then the two ways a request names no version.
        let requested: Vec<(String, Option<String>, String)> = vec![
            ("the newest offered line".to_string(), Some(newest.clone()), newest.clone()),
            ("the oldest offered line".to_string(), Some(oldest.clone()), oldest),
            ("the absent member".to_string(), None, newest.clone()),
            ("the empty member".to_string(), Some(String::new()), newest),
        ];

        for (index, (what, version, expected_line)) in requested.into_iter().enumerate() {
            let case = format!("{engine_type} {what}");
            let name = format!("offered-bound-{}-{index}", engine_type.to_lowercase());

            let (status, created) = mq
                .create_broker(broker_body(&name, engine_type, version.as_deref()))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be accepted, got {status} {created:?}"
            );
            let (status, described) = mq.describe_broker(&string_at(&created, "/brokerId")).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected to read the broker back, got {status} {described:?}"
            );
            // A broker reports the RELEASE of the line it was created on, so the line is
            // what the reported release has to belong to.
            let running = string_at(&described, "/engineVersion");
            assert!(
                running == expected_line || running.starts_with(&format!("{expected_line}.")),
                "case {case:?}: expected a release of the {expected_line:?} line, got \
                 {running:?}"
            );

            let (status, code, created) = mq
                .call_with_code(
                    "POST",
                    "/v1/configurations",
                    Some(configuration_body(&name, engine_type, version.as_deref())),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the configuration create to be accepted, got \
                 {status} {code:?} {created:?}"
            );
            let (status, _code, described) =
                mq.describe_configuration(&string_at(&created, "/id")).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected to read the configuration back, got {status} \
                 {described:?}"
            );
            assert_eq!(
                string_at(&described, "/engineVersion"),
                expected_line,
                "case {case:?}: expected the configuration on the {expected_line:?} line, \
                 got {described:?}"
            );
            rows += 1;
        }
    }

    assert_eq!(
        rows,
        4 * ENGINE_TYPE_VALUES.len(),
        "the table must cover both bounds and both unnamed forms per engine, covered {rows}"
    );
}
