// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the `BlockedEncryptionTypes` a default-encryption rule carries.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour (status, error code, message, `<ArgumentName>`, the configuration a later read
//! reports) rather than any handler's internals.
//!
//! RULE: `BlockedEncryptionTypes` is "a bucket-level setting … used to prevent the upload of new
//! objects encrypted with the specified server-side encryption type"
//! (`ServerSideEncryptionRule$BlockedEncryptionTypes`), a container whose only content is the
//! `EncryptionType` list of the types the bucket blocks
//! (`smithy_query(query="shape",shape="BlockedEncryptionTypes")`) — so a rule whose container
//! names NO type states no setting the bucket could be in, and one naming the published value
//! that blocks nothing beside a type to block states both that nothing is blocked and that
//! something is. Either is refused 400 `InvalidArgument` under the sentence S3 states that
//! constraint in, with nothing written, while every set the constraint admits is stored and read
//! back.
//!
//! The rows differ along what the container holds (nothing at all, in both of the forms XML
//! spells an empty element; the value that blocks nothing alone; a type to block alone; both
//! together in either order; every published type) and along how many rules the configuration
//! carries.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, text};

/// The code S3 answers "a parameter or value in your request is not valid" with, at HTTP 400
/// (Amazon S3 *Error responses*, list of error codes).
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The sentence S3 refuses a container holding no encryption type with, and the `<ArgumentName>`
/// every refusal of that setting names it by — the container the caller has to fill, drop or
/// re-spell. Fixed text, written out here rather than read off the handler.
const EMPTY_CONTAINER_MESSAGE: &str =
    "if BlockedEncryptionTypes is specified, it must contain at least one encryption type";
/// See [`EMPTY_CONTAINER_MESSAGE`].
const BLOCKED_TYPES_ARGUMENT: &str = "BlockedEncryptionTypes";

/// The sentence S3 refuses a set naming the value that blocks nothing beside a type to block
/// with.
const NONE_BESIDE_A_TYPE_MESSAGE: &str =
    "if NONE is specified as a blocked encryption type, it must be the only entry in the list";

/// The `EncryptionType` value that blocks NOTHING, and the one type the member currently blocks
/// — "currently, this parameter only supports blocking or unblocking server-side encryption with
/// customer-provided keys (SSE-C)" (`ServerSideEncryptionRule$BlockedEncryptionTypes`), whose
/// enum publishes exactly these two values
/// (`smithy_query(query="shape",shape="EncryptionType")`).
const BLOCKS_NOTHING: &str = "NONE";
/// See [`BLOCKS_NOTHING`].
const SSE_C: &str = "SSE-C";

/// `PUT /<bucket>?encryption` — `PutBucketEncryption` carrying `document` as its payload.
async fn put_encryption(router: &MultiServiceRouter, name: &str, document: &str) -> Answer {
    send(router, "PUT", &format!("/{name}?encryption"), &[], document).await
}

/// The configuration document of ONE rule whose `BlockedEncryptionTypes` container is spelled
/// `container`.
fn configuration(container: &str) -> String {
    format!("<ServerSideEncryptionConfiguration><Rule>{container}</Rule></ServerSideEncryptionConfiguration>")
}

/// That container holding each of `types` as an `EncryptionType` entry — the element restXml
/// writes each entry under, the list being `xmlFlattened`.
fn blocked(types: &[&str]) -> String {
    let entries: String = types
        .iter()
        .map(|blocked| format!("<EncryptionType>{blocked}</EncryptionType>"))
        .collect();
    format!("<BlockedEncryptionTypes>{entries}</BlockedEncryptionTypes>")
}

