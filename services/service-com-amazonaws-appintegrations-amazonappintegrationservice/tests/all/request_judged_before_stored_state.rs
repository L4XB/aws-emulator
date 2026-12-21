// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER in which this service's write paths refuse a request:
//! a refusal grounded in the REQUEST'S OWN members is answered before a refusal grounded
//! in the stored state the request would collide with (a name another record holds, a
//! resource that has already been associated, the store's ceiling), so a request that is
//! invalid in itself is refused with the member the caller has to fix whatever else is
//! stored.
//!
//! The application write paths carry that rule for their `AuthConfig` and are covered in
//! `application_auth_config.rs`. This suite covers the other write paths of the crate
//! that have both kinds of check: `CreateDataIntegration`, whose `SourceURI` rule meets
//! the duplicate-name refusal and the store's ceiling, and
//! `CreateDataIntegrationAssociation`, whose `ExecutionConfiguration` rule meets the
//! integration that has already been associated and the association a replayed
//! `ClientToken` would otherwise be answered with.
//!
//! Every assertion goes over the wire through the same [`MultiServiceRouter`] the
//! production emulator mounts (see `harness.rs`), and only the HTTP status, the
//! `x-amzn-errortype` header and the JSON body are inspected, so a response that is not
//! computed from persisted state cannot pass.
//!
//! The suites are tables whose rows differ along what the rule generalises over: how the
//! request is invalid in itself (which member breaks which published constraint) and
//! which stored state it would collide with.

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, Reply, REGION};

/// The emulator's own ceiling on the data-integration store, read from the crate rather
/// than restated, so the quota row follows the constant the handler checks.
const DATA_INTEGRATION_CEILING: usize =
    service_com_amazonaws_appintegrations_amazonappintegrationservice::state::MAX_STORED_DATA_INTEGRATIONS;

/// A `SourceURI` this service accepts: an S3 data source IS the bucket.
const BUCKET_SOURCE: &str = "s3://feed-bucket";

/// `POST /dataIntegrations` with `body`.
async fn create_integration(emulator: &Emulator, body: Value) -> Reply {
    emulator
        .send("POST", "/dataIntegrations", REGION, Some(body))
        .await
}

/// `GET /dataIntegrations/{Identifier}`.
async fn get_integration(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/dataIntegrations/{}", encode_label(identifier)),
            REGION,
            None,
        )
        .await
}

/// `POST /dataIntegrations/{DataIntegrationIdentifier}/associations` with `body`.
async fn associate(emulator: &Emulator, integration: &str, body: Value) -> Reply {
    emulator
        .send(
            "POST",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(integration)
            ),
            REGION,
            Some(body),
        )
        .await
}

/// The associations of `integration`, as the listing reports them.
async fn associations_of(emulator: &Emulator, integration: &str) -> Vec<Value> {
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
        "ListDataIntegrationAssociations must answer so a case can read what is stored, \
         got {} with {}",
        reply.status, reply.body
    );
    reply
        .field("DataIntegrationAssociations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The sentence `CreateDataIntegration` answers for a source beneath the bucket, built
/// from the request exactly as the handler builds it.
fn expected_source_refusal(name: &str, source_uri: &str) -> String {
    format!(
        "Failed to create DataIntegration with name: {name}. Source S3 only supports bucket \
         name. SourceURI: {source_uri} includes a bucket prefix."
    )
}

/// The sentence `CreateDataIntegrationAssociation` answers for an association this
/// service will not create, with the integration's minted id as its only variable part.
fn expected_association_refusal(data_integration_id: &str) -> String {
    format!(
        "Failed to create DataIntegrationAssociation for DataIntegration \
         {data_integration_id}. DATA_INTEGRATION_ASSOCIATION_VALIDATION_EXCEPTION: \
         Access Denied to S3 Bucket"
    )
}

/// Every `SourceURI` the S3 rule refuses, by how it reaches beneath the bucket: a single
/// key prefix, a deeper one, and one under the scheme spelled in upper case (the scheme
/// is compared case-insensitively).
fn sources_beneath_the_bucket() -> Vec<(&'static str, &'static str)> {
    vec![
        ("one key prefix under the bucket", "s3://feed-bucket/accounts"),
        (
            "a deeper key prefix under the bucket",
            "s3://feed-bucket/accounts/2026/01",
        ),
        (
            "a key prefix under an upper-case scheme",
            "S3://feed-bucket/accounts",
        ),
    ]
}

/// Every `ExecutionConfiguration` the mode rule refuses: the named mode's own block
/// missing, the other mode's block carried instead, both carried at once, and an
/// on-demand window that names no instant or ends before it starts.
fn illegal_execution_configurations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "ON_DEMAND with no block at all",
            json!({ "ExecutionMode": "ON_DEMAND" }),
        ),
        (
            "SCHEDULED carrying the on-demand block",
            json!({
                "ExecutionMode": "SCHEDULED",
                "OnDemandConfiguration": { "StartTime": "1685400000000" },
            }),
        ),
        (
            "ON_DEMAND carrying both blocks",
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": { "StartTime": "1685400000000" },
                "ScheduleConfiguration": { "ScheduleExpression": "rate(1 hour)" },
            }),
        ),
        (
            "a StartTime that is no epoch time",
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": { "StartTime": "yesterday" },
            }),
        ),
        (
            "an EndTime before its StartTime",
            json!({
                "ExecutionMode": "ON_DEMAND",
                "OnDemandConfiguration": {
                    "StartTime": "1685400000000",
                    "EndTime": "1685300000000",
                },
            }),
        ),
    ]
}

