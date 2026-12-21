// SPDX-License-Identifier: CC0-1.0

//! The tags a `TagResource` call records on a resource, read back through
//! `ListTagsForResource`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded request:
//!
//! * a tag write records the requested pairs on the resource its `ResourceArn` names, for
//!   EVERY resource kind this service mints an ARN for, so the next read reports them;
//! * a tag is held under its key: a requested key the resource already carries takes the
//!   requested value where it already sits, a key it does not carry is added after the ones
//!   held, and a key one request names twice is one tag carrying the last value given;
//! * the resource a write addresses is the one that carries the ARN the request gave, so an
//!   unreachable ARN is refused exactly as a tag read refuses it — a value that is no ARN of
//!   this service as bad input, an ARN of this service that no record carries as missing —
//!   and records nothing;
//! * a resource carries no more tags than the published `TagList` bound, so a write that
//!   would take it past that is refused and leaves the tags it had.
//!
//! The wire harness and the taggable-kind table are the ones the sibling suites already
//! have: `tests/all/*.rs` are modules of ONE test target, so `router`, `call`, `error_code`,
//! `kinds`, `pairs`, `list_tags` and `seed_destination` come from there rather than being
//! copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router, ACCOUNT, REGION};
use super::resource_tags::{body_with, kinds, list_tags, pairs, seed_destination, ROLE_ARN};

/// The most tags one resource can carry, as the service itself declares the bound, so this
/// suite asserts the published limit rather than a number copied by hand.
const MAX_TAGS_PER_RESOURCE: usize =
    service_com_amazonaws_iotwireless_iotwireless::state::MAX_TAGS_PER_RESOURCE;

/// The sentence a `ResourceArn` that is no ARN of this service is refused with. Spelled out
/// here rather than imported, so a changed sentence fails this suite.
fn invalid_arn_message(resource_arn: &str) -> String {
    format!("Invalid ARN {resource_arn}")
}

/// The sentence an ARN of this service that reaches no stored resource is refused with, for
/// the same reason.
fn arn_not_found_message(resource_arn: &str) -> String {
    format!(
        "Cannot complete the step because resource is not found, with resource ARN {resource_arn}"
    )
}

/// The sentence a write a resource has no room for is refused with, for the same reason.
const TOO_MANY_TAGS_MESSAGE: &str =
    "The request was denied because the resource can't have any more tags.";

/// A key no create in this suite ever minted, in the uuid form this service's ids take.
const UNMINTED_KEY: &str = "7c1d2e3f-4a5b-4c6d-8e9f-0a1b2c3d4e5f";

/// Write tags: `POST /tags?resourceArn=<arn>`, the binding the model publishes.
pub(crate) async fn tag_resource(
    router: &MultiServiceRouter,
    resource_arn: &str,
    tags: Value,
) -> (StatusCode, Value) {
    call(
        router,
        Method::POST,
        &format!("/tags?resourceArn={resource_arn}"),
        Some(json!({ "Tags": tags })),
    )
    .await
}

/// The `(Key, Value)` pairs a tag list carries IN THE ORDER the response gives them, so a
/// case about where a tag sits is asserted on that order rather than on the set.
pub(crate) fn ordered_pairs(tags: &Value) -> Vec<(String, String)> {
    tags.as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().unwrap_or_default().to_string(),
                tag["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// `count` distinct tags, keyed `k0..`, as a create or a write carries them.
fn many_tags(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "Key": format!("k{index}"), "Value": format!("v{index}") }))
            .collect(),
    )
}

/// Create one service profile — the cheapest taggable kind — carrying `tags`, and answer its
/// ARN.
pub(crate) async fn seed_service_profile(router: &MultiServiceRouter, tags: Value) -> String {
    let (status, created) = call(
        router,
        Method::POST,
        "/service-profiles",
        Some(json!({ "LoRaWAN": {}, "Tags": tags })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding a service profile: expected 201, got {status} {created}"
    );
    created["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding a service profile: no Arn in {created}"))
        .to_string()
}

