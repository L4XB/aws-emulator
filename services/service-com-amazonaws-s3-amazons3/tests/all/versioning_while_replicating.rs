// SPDX-License-Identifier: CC0-1.0

//! The versioning state of a bucket that carries a REPLICATION configuration.
//!
//! The rule under test: replication copies object VERSIONS, so a bucket replicates only while
//! its versioning is enabled (Amazon S3 User Guide, *Replication configuration*: the source and
//! the destination bucket must both have versioning enabled, which is also why
//! `PutBucketReplication` refuses a bucket whose versioning is not `Enabled`). A
//! `PutBucketVersioning` that would CHANGE the versioning state of a bucket carrying such a
//! configuration is therefore refused for the state that bucket is in — `InvalidBucketState`,
//! HTTP 409 — and the sentence names the configuration the caller has to delete first; a
//! request naming the state the bucket is already in changes nothing and is served.
//!
//! What the rule generalises over, and what the cases below therefore differ along: whether the
//! bucket carries a configuration at all, whether the request would change the state or name
//! the one in force, and whether the configuration was taken away again — the guard is read
//! from the bucket's own state, so taking the configuration off releases it.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns), so what is pinned is the wire behaviour.

use service_com_amazonaws_s3_amazons3::state::{
    INVALID_BUCKET_STATE_CODE, INVALID_BUCKET_STATE_STATUS, REPLICATION_VERSIONING_IMMUTABLE_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::text;

/// The `Role` the configuration names.
const ROLE: &str = "arn:aws:iam::000000000000:role/s3-replication-role";

/// The destination the rule replicates into.
const DESTINATION: &str = "versioning-guard-destination";

/// The versioning status a replicating bucket is in.
const ENABLED: &str = "Enabled";

/// The other status a bucket's versioning configuration may state.
const SUSPENDED: &str = "Suspended";

/// A bucket with versioning enabled, which both ends of a replication have to be in.
async fn versioned_bucket(router: &MultiServiceRouter, name: &str) {
    let created = send(router, "PUT", &format!("/{name}"), &[], "").await;
    assert_eq!(
        created.status, 200,
        "the bucket {name:?} must be created first, got {} with {:?}",
        created.status,
        text(&created)
    );
    let versioned = put_versioning(router, name, ENABLED).await;
    assert_eq!(
        versioned.status, 200,
        "versioning must be enabled on {name:?}, got {} with {:?}",
        versioned.status,
        text(&versioned)
    );
}

/// `PUT /<bucket>?versioning` — `PutBucketVersioning`.
async fn put_versioning(router: &MultiServiceRouter, bucket: &str, status: &str) -> Answer {
    send(
        router,
        "PUT",
        &format!("/{bucket}?versioning"),
        &[],
        &format!("<VersioningConfiguration><Status>{status}</Status></VersioningConfiguration>"),
    )
    .await
}

/// `GET /<bucket>?versioning` — `GetBucketVersioning`, as the body reports it.
async fn reported_versioning(router: &MultiServiceRouter, bucket: &str) -> String {
    let read = send(router, "GET", &format!("/{bucket}?versioning"), &[], "").await;
    assert_eq!(
        read.status, 200,
        "the versioning state of {bucket:?} must read back, got {} with {:?}",
        read.status,
        text(&read)
    );
    text(&read)
}

/// `PUT /<bucket>?replication` — `PutBucketReplication` with one rule covering every object.
async fn put_replication(router: &MultiServiceRouter, bucket: &str) -> Answer {
    let payload = format!(
        "<ReplicationConfiguration><Role>{ROLE}</Role>\
         <Rule><ID>everything</ID><Priority>1</Priority><Filter></Filter>\
         <Status>Enabled</Status>\
         <Destination><Bucket>arn:aws:s3:::{DESTINATION}</Bucket></Destination>\
         <DeleteMarkerReplication><Status>Disabled</Status></DeleteMarkerReplication>\
         </Rule></ReplicationConfiguration>"
    );
    send(
        router,
        "PUT",
        &format!("/{bucket}?replication"),
        &[],
        &payload,
    )
    .await
}

/// RULE: while a replication configuration is present, a versioning change is refused 409
/// `InvalidBucketState` and the state does not move; naming the state in force is served, and
/// taking the configuration away releases the guard.
#[tokio::test]
async fn a_replicating_bucket_keeps_its_versioning_state() {
    let router = router();
    versioned_bucket(&router, DESTINATION).await;
    let bucket = "versioning-guard-source";
    versioned_bucket(&router, bucket).await;

    let replicating = put_replication(&router, bucket).await;
    assert_eq!(
        replicating.status, 200,
        "the configuration must be recorded first, got {} with {:?}",
        replicating.status,
        text(&replicating)
    );

    // The change the guard is about.
    let refused = put_versioning(&router, bucket, SUSPENDED).await;
    let body = text(&refused);
    assert_eq!(
        (
            refused.status,
            refused.error_code(),
            refused.error_message()
        ),
        (
            INVALID_BUCKET_STATE_STATUS,
            INVALID_BUCKET_STATE_CODE.to_string(),
            REPLICATION_VERSIONING_IMMUTABLE_MESSAGE.to_string()
        ),
        "a versioning change on a replicating bucket must be refused \
         {INVALID_BUCKET_STATE_STATUS} {INVALID_BUCKET_STATE_CODE} \
         {REPLICATION_VERSIONING_IMMUTABLE_MESSAGE:?}, got {} with {body:?}",
        refused.status
    );
    let reported = reported_versioning(&router, bucket).await;
    assert!(
        reported.contains(&format!("<Status>{ENABLED}</Status>")),
        "the refused change must leave the bucket versioning-enabled, got {reported:?}"
    );

    // Naming the state the bucket is already in changes nothing, so it is served.
    let unchanged = put_versioning(&router, bucket, ENABLED).await;
    assert_eq!(
        unchanged.status, 200,
        "naming the state in force must be served, got {} with {:?}",
        unchanged.status,
        text(&unchanged)
    );

    // The guard is read from the bucket's own state: with the configuration gone, the same
    // request is served and the state moves.
    let deleted = send(
        &router,
        "DELETE",
        &format!("/{bucket}?replication"),
        &[],
        "",
    )
    .await;
    assert_eq!(
        deleted.status, 204,
        "the configuration must be deletable, got {} with {:?}",
        deleted.status,
        text(&deleted)
    );
    let suspended = put_versioning(&router, bucket, SUSPENDED).await;
    assert_eq!(
        suspended.status, 200,
        "with no configuration the change must be served, got {} with {:?}",
        suspended.status,
        text(&suspended)
    );
    let reported = reported_versioning(&router, bucket).await;
    assert!(
        reported.contains(&format!("<Status>{SUSPENDED}</Status>")),
        "the served change must move the bucket's versioning state, got {reported:?}"
    );
}

/// RULE: a bucket that carries NO replication configuration takes either versioning state —
/// the guard is the configuration's, not the operation's.
#[tokio::test]
async fn a_bucket_with_no_configuration_changes_its_versioning_state() {
    let router = router();
    let bucket = "versioning-guard-unreplicated";
    versioned_bucket(&router, bucket).await;
    for status in [SUSPENDED, ENABLED, SUSPENDED] {
        let answer = put_versioning(&router, bucket, status).await;
        assert_eq!(
            answer.status, 200,
            "case {status:?}: the change must be served, got {} with {:?}",
            answer.status,
            text(&answer)
        );
        let reported = reported_versioning(&router, bucket).await;
        assert!(
            reported.contains(&format!("<Status>{status}</Status>")),
            "case {status:?}: the state must be the one just put, got {reported:?}"
        );
    }
}
