// SPDX-License-Identifier: CC0-1.0

//! What a call on an object's TAG SET does when the address resolves to a DELETE MARKER.
//!
//! The rule under test: **the version an object-level call addresses is the one its
//! `versionId` names, or the key's CURRENT version when it names none — so a call behind a
//! delete marker resolves to that marker and is refused for the METHOD, not answered as a key
//! that holds nothing.** "A `DELETE` request without a version ID creates a delete marker",
//! which then IS the current version of the key (Amazon S3 User Guide, *Working with delete
//! markers*), and a delete marker is no object: it carries no tag set to report, to replace or
//! to remove. The refusal is the 405 `MethodNotAllowed` every object-level call addressed at a
//! marker answers, with the two headers that name the marker it resolved to — the same answer
//! the same call gets when it names that marker's version id itself.
//!
//! The rows span what the rule generalises over: the three operations of the tag-set plane
//! (`GetObjectTagging`, `PutObjectTagging`, `DeleteObjectTagging`, so a read, a write and a
//! removal), the shape of the key (a flat name and one under a prefix), and how the request
//! addresses the version (by the marker's own id, and by naming none at all).
//!
//! The negative control is the version BEHIND the marker: addressed by its own id, each of the
//! same calls is served, so what earns the 405 is the marker the address resolved to rather
//! than the key.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour — status, code, message and the two delete-marker headers.

use service_com_amazonaws_s3_amazons3::state::{
    METHOD_NOT_ALLOWED_CODE, METHOD_NOT_ALLOWED_MESSAGE, METHOD_NOT_ALLOWED_STATUS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::bucket_tagging::{tag, tagging_payload};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_versioning::{delete_object, set_versioning};

/// The bytes of the object version the marker is laid over.
const BODY: &[u8] = b"a-tagged-version-behind-a-marker";

/// One call on the tag-set plane: the operation, the method it is bound to (which is what its
/// `MethodNotAllowed` document reports), the body it carries and the status its own model
/// states for a call that IS served — the negative control below pins that one.
struct Call {
    operation: &'static str,
    method: &'static str,
    body: String,
    served: u16,
}

/// The three operations of the plane, each as the model binds it.
fn calls() -> Vec<Call> {
    vec![
        Call {
            operation: "GetObjectTagging",
            method: "GET",
            body: String::new(),
            served: 200,
        },
        Call {
            operation: "PutObjectTagging",
            method: "PUT",
            body: tagging_payload(&[tag("owner", "platform")]),
            served: 200,
        },
        Call {
            operation: "DeleteObjectTagging",
            method: "DELETE",
            body: String::new(),
            served: 204,
        },
    ]
}

/// The call `call` addressed to `key`, with `query` after the `?tagging` selector.
async fn tagging_call(
    router: &MultiServiceRouter,
    bucket_name: &str,
    key: &str,
    call: &Call,
    query: &str,
) -> Answer {
    send(
        router,
        call.method,
        &format!("/{bucket_name}/{key}?tagging{query}"),
        &[],
        &call.body,
    )
    .await
}

/// RULE: every tag-set call behind a delete marker is the marker's 405, whether it names the
/// marker's version id or no version at all.
#[tokio::test]
async fn a_tag_set_call_behind_a_delete_marker_is_refused_for_the_method() {
    let router = router();
    let bucket_name = "tagging-behind-a-marker";
    bucket(&router, bucket_name).await;
    set_versioning(&router, bucket_name, "Enabled").await;

    for key in ["marked.csv", "deep/marked.csv"] {
        let written = put_object(&router, bucket_name, key, BODY, &[]).await;
        assert_eq!(
            written.status,
            200,
            "the version the marker hides must be written first, got {} with body {:?}",
            written.status,
            text(&written)
        );
        let version = written
            .header("x-amz-version-id")
            .expect("a write to a versioning-enabled bucket reports the version it minted");
        let deleted = delete_object(&router, bucket_name, key, "").await;
        assert_eq!(
            deleted.status,
            204,
            "the delete must lay a marker over {key:?}, got {} with body {:?}",
            deleted.status,
            text(&deleted)
        );
        let marker = deleted
            .header("x-amz-version-id")
            .expect("the delete that laid the marker reports the marker's version");

        for call in calls() {
            // The two ways a request addresses that marker: by its own version id, and by
            // naming no version at all, which resolves to the key's current version.
            for (addressed, query) in [
                ("the marker's own version id", format!("&versionId={marker}")),
                ("no version at all", String::new()),
            ] {
                let case = format!("{} at {key:?} by {addressed}", call.operation);
                let answer = tagging_call(&router, bucket_name, key, &call, &query).await;
                assert_eq!(
                    (
                        answer.status,
                        answer.error_code(),
                        answer.error_message()
                    ),
                    (
                        METHOD_NOT_ALLOWED_STATUS,
                        METHOD_NOT_ALLOWED_CODE.to_string(),
                        METHOD_NOT_ALLOWED_MESSAGE.to_string()
                    ),
                    "case {case:?}: expected the marker's published 405, got {:?} with body \
                     {:?}",
                    (
                        answer.status,
                        answer.error_code(),
                        answer.error_message()
                    ),
                    text(&answer)
                );
                assert_eq!(
                    answer.header("x-amz-delete-marker").as_deref(),
                    Some("true"),
                    "case {case:?}: the refusal must flag the delete marker, got {:?}",
                    answer.header("x-amz-delete-marker")
                );
                assert_eq!(
                    answer.header("x-amz-version-id").as_deref(),
                    Some(marker.as_str()),
                    "case {case:?}: the refusal must name the marker it resolved to, got {:?}",
                    answer.header("x-amz-version-id")
                );
                assert_eq!(
                    answer.element("Method").as_deref(),
                    Some(call.method),
                    "case {case:?}: the document must name the method it refused, got body {:?}",
                    text(&answer)
                );
            }

            // The negative control: the version BEHIND the marker is still addressable by its
            // own id, so the same call is SERVED there — with the status its own model states
            // — and reports no marker.
            let case = format!("{} at the version behind the marker of {key:?}", call.operation);
            let served = tagging_call(
                &router,
                bucket_name,
                key,
                &call,
                &format!("&versionId={version}"),
            )
            .await;
            assert_eq!(
                served.status, call.served,
                "case {case:?}: a call on the stored version must be served with HTTP {}, got \
                 {} with body {:?}",
                call.served,
                served.status,
                text(&served)
            );
            assert_eq!(
                served.header("x-amz-delete-marker"),
                None,
                "case {case:?}: an answer about a stored version reports no delete marker, got \
                 {:?}",
                served.header("x-amz-delete-marker")
            );
        }
    }
}
