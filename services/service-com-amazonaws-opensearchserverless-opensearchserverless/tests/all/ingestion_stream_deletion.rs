// SPDX-License-Identifier: CC0-1.0

//! Deleting an ingestion stream that is already on its way out, and the name such a stream
//! still holds — end to end over the wire.
//!
//! Every case drives the real request path through [`crate::collection_lifecycle::call`] —
//! `MultiServiceRouter::dispatch` with `POST /`, `X-Amz-Target:
//! OpenSearchServerless.<Operation>` and an `awsJson1_0` body — so the boundary validator,
//! the protocol codec and the handler all take part, exactly as they do for an SDK client.
//!
//! The rules under test:
//!
//! 1. `DeleteIngestionStream` is `@idempotent`, and the deletion it accepts ends in a status
//!    the stream's own `IngestionStreamStatus` declares (`DELETING`, then the terminal
//!    `DELETED`): a delete of a stream whose deletion was already accepted asks for nothing
//!    that is not already under way, so it answers that stream's stored deletion —
//!    `{collectionId, ingestionStreamId, ingestionStreamName, status}` — rather than
//!    conflicting, whichever `clientToken` it carries or none at all. A genuine state
//!    conflict — a delete of a stream that is still being created — is still refused.
//! 2. a create whose `ingestionStreamName` is already held is refused as a conflict naming
//!    the requested name and the caller's account.
//!
//! The rows span what rule 1 generalises over: the `clientToken` (the one the accepted
//! delete carried, a fresh one, and none), and both statuses an accepted deletion stands in
//! (`DELETING` and the terminal `DELETED`). Nothing here sleeps for a status or asserts how
//! long a step took: each wait looks again until the condition holds or a generous deadline
//! passes.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::collection_lifecycle::{call, emulator, text, CLIENT_ERROR};
use crate::ingestion_resources::{active_collection, get_stream, role_arn, stream_source};

/// The account every resource this emulator mints belongs to
/// (`engine::emulator_account_id`), which the create's refusal names.
const ACCOUNT: &str = "000000000000";

/// `IngestionStreamStatus` members this suite reads
/// (`smithy_query(query="shape", shape="IngestionStreamStatus")` -> `values`).
const CREATING: &str = "CREATING";
const ACTIVE: &str = "ACTIVE";
const DELETING: &str = "DELETING";
const DELETED: &str = "DELETED";

/// How many times a read looks again for a step the clock owes, and how long one look
/// waits: generous for the few hundred milliseconds such a step is owed in, while one look
/// is short so a step that has fallen due is seen at once.
const SETTLE_ATTEMPTS: usize = 400;
const SETTLE_PAUSE: Duration = Duration::from_millis(25);

/// The create request for the stream `name` of `collection`.
fn create_request(collection: &str, name: &str) -> Value {
    json!({
        "collectionId": collection,
        "ingestionStreamName": name,
        "indexName": "orders",
        "roleArn": role_arn(),
        "source": stream_source(
            &format!("{name}-queue"),
            &[json!({ "bucket": format!("{name}-bucket") })],
        ),
    })
}

