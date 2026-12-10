// SPDX-License-Identifier: CC0-1.0

//! WHEN a cluster-minting call judges the refusals it can decide without a socket.
//!
//! The rule these suites assert: **a mint call decides every refusal that follows from the
//! request and the stored records alone BEFORE it opens the new cluster's data-plane
//! socket, so such a request is answered its own refusal — the quota, the taken name, a
//! malformed member, the snapshot that is not there, or the retry's recorded answer —
//! whether or not this emulator can open a socket at all.** A refusal judged only after
//! the socket is a different refusal on an engine that binds none: the request is answered
//! the server failure a cluster with no endpoint is owed instead of the 400/402/409 its own
//! class carries.
//!
//! Each row below is driven on a runtime that has NO IO driver, which is the engine this
//! service already words `InternalServerException` for (`DATA_PLANE_UNAVAILABLE` in
//! `src/state.rs`): no listener can be bound on it, so the ORDER of the two judgements is
//! what the answer reveals. The rows differ along what the rule generalises over — which
//! mint path is asked (`CreateCluster`, `RestoreClusterFromSnapshot`), which refusal class
//! the request is owed (400, 402, 404, 409, and the 200 a retry replays), the spelling and
//! case of the name asked for, and whether the refusal is about the request or about the
//! store — and the last row of each table is the positive control: a call that really must
//! mint a cluster still answers the server failure there, which is what proves the runtime
//! binds nothing.
//!
//! The request harness is the one `all/error_type_header_form.rs` already exports to its
//! sibling suites (`emulator`, `answer`, `label`, `error_code`, `minimal_create`), so only
//! the no-socket driver below is this suite's own.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_type_header_form::{answer, emulator, error_code, label, minimal_create};

/// How many clusters this service holds at most. Source: `MAX_CLUSTERS` in `src/state.rs`,
/// the constant `state::ensure_cluster_capacity` judges against.
const MAX_CLUSTERS: usize = 100;

/// The fixed sentence a create answers when a cluster already holds the requested name.
const CLUSTER_NAME_HELD: &str = "A cluster already exists with given name";

/// The fixed sentence every reader of this service answers for a snapshot ARN it holds
/// nothing under.
const SNAPSHOT_NOT_FOUND: &str = "Unable to find the snapshot";

/// The sentence a cluster-minting call answers when no data-plane socket could be opened.
/// Source: `DATA_PLANE_UNAVAILABLE` in `src/state.rs`.
const DATA_PLANE_UNAVAILABLE: &str =
    "The elastic cluster's connection endpoint could not be opened.";

/// The sentence the cluster quota is stated in. Everything but the quota itself is fixed
/// text.
fn quota_sentence() -> String {
    format!(
        "The maximum number of elastic clusters ({MAX_CLUSTERS}) has been reached; delete one \
         before creating another"
    )
}

/// Send one request on a runtime that can bind NO socket: a current-thread runtime built
/// without an IO driver, which is the "emulator driven on a runtime that binds none" this
/// service words its data-plane failure for.
///
/// It runs on a thread of its own because the suite's own runtime does bind sockets — the
/// fixtures are real clusters with real endpoints — and one thread drives one runtime.
fn call_where_nothing_can_be_bound(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .build()
                    .expect("a current-thread runtime with no IO driver");
                let (status, _, parsed) = runtime.block_on(answer(router, method, path, body));
                (status, parsed)
            })
            .join()
            .expect("the request must be answered, not panic the thread it ran on")
    })
}

/// `POST /cluster` with a `clientToken`, which is what an SDK retry reuses.
fn create_with_token(name: &str, token: &str) -> Value {
    let mut body = minimal_create(name);
    body.as_object_mut()
        .expect("an object body")
        .insert("clientToken".to_string(), json!(token));
    body
}

/// Create a cluster that must succeed, returning its `Cluster`.
async fn create_ok(router: &MultiServiceRouter, case: &str, body: Value) -> Value {
    let (status, _, response) = answer(router, "POST", "/cluster", Some(body)).await;
    assert_eq!(
        status, 200,
        "fixture {case:?}: the cluster must be created, got {status} with {response}"
    );
    response["cluster"].clone()
}

