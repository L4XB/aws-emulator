// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the rule every update path of this service follows: a resource's
//! own `last_modified_time` moves only when the resource DID — a request that re-sends
//! what is already stored, or carries no updatable member at all, is accepted and leaves
//! the record, timestamp included, as it was.
//!
//! Each case drives the operations over the wire through the same [`MultiServiceRouter`]
//! the production emulator mounts (see `harness.rs`). No output of
//! `UpdateDataIntegrationAssociation`, `UpdateDataIntegration` or
//! `UpdateEventIntegration` models a timestamp, so the clock itself is read from the
//! store the router serves from — every value that IS on the wire (the stored
//! configuration a listing reports) is still read off the wire.
//!
//! The tests are tables: the rows differ along what the rule generalises over — which
//! member of the configuration differs (the mode, a required nested member, an optional
//! one, its presence), which resource is updated and which of its updatable members the
//! request carries.

use std::time::SystemTime;

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, Reply, REGION};

/// One record's `(created_time, last_modified_time)`.
type Clock = (SystemTime, SystemTime);

/// Create one DataIntegration with `name` and `description`, answering its `Id`.
async fn create_integration(
    emulator: &Emulator,
    kms_key: &str,
    name: &str,
    description: &str,
) -> String {
    let reply = emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({
                "Name": name,
                "Description": description,
                "KmsKey": kms_key,
                "SourceURI": "s3://feed-bucket",
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegration must succeed so a case has an integration, got {} / {}",
        reply.status, reply.body
    );
    reply.string("Id").expect("the create reported an Id")
}

/// `CreateDataIntegrationAssociation`, answering the `DataIntegrationAssociationId` it
/// minted.
async fn associate(emulator: &Emulator, integration: &str, configuration: &Value) -> String {
    let reply = emulator
        .send(
            "POST",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(integration)
            ),
            REGION,
            Some(json!({ "ExecutionConfiguration": configuration })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegrationAssociation must succeed so a case has an association, got {} / {}",
        reply.status, reply.body
    );
    reply
        .string("DataIntegrationAssociationId")
        .expect("the create reported the association id it minted")
}

/// `UpdateDataIntegrationAssociation`.
async fn update_association(
    emulator: &Emulator,
    integration: &str,
    association: &str,
    configuration: &Value,
) -> Reply {
    emulator
        .send(
            "PATCH",
            &format!(
                "/dataIntegrations/{}/associations/{}",
                encode_label(integration),
                encode_label(association)
            ),
            REGION,
            Some(json!({ "ExecutionConfiguration": configuration })),
        )
        .await
}

/// The `ExecutionConfiguration` `ListDataIntegrationAssociations` reports for the
/// association of `integration` — the stored value, read off the wire.
async fn listed_configuration(emulator: &Emulator, integration: &str) -> Option<Value> {
    let reply = emulator
        .send(
            "GET",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(integration)
            ),
            REGION,
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "ListDataIntegrationAssociations must succeed, got {} / {}",
        reply.status, reply.body
    );
    reply
        .field("DataIntegrationAssociations")
        .and_then(Value::as_array)
        .and_then(|page| page.first())
        .and_then(|entry| entry.get("ExecutionConfiguration"))
        .cloned()
}

fn association_clock(emulator: &Emulator, association_id: &str) -> Clock {
    let state = emulator.appintegrations_state();
    let guard = state.lock();
    let record = guard
        .data_integration_associations
        .get(association_id)
        .expect("the association the create minted is stored");
    (record.created_time, record.last_modified_time)
}

fn integration_clock(emulator: &Emulator, integration_id: &str) -> Clock {
    let state = emulator.appintegrations_state();
    let guard = state.lock();
    let record = guard
        .data_integrations
        .get(integration_id)
        .expect("the data integration the create minted is stored");
    (record.created_time, record.last_modified_time)
}

fn event_integration_clock(emulator: &Emulator, name: &str) -> Clock {
    let state = emulator.appintegrations_state();
    let guard = state.lock();
    let record = guard
        .event_integrations
        .get(name)
        .expect("the event integration the create minted is stored");
    (record.created_time, record.last_modified_time)
}

