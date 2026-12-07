// SPDX-License-Identifier: CC0-1.0

//! The ONE refusal every tag-input verdict of this service travels in, driven over the
//! wire through the shared [`crate::emulator`] harness.
//!
//! RULE under test: a verdict about the tag input a request carries — the tag set a
//! write would store, or the tag keys a removal names — is mapped onto the calling
//! operation's error channel in ONE place, so every operation that writes or removes
//! tags refuses the same tag-input fault with the same class and the same sentence: the
//! modelled `InterconnectValidationException` under HTTP 400, naming what the verdict
//! found. The operation the request was made to decides only which variant of its own
//! modelled channel the refusal travels in, never how the fault is classified or worded,
//! and the judgement sites within one operation (what the REQUEST carries, and what the
//! resource would be LEFT holding once the write is merged) answer alike.
//!
//! This is the suite for the shared mapping rather than for the bounds themselves: the
//! rows differ along what the rule generalises over — which half of the verdict decided
//! the row (a modelled key length, the reserved key namespace, the entry count a
//! resource holds), whether the offending entry travels alone or beside legal ones, the
//! case of a reserved key, and which of the operations that judge tag input made the
//! call (`CreateConnection`'s tag-on-create, `AcceptConnectionProposal`'s request-level
//! and merged-set judgements, `TagResource`'s request-level and merged-set judgements,
//! and `UntagResource`'s keys). A control table drives the same shared path with input
//! INSIDE every bound, so the one mapping is shown to refuse only what the verdict
//! refuses.
//!
//! The bounds the rows are built from come from the model:
//! `smithy_query(query="shape",shape="TagKey,TagValue")` gives `TagKey`
//! `@length(min: 1, max: 128)` and `TagValue` `@length(min: 0, max: 256)`. A tag KEY
//! outside that length reaches the handler, because the boundary validator holds a
//! map's values but not its keys to their target's constraints — and
//! `UntagResourceRequest$tagKeys` targets a LIST of `TagKey`, whose members that
//! validator does hold to the length, so the verdict the untagging path shares with the
//! writers is the reserved-namespace one.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::emulator::{
    code, create_with_tag_member, message, placements, tags_of, text, Emulator,
    DEFAULT_SIGNING_REGION,
};

/// `TagKey` is modelled `@length(min: 1, max: 128)`.
const TAG_KEY_LENGTH: (usize, usize) = (1, 128);

/// `TagValue` is modelled `@length(min: 0, max: 256)`.
const TAG_VALUE_LENGTH: (usize, usize) = (0, 256);

/// The most tags one resource holds at once, as `state.rs` documents the bound.
const MAX_TAGS: usize = 50;

/// The error every operation of this service models for a fault in its input, under
/// HTTP 400 (`smithy_query(query="operation",operation="TagResource,UntagResource")`).
const VALIDATION_ERROR: &str = "InterconnectValidationException";

/// One row of the fault table: the `tags` map a write carries, and — for a row whose
/// fault is a reserved KEY — the key `UntagResource` can name, that path judging keys
/// rather than a tag set.
struct TagFault {
    name: &'static str,
    tags: BTreeMap<String, String>,
    reserved_key: Option<String>,
}

/// A `(key, value)` table as the map the wire carries.
fn pairs(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// The tag input every writer of a tag set here must refuse, one row per class of
/// verdict.
///
/// Rows differ in WHICH half of the shared verdict decided them (a key outside the
/// modelled length at either bound, a key in the namespace AWS reserves for its own
/// tags, more entries than a resource holds), whether the offending entry travels alone
/// or beside legal ones, and the case of a reserved key — none of which may change the
/// class or the wording of the refusal.
fn fault_table() -> Vec<TagFault> {
    let (key_min, key_max) = TAG_KEY_LENGTH;
    vec![
        TagFault {
            name: "a key one character past the modelled maximum",
            tags: [("k".repeat(key_max + 1), "v".to_string())]
                .into_iter()
                .collect(),
            reserved_key: None,
        },
        TagFault {
            name: "a key one character below the modelled minimum",
            tags: [("k".repeat(key_min - 1), "v".to_string())]
                .into_iter()
                .collect(),
            reserved_key: None,
        },
        TagFault {
            name: "a reserved key, alone in the request",
            tags: pairs(&[("aws:cloudformation:stack-name", "mystack")]),
            reserved_key: Some("aws:cloudformation:stack-name".to_string()),
        },
        TagFault {
            // A reservation cased unlike the prefix, in a system-tag namespace no other
            // row names.
            name: "a reserved key cased unlike the prefix",
            tags: pairs(&[("AwS:servicecatalog:provisioningPrincipalArn", "role")]),
            reserved_key: Some("AwS:servicecatalog:provisioningPrincipalArn".to_string()),
        },
        TagFault {
            name: "a reserved key beside legal entries",
            tags: pairs(&[
                ("aws:ec2:fleet-id", "fleet"),
                ("env", "test"),
                ("team", "network"),
            ]),
            reserved_key: Some("aws:ec2:fleet-id".to_string()),
        },
        TagFault {
            name: "one entry more than a resource holds",
            tags: (0..=MAX_TAGS)
                .map(|index| (format!("key-{index:02}"), format!("value-{index:02}")))
                .collect(),
            reserved_key: None,
        },
    ]
}

/// Assert `body` is the one refusal a tag-input verdict travels in, and answer the
/// sentence it carried so the next caller can be held to the same one.
fn refusal(case: &str, status: u16, body: &Value) -> String {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 for a tag-input fault, got {status} with {body:?}"
    );
    assert!(
        code(body).contains(VALIDATION_ERROR),
        "case {case:?}: expected {VALIDATION_ERROR}, got {:?}",
        code(body)
    );
    let sentence = message(body);
    assert!(
        !sentence.is_empty(),
        "case {case:?}: expected the refusal to carry the verdict's sentence, got {body:?}"
    );
    sentence
}