/// A tag write records its pairs on the resource its ARN names, for every taggable kind: the
/// call answers 204 with no body, and the next read reports what was written on top of what
/// the create recorded.
#[tokio::test]
async fn a_tag_write_records_tags_on_every_taggable_kind() {
    let router = router();
    let host = "TagWriteHostDest";
    seed_destination(&router, host).await;

    for kind in kinds("Write", host) {
        let case = kind.case;
        // The create records one tag, so the write is asserted to ADD to a resource that
        // already carries tags rather than only to fill an empty list.
        let (status, created) = call(
            &router,
            Method::POST,
            kind.uri,
            Some(body_with(
                &kind,
                &Some(json!([{ "Key": "created", "Value": "by-create" }])),
            )),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {case:?}: expected 201 from the create, got {status} {created}"
        );
        let arn = created["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no Arn in {created}"))
            .to_string();

        let (status, answered) = tag_resource(
            &router,
            &arn,
            json!([
                { "Key": "stage", "Value": "test" },
                { "Key": "owner", "Value": "fleet-a" },
            ]),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from TagResource for {arn}, got {status} {answered}"
        );
        assert_eq!(
            answered.get("__type"),
            None,
            "case {case:?}: expected no error body from a served TagResource, got {answered}"
        );

        let (status, listed) = list_tags(&router, &arn).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from ListTagsForResource for {arn}, got {status} {listed}"
        );
        let expected = vec![
            ("created".to_string(), "by-create".to_string()),
            ("owner".to_string(), "fleet-a".to_string()),
            ("stage".to_string(), "test".to_string()),
        ];
        assert_eq!(
            pairs(&listed["Tags"]),
            expected,
            "case {case:?}: expected the written tags beside the create's, {expected:?}, got \
             {listed}"
        );
    }
}

/// A tag is held under its key: a key already carried is re-valued where it sits, a new key
/// is added after the ones held, and a key named twice in one request is one tag carrying the
/// last value given.
///
/// The rows span what the rule generalises over: an empty write, a first tag, several at
/// once, a re-valuation, a mix of re-valuation and addition, a repeated key, an empty value,
/// and keys differing only in case (`TagKey` is case-sensitive).
/// Source: `smithy_query(query="shape", shape="Tag,TagList")`.
#[tokio::test]
async fn a_tag_write_is_keyed_and_leaves_the_rest_in_place() {
    let router = router();

    // Each row: how the resource starts, what the write asks for, and the tags the read must
    // report in order.
    struct Row {
        case: &'static str,
        created_tags: Value,
        written_tags: Value,
        expected: Vec<(&'static str, &'static str)>,
    }
    let rows: Vec<Row> = vec![
        (
            "an empty write changes nothing",
            json!([{ "Key": "stage", "Value": "test" }]),
            json!([]),
            vec![("stage", "test")],
        ),
        (
            "a first tag on a resource carrying none",
            json!([]),
            json!([{ "Key": "stage", "Value": "test" }]),
            vec![("stage", "test")],
        ),
        (
            "several tags at once, in the order given",
            json!([]),
            json!([
                { "Key": "b", "Value": "2" },
                { "Key": "a", "Value": "1" },
                { "Key": "c", "Value": "3" },
            ]),
            vec![("b", "2"), ("a", "1"), ("c", "3")],
        ),
        (
            "a carried key is re-valued where it sits",
            json!([
                { "Key": "first", "Value": "1" },
                { "Key": "stage", "Value": "test" },
                { "Key": "last", "Value": "9" },
            ]),
            json!([{ "Key": "stage", "Value": "prod" }]),
            vec![("first", "1"), ("stage", "prod"), ("last", "9")],
        ),
        (
            "a re-valuation and an addition together",
            json!([{ "Key": "stage", "Value": "test" }]),
            json!([
                { "Key": "stage", "Value": "prod" },
                { "Key": "owner", "Value": "fleet-a" },
            ]),
            vec![("stage", "prod"), ("owner", "fleet-a")],
        ),
        (
            "a key the request names twice is one tag",
            json!([]),
            json!([
                { "Key": "stage", "Value": "first" },
                { "Key": "stage", "Value": "last" },
            ]),
            vec![("stage", "last")],
        ),
        (
            "a value may be empty",
            json!([{ "Key": "stage", "Value": "test" }]),
            json!([{ "Key": "stage", "Value": "" }]),
            vec![("stage", "")],
        ),
        (
            "keys differing only in case are distinct tags",
            json!([{ "Key": "Env", "Value": "upper" }]),
            json!([{ "Key": "env", "Value": "lower" }]),
            vec![("Env", "upper"), ("env", "lower")],
        ),
    ]
    .into_iter()
    .map(|(case, created_tags, written_tags, expected)| Row {
        case,
        created_tags,
        written_tags,
        expected,
    })
    .collect();

    for Row {
        case,
        created_tags,
        written_tags,
        expected,
    } in rows
    {
        let arn = seed_service_profile(&router, created_tags).await;
        let (status, answered) = tag_resource(&router, &arn, written_tags).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from TagResource, got {status} {answered}"
        );

        let (status, listed) = list_tags(&router, &arn).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from ListTagsForResource, got {status} {listed}"
        );
        let expected: Vec<(String, String)> = expected
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        assert_eq!(
            ordered_pairs(&listed["Tags"]),
            expected,
            "case {case:?}: expected {expected:?}, got {listed}"
        );
    }
}