/// Every row of the association table: a label, the configuration the association is
/// created with, and one that differs from it in a single respect.
///
/// The members come from the model (`smithy_query(query="shape",
/// shape="ExecutionConfiguration,OnDemandConfiguration,ScheduleConfiguration")`):
/// `ExecutionMode` selects the block, `OnDemandConfiguration` carries a required
/// `StartTime` and an optional `EndTime`, `ScheduleConfiguration` a required
/// `ScheduleExpression` and the optional `FirstExecutionFrom` and `Object`.
fn association_rows() -> Vec<(&'static str, Value, Value)> {
    vec![
        (
            "on-demand, required member differs",
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": { "StartTime": "1685400000000" },
            }),
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": { "StartTime": "1685400060000" },
            }),
        ),
        (
            "on-demand, optional member differs",
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": {
                    "StartTime": "1685400000000",
                    "EndTime": "1685403600000",
                },
            }),
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": {
                    "StartTime": "1685400000000",
                    "EndTime": "1685407200000",
                },
            }),
        ),
        (
            "on-demand, optional member dropped",
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": {
                    "StartTime": "1685400000000",
                    "EndTime": "1685403600000",
                },
            }),
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": { "StartTime": "1685400000000" },
            }),
        ),
        (
            "scheduled, required member differs",
            json!({
                "ExecutionMode": "SCHEDULED",
                "ScheduleConfiguration": { "ScheduleExpression": "rate(1 hour)" },
            }),
            json!({
                "ExecutionMode": "SCHEDULED",
                "ScheduleConfiguration": { "ScheduleExpression": "rate(2 hours)" },
            }),
        ),
        (
            "scheduled, optional members differ",
            json!({
                "ExecutionMode": "SCHEDULED",
                "ScheduleConfiguration": {
                    "FirstExecutionFrom": "1685400000000",
                    "Object": "Account",
                    "ScheduleExpression": "rate(1 hour)",
                },
            }),
            json!({
                "ExecutionMode": "SCHEDULED",
                "ScheduleConfiguration": {
                    "FirstExecutionFrom": "1685400000000",
                    "Object": "Contact",
                    "ScheduleExpression": "rate(1 hour)",
                },
            }),
        ),
        (
            "the execution mode itself differs",
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": { "StartTime": "1685400000000" },
            }),
            json!({
                "ExecutionMode": "SCHEDULED",
                "ScheduleConfiguration": { "ScheduleExpression": "rate(1 hour)" },
            }),
        ),
    ]
}

#[tokio::test]
async fn an_association_update_moves_the_record_clock_only_when_the_configuration_changed() {
    for (case, stored, replacement) in association_rows() {
        let emulator = Emulator::new();
        let kms_key = emulator.create_kms_key(REGION).await;
        let integration_id =
            create_integration(&emulator, &kms_key, "feed-integration", "a feed").await;
        let association_id = associate(&emulator, &integration_id, &stored).await;

        let (created, baseline) = association_clock(&emulator, &association_id);
        assert_eq!(
            created, baseline,
            "case {case:?}: a freshly created association must carry one instant for both \
             of its times, got {created:?} and {baseline:?}"
        );

        // Re-sending the configuration already stored changes nothing, so the record's
        // clock stays where it was.
        let reply = update_association(&emulator, &integration_id, &association_id, &stored).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: a no-op update is accepted, got {} / {}",
            reply.status, reply.body
        );
        let (created_after_noop, after_noop) = association_clock(&emulator, &association_id);
        assert_eq!(
            after_noop, baseline,
            "case {case:?}: an update that re-sends the stored configuration must leave \
             last_modified_time at {baseline:?}, got {after_noop:?}"
        );
        assert_eq!(
            created_after_noop, created,
            "case {case:?}: no update may move created_time from {created:?}, got \
             {created_after_noop:?}"
        );
        assert_eq!(
            listed_configuration(&emulator, &integration_id).await,
            Some(stored.clone()),
            "case {case:?}: a no-op update must leave the reported configuration as it was"
        );

        // A configuration that differs in one respect IS a change, so the clock moves and
        // the new configuration is what a read reports.
        let reply =
            update_association(&emulator, &integration_id, &association_id, &replacement).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: a changing update is accepted, got {} / {}",
            reply.status, reply.body
        );
        let (created_after_change, after_change) = association_clock(&emulator, &association_id);
        assert!(
            after_change > baseline,
            "case {case:?}: an update that replaced the configuration must move \
             last_modified_time past {baseline:?}, got {after_change:?}"
        );
        assert_eq!(
            created_after_change, created,
            "case {case:?}: no update may move created_time from {created:?}, got \
             {created_after_change:?}"
        );
        assert_eq!(
            listed_configuration(&emulator, &integration_id).await,
            Some(replacement.clone()),
            "case {case:?}: the changing update's configuration must be the one reported"
        );

        // And the same request once more is now the no-op one, so the clock stays put.
        let reply =
            update_association(&emulator, &integration_id, &association_id, &replacement).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: a repeated update is accepted, got {} / {}",
            reply.status, reply.body
        );
        let (_, after_repeat) = association_clock(&emulator, &association_id);
        assert_eq!(
            after_repeat, after_change,
            "case {case:?}: repeating the update that already landed must leave \
             last_modified_time at {after_change:?}, got {after_repeat:?}"
        );
    }
}