/// Snapshot `cluster_arn` under `name`, which must succeed, returning the snapshot's ARN.
async fn create_snapshot(router: &MultiServiceRouter, cluster_arn: &str, name: &str) -> String {
    let (status, _, response) = answer(
        router,
        "POST",
        "/cluster-snapshot",
        Some(json!({"clusterArn": cluster_arn, "snapshotName": name})),
    )
    .await;
    assert_eq!(
        status, 200,
        "fixture {name:?}: the snapshot must be created, got {status} with {response}"
    );
    response["snapshot"]["snapshotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("fixture {name:?}: no snapshotArn in {response}"))
        .to_string()
}

/// The path `RestoreClusterFromSnapshot` is addressed at.
fn restore_path(snapshot_arn: &str) -> String {
    format!("/cluster-snapshot/{}/restore", label(snapshot_arn))
}

/// How many clusters this service holds, walking every page of `ListClusters`.
async fn cluster_count(router: &MultiServiceRouter, case: &str) -> usize {
    let mut total = 0usize;
    let mut cursor: Option<String> = None;
    loop {
        let path = match &cursor {
            Some(token) => format!("/clusters?maxResults=100&nextToken={}", label(token)),
            None => "/clusters?maxResults=100".to_string(),
        };
        let (status, _, response) = answer(router, "GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListClusters must answer 200, got {status} with {response}"
        );
        total += response["clusters"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: ListClusters must carry `clusters`, got {response}")
            })
            .len();
        match response.get("nextToken").and_then(Value::as_str) {
            Some(token) => cursor = Some(token.to_string()),
            None => return total,
        }
    }
}

/// One row: a request issued where no socket can be opened, and the answer its own class
/// owes it.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    status: u16,
    code: &'static str,
    message: String,
}

/// Check one row's answer.
fn assert_row(row: &Row, status: u16, response: &Value) {
    let case = row.case;
    assert_eq!(
        status, row.status,
        "case {case:?}: expected HTTP {}, got {status} with {response}",
        row.status
    );
    assert_eq!(
        error_code(response),
        row.code,
        "case {case:?}: expected a {}, got {response}",
        row.code
    );
    assert_eq!(
        response["message"].as_str(),
        Some(row.message.as_str()),
        "case {case:?}: expected the message {:?}, got {response}",
        row.message
    );
}

#[tokio::test]
async fn refusals_decidable_from_the_request_and_the_store_keep_their_class_with_no_socket() {
    let router = emulator();

    // The fixtures are real clusters with real endpoints, created on this suite's own
    // runtime, which does bind sockets.
    let held = create_ok(
        &router,
        "the cluster holding the name",
        create_with_token("held-name", "served-token"),
    )
    .await;
    let held_arn = held["clusterArn"]
        .as_str()
        .expect("the created cluster carries its ARN")
        .to_string();
    let snapshot_arn = create_snapshot(&router, &held_arn, "held-name-snap").await;
    let absent_snapshot_arn = format!("{snapshot_arn}-nothing-under-this");
    let before = cluster_count(&router, "the fixtures").await;

    let rows = vec![
        Row {
            case: "a create under a name a cluster already holds",
            method: "POST",
            path: "/cluster".to_string(),
            body: Some(minimal_create("held-name")),
            status: 409,
            code: "ConflictException",
            message: CLUSTER_NAME_HELD.to_string(),
        },
        Row {
            // A cluster name is stored lowercased, so another spelling asks for the same
            // name and meets the same refusal.
            case: "a create under that name in another case",
            method: "POST",
            path: "/cluster".to_string(),
            body: Some(minimal_create("HELD-Name")),
            status: 409,
            code: "ConflictException",
            message: CLUSTER_NAME_HELD.to_string(),
        },
        Row {
            // "The first character must be a letter" —
            // `CreateClusterInput$clusterName`. A refusal about the request alone.
            case: "a create whose name is outside the documented form",
            method: "POST",
            path: "/cluster".to_string(),
            body: Some(minimal_create("9starts-with-a-digit")),
            status: 400,
            code: "ValidationException",
            message: "Invalid cluster name - 9starts-with-a-digit.".to_string(),
        },
        Row {
            // The sibling mint path: a restore under a taken name is request validation,
            // and states both names it compared.
            case: "a restore under a name a cluster already holds",
            method: "POST",
            path: restore_path(&snapshot_arn),
            body: Some(json!({"clusterName": "HELD-Name"})),
            status: 400,
            code: "ValidationException",
            message: "Invalid cluster name: Cluster names are case-insensitive and cannot be \
                      the same as name as an existing cluster. Cluster name HELD-Name is not \
                      valid because cluster held-name exists."
                .to_string(),
        },
        Row {
            case: "a restore naming a snapshot this service does not hold",
            method: "POST",
            path: restore_path(&absent_snapshot_arn),
            body: Some(json!({"clusterName": "restored-from-nothing"})),
            status: 404,
            code: "ResourceNotFoundException",
            message: SNAPSHOT_NOT_FOUND.to_string(),
        },
        Row {
            // The positive control: a create that really must mint a cluster has nowhere
            // to publish an endpoint, so it — and only it — is the server failure.
            case: "a create that must mint a cluster",
            method: "POST",
            path: "/cluster".to_string(),
            body: Some(minimal_create("needs-a-socket")),
            status: 500,
            code: "InternalServerException",
            message: DATA_PLANE_UNAVAILABLE.to_string(),
        },
    ];

    for row in &rows {
        let (status, response) =
            call_where_nothing_can_be_bound(&router, row.method, &row.path, row.body.clone());
        assert_row(row, status, &response);
    }

    // The retry of a create this service already served is answered from the ledger, so it
    // costs no socket either: the cluster the first call minted comes back unchanged.
    let case = "a retry of a create this service has served";
    let (status, replayed) = call_where_nothing_can_be_bound(
        &router,
        "POST",
        "/cluster",
        Some(create_with_token("held-name", "served-token")),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: a retry must be answered the cluster its first call minted, got \
         {status} with {replayed}"
    );
    assert_eq!(
        replayed["cluster"]["clusterArn"].as_str(),
        Some(held_arn.as_str()),
        "case {case:?}: the retry must answer the cluster that token minted, got {replayed}"
    );

    // None of the rows minted anything, and the fixture cluster still reads back under its
    // own name through the implemented reader.
    let case = "after the refusals";
    let after = cluster_count(&router, case).await;
    assert_eq!(
        after, before,
        "case {case:?}: a refused mint call must leave the cluster count where it was, got \
         {after} instead of {before}"
    );
    let (status, _, stored) =
        answer(&router, "GET", &format!("/cluster/{}", label(&held_arn)), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture cluster must still read back, got {status} with {stored}"
    );
    assert_eq!(
        stored["cluster"]["clusterName"].as_str(),
        Some("held-name"),
        "case {case:?}: the fixture cluster must still hold its name, got {stored}"
    );
}