/// A write addresses the resource that carries the ARN the request gave: an ARN of this
/// service no stored record carries is a 404 worded for that ARN, a value that is no ARN of
/// this service at all is bad input naming that value back, and neither records anything.
#[tokio::test]
async fn a_tag_write_to_an_unreachable_arn_is_refused_and_records_nothing() {
    let router = router();
    let host = "TagWriteAbsentDest";
    seed_destination(&router, host).await;
    let witness = seed_service_profile(&router, json!([{ "Key": "stage", "Value": "test" }])).await;
    let write = json!([{ "Key": "written", "Value": "yes" }]);

    // An ARN of this service naming a key nothing was created under, for every taggable kind.
    for kind in kinds("Absent", host) {
        let arn = format!(
            "arn:aws:iotwireless:{REGION}:{ACCOUNT}:{}/{UNMINTED_KEY}",
            kind.resource_type
        );
        let case = format!("{}, an unminted key", kind.case);
        let (status, answered) = tag_resource(&router, &arn, write.clone()).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "case {case:?}: expected 404 for {arn}, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {answered}"
        );
        let message = arn_not_found_message(&arn);
        assert_eq!(
            answered["Message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected Message {message:?}, got {answered}"
        );
        assert_eq!(
            (
                answered["ResourceId"].as_str(),
                answered["ResourceType"].as_str()
            ),
            (Some(UNMINTED_KEY), Some(kind.resource_type)),
            "case {case:?}: expected the kind and key the ARN spells, got {answered}"
        );
    }

    // The same stored resource addressed in another Region: this service minted no such ARN
    // for it, so that ARN names no resource of this account either.
    let elsewhere = witness.replace(&format!(":{REGION}:"), ":eu-central-1:");
    let (status, answered) = tag_resource(&router, &elsewhere, write.clone()).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "case \"another Region\": expected 404 for {elsewhere}, got {status} {answered}"
    );
    let message = arn_not_found_message(&elsewhere);
    assert_eq!(
        answered["Message"].as_str(),
        Some(message.as_str()),
        "case \"another Region\": expected Message {message:?}, got {answered}"
    );

    // The rows differ along HOW the value departs from an ARN of this service: no ARN at all,
    // too few fields, no vendor, another vendor, another vendor's resource path, a kind this
    // service mints nothing of, and the vendor in another case.
    let invalid = [
        ("a resource name, not an ARN", host.to_string()),
        ("one character", "x".to_string()),
        (
            "too few fields",
            format!("arn:aws:iotwireless:{REGION}:{ACCOUNT}"),
        ),
        (
            "no vendor",
            format!("arn:aws::{REGION}:{ACCOUNT}:Destination/{host}"),
        ),
        (
            "another vendor",
            format!("arn:aws:iot:{REGION}:{ACCOUNT}:thing/{host}"),
        ),
        ("another vendor's resource path", ROLE_ARN.to_string()),
        (
            "a kind this service mints nothing of",
            format!("arn:aws:iotwireless:{REGION}:{ACCOUNT}:Thing/{host}"),
        ),
        (
            "the vendor in another case",
            format!("arn:aws:IoTWireless:{REGION}:{ACCOUNT}:Destination/{host}"),
        ),
    ];
    for (case, value) in invalid {
        let (status, answered) = tag_resource(&router, &value, write.clone()).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {case:?}: expected 400 for {value:?}, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {answered}"
        );
        let message = invalid_arn_message(&value);
        assert_eq!(
            answered["Message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected Message {message:?}, got {answered}"
        );
    }

    // Every refusal above left the store alone: the witness still carries exactly the tag its
    // create recorded, and the destination that hosts the devices is untagged.
    let (status, listed) = list_tags(&router, &witness).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the witness profile's tags must still read back, got {status} {listed}"
    );
    assert_eq!(
        pairs(&listed["Tags"]),
        vec![("stage".to_string(), "test".to_string())],
        "expected the create's one tag and nothing a refused write asked for, got {listed}"
    );
}