/// RULE: a `CreateDataIntegration` that is invalid in itself is refused on its own
/// members, not on the name another integration already holds — the request is judged
/// before the state it would collide with, so the refusal names the `SourceURI` the
/// caller must fix rather than the duplicate name.
#[tokio::test]
async fn a_data_integration_create_is_judged_before_the_name_it_collides_with() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    for (index, (case, source_uri)) in sources_beneath_the_bucket().into_iter().enumerate() {
        let name = format!("taken-{index}");
        let taken = create_integration(
            &emulator,
            json!({ "Name": name, "KmsKey": kms_key, "SourceURI": BUCKET_SOURCE }),
        )
        .await;
        assert_eq!(
            taken.status, 200,
            "case {case:?}: the integration holding the name must exist, got {} with {}",
            taken.status, taken.body
        );
        let holder = taken.string("Id").expect("the create reported an Id");

        // The second create breaks the request rule AND reuses the taken name.
        let refused = create_integration(
            &emulator,
            json!({ "Name": name, "KmsKey": kms_key, "SourceURI": source_uri }),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected the source rule's HTTP 400 InvalidRequestException \
             rather than the duplicate name's 409, got {} / {:?} with body {}",
            refused.status,
            refused.error_type,
            refused.body
        );
        let expected = expected_source_refusal(&name, source_uri);
        assert_eq!(
            refused.message().as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.message()
        );

        // The refused create left the integration holding the name exactly as it was.
        let stored = get_integration(&emulator, &holder).await;
        assert_eq!(
            stored.string("SourceURI").as_deref(),
            Some(BUCKET_SOURCE),
            "case {case:?}: expected the stored integration to be untouched, got {:?}",
            stored.field("SourceURI")
        );
    }
}

/// RULE: the same precedence against the OTHER state a create collides with — a store at
/// its ceiling still reports the request's own defect, because a request that is invalid
/// in itself is invalid whatever else is stored.
#[tokio::test]
async fn a_data_integration_create_is_judged_before_the_stores_ceiling() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    for index in 0..DATA_INTEGRATION_CEILING {
        let reply = create_integration(
            &emulator,
            json!({ "Name": format!("ceiling-{index:05}"), "KmsKey": kms_key }),
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case filling slot {index}: a create below the ceiling must succeed, got {} with {}",
            reply.status, reply.body
        );
    }

    // A request this service can serve is the one the ceiling refuses...
    let full = create_integration(
        &emulator,
        json!({ "Name": "one-too-many", "KmsKey": kms_key, "SourceURI": BUCKET_SOURCE }),
    )
    .await;
    assert_eq!(
        (full.status, full.error_type.as_str()),
        (429, "ResourceQuotaExceededException"),
        "case \"a valid create at the ceiling\": expected the quota refusal, got {} / {:?} \
         with body {}",
        full.status,
        full.error_type,
        full.body
    );

    // ...while one that is invalid in itself is still told what to fix.
    for (case, source_uri) in sources_beneath_the_bucket() {
        let name = "one-too-many";
        let refused = create_integration(
            &emulator,
            json!({ "Name": name, "KmsKey": kms_key, "SourceURI": source_uri }),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?} at the ceiling: expected the source rule's HTTP 400 \
             InvalidRequestException rather than the quota's 429, got {} / {:?} with body {}",
            refused.status,
            refused.error_type,
            refused.body
        );
        let expected = expected_source_refusal(name, source_uri);
        assert_eq!(
            refused.message().as_deref(),
            Some(expected.as_str()),
            "case {case:?} at the ceiling: expected {expected:?}, got {:?}",
            refused.message()
        );
    }
}

/// An `ExecutionConfiguration` this service DOES act on, so a case can tell the stored
/// configuration apart from the one a refused request carried: `ON_DEMAND` with the block
/// that belongs to it and no other.
fn accepted_execution_configuration() -> Value {
    json!({
        "ExecutionMode": "ON_DEMAND",
        "OnDemandConfiguration": { "StartTime": "1685400000000" },
    })
}