/// Create the stream `name` in `collection` and poll until it reports `ACTIVE` — the status
/// a delete is accepted from — answering its minted id.
async fn active_stream(router: &MultiServiceRouter, collection: &str, name: &str) -> String {
    let (status, code, answer) =
        call(router, "CreateIngestionStream", create_request(collection, name)).await;
    assert_eq!(
        status, 200,
        "setup CreateIngestionStream({name}): expected 200, got {status} {code} with {answer}"
    );
    let id = text(&answer, "ingestionStreamDetail.ingestionStreamId");
    for _ in 0..SETTLE_ATTEMPTS {
        let (status, code, answer) = get_stream(router, collection, &id).await;
        assert_eq!(
            status, 200,
            "setup GetIngestionStream({id}): expected 200, got {status} {code} with {answer}"
        );
        if text(&answer, "ingestionStreamDetail.status") == ACTIVE {
            return id;
        }
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
    panic!("setup: the stream {name} never reached {ACTIVE}");
}

/// The identity and status a delete answer carries.
fn deletion(answer: &Value) -> (String, String, String, String) {
    (
        text(answer, "collectionId"),
        text(answer, "ingestionStreamId"),
        text(answer, "ingestionStreamName"),
        text(answer, "status"),
    )
}

// ---------------------------------------------------------------------------
// Rule 1: a delete of a stream whose deletion was already accepted answers that deletion.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn deleting_a_stream_whose_deletion_was_accepted_answers_that_same_deletion() {
    let router = emulator();
    let collection = active_collection(&router, "stream-delete-again").await;
    let name = "deleted-again-stream";
    let id = active_stream(&router, &collection, name).await;

    let token = "the-accepted-deletes-token";
    let (status, code, answer) = call(
        &router,
        "DeleteIngestionStream",
        json!({ "collectionId": &collection, "ingestionStreamId": &id, "clientToken": token }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the accepted delete: expected 200, got {status} {code} with {answer}"
    );
    assert_eq!(
        deletion(&answer),
        (
            collection.clone(),
            id.clone(),
            name.to_string(),
            DELETING.to_string()
        ),
        "case the accepted delete: expected the stream's identity in {DELETING}, got {answer}"
    );

    // Each row is another delete of the same stream, differing in the `clientToken` it
    // carries: the one the accepted delete carried, a fresh one, and none at all. None of
    // them is a conflict, and each answers the stream's stored deletion.
    let rows: Vec<(&str, Value)> = vec![
        (
            "the clientToken the accepted delete carried",
            json!({ "clientToken": token }),
        ),
        (
            "a clientToken nothing has spent",
            json!({ "clientToken": "a-fresh-client-token" }),
        ),
        ("no clientToken at all", json!({})),
    ];
    for (case, extra) in &rows {
        let mut request = extra.clone();
        request["collectionId"] = json!(&collection);
        request["ingestionStreamId"] = json!(&id);
        let (status, code, answer) = call(&router, "DeleteIngestionStream", request).await;
        assert_eq!(
            status, 200,
            "case {case}: expected the delete of a stream already being deleted to be answered, \
             got {status} {code} with {answer}"
        );
        let (answered_collection, answered_id, answered_name, answered_status) = deletion(&answer);
        assert_eq!(
            (answered_collection, answered_id, answered_name),
            (collection.clone(), id.clone(), name.to_string()),
            "case {case}: expected the deleted stream's identity, got {answer}"
        );
        assert!(
            [DELETING, DELETED].contains(&answered_status.as_str()),
            "case {case}: expected the status of an accepted deletion, got {answered_status:?} in \
             {answer}"
        );
    }

    // The clock carries the deletion on with nobody calling: the stream reaches the terminal
    // `DELETED` its status enum declares, and every repeat of the delete answers that same
    // deletion — never a conflict.
    let mut deleted = false;
    for _ in 0..SETTLE_ATTEMPTS {
        let (status, code, answer) = call(
            &router,
            "DeleteIngestionStream",
            json!({ "collectionId": &collection, "ingestionStreamId": &id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case the repeated delete: expected the stored deletion, got {status} {code} with \
             {answer}"
        );
        let (answered_collection, answered_id, answered_name, answered_status) = deletion(&answer);
        assert_eq!(
            (answered_collection, answered_id, answered_name),
            (collection.clone(), id.clone(), name.to_string()),
            "case the repeated delete: expected the deleted stream's identity, got {answer}"
        );
        if answered_status == DELETED {
            deleted = true;
            break;
        }
        assert_eq!(
            answered_status, DELETING,
            "case the repeated delete: expected the status of an accepted deletion, got {answer}"
        );
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
    assert!(
        deleted,
        "case the repeated delete: expected the clock to carry the accepted deletion to {DELETED}"
    );

    // The read agrees with what the delete answers, so the deletion is the stream's own
    // state and not something the delete made up.
    let (status, code, answer) = get_stream(&router, &collection, &id).await;
    assert_eq!(
        status, 200,
        "case the read of the deleted stream: expected 200, got {status} {code} with {answer}"
    );
    assert_eq!(
        text(&answer, "ingestionStreamDetail.status"),
        DELETED,
        "case the read of the deleted stream: expected {DELETED}, got {answer}"
    );
}

// ---------------------------------------------------------------------------
// Rule 1, the other side: a status that genuinely rules a delete out is still a conflict.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn deleting_a_stream_that_is_still_being_created_is_a_conflict() {
    let router = emulator();
    let collection = active_collection(&router, "stream-delete-creating").await;

    let (status, code, answer) = call(
        &router,
        "CreateIngestionStream",
        create_request(&collection, "creating-stream"),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected the stream accepted, got {status} {code} with {answer}"
    );
    let id = text(&answer, "ingestionStreamDetail.ingestionStreamId");
    assert_eq!(
        text(&answer, "ingestionStreamDetail.status"),
        CREATING,
        "setup: expected the create to report {CREATING}, got {answer}"
    );

    let (status, code, answer) = call(
        &router,
        "DeleteIngestionStream",
        json!({ "collectionId": &collection, "ingestionStreamId": &id }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (CLIENT_ERROR, "ConflictException"),
        "case the delete of a stream still being created: expected {CLIENT_ERROR} \
         ConflictException, got {status} {code} with {answer}"
    );
    assert_eq!(
        text(&answer, "message"),
        format!(
            "Ingestion stream with ID {id} cannot be deleted because it is in {CREATING} status, \
             not ACTIVE, CREATE_FAILED, or DELETE_FAILED"
        ),
        "case the delete of a stream still being created: expected the status precondition's \
         refusal, got {answer}"
    );
}

// ---------------------------------------------------------------------------
// Rule 2: the name a stream holds, and how a create that asks for it again is refused.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_create_under_a_held_stream_name_is_refused_naming_the_name_and_the_account() {
    let router = emulator();
    let collection = active_collection(&router, "stream-held-names").await;
    let name = "held-stream-name";
    let id = active_stream(&router, &collection, name).await;

    // (case, the create the second call makes) — the name alone decides the conflict, so
    // rows that differ in everything else are refused the same way.
    let rows: Vec<(&str, Value)> = vec![
        ("the identical request", create_request(&collection, name)),
        ("another index and another source", {
            let mut request = create_request(&collection, "other-stream");
            request["ingestionStreamName"] = json!(name);
            request["indexName"] = json!("invoices");
            request
        }),
    ];
    for (case, request) in rows {
        let (status, code, answer) = call(&router, "CreateIngestionStream", request).await;
        assert_eq!(
            (status, code.as_str()),
            (CLIENT_ERROR, "ConflictException"),
            "case {case}: expected {CLIENT_ERROR} ConflictException, got {status} {code} with \
             {answer}"
        );
        assert_eq!(
            text(&answer, "message"),
            format!("An ingestion named '{name}' already exists in account '{ACCOUNT}'."),
            "case {case}: expected the refusal AWS words for a name already held, got {answer}"
        );
    }

    // A stream on its way out, and one already out, still hold their name: the record is
    // what holds it, so the same create is refused the same way in either status.
    let (status, code, answer) = call(
        &router,
        "DeleteIngestionStream",
        json!({ "collectionId": &collection, "ingestionStreamId": &id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected the delete accepted, got {status} {code} with {answer}"
    );
    let (status, code, answer) = call(
        &router,
        "CreateIngestionStream",
        create_request(&collection, name),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (CLIENT_ERROR, "ConflictException"),
        "case the name of a stream on its way out: expected {CLIENT_ERROR} ConflictException, got \
         {status} {code} with {answer}"
    );
    assert_eq!(
        text(&answer, "message"),
        format!("An ingestion named '{name}' already exists in account '{ACCOUNT}'."),
        "case the name of a stream on its way out: expected the refusal AWS words for a name \
         already held, got {answer}"
    );

    // The rest of the deletion is owed by the clock, so this looks again until the stream
    // reads the terminal `DELETED` or a generous deadline passes.
    for attempt in 0..SETTLE_ATTEMPTS {
        let (status, code, answer) = get_stream(&router, &collection, &id).await;
        assert_eq!(
            status, 200,
            "case the deleted stream: expected 200, got {status} {code} with {answer}"
        );
        if text(&answer, "ingestionStreamDetail.status") == DELETED {
            break;
        }
        assert!(
            attempt + 1 < SETTLE_ATTEMPTS,
            "case the deleted stream: expected the clock to carry the deletion to {DELETED}"
        );
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
    let (status, code, answer) = call(
        &router,
        "CreateIngestionStream",
        create_request(&collection, name),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (CLIENT_ERROR, "ConflictException"),
        "case the name of a deleted stream: expected {CLIENT_ERROR} ConflictException, got \
         {status} {code} with {answer}"
    );
    assert_eq!(
        text(&answer, "message"),
        format!("An ingestion named '{name}' already exists in account '{ACCOUNT}'."),
        "case the name of a deleted stream: expected the refusal AWS words for a name already \
         held, got {answer}"
    );

    // Another name in the same collection is still free, so the refusal is about the name
    // and not about the collection.
    let (status, code, answer) = call(
        &router,
        "CreateIngestionStream",
        create_request(&collection, "free-stream-name"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a free name: expected the create accepted, got {status} {code} with {answer}"
    );
    assert_ne!(
        text(&answer, "ingestionStreamDetail.ingestionStreamId"),
        id,
        "case a free name: expected a stream of its own, got {answer}"
    );
}