#[tokio::test]
async fn a_data_integration_update_moves_the_record_clock_only_when_a_member_changed() {
    // Rows differ in which updatable members the PATCH carries and whether each repeats
    // the stored value: `Name` and `Description` (model:
    // `smithy_query(query="operation", operation="UpdateDataIntegration")`).
    let rows: &[(&str, Value, bool)] = &[
        ("no updatable member at all", json!({}), false),
        (
            "the stored name re-sent",
            json!({ "Name": "feed-integration" }),
            false,
        ),
        (
            "the stored description re-sent",
            json!({ "Description": "a feed" }),
            false,
        ),
        (
            "both members re-sent",
            json!({ "Name": "feed-integration", "Description": "a feed" }),
            false,
        ),
        (
            "a different name",
            json!({ "Name": "other-integration" }),
            true,
        ),
        (
            "a different description",
            json!({ "Description": "another feed" }),
            true,
        ),
        (
            "the stored name beside a different description",
            json!({ "Name": "feed-integration", "Description": "another feed" }),
            true,
        ),
    ];

    for (case, body, expected_to_move) in rows {
        let emulator = Emulator::new();
        let kms_key = emulator.create_kms_key(REGION).await;
        let integration_id =
            create_integration(&emulator, &kms_key, "feed-integration", "a feed").await;
        let (created, baseline) = integration_clock(&emulator, &integration_id);

        let reply = emulator
            .send(
                "PATCH",
                &format!("/dataIntegrations/{}", encode_label(&integration_id)),
                REGION,
                Some(body.clone()),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: the update is accepted, got {} / {}",
            reply.status, reply.body
        );

        let (created_after, after) = integration_clock(&emulator, &integration_id);
        if *expected_to_move {
            assert!(
                after > baseline,
                "case {case:?}: expected last_modified_time past {baseline:?}, got {after:?}"
            );
        } else {
            assert_eq!(
                after, baseline,
                "case {case:?}: expected last_modified_time to stay at {baseline:?}, got \
                 {after:?}"
            );
        }
        assert_eq!(
            created_after, created,
            "case {case:?}: no update may move created_time from {created:?}, got \
             {created_after:?}"
        );
    }
}

/// The `Description` `GetEventIntegration` reports for `name` — the stored value, read
/// off the wire.
async fn reported_description(emulator: &Emulator, name: &str) -> Option<String> {
    let reply = emulator
        .send("GET", &format!("/eventIntegrations/{name}"), REGION, None)
        .await;
    assert_eq!(
        reply.status, 200,
        "GetEventIntegration must succeed, got {} / {}",
        reply.status, reply.body
    );
    reply.string("Description")
}

/// Every row of the event integration table: a label, the description the integration is
/// created with (`None` creates it without one), the description the PATCH carries
/// (`None` omits the member) and whether that request changes the resource.
///
/// `Description` is the only updatable member (model: `smithy_query(query="operation",
/// operation="UpdateEventIntegration")`), so the rows differ along everything the rule
/// generalises over for one string member: its presence before and after, and whether the
/// value sent equals the one stored — down to case, trailing space and non-ASCII text —
/// at both published bounds of `Description` (len 0..1000, pattern `.*`), the empty
/// string being a value like any other.
fn event_integration_rows() -> Vec<(&'static str, Option<String>, Option<String>, bool)> {
    let longest = "d".repeat(1000);
    vec![
        (
            "no updatable member at all",
            Some("an event feed".to_string()),
            None,
            false,
        ),
        (
            "the stored description re-sent",
            Some("an event feed".to_string()),
            Some("an event feed".to_string()),
            false,
        ),
        (
            "the longest legal description re-sent",
            Some(longest.clone()),
            Some(longest.clone()),
            false,
        ),
        (
            "the stored empty description re-sent",
            Some(String::new()),
            Some(String::new()),
            false,
        ),
        (
            "a non-ASCII description re-sent",
            Some("Ereignisübersicht — イベント".to_string()),
            Some("Ereignisübersicht — イベント".to_string()),
            false,
        ),
        (
            "no description stored and none sent",
            None,
            None,
            false,
        ),
        (
            "a different description",
            Some("an event feed".to_string()),
            Some("another event feed".to_string()),
            true,
        ),
        (
            "a description differing only in case",
            Some("an event feed".to_string()),
            Some("An Event Feed".to_string()),
            true,
        ),
        (
            "a description differing only by a trailing space",
            Some("an event feed".to_string()),
            Some("an event feed ".to_string()),
            true,
        ),
        (
            "a non-ASCII description replaced",
            Some("Ereignisübersicht".to_string()),
            Some("Ereignisübersicht!".to_string()),
            true,
        ),
        (
            "an emptied description",
            Some("an event feed".to_string()),
            Some(String::new()),
            true,
        ),
        (
            "the longest legal description replacing a short one",
            Some("short".to_string()),
            Some(longest),
            true,
        ),
        (
            "a description given to an integration created without one",
            None,
            Some("now described".to_string()),
            true,
        ),
        (
            "the empty string given to an integration created without a description",
            None,
            Some(String::new()),
            true,
        ),
    ]
}