#[tokio::test]
async fn the_cluster_quota_is_answered_with_no_socket_through_either_mint_path() {
    let router = emulator();

    // The store is filled to the quota through the create path itself, so the count the cap
    // bounds is the count real records make up.
    let first = create_ok(
        &router,
        "the snapshot source",
        minimal_create("quota-source"),
    )
    .await;
    let source_arn = first["clusterArn"]
        .as_str()
        .expect("the created cluster carries its ARN")
        .to_string();
    let snapshot_arn = create_snapshot(&router, &source_arn, "quota-source-snap").await;
    for index in 0..MAX_CLUSTERS - 1 {
        create_ok(
            &router,
            "filling the store to the quota",
            minimal_create(&format!("quota-fill{index}")),
        )
        .await;
    }
    let at_the_quota = cluster_count(&router, "at the quota").await;
    assert_eq!(
        at_the_quota, MAX_CLUSTERS,
        "the fixture must leave the store exactly at the quota, got {at_the_quota}"
    );

    // Past the cap, both mint paths state the quota — on a runtime that can bind nothing,
    // because neither of them needs a socket to know the store is full.
    let rows = vec![
        Row {
            case: "a create arriving past the cluster quota",
            method: "POST",
            path: "/cluster".to_string(),
            body: Some(minimal_create("quota-past-create")),
            status: 402,
            code: "ServiceQuotaExceededException",
            message: quota_sentence(),
        },
        Row {
            case: "a restore arriving past the cluster quota",
            method: "POST",
            path: restore_path(&snapshot_arn),
            body: Some(json!({"clusterName": "quota-past-restore"})),
            status: 402,
            code: "ServiceQuotaExceededException",
            message: quota_sentence(),
        },
    ];
    for row in &rows {
        let (status, response) =
            call_where_nothing_can_be_bound(&router, row.method, &row.path, row.body.clone());
        assert_row(row, status, &response);
    }

    // A freed slot is the other side of the rule: with room for one cluster again, the
    // create is no longer the quota refusal — on this runtime it is the server failure a
    // cluster with no endpoint is owed, which is what says the quota answer above was the
    // ordering and not the socket.
    let case = "one slot freed";
    let (status, _, deleted) = answer(
        &router,
        "DELETE",
        &format!("/cluster/{}", label(&source_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the cleanup delete must answer 200, got {status} with {deleted}"
    );
    let (status, response) = call_where_nothing_can_be_bound(
        &router,
        "POST",
        "/cluster",
        Some(minimal_create("quota-freed-slot")),
    );
    assert_eq!(
        status, 500,
        "case {case:?}: with a slot free the create is no longer the quota refusal, got \
         {status} with {response}"
    );
    assert_eq!(
        response["message"].as_str(),
        Some(DATA_PLANE_UNAVAILABLE),
        "case {case:?}: it must be the data-plane failure, got {response}"
    );
    assert_eq!(
        cluster_count(&router, case).await,
        MAX_CLUSTERS - 1,
        "case {case:?}: a refused create must mint nothing"
    );
}
