// SPDX-License-Identifier: CC0-1.0

//! The precondition chain of the Data API's TRANSACTION-CONTROL calls, on the assembled
//! emulator.
//!
//! RULE: every RDS Data API call resolves the Secrets Manager secret `secretArn` names
//! before it touches the transaction, so a secret that is not a database login refuses the
//! call with HTTP 400 `InvalidSecretException` and PERFORMS NOTHING; and a transaction
//! belongs to the LOGIN it was opened with — the user name and password the secret carries
//! — so a call authenticating as another login finds no transaction of that id (HTTP 404
//! `TransactionNotFoundException`) and performs nothing either, while another secret
//! holding the SAME credentials ends it. The transaction stays open through every refusal.
//!
//! Only a cross-service suite can pin this: the secret lives in Secrets Manager, the cluster
//! in Amazon RDS and the transaction in the Data API, which is three services over one
//! engine as `core/router/src/lib.rs` mounts them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{element, form_encode};

/// Keep this at or above the stack the other whole-router suites build on.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// The master user the cluster is created with, and the password the secret carries — a test
/// credential, and the only place it appears.
const MASTER_USER: &str = "ledgerowner";
/// See [`MASTER_USER`].
const MASTER_PASSWORD: &str = "emu-Secret-91";

/// The database the cluster is created with.
const DATABASE: &str = "ledger";

/// How long a poll waits for a state the RDS control plane owes before giving up.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// What one call answered.
struct Answer {
    status: u16,
    body: String,
}

impl Answer {
    /// Assert the call was served, and hand back its body.
    fn served(self, case: &str) -> String {
        assert_eq!(
            self.status, 200,
            "case {case:?}: the call must be served, got HTTP {} with {}",
            self.status, self.body
        );
        self.body
    }

    /// The body as JSON.
    fn json(&self, case: &str) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|error| panic!("case {case:?}: JSON was expected, got {error}"))
    }
}

/// One call of `method` to the service `signing_name` at `path`, with `body`.
async fn dispatch(
    router: &MultiServiceRouter,
    signing_name: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: String,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            // The signature is never checked: this router runs with authentication off.
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
    }
}

/// One awsQuery call to Amazon RDS, as an SDK client sends one.
async fn rds(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> Answer {
    let mut body = format!("Action={action}&Version=2014-10-31");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    dispatch(
        router,
        "rds",
        "/",
        &[("content-type", "application/x-www-form-urlencoded")],
        body,
    )
    .await
}

/// One call to the cluster's Data API HTTP endpoint at `path`.
async fn data_api(router: &MultiServiceRouter, path: &str, call: &Value) -> Answer {
    dispatch(
        router,
        "rds-data",
        path,
        &[("content-type", "application/json")],
        call.to_string(),
    )
    .await
}

/// Create a secret holding `value` verbatim, answering its ARN.
async fn secret(router: &MultiServiceRouter, name: &str, value: &str) -> String {
    let minted = dispatch(
        router,
        "secretsmanager",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", "secretsmanager.CreateSecret"),
        ],
        json!({
            "Name": name,
            "ClientRequestToken": format!("0f2c7a16-9b3d-4e58-8a71-6c4d2f9e5b{:02x}", name.len()),
            "SecretString": value,
        })
        .to_string(),
    )
    .await
    .served(&format!("create the secret {name}"));
    let minted: Value = serde_json::from_str(&minted).expect("Secrets Manager answers JSON");
    minted["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("Secrets Manager reports the secret it minted: {minted}"))
        .to_string()
}

/// Create the cluster with its Data API HTTP endpoint on and a writer, and wait until the
/// control plane reports it `available`. Answers the cluster's ARN.
async fn provisioned(router: &MultiServiceRouter, identifier: &str) -> String {
    let created = rds(
        router,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", identifier),
            ("Engine", "aurora-postgresql"),
            ("MasterUsername", MASTER_USER),
            ("MasterUserPassword", MASTER_PASSWORD),
            ("DatabaseName", DATABASE),
            ("EnableHttpEndpoint", "true"),
        ],
    )
    .await
    .served("create the DB cluster");
    let cluster_arn = element(&created, "DBClusterArn");

    rds(
        router,
        "CreateDBInstance",
        &[
            ("DBInstanceIdentifier", &format!("{identifier}-writer")),
            ("DBClusterIdentifier", identifier),
            ("Engine", "aurora-postgresql"),
            ("DBInstanceClass", "db.serverless"),
        ],
    )
    .await
    .served("create the cluster's writer instance");

    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let described = rds(
            router,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", identifier)],
        )
        .await
        .served("describe the DB cluster");
        if element(&described, "Status") == "available" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the cluster must reach `available`, last answer was {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    cluster_arn
}

/// The ids committed in `entries`, read OUTSIDE any transaction.
async fn committed_ids(
    router: &MultiServiceRouter,
    cluster: &str,
    secret_arn: &str,
    case: &str,
) -> Vec<i64> {
    let answer = data_api(
        router,
        "/Execute",
        &json!({
            "resourceArn": cluster,
            "secretArn": secret_arn,
            "database": DATABASE,
            "sql": "SELECT id FROM entries ORDER BY id",
        }),
    )
    .await;
    let body = answer.json(case);
    answer.served(case);
    body["records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|record| {
            record
                .as_array()
                .and_then(|fields| fields.first())
                .and_then(|field| field.get("longValue"))
                .and_then(Value::as_i64)
        })
        .collect()
}

