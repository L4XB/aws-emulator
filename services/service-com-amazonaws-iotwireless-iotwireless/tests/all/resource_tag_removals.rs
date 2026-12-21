// SPDX-License-Identifier: CC0-1.0

//! The tags an `UntagResource` call removes from a resource, read back through
//! `ListTagsForResource`, end to end over HTTP — and the keys a tag write may not record at
//! all.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded request:
//!
//! * a resource's reported tag set is the one its create recorded plus every served tag
//!   write (last value wins) minus every key a removal named, for EVERY resource kind this
//!   service mints an ARN for;
//! * a tag is held under its key, so a removal takes exactly the named keys out and leaves
//!   every other key where it sits; naming a key the resource does not carry removes nothing
//!   and is served, so a repeated removal answers the same set;
//! * the resource a removal addresses is the one that carries the ARN the request gave, so an
//!   unreachable ARN is refused exactly as a tag read and a tag write refuse it, and removes
//!   nothing;
//! * the tag-key namespace the service keeps for itself is not a caller's to write, so a tag
//!   write naming a key in it is refused whole and records none of its keys.
//!
//! The wire harness, the taggable-kind table and the tag-write helpers are the ones the
//! sibling suites already have: `tests/all/*.rs` are modules of ONE test target, so `router`,
//! `call`, `error_code`, `kinds`, `list_tags`, `pairs`, `ordered_pairs`, `tag_resource`,
//! `seed_service_profile`, `seed_destination` and `body_with` come from there rather than
//! being copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router, ACCOUNT, REGION};
use super::resource_tag_writes::{ordered_pairs, seed_service_profile, tag_resource};
use super::resource_tags::{body_with, kinds, list_tags, pairs, seed_destination};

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

/// The sentence a tag write naming a key in the service's own namespace is refused with, for
/// the same reason. The whole sentence is fixed text for this error class.
const RESERVED_TAG_KEY_MESSAGE: &str = "Tag keys beginning with aws: are reserved for system use";

/// A key no create in this suite ever minted, in the uuid form this service's ids take.
const UNMINTED_KEY: &str = "2f3e4d5c-6b7a-4980-9a1b-2c3d4e5f6071";

/// Remove tags: `DELETE /tags?resourceArn=<arn>&tagKeys=<key>…`, the binding the model
/// publishes — `TagKeys` is an `httpQuery` list, so each key is one repetition of the
/// parameter.
async fn untag_resource(
    router: &MultiServiceRouter,
    resource_arn: &str,
    keys: &[&str],
) -> (StatusCode, Value) {
    let mut uri = format!("/tags?resourceArn={resource_arn}");
    for key in keys {
        uri.push_str(&format!("&tagKeys={key}"));
    }
    call(router, Method::DELETE, &uri, None).await
}

/// A removal takes the named keys off the resource its ARN names, for every taggable kind:
/// the call answers 204 with no body, and the next read reports the keys that survived — the
/// create's and a later write's alike.
#[tokio::test]
async fn a_tag_removal_applies_to_every_taggable_kind() {
    let router = router();
    let host = "TagRemovalHostDest";
    seed_destination(&router, host).await;

    for kind in kinds("Removal", host) {
        let case = kind.case;
        let (status, created) = call(
            &router,
            Method::POST,
            kind.uri,
            Some(body_with(
                &kind,
                &Some(json!([
                    { "Key": "created", "Value": "by-create" },
                    { "Key": "doomed", "Value": "by-create" },
                ])),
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

        // A key written after the create must survive the removal just as a create-time key
        // does: the reported set is the resource's, not one call's.
        let (status, answered) =
            tag_resource(&router, &arn, json!([{ "Key": "added", "Value": "by-write" }])).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from TagResource for {arn}, got {status} {answered}"
        );

        let (status, answered) = untag_resource(&router, &arn, &["doomed"]).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from UntagResource for {arn}, got {status} {answered}"
        );
        assert_eq!(
            answered.get("__type"),
            None,
            "case {case:?}: expected no error body from a served UntagResource, got {answered}"
        );

        let (status, listed) = list_tags(&router, &arn).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from ListTagsForResource for {arn}, got {status} {listed}"
        );
        let expected = vec![
            ("added".to_string(), "by-write".to_string()),
            ("created".to_string(), "by-create".to_string()),
        ];
        assert_eq!(
            pairs(&listed["Tags"]),
            expected,
            "case {case:?}: expected the keys that survived the removal, {expected:?}, got \
             {listed}"
        );
    }
}

