// SPDX-License-Identifier: CC0-1.0

//! The resource-tagging layer's refusal classes, as this service answers them, are the SHARED
//! statement of those classes.
//!
//! The rule under test: the layer that serves `/tags/{ResourceArn}` answers a value it cannot
//! read as an ARN, and an ARN it resolves to no resource, with its OWN refusal classes — one
//! code, one status, one fixed sentence and one shape per class, the same for every service
//! that layer fronts — so what this service answers for each of them is read out of
//! [`service_common::tagging_refusal`] rather than compared with a literal spelled again here.
//! A sentence this family of services words for itself over one of those classes (the
//! per-resource tag ceiling) keeps that class's code and status.
//!
//! Each case therefore asserts the answer against the shared module's own constants: were this
//! crate to keep a second copy of them, a correction to the shared statement alone would leave
//! these assertions failing instead of silently drifting.
//!
//! The rows differ along what the rule generalises over — which part of the ARN form a value
//! breaks (the field count, the prefix, an empty required field, the separator) on the one
//! side, and, on the other, which well-formed ARN naming nothing here it is (another vendor's,
//! a partition-global one, one whose resource field carries colons, this service's own
//! connector and challenge forms) — and every row is sent to all three operations that share
//! the route.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;
use service_common::tagging_refusal::{
    TAG_BAD_REQUEST_ERROR_CODE, TAG_BAD_REQUEST_MESSAGE, TAG_BAD_REQUEST_STATUS,
    TAG_NOT_FOUND_ERROR_CODE, TAG_NOT_FOUND_MESSAGE, TAG_NOT_FOUND_STATUS,
};

use crate::harness::{self, label, new_router, Answer};

/// The Region every call in this suite is signed for.
const REGION: &str = "eu-west-3";

/// The canonical emulator account id.
const ACCOUNT: &str = "000000000000";

/// A private-CA ARN matching `CertificateAuthorityArn`'s own pattern, for the connector a case
/// needs live state to answer beside.
const CA_ARN: &str =
    "arn:aws:acm-pca:eu-west-3:000000000000:certificate-authority/22222222-3333-4444-5555-666666666666";

/// A UUID in the form this service's ARN patterns require. Nothing is created under it.
const UUID: &str = "11111111-2222-3333-4444-555555555555";

/// A second one, for the challenge segment of a challenge ARN.
const OTHER_UUID: &str = "66666666-7777-8888-9999-aaaaaaaaaaaa";

/// The per-resource tag ceiling this service enforces, which the sentence over the shared
/// bad-request class states.
const MAX_TAGS_PER_RESOURCE: usize = scep::state::MAX_TAGS_PER_RESOURCE;

async fn list_tags(router: &MultiServiceRouter, arn: &str) -> Answer {
    harness::call(router, REGION, "GET", &format!("/tags/{}", label(arn)), None).await
}

async fn tag_resource(router: &MultiServiceRouter, arn: &str, tags: Value) -> Answer {
    harness::call(
        router,
        REGION,
        "POST",
        &format!("/tags/{}", label(arn)),
        Some(json!({ "Tags": tags })),
    )
    .await
}

async fn untag_resource(router: &MultiServiceRouter, arn: &str) -> Answer {
    harness::call(
        router,
        REGION,
        "DELETE",
        &format!("/tags/{}?tagKeys=owner", label(arn)),
        None,
    )
    .await
}

/// The three answers to one `ResourceArn`, one per operation sharing the route.
async fn answers(router: &MultiServiceRouter, arn: &str) -> Vec<(&'static str, Answer)> {
    vec![
        ("ListTagsForResource", list_tags(router, arn).await),
        (
            "TagResource",
            tag_resource(router, arn, json!({ "owner": "platform" })).await,
        ),
        ("UntagResource", untag_resource(router, arn).await),
    ]
}

/// Values the ARN form cannot be read out of, each row naming which part of it the value
/// breaks.
fn not_an_arn() -> Vec<(&'static str, String)> {
    vec![
        ("no separator at all", "tangerine".to_string()),
        (
            "one field short of the six",
            format!("arn:aws:pca-connector-scep:{REGION}:{ACCOUNT}"),
        ),
        ("the prefix alone", "arn:".to_string()),
        (
            "an empty partition",
            format!("arn::pca-connector-scep:{REGION}:{ACCOUNT}:connector/{UUID}"),
        ),
        (
            "an empty vendor",
            format!("arn:aws::{REGION}:{ACCOUNT}:connector/{UUID}"),
        ),
        (
            "an empty resource",
            format!("arn:aws:pca-connector-scep:{REGION}:{ACCOUNT}:"),
        ),
        (
            "a prefix of another spelling",
            format!("urn:aws:pca-connector-scep:{REGION}:{ACCOUNT}:connector/{UUID}"),
        ),
        (
            "slashes where the separators belong",
            format!("arn/aws/pca-connector-scep/{REGION}/{ACCOUNT}/connector/{UUID}"),
        ),
        ("a value of another script entirely", "ресурс".to_string()),
    ]
}