#[tokio::test]
async fn an_event_integration_update_moves_the_record_clock_only_when_its_description_changed() {
    for (case, stored, sent, expected_to_move) in event_integration_rows() {
        let emulator = Emulator::new();
        let name = "event-feed";
        let mut create_body = json!({
            "Name": name,
            "EventBridgeBus": "default",
            "EventFilter": { "Source": "aws.partner/demo" },
        });
        if let Some(description) = &stored {
            create_body["Description"] = json!(description);
        }
        let created_reply = emulator
            .send("POST", "/eventIntegrations", REGION, Some(create_body))
            .await;
        assert_eq!(
            created_reply.status, 200,
            "case {case:?}: CreateEventIntegration must succeed, got {} / {}",
            created_reply.status, created_reply.body
        );
        let (created, baseline) = event_integration_clock(&emulator, name);
        assert_eq!(
            created, baseline,
            "case {case:?}: a freshly created event integration must carry one instant for \
             both of its times, got {created:?} and {baseline:?}"
        );

        let patch = match &sent {
            Some(description) => json!({ "Description": description }),
            None => json!({}),
        };
        // Whatever the update carries, the description a read reports afterwards is the
        // one the request sent, or the stored one when it sent none.
        let expected_description = sent.clone().or_else(|| stored.clone());

        let reply = emulator
            .send(
                "PATCH",
                &format!("/eventIntegrations/{name}"),
                REGION,
                Some(patch.clone()),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: the update is accepted, got {} / {}",
            reply.status, reply.body
        );

        let (created_after, after) = event_integration_clock(&emulator, name);
        if expected_to_move {
            assert!(
                after > baseline,
                "case {case:?}: expected last_modified_time past {baseline:?}, got {after:?}"
            );
        } else {
            assert_eq!(
                after, baseline,
                "case {case:?}: expected last_modified_time to stay at {baseline:?}, got \
                 {after:?}"
            );
        }
        assert_eq!(
            created_after, created,
            "case {case:?}: no update may move created_time from {created:?}, got \
             {created_after:?}"
        );
        let reported = reported_description(&emulator, name).await;
        assert_eq!(
            reported, expected_description,
            "case {case:?}: expected the reported Description {expected_description:?}, got \
             {reported:?}"
        );

        // The same request once more is now a no-op whatever it was the first time, so the
        // clock stays where the first one left it and the description is still the same.
        let reply = emulator
            .send(
                "PATCH",
                &format!("/eventIntegrations/{name}"),
                REGION,
                Some(patch),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: the repeated update is accepted, got {} / {}",
            reply.status, reply.body
        );
        let (created_after_repeat, after_repeat) = event_integration_clock(&emulator, name);
        assert_eq!(
            after_repeat, after,
            "case {case:?}: repeating the update that already landed must leave \
             last_modified_time at {after:?}, got {after_repeat:?}"
        );
        assert_eq!(
            created_after_repeat, created,
            "case {case:?}: no update may move created_time from {created:?}, got \
             {created_after_repeat:?}"
        );
        let reported = reported_description(&emulator, name).await;
        assert_eq!(
            reported, expected_description,
            "case {case:?}: expected the repeated update to leave the reported Description \
             at {expected_description:?}, got {reported:?}"
        );
    }
}