/// A removal is keyed: exactly the named keys leave the list, every other key stays where it
/// sits, and a key the resource does not carry is nothing to remove — so repeating the same
/// removal answers the same set.
///
/// The rows span what the rule generalises over: one key of several, several at once, every
/// key, a key never written, a key named twice in one request, keys differing only in case
/// (`TagKey` is case-sensitive), a key a tag write added, and a key a tag write re-valued.
/// Source: `smithy_query(query="shape", shape="Tag,TagList")`.
#[tokio::test]
async fn a_tag_removal_is_keyed_and_leaves_the_rest_in_place() {
    let router = router();

    /// How a resource starts, what is written on top, what is then removed, and the tags the
    /// read must report in order.
    struct Row {
        case: &'static str,
        created_tags: Value,
        written_tags: Value,
        removed_keys: &'static [&'static str],
        expected: Vec<(&'static str, &'static str)>,
    }
    let rows: Vec<Row> = vec![
        (
            "one key of several, the rest in place",
            json!([
                { "Key": "a", "Value": "1" },
                { "Key": "b", "Value": "2" },
                { "Key": "c", "Value": "3" },
            ]),
            json!([]),
            &["b"][..],
            vec![("a", "1"), ("c", "3")],
        ),
        (
            "several keys at once",
            json!([
                { "Key": "a", "Value": "1" },
                { "Key": "b", "Value": "2" },
                { "Key": "c", "Value": "3" },
            ]),
            json!([]),
            &["a", "c"][..],
            vec![("b", "2")],
        ),
        (
            "every key leaves the resource untagged",
            json!([
                { "Key": "a", "Value": "1" },
                { "Key": "b", "Value": "2" },
            ]),
            json!([]),
            &["a", "b"][..],
            vec![],
        ),
        (
            "a key the resource never carried",
            json!([{ "Key": "stage", "Value": "test" }]),
            json!([]),
            &["never-written"][..],
            vec![("stage", "test")],
        ),
        (
            "a key the request names twice",
            json!([
                { "Key": "a", "Value": "1" },
                { "Key": "b", "Value": "2" },
            ]),
            json!([]),
            &["a", "a"][..],
            vec![("b", "2")],
        ),
        (
            "keys differing only in case are distinct tags",
            json!([
                { "Key": "Env", "Value": "upper" },
                { "Key": "env", "Value": "lower" },
            ]),
            json!([]),
            &["env"][..],
            vec![("Env", "upper")],
        ),
        (
            "a key a tag write added",
            json!([{ "Key": "stage", "Value": "test" }]),
            json!([{ "Key": "owner", "Value": "fleet-a" }]),
            &["owner"][..],
            vec![("stage", "test")],
        ),
        (
            "a key a tag write re-valued, leaving the key it added",
            json!([{ "Key": "tier", "Value": "first" }]),
            json!([
                { "Key": "owner", "Value": "fleet-a" },
                { "Key": "tier", "Value": "second" },
            ]),
            &["tier"][..],
            vec![("owner", "fleet-a")],
        ),
    ]
    .into_iter()
    .map(
        |(case, created_tags, written_tags, removed_keys, expected)| Row {
            case,
            created_tags,
            written_tags,
            removed_keys,
            expected,
        },
    )
    .collect();

    for Row {
        case,
        created_tags,
        written_tags,
        removed_keys,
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

        let expected: Vec<(String, String)> = expected
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();

        // The same removal twice: removing a key the resource no longer carries removes
        // nothing, so the second call is served and answers the same set as the first.
        for attempt in ["first", "second"] {
            let (status, answered) = untag_resource(&router, &arn, removed_keys).await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?} ({attempt} removal): expected 204 from UntagResource, got {status} \
                 {answered}"
            );

            let (status, listed) = list_tags(&router, &arn).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {case:?} ({attempt} removal): expected 200 from ListTagsForResource, got \
                 {status} {listed}"
            );
            assert_eq!(
                ordered_pairs(&listed["Tags"]),
                expected,
                "case {case:?} ({attempt} removal): expected {expected:?}, got {listed}"
            );
        }
    }
}