/// RULE: the same precedence against the state a `ClientToken` replay would answer from —
/// a create whose own `ExecutionConfiguration` this service declines is refused on that
/// member even when its token already minted an association, because a request that is
/// invalid in itself is invalid whatever else is stored; the association the earlier call
/// minted keeps the configuration it was created with.
#[tokio::test]
async fn an_association_create_is_judged_before_the_client_token_it_replays() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    let created = create_integration(
        &emulator,
        json!({ "Name": "replayed.token", "KmsKey": kms_key, "SourceURI": BUCKET_SOURCE }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the integration a case associates must exist, got {} with {}",
        created.status, created.body
    );
    let integration_id = created.string("Id").expect("the create reported an Id");

    let token = "replayed-token";
    let accepted = json!({
        "ClientId": "first",
        "ClientToken": token,
        "ExecutionConfiguration": accepted_execution_configuration(),
    });
    let first = associate(&emulator, &integration_id, accepted.clone()).await;
    assert_eq!(
        first.status, 200,
        "the association the token mints must succeed, got {} with {}",
        first.status, first.body
    );
    let minted = first
        .string("DataIntegrationAssociationId")
        .expect("the create reported a DataIntegrationAssociationId");

    let expected = expected_association_refusal(&integration_id);
    for (case, configuration) in illegal_execution_configurations() {
        let refused = associate(
            &emulator,
            &integration_id,
            json!({
                "ClientId": "first",
                "ClientToken": token,
                "ExecutionConfiguration": configuration,
            }),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?} under a replayed token: expected the configuration rule's HTTP \
             400 InvalidRequestException rather than the replay's 200, got {} / {:?} with \
             body {}",
            refused.status,
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.message().as_deref(),
            Some(expected.as_str()),
            "case {case:?} under a replayed token: expected {expected:?}, got {:?}",
            refused.message()
        );

        // The refused request changed nothing: one association, still carrying the
        // configuration the accepted call stored.
        let stored = associations_of(&emulator, &integration_id).await;
        assert_eq!(
            stored.len(),
            1,
            "case {case:?} under a replayed token: expected the refused create to persist \
             nothing, got {stored:?}"
        );
        assert_eq!(
            stored[0].get("ExecutionConfiguration"),
            Some(&accepted_execution_configuration()),
            "case {case:?} under a replayed token: expected the stored configuration to be \
             untouched, got {}",
            stored[0]
        );
    }

    // The rule orders the two checks, it does not drop the replay: the same token with a
    // request that is valid in itself still answers with the association it minted.
    let replay = associate(&emulator, &integration_id, accepted).await;
    assert_eq!(
        (replay.status, replay.string("DataIntegrationAssociationId")),
        (200, Some(minted.clone())),
        "case \"a valid replay\": expected HTTP 200 reporting {minted:?}, got {} with {}",
        replay.status,
        replay.body
    );
}

/// RULE: a `CreateDataIntegrationAssociation` that is invalid in itself is refused on its
/// own `ExecutionConfiguration`, not on the association the integration already carries,
/// and persists nothing either way.
#[tokio::test]
async fn an_association_create_is_judged_before_the_association_it_collides_with() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    let created = create_integration(
        &emulator,
        json!({ "Name": "associated.once", "KmsKey": kms_key, "SourceURI": BUCKET_SOURCE }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the integration a case associates must exist, got {} with {}",
        created.status, created.body
    );
    let integration_id = created.string("Id").expect("the create reported an Id");

    let first = associate(&emulator, &integration_id, json!({ "ClientId": "first" })).await;
    assert_eq!(
        first.status, 200,
        "the first association must succeed, got {} with {}",
        first.status, first.body
    );

    let expected = expected_association_refusal(&integration_id);
    for (case, configuration) in illegal_execution_configurations() {
        let refused = associate(
            &emulator,
            &integration_id,
            json!({ "ClientId": "second", "ExecutionConfiguration": configuration }),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected HTTP 400 InvalidRequestException, got {} / {:?} with \
             body {}",
            refused.status,
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.message().as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the declined configuration to be reported ({expected:?}) \
             rather than the integration's existing association, got {:?}",
            refused.message()
        );

        let stored = associations_of(&emulator, &integration_id).await;
        assert_eq!(
            stored.len(),
            1,
            "case {case:?}: expected the refused create to persist nothing, got {stored:?}"
        );
        assert_eq!(
            stored[0].get("ClientId"),
            Some(&json!("first")),
            "case {case:?}: expected the first association to survive, got {}",
            stored[0]
        );
    }

    // The collision is still reported for a request that is valid in itself: the rule
    // orders the two checks, it does not drop one.
    let collided = associate(&emulator, &integration_id, json!({ "ClientId": "second" })).await;
    assert_eq!(
        (collided.status, collided.error_type.as_str()),
        (400, "InvalidRequestException"),
        "case \"a valid second association\": expected HTTP 400 InvalidRequestException, got \
         {} / {:?} with body {}",
        collided.status,
        collided.error_type,
        collided.body
    );
    let previously_associated = format!(
        "The data integration {integration_id} has been previously associated. Use a \
         different DataIntegration, or recreate the DataIntegration using the \
         CreateDataIntegration API."
    );
    assert_eq!(
        collided.message().as_deref(),
        Some(previously_associated.as_str()),
        "case \"a valid second association\": expected {previously_associated:?}, got {:?}",
        collided.message()
    );
}