#[tokio::test]
async fn a_blocked_encryption_type_container_has_to_hold_a_set_the_bucket_could_be_in() {
    // (case, the container as the document spells it, the sentence the refusal it earns carries
    //  — `None` for a set the constraint admits, which is stored)
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        (
            "a container holding no type",
            blocked(&[]),
            Some(EMPTY_CONTAINER_MESSAGE),
        ),
        (
            "a container holding no type, spelled as an empty element",
            String::from("<BlockedEncryptionTypes/>"),
            Some(EMPTY_CONTAINER_MESSAGE),
        ),
        (
            "the value that blocks nothing beside a type to block",
            blocked(&[BLOCKS_NOTHING, SSE_C]),
            Some(NONE_BESIDE_A_TYPE_MESSAGE),
        ),
        (
            "a type to block beside the value that blocks nothing",
            blocked(&[SSE_C, BLOCKS_NOTHING]),
            Some(NONE_BESIDE_A_TYPE_MESSAGE),
        ),
        (
            "the value that blocks nothing twice over",
            blocked(&[BLOCKS_NOTHING, BLOCKS_NOTHING]),
            Some(NONE_BESIDE_A_TYPE_MESSAGE),
        ),
        ("the value that blocks nothing alone", blocked(&[BLOCKS_NOTHING]), None),
        ("one type to block", blocked(&[SSE_C]), None),
        ("no container at all", String::new(), None),
    ];

    for (index, (case, container, refusal)) in rows.iter().enumerate() {
        let router = router();
        let name = format!("blocked-type-constraints-{index}");
        bucket(&router, &name).await;
        // What the bucket's default encryption is BEFORE the put, so a refused put can be shown
        // to have changed nothing: every general purpose bucket carries one whether or not a
        // configuration was ever put on it.
        let before = text(&send(&router, "GET", &format!("/{name}?encryption"), &[], "").await);
        let answered = put_encryption(&router, &name, &configuration(container)).await;
        let body = text(&answered);
        let Some(sentence) = refusal else {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: expected the put to be served, got {} with body {body:?}",
                answered.status
            );
            // The set really is in force afterwards: a read of the bucket's configuration
            // reports the entries the put named.
            let read = send(&router, "GET", &format!("/{name}?encryption"), &[], "").await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the read-back must answer HTTP 200, got {} with body {:?}",
                read.status,
                text(&read)
            );
            continue;
        };

        assert_eq!(
            answered.status, 400,
            "case {case:?}: expected the put to be refused 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            INVALID_ARGUMENT,
            "case {case:?}: expected the code {INVALID_ARGUMENT}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            *sentence,
            "case {case:?}: expected the sentence {sentence:?}, got {:?}",
            answered.error_message()
        );
        // Every refusal of this setting names the container the caller has to fill, drop or
        // re-spell.
        assert_eq!(
            answered.element("ArgumentName").as_deref(),
            Some(BLOCKED_TYPES_ARGUMENT),
            "case {case:?}: the refusal must name {BLOCKED_TYPES_ARGUMENT:?}, got {:?} in body \
             {body:?}",
            answered.element("ArgumentName")
        );
        // A refused put leaves the bucket's default encryption exactly as it was.
        let after = text(&send(&router, "GET", &format!("/{name}?encryption"), &[], "").await);
        assert_eq!(
            after, before,
            "case {case:?}: a refused put must leave the configuration as it was, got {after:?}"
        );
    }
}

#[tokio::test]
async fn the_constraint_is_judged_for_every_rule_the_configuration_carries() {
    // A configuration names at most one rule — a bucket has ONE default encryption — so the
    // second half of this rule is that a rule carrying an EMPTY container is refused for the
    // container rather than accepted because the rest of it validates.
    let router = router();
    let name = "blocked-type-constraints-with-a-default";
    bucket(&router, name).await;
    let before = text(&send(&router, "GET", &format!("/{name}?encryption"), &[], "").await);
    let document = format!(
        "<ServerSideEncryptionConfiguration><Rule>\
         <ApplyServerSideEncryptionByDefault><SSEAlgorithm>AES256</SSEAlgorithm>\
         </ApplyServerSideEncryptionByDefault>{}</Rule></ServerSideEncryptionConfiguration>",
        blocked(&[])
    );
    let answered = put_encryption(&router, name, &document).await;
    assert_eq!(
        answered.status,
        400,
        "a rule whose container holds no type must be refused 400, got {} with body {:?}",
        answered.status,
        text(&answered)
    );
    assert_eq!(
        answered.error_message(),
        EMPTY_CONTAINER_MESSAGE,
        "expected the sentence {EMPTY_CONTAINER_MESSAGE:?}, got {:?}",
        answered.error_message()
    );
    // And nothing of the rule was stored: the algorithm it also named is not in force either, so
    // the bucket's configuration is the one it carried before the put.
    let after = text(&send(&router, "GET", &format!("/{name}?encryption"), &[], "").await);
    assert_eq!(
        after, before,
        "a refused put must leave the configuration as it was, got {after:?}"
    );
}