/// Well-formed ARNs that name no resource this emulator holds, each row a different ARN the
/// one form reads.
fn parses_but_names_nothing() -> Vec<(&'static str, String)> {
    vec![
        (
            "the shortest value the form admits",
            "arn:a:b:::c".to_string(),
        ),
        (
            "a partition-global ARN, whose Region and account fields are empty",
            "arn:aws:s3:::tangerine-bucket".to_string(),
        ),
        (
            "a resource field carrying further colons",
            format!("arn:aws:logs:{REGION}:{ACCOUNT}:log-group:/aws/nothing:*"),
        ),
        (
            "another vendor's ARN in this account",
            format!("arn:aws:sqs:{REGION}:{ACCOUNT}:tangerine-queue"),
        ),
        (
            "a connector ARN of this service nothing was created under",
            format!("arn:aws:pca-connector-scep:{REGION}:{ACCOUNT}:connector/{UUID}"),
        ),
        (
            "a challenge ARN of this service nothing was created under",
            format!(
                "arn:aws:pca-connector-scep:{REGION}:{ACCOUNT}:connector/{UUID}/challenge/{OTHER_UUID}"
            ),
        ),
    ]
}

/// A connector that DOES exist, carrying `tags`, so every row is answered beside live state
/// rather than out of an empty store.
async fn live_connector(router: &MultiServiceRouter, tags: Value) -> String {
    let created = harness::call(
        router,
        REGION,
        "POST",
        "/connectors",
        Some(json!({ "CertificateAuthorityArn": CA_ARN, "Tags": tags })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "expected 202 from CreateConnector, got {} / {:?}",
        created.status, created.body
    );
    created.text("ConnectorArn")
}

/// Assert `answer` is the shared refusal class `code` / `status` / `message` state, under the
/// single lower-case `message` member that class's shape declares.
fn assert_shared_class(answer: &Answer, status: u16, code: &str, message: &str, case: &str) {
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (status, code),
        "case {case:?}: expected the shared class's {status} {code}, got {} / {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(message),
        "case {case:?}: expected the shared class's sentence {message:?}, got {:?}",
        answer.body
    );
}

#[tokio::test]
async fn an_unreadable_resource_arn_is_the_shared_bad_request_class() {
    let (router, engine) = new_router();
    let connector = live_connector(&router, json!({ "keep": "me" })).await;
    harness::release_pending_if_owed(&engine, &connector);

    for (case, arn) in not_an_arn() {
        for (operation, answer) in answers(&router, &arn).await {
            assert_shared_class(
                &answer,
                TAG_BAD_REQUEST_STATUS,
                TAG_BAD_REQUEST_ERROR_CODE,
                TAG_BAD_REQUEST_MESSAGE,
                &format!("{case} on {operation}"),
            );
        }
    }

    let listed = list_tags(&router, &connector).await;
    assert_eq!(
        listed.body["Tags"],
        json!({ "keep": "me" }),
        "a refused call must leave the stored tags alone, got {} / {:?}",
        listed.status,
        listed.body
    );
}

#[tokio::test]
async fn a_readable_arn_naming_nothing_is_the_shared_not_found_class() {
    let (router, engine) = new_router();
    let connector = live_connector(&router, json!({ "keep": "me" })).await;
    harness::release_pending_if_owed(&engine, &connector);

    for (case, arn) in parses_but_names_nothing() {
        for (operation, answer) in answers(&router, &arn).await {
            assert_shared_class(
                &answer,
                TAG_NOT_FOUND_STATUS,
                TAG_NOT_FOUND_ERROR_CODE,
                TAG_NOT_FOUND_MESSAGE,
                &format!("{case} on {operation}"),
            );
        }
    }
}

#[tokio::test]
async fn the_tag_ceiling_is_this_services_sentence_over_the_shared_bad_request_class() {
    let (router, engine) = new_router();
    let connector = live_connector(&router, json!({ "keep": "me" })).await;
    harness::release_pending_if_owed(&engine, &connector);

    // One call carrying more entries than a resource may ever hold.
    let one_call_over: Value = (0..=MAX_TAGS_PER_RESOURCE)
        .map(|index| (format!("sent-{index:03}"), json!(format!("value-{index}"))))
        .collect();
    let refused = tag_resource(&router, &connector, one_call_over).await;
    assert_shared_class(
        &refused,
        TAG_BAD_REQUEST_STATUS,
        TAG_BAD_REQUEST_ERROR_CODE,
        scep::state::TAG_LIMIT_EXCEEDED_MESSAGE,
        "one call carrying more entries than the ceiling",
    );

    // The resource filled exactly to the ceiling — the create left one entry on it — is
    // accepted, and the entry after that is the same refusal.
    let fills_it: Value = (0..MAX_TAGS_PER_RESOURCE - 1)
        .map(|index| (format!("key-{index:03}"), json!(format!("value-{index}"))))
        .collect();
    let accepted = tag_resource(&router, &connector, fills_it).await;
    assert_eq!(
        accepted.status, 204,
        "expected the write that fills the resource to the ceiling to be accepted, got {} / {:?}",
        accepted.status, accepted.body
    );
    let refused = tag_resource(&router, &connector, json!({ "one-too-many": "x" })).await;
    assert_shared_class(
        &refused,
        TAG_BAD_REQUEST_STATUS,
        TAG_BAD_REQUEST_ERROR_CODE,
        scep::state::TAG_LIMIT_EXCEEDED_MESSAGE,
        "the entry that takes a filled resource over the ceiling",
    );

    // Neither refusal landed anything: the resource carries exactly the ceiling it was filled
    // to, and none of the keys a refused call sent.
    let listed = list_tags(&router, &connector).await;
    assert_eq!(
        listed.tags().len(),
        MAX_TAGS_PER_RESOURCE,
        "a refused write lands nothing, so the resource still carries what was accepted, got \
         {:?}",
        listed.body
    );
    for key in ["one-too-many", "sent-000"] {
        assert!(
            listed.tags().get(key).is_none(),
            "a refused write lands nothing, so {key:?} must not be stored, got {:?}",
            listed.body
        );
    }
}