/// RULE: the verdict about what the REQUEST carries is mapped onto one refusal, so
/// tag-on-create, the acceptance that writes tags and the tagging operation answer the
/// same tag-input fault with the same class, the same status and the same sentence —
/// and none of them writes anything.
#[tokio::test]
async fn every_tag_writer_refuses_a_request_level_tag_fault_identically() {
    let emulator = Emulator::new();
    let placements = placements(&emulator).await;
    let gateway = emulator.attach_point().await;

    // One connection to tag, and one unaccepted proposal to offer the acceptance: a
    // refused write writes nothing, so every row of the table is driven at the same
    // two resources and each is left exactly as it was.
    let connection =
        create_with_tag_member(&emulator, DEFAULT_SIGNING_REGION, &placements[0], 700, None).await;
    let arn = text(&connection, "arn");
    let id = text(&connection, "id");
    let proposal = create_with_tag_member(
        &emulator,
        DEFAULT_SIGNING_REGION,
        &placements[1 % placements.len()],
        701,
        None,
    )
    .await;
    let activation_key = text(&proposal, "activationKey");

    for fault in fault_table() {
        let case = fault.name;

        // Tag-on-create: the create's own request-level judgement.
        let create = crate::emulator::create_request(
            &emulator,
            DEFAULT_SIGNING_REGION,
            &placements[0],
            702,
            Some(&json!(fault.tags)),
            None,
        )
        .await;
        let (status, body) = emulator.ic("CreateConnection", create).await;
        let on_create = refusal(&format!("{case} / CreateConnection"), status, &body);
        assert!(
            body["connection"].is_null(),
            "case {case:?} / CreateConnection: expected a refusal to carry no connection, got {body:?}"
        );

        // The acceptance's request-level judgement, ahead of the proposal lookup.
        let (status, body) = emulator
            .ic(
                "AcceptConnectionProposal",
                json!({
                    "activationKey": activation_key.clone(),
                    "attachPoint": { "directConnectGateway": gateway.clone() },
                    "tags": fault.tags,
                }),
            )
            .await;
        let on_accept = refusal(&format!("{case} / AcceptConnectionProposal"), status, &body);

        // The tagging operation's request-level judgement, ahead of the ARN lookup.
        let (status, body) = emulator
            .ic("TagResource", json!({ "arn": arn, "tags": fault.tags }))
            .await;
        let on_tag = refusal(&format!("{case} / TagResource"), status, &body);

        assert_eq!(
            on_accept, on_create,
            "case {case:?}: expected the acceptance to word the refusal exactly as the create does, got {on_accept:?} and {on_create:?}"
        );
        assert_eq!(
            on_tag, on_create,
            "case {case:?}: expected the tagging operation to word the refusal exactly as the create does, got {on_tag:?} and {on_create:?}"
        );

        // Nothing moved on either resource: a refused tag input writes nothing.
        let stored = tags_of(&emulator.get_connection(&id).await.1["connection"]);
        assert!(
            stored.is_empty(),
            "case {case:?}: expected the refused writes to leave the connection untagged, got {stored:?}"
        );
        let proposal_tags = tags_of(
            &emulator
                .get_connection(&text(&proposal, "id"))
                .await
                .1["connection"],
        );
        assert!(
            proposal_tags.is_empty(),
            "case {case:?}: expected the refused acceptance to leave the proposal untagged, got {proposal_tags:?}"
        );
    }
}