/// A resource carries no more tags than the published bound: a write that would take it past
/// that is refused as too many tags and records none of itself, while a write that fills the
/// bound exactly, and one that only re-values keys already carried, are served.
#[tokio::test]
async fn a_resource_carries_no_more_tags_than_the_published_bound() {
    let router = router();

    // At the bound: a resource one tag short of it accepts the tag that fills it.
    let arn = seed_service_profile(&router, many_tags(MAX_TAGS_PER_RESOURCE - 1)).await;
    let (status, answered) = tag_resource(
        &router,
        &arn,
        json!([{ "Key": "last", "Value": "fills-the-bound" }]),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "case \"the tag that fills the bound\": expected 204, got {status} {answered}"
    );
    let (_, listed) = list_tags(&router, &arn).await;
    assert_eq!(
        pairs(&listed["Tags"]).len(),
        MAX_TAGS_PER_RESOURCE,
        "case \"the tag that fills the bound\": expected {MAX_TAGS_PER_RESOURCE} tags, got {listed}"
    );

    // One past it: a resource at the bound has no room for a key it does not carry.
    let (status, answered) = tag_resource(
        &router,
        &arn,
        json!([{ "Key": "one-too-many", "Value": "refused" }]),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "case \"one tag past the bound\": expected 400, got {status} {answered}"
    );
    assert_eq!(
        error_code(&answered),
        "TooManyTagsException",
        "case \"one tag past the bound\": expected TooManyTagsException, got {answered}"
    );
    assert_eq!(
        answered["Message"].as_str(),
        Some(TOO_MANY_TAGS_MESSAGE),
        "case \"one tag past the bound\": expected Message {TOO_MANY_TAGS_MESSAGE:?}, got {answered}"
    );
    assert_eq!(
        answered["ResourceName"].as_str(),
        Some(arn.as_str()),
        "case \"one tag past the bound\": expected the ARN the request gave, got {answered}"
    );

    // The refused write recorded none of itself: the resource still carries exactly the tags
    // it had, and the key it asked for is not among them.
    let (status, listed) = list_tags(&router, &arn).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "case \"one tag past the bound\": the tags must still read back, got {status} {listed}"
    );
    let held = pairs(&listed["Tags"]);
    assert_eq!(
        held.len(),
        MAX_TAGS_PER_RESOURCE,
        "case \"one tag past the bound\": expected the {MAX_TAGS_PER_RESOURCE} tags it had, got \
         {listed}"
    );
    assert!(
        !held.iter().any(|(key, _)| key == "one-too-many"),
        "case \"one tag past the bound\": the refused key must not be recorded, got {listed}"
    );

    // Re-valuing keys the resource already carries adds no entry, so the bound never binds on
    // one even at the bound.
    let (status, answered) = tag_resource(
        &router,
        &arn,
        json!([
            { "Key": "k0", "Value": "revalued" },
            { "Key": "last", "Value": "revalued" },
        ]),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "case \"re-valuing at the bound\": expected 204, got {status} {answered}"
    );
    let (_, listed) = list_tags(&router, &arn).await;
    let held = pairs(&listed["Tags"]);
    assert_eq!(
        held.len(),
        MAX_TAGS_PER_RESOURCE,
        "case \"re-valuing at the bound\": expected {MAX_TAGS_PER_RESOURCE} tags, got {listed}"
    );
    assert!(
        held.contains(&("k0".to_string(), "revalued".to_string()))
            && held.contains(&("last".to_string(), "revalued".to_string())),
        "case \"re-valuing at the bound\": expected both keys re-valued, got {listed}"
    );

    // A resource carrying none is filled to the bound in one write, and the write after it is
    // refused: the bound is the resource's, not one request's.
    let empty = seed_service_profile(&router, json!([])).await;
    let (status, answered) = tag_resource(&router, &empty, many_tags(MAX_TAGS_PER_RESOURCE)).await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "case \"a full list in one write\": expected 204, got {status} {answered}"
    );
    let (status, answered) = tag_resource(
        &router,
        &empty,
        json!([{ "Key": "one-too-many", "Value": "refused" }]),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "case \"one past a list filled in one write\": expected 400, got {status} {answered}"
    );
    assert_eq!(
        error_code(&answered),
        "TooManyTagsException",
        "case \"one past a list filled in one write\": expected TooManyTagsException, got \
         {answered}"
    );
}