/// Every transaction-control call an unusable secret is refused on, each leaving the
/// transaction open.
#[test]
fn transaction_control_reads_its_secret_before_it_ends_a_transaction() {
    std::thread::Builder::new()
        .name("rds-data-transaction-control-preconditions".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime");
            runtime.block_on(async {
                let cluster = provisioned(&router, "ledger-precondition-cluster").await;
                let owner = secret(
                    &router,
                    "ledger-owner",
                    &json!({"username": MASTER_USER, "password": MASTER_PASSWORD}).to_string(),
                )
                .await;
                let nopw = secret(
                    &router,
                    "ledger-nopw",
                    &json!({"username": MASTER_USER}).to_string(),
                )
                .await;
                let not_json = secret(
                    &router,
                    "ledger-not-json",
                    &format!("{MASTER_USER}:{MASTER_PASSWORD}"),
                )
                .await;
                // A login document the cluster admits whose PASSWORD is not the
                // cluster's: another login, so no transaction of the one below is its.
                let stranger = secret(
                    &router,
                    "ledger-stranger",
                    &json!({"username": MASTER_USER, "password": "emu-Other-13"}).to_string(),
                )
                .await;
                // The cluster's own credentials in a SECOND secret: the same login, which
                // is what a transaction belongs to.
                let twin = secret(
                    &router,
                    "ledger-owner-twin",
                    &json!({"username": MASTER_USER, "password": MASTER_PASSWORD}).to_string(),
                )
                .await;

                data_api(
                    &router,
                    "/Execute",
                    &json!({
                        "resourceArn": cluster,
                        "secretArn": owner,
                        "database": DATABASE,
                        "sql": "CREATE TABLE entries (id BIGINT PRIMARY KEY)",
                    }),
                )
                .await
                .served("create the table");

                let opened = data_api(
                    &router,
                    "/BeginTransaction",
                    &json!({
                        "resourceArn": cluster,
                        "secretArn": owner,
                        "database": DATABASE,
                    }),
                )
                .await;
                let body = opened.json("open the transaction");
                opened.served("open the transaction");
                let transaction = body["transactionId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("BeginTransaction reports its id: {body}"))
                    .to_string();

                data_api(
                    &router,
                    "/Execute",
                    &json!({
                        "resourceArn": cluster,
                        "secretArn": owner,
                        "sql": "INSERT INTO entries (id) VALUES (7)",
                        "transactionId": transaction,
                    }),
                )
                .await
                .served("insert inside the transaction");

                // Each way the secret a transaction-control call carries keeps it from
                // ending the transaction: refused, and the transaction untouched.
                let not_found = format!("The transaction id {transaction} wasn't found");
                for (case, path, unusable, expected) in [
                    (
                        "a commit with a secret holding no password",
                        "/CommitTransaction",
                        nopw.as_str(),
                        (400, "The secret retrieved is missing the username or password."),
                    ),
                    (
                        "a commit with a secret that is not JSON",
                        "/CommitTransaction",
                        not_json.as_str(),
                        (400, "The secret retrieved isn't valid JSON."),
                    ),
                    (
                        "a commit with another password of the same user",
                        "/CommitTransaction",
                        stranger.as_str(),
                        (404, not_found.as_str()),
                    ),
                    (
                        "a rollback with a secret holding no password",
                        "/RollbackTransaction",
                        nopw.as_str(),
                        (400, "The secret retrieved is missing the username or password."),
                    ),
                    (
                        "a rollback with a secret that is not JSON",
                        "/RollbackTransaction",
                        not_json.as_str(),
                        (400, "The secret retrieved isn't valid JSON."),
                    ),
                    (
                        "a rollback with another password of the same user",
                        "/RollbackTransaction",
                        stranger.as_str(),
                        (404, not_found.as_str()),
                    ),
                ] {
                    let (expected_status, sentence) = expected;
                    let answer = data_api(
                        &router,
                        path,
                        &json!({
                            "resourceArn": cluster,
                            "secretArn": unusable,
                            "transactionId": transaction,
                        }),
                    )
                    .await;
                    let status = answer.status;
                    let body = answer.json(case);
                    assert_eq!(
                        status, expected_status,
                        "case {case:?}: expected the call refused with HTTP \
                         {expected_status}, got HTTP {status} with {body}"
                    );
                    assert_eq!(
                        body["message"].as_str(),
                        Some(sentence),
                        "case {case:?}: expected {sentence:?}, got {body}"
                    );
                    // The refusal performed nothing: the row the open transaction wrote is
                    // still invisible outside it.
                    let committed = committed_ids(&router, &cluster, &owner, case).await;
                    assert!(
                        committed.is_empty(),
                        "case {case:?}: a refused call applies nothing, got {committed:?}"
                    );
                }

                // The transaction survived every refusal, so the cluster's own credentials
                // still commit it — held by a SECOND secret, because what the transaction
                // belongs to is the login and not the ARN that carries it — and its row is
                // committed.
                let committed = data_api(
                    &router,
                    "/CommitTransaction",
                    &json!({
                        "resourceArn": cluster,
                        "secretArn": twin,
                        "transactionId": transaction,
                    }),
                )
                .await;
                let status = committed.status;
                let body = committed.json("the commit after the refusals");
                assert_eq!(
                    (status, body["transactionStatus"].as_str()),
                    (200, Some("Transaction Committed")),
                    "case the commit after the refusals: expected the transaction still \
                     open, got HTTP {status} with {body}"
                );
                let ids = committed_ids(&router, &cluster, &owner, "after the commit").await;
                assert_eq!(
                    ids,
                    vec![7],
                    "case after the commit: expected the transaction's own row, got {ids:?}"
                );
            });
        })
        .expect("the suite's thread starts")
        .join()
        .expect("the suite's thread finishes");
}