/// RULE: the same mapping carries the verdict about the set the resource would be LEFT
/// holding, so the entry-count refusal the tagging operation answers once an ARN is
/// resolved and the one the acceptance answers once a proposal is resolved are the same
/// class, status and sentence — the judgement SITE inside an operation does not change
/// the refusal either.
#[tokio::test]
async fn both_merged_set_judgements_refuse_identically() {
    let emulator = Emulator::new();
    let placements = placements(&emulator).await;
    let gateway = emulator.attach_point().await;

    // A resource at the bound, so a single fresh key is what the merged set refuses:
    // the request itself carries one legal entry, so only the merged judgement can
    // refuse it.
    let at_bound: BTreeMap<String, String> = (0..MAX_TAGS)
        .map(|index| (format!("held-{index:02}"), format!("value-{index:02}")))
        .collect();
    let one_fresh_key = pairs(&[("one-too-many", "x")]);

    let connection = create_with_tag_member(
        &emulator,
        DEFAULT_SIGNING_REGION,
        &placements[0],
        710,
        Some(&json!(at_bound)),
    )
    .await;
    let (status, body) = emulator
        .ic(
            "TagResource",
            json!({ "arn": text(&connection, "arn"), "tags": one_fresh_key }),
        )
        .await;
    let on_tag = refusal("one fresh key onto a resource at the bound / TagResource", status, &body);

    let proposal = create_with_tag_member(
        &emulator,
        DEFAULT_SIGNING_REGION,
        &placements[1 % placements.len()],
        711,
        Some(&json!(at_bound)),
    )
    .await;
    let (status, body) = emulator
        .ic(
            "AcceptConnectionProposal",
            json!({
                "activationKey": text(&proposal, "activationKey"),
                "attachPoint": { "directConnectGateway": gateway },
                "tags": one_fresh_key,
            }),
        )
        .await;
    let on_accept = refusal(
        "one fresh key onto a proposal at the bound / AcceptConnectionProposal",
        status,
        &body,
    );

    assert_eq!(
        on_accept, on_tag,
        "case \"one fresh key onto a resource at the bound\": expected both merged-set judgements to word the refusal identically, got {on_accept:?} and {on_tag:?}"
    );

    // And neither wrote: both resources are left holding exactly the set they held.
    for (which, identifier) in [
        ("TagResource", text(&connection, "id")),
        ("AcceptConnectionProposal", text(&proposal, "id")),
    ] {
        let stored = tags_of(&emulator.get_connection(&identifier).await.1["connection"]);
        assert_eq!(
            stored, at_bound,
            "case \"one fresh key onto a resource at the bound\" / {which}: expected the refusal to write nothing, got {} entries",
            stored.len()
        );
    }
}

/// RULE: the removal path judges the reserved-namespace half of the same verdict and
/// travels in the same refusal, so a key a caller may not WRITE is refused by
/// `UntagResource` exactly as the writers refuse it — same class, same status, same
/// sentence — whether it is named alone or beside keys the resource really holds.
#[tokio::test]
async fn untag_resource_refuses_a_reserved_key_as_the_writers_do() {
    let emulator = Emulator::new();
    let placements = placements(&emulator).await;
    let held = pairs(&[("env", "test"), ("team", "network")]);
    let connection = create_with_tag_member(
        &emulator,
        DEFAULT_SIGNING_REGION,
        &placements[0],
        720,
        Some(&json!(held)),
    )
    .await;
    let arn = text(&connection, "arn");
    let id = text(&connection, "id");

    let reserved: Vec<(&str, String)> = fault_table()
        .into_iter()
        .filter_map(|fault| fault.reserved_key.map(|key| (fault.name, key)))
        .collect();
    assert!(
        reserved.len() >= 3,
        "case \"the reserved rows of the fault table\": expected the table to span the reserved-key class, got {} rows",
        reserved.len()
    );

    for (seed, (case, key)) in reserved.iter().enumerate() {
        // Rows alternate between naming the reserved key alone and naming it beside a
        // key the resource really holds, which a refused removal must keep.
        let mut keys = vec![key.clone()];
        if seed.is_multiple_of(2) {
            keys.push("env".to_string());
        }

        let (status, body) = emulator
            .ic("UntagResource", json!({ "arn": arn, "tagKeys": keys }))
            .await;
        let on_untag = refusal(&format!("{case} / UntagResource"), status, &body);

        let written: BTreeMap<String, String> =
            [(key.clone(), "written".to_string())].into_iter().collect();
        let (status, body) = emulator
            .ic("TagResource", json!({ "arn": arn, "tags": written }))
            .await;
        let on_tag = refusal(&format!("{case} / TagResource"), status, &body);

        assert_eq!(
            on_untag, on_tag,
            "case {case:?}: expected the removal to word the reserved-key refusal exactly as the write does, got {on_untag:?} and {on_tag:?}"
        );

        let stored = tags_of(&emulator.get_connection(&id).await.1["connection"]);
        assert_eq!(
            stored, held,
            "case {case:?}: expected the refused removal to leave the tag set untouched, got {stored:?}"
        );
    }
}