/// A removal addresses the resource that carries the ARN the request gave: an ARN of this
/// service no stored record carries is a 404 worded for that ARN, a value that is no ARN of
/// this service at all is bad input naming that value back, and neither removes anything.
#[tokio::test]
async fn a_tag_removal_on_an_unreachable_arn_is_refused_and_removes_nothing() {
    let router = router();
    let host = "TagRemovalAbsentDest";
    seed_destination(&router, host).await;
    let witness = seed_service_profile(
        &router,
        json!([
            { "Key": "stage", "Value": "test" },
            { "Key": "owner", "Value": "fleet-a" },
        ]),
    )
    .await;

    // An ARN of this service naming a key nothing was created under, for every taggable kind.
    for kind in kinds("RemovalAbsent", host) {
        let arn = format!(
            "arn:aws:iotwireless:{REGION}:{ACCOUNT}:{}/{UNMINTED_KEY}",
            kind.resource_type
        );
        let case = format!("{}, an unminted key", kind.case);
        let (status, answered) = untag_resource(&router, &arn, &["stage"]).await;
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
    let (status, answered) = untag_resource(&router, &elsewhere, &["stage"]).await;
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
    // too few fields, another vendor, a kind this service mints nothing of, and the vendor in
    // another case.
    let invalid = [
        ("a resource name, not an ARN", host.to_string()),
        (
            "too few fields",
            format!("arn:aws:iotwireless:{REGION}:{ACCOUNT}"),
        ),
        (
            "another vendor",
            format!("arn:aws:iot:{REGION}:{ACCOUNT}:thing/{host}"),
        ),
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
        let (status, answered) = untag_resource(&router, &value, &["stage"]).await;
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

    // Every refusal above left the store alone: the witness still carries exactly the tags
    // its create recorded.
    let (status, listed) = list_tags(&router, &witness).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the witness profile's tags must still read back, got {status} {listed}"
    );
    assert_eq!(
        pairs(&listed["Tags"]),
        vec![
            ("owner".to_string(), "fleet-a".to_string()),
            ("stage".to_string(), "test".to_string()),
        ],
        "expected the create's tags and nothing a refused removal asked for, got {listed}"
    );
}

/// The tag-key namespace the service keeps for its own tags is not a caller's to write: a tag
/// write naming a key in it is refused as bad input, with the fixed sentence of that error
/// class, and records none of its keys — while a key that merely resembles one of that
/// namespace is an ordinary key.
///
/// The rows span what the rule generalises over: the prefix alone, the prefix with a suffix,
/// a reserved key travelling beside an ordinary one, and the reverse order.
#[tokio::test]
async fn a_tag_write_naming_a_reserved_key_is_refused_whole() {
    let router = router();
    let arn = seed_service_profile(&router, json!([{ "Key": "stage", "Value": "test" }])).await;

    let refused = [
        ("the prefix alone", json!([{ "Key": "aws:", "Value": "x" }])),
        (
            "the prefix with a suffix",
            json!([{ "Key": "aws:owner", "Value": "field-ops" }]),
        ),
        (
            "a reserved key after an ordinary one",
            json!([
                { "Key": "ordinary", "Value": "yes" },
                { "Key": "aws:cloudformation:stack-name", "Value": "mine" },
            ]),
        ),
        (
            "a reserved key before an ordinary one",
            json!([
                { "Key": "aws:owner", "Value": "field-ops" },
                { "Key": "ordinary", "Value": "yes" },
            ]),
        ),
    ];
    for (case, tags) in refused {
        let (status, answered) = tag_resource(&router, &arn, tags).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {case:?}: expected 400 from TagResource, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {answered}"
        );
        assert_eq!(
            answered["Message"].as_str(),
            Some(RESERVED_TAG_KEY_MESSAGE),
            "case {case:?}: expected Message {RESERVED_TAG_KEY_MESSAGE:?}, got {answered}"
        );

        let (status, listed) = list_tags(&router, &arn).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from ListTagsForResource, got {status} {listed}"
        );
        assert_eq!(
            pairs(&listed["Tags"]),
            vec![("stage".to_string(), "test".to_string())],
            "case {case:?}: expected the refused write to record none of its keys, got {listed}"
        );
    }

    // A key that is not in that namespace is written like any other: the prefix is a prefix,
    // not a substring, and the colon is part of it.
    let ordinary = [
        ("the prefix without its colon", "awsome"),
        ("the prefix not at the start", "my-aws:owner"),
        ("a key that only contains the letters", "laws:owner"),
    ];
    for (case, key) in ordinary {
        let (status, answered) =
            tag_resource(&router, &arn, json!([{ "Key": key, "Value": "ok" }])).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from TagResource for {key:?}, got {status} {answered}"
        );

        let (_, listed) = list_tags(&router, &arn).await;
        assert!(
            pairs(&listed["Tags"]).contains(&(key.to_string(), "ok".to_string())),
            "case {case:?}: expected {key:?} to be recorded, got {listed}"
        );
    }
}