/// RULE, the other side of it: the shared mapping refuses only what the verdict
/// refuses, so tag input INSIDE every bound — a key at each modelled length bound, a
/// value at each, a key that merely resembles the reserved prefix, and exactly as many
/// entries as a resource holds — passes through every one of the judgement sites and is
/// stored, read back and removed.
#[tokio::test]
async fn tag_input_inside_every_bound_passes_the_shared_judgement() {
    let emulator = Emulator::new();
    let placements = placements(&emulator).await;
    let gateway = emulator.attach_point().await;
    let (key_min, key_max) = TAG_KEY_LENGTH;
    let (value_min, value_max) = TAG_VALUE_LENGTH;

    // Each modelled bound, exactly at the bound, plus a near miss of the reserved
    // prefix — which is a caller's own key.
    let legal: BTreeMap<String, String> = [
        ("k".repeat(key_min), "v".repeat(value_min)),
        ("k".repeat(key_max), "v".repeat(value_max)),
        ("awsome".to_string(), "not-reserved".to_string()),
    ]
    .into_iter()
    .collect();

    // Tag-on-create, through the create's request-level judgement.
    let connection = create_with_tag_member(
        &emulator,
        DEFAULT_SIGNING_REGION,
        &placements[0],
        730,
        Some(&json!(legal)),
    )
    .await;
    assert_eq!(
        tags_of(&connection),
        legal,
        "case \"tag input at every modelled bound / CreateConnection\": expected the set to be stored, got {:?}",
        connection["tags"]
    );
    let arn = text(&connection, "arn");
    let id = text(&connection, "id");

    // The tagging operation, through both of its judgement sites: the merged set stays
    // at the entry-count bound because every carried key is one the resource holds.
    let (status, body) = emulator
        .ic("TagResource", json!({ "arn": arn, "tags": legal }))
        .await;
    assert_eq!(
        status, 200,
        "case \"tag input at every modelled bound / TagResource\": expected HTTP 200, got {status} with {body:?}"
    );
    let stored = tags_of(&emulator.get_connection(&id).await.1["connection"]);
    assert_eq!(
        stored, legal,
        "case \"tag input at every modelled bound / TagResource\": expected the set unchanged by rewriting it, got {stored:?}"
    );

    // Exactly as many entries as a resource holds, through the acceptance's two
    // judgement sites.
    let at_bound: BTreeMap<String, String> = (0..MAX_TAGS)
        .map(|index| (format!("key-{index:02}"), format!("value-{index:02}")))
        .collect();
    let proposal = create_with_tag_member(
        &emulator,
        DEFAULT_SIGNING_REGION,
        &placements[1 % placements.len()],
        731,
        None,
    )
    .await;
    let (status, body) = emulator
        .ic(
            "AcceptConnectionProposal",
            json!({
                "activationKey": text(&proposal, "activationKey"),
                "attachPoint": { "directConnectGateway": gateway },
                "tags": at_bound,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"as many entries as a resource holds / AcceptConnectionProposal\": expected HTTP 200, got {status} with {body:?}"
    );
    assert_eq!(
        tags_of(&body["connection"]),
        at_bound,
        "case \"as many entries as a resource holds / AcceptConnectionProposal\": expected every entry stored, got {:?}",
        body["connection"]["tags"]
    );

    // And the removal path lets a key of the caller's own through.
    let (status, body) = emulator
        .ic(
            "UntagResource",
            json!({ "arn": arn, "tagKeys": ["awsome"] }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a near miss of the reserved prefix / UntagResource\": expected HTTP 200, got {status} with {body:?}"
    );
    let stored = tags_of(&emulator.get_connection(&id).await.1["connection"]);
    assert!(
        !stored.contains_key("awsome"),
        "case \"a near miss of the reserved prefix / UntagResource\": expected the key to be gone, got {stored:?}"
    );
}
