// SPDX-License-Identifier: CC0-1.0

//! Which LOGIN a transaction of this API belongs to, driven end to end against the services
//! that own the cluster, the secret and the key it is sealed under (the `Cloud` harness of
//! `tests/all/call_preconditions.rs`).
//!
//! RULE: a transaction is opened on a resource AND with a login — the user name and the
//! password the secret carries — and it is that pair every later call's `transactionId` is
//! resolved against. So a call authenticating as ANOTHER login has no transaction of that
//! id to run in or to end: HTTP 404 `TransactionNotFoundException` with "The transaction id
//! " and the id the request quoted, and nothing of the call is carried out; while a call
//! carrying the SAME credentials in another secret ends it, because the login and not the
//! secret's ARN is what the transaction is the transaction of.
//!
//! What the rows span: which operation quotes the id (all four that take one), which of the
//! logins opened the transaction and which presented it, and whether the cluster's own
//! managed secret is the opener or the stranger. Beside them, the two neighbours of the
//! class: a secret that is not a login at all is still the SECRET refusal (that leg is
//! decided first), and an id this cluster holds no record for is still answered for a
//! transaction that is not running, because nothing is known about the login of a
//! transaction nobody holds.

use serde_json::{json, Value};

use crate::call_preconditions::{error_code, message, Cloud, DATABASE, MASTER_USER};
use crate::sql_data_api::a_sibling_id;

/// The engine every cluster below runs.
const POSTGRESQL: &str = "aurora-postgresql";

/// The password `Cloud::create_secret` writes into a secret, so a suite can hold another
/// secret to the same login.
const SHARED_PASSWORD: &str = "ThePassw0rd!";

/// AWS's sentence for a `transactionId` that names no transaction of the call presenting
/// it, written out here so a change of wording in the service's own helper fails this
/// suite. The id the REQUEST quoted is its only variable part.
fn expected_not_found(transaction_id: &str) -> String {
    format!("The transaction id {transaction_id} wasn't found")
}

/// Every operation that quotes a `transactionId`, by the path it is bound to and the
/// members that make a call of it with `secret_arn` as the credential. `row` is the id the
/// two writing operations carry, so what a refused call did NOT write is visible after it.
fn calls_quoting_an_id(
    resource_arn: &str,
    secret_arn: &str,
    transaction_id: &str,
    row: i64,
) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "ExecuteStatement",
            "/Execute",
            json!({
                "resourceArn": resource_arn,
                "secretArn": secret_arn,
                "sql": format!("INSERT INTO entries (id) VALUES ({row})"),
                "transactionId": transaction_id,
            }),
        ),
        (
            "BatchExecuteStatement",
            "/BatchExecute",
            json!({
                "resourceArn": resource_arn,
                "secretArn": secret_arn,
                "sql": "INSERT INTO entries (id) VALUES (:id)",
                "parameterSets": [[{"name": "id", "value": {"longValue": row + 1}}]],
                "transactionId": transaction_id,
            }),
        ),
        (
            "CommitTransaction",
            "/CommitTransaction",
            json!({
                "resourceArn": resource_arn,
                "secretArn": secret_arn,
                "transactionId": transaction_id,
            }),
        ),
        (
            "RollbackTransaction",
            "/RollbackTransaction",
            json!({
                "resourceArn": resource_arn,
                "secretArn": secret_arn,
                "transactionId": transaction_id,
            }),
        ),
    ]
}

/// Open a transaction with `secret_arn` and answer its id.
async fn opened_with(cloud: &Cloud, resource_arn: &str, secret_arn: &str, case: &str) -> String {
    let (status, opened) = cloud
        .call(
            "/BeginTransaction",
            json!({
                "resourceArn": resource_arn,
                "secretArn": secret_arn,
                "database": DATABASE,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: BeginTransaction must be served, got {status} with {opened}"
    );
    opened["transactionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: an opened transaction reports its id: {opened}"))
        .to_string()
}

/// The ids a `SELECT` answers, run as `body` says.
async fn selected_ids(cloud: &Cloud, body: Value, case: &str) -> Vec<i64> {
    let (status, answered) = cloud.execute(body).await;
    assert_eq!(
        status, 200,
        "case {case}: the SELECT must be served, got {status} with {answered}"
    );
    answered["records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|record| record[0]["longValue"].as_i64())
        .collect()
}

/// RULE: every operation that quotes a `transactionId` resolves it against the LOGIN the
/// call authenticates as, so a stranger login is answered HTTP 404
/// `TransactionNotFoundException` with "The transaction id <id> wasn't found" and performs
/// nothing — whichever of the logins opened the transaction.
#[tokio::test]
async fn a_transaction_belongs_to_the_login_that_opened_it() {
    let cloud = Cloud::new();
    let (cluster, managed) = cloud
        .create_cluster_running("login-scoped-transactions", POSTGRESQL, true)
        .await;
    // Two more credentials of the cluster's own master user, each in a secret of its own
    // and each a DIFFERENT login from the managed secret's, whose password the control
    // plane keeps.
    let own = cloud.create_secret("scoped-login-one", MASTER_USER).await;
    let another = cloud
        .create_secret_holding(
            "scoped-login-two",
            &json!({"username": MASTER_USER, "password": "An0ther-Pw!"}).to_string(),
        )
        .await;
    cloud
        .run(json!({
            "resourceArn": cluster,
            "secretArn": managed,
            "database": DATABASE,
            "sql": "CREATE TABLE entries (id BIGINT PRIMARY KEY)",
        }))
        .await;

    // Each row: which login opened the transaction, which presented its id, and the row
    // the transaction writes — so what the refused calls did NOT do is visible afterwards.
    let pairings = [
        (
            "the cluster's managed login opened it, a login of its own presented it",
            &managed,
            &own,
            1_i64,
        ),
        (
            "a login of its own opened it, the cluster's managed login presented it",
            &own,
            &managed,
            2,
        ),
        (
            "one login opened it, another password of the same user presented it",
            &own,
            &another,
            3,
        ),
    ];

    for (case, opener, stranger, row) in pairings {
        let transaction = opened_with(&cloud, &cluster, opener, case).await;
        let (status, inserted) = cloud
            .execute(json!({
                "resourceArn": cluster,
                "secretArn": opener,
                "sql": format!("INSERT INTO entries (id) VALUES ({row})"),
                "transactionId": transaction,
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {case}: the transaction's own insert must be served, got {status} with \
             {inserted}"
        );

        for (operation, path, body) in
            calls_quoting_an_id(&cluster, stranger, &transaction, 100 + row * 10)
        {
            let (status, answered) = cloud.call(path, body).await;
            assert_eq!(
                (status, error_code(&answered), message(&answered)),
                (
                    404,
                    "TransactionNotFoundException",
                    expected_not_found(&transaction).as_str()
                ),
                "case {case} on {operation}: expected the 404 naming the id the request \
                 quoted, got {status} with {answered}"
            );
        }

        // Not one of those calls reached the transaction: it is still open to the login
        // that opened it, it still reads its own write — a transaction reads at READ
        // COMMITTED, so what it sees is everything committed on the database alongside
        // that write and nothing a refused call carried — and its commit is still served.
        let inside = selected_ids(
            &cloud,
            json!({
                "resourceArn": cluster,
                "secretArn": opener,
                "sql": "SELECT id FROM entries ORDER BY id",
                "transactionId": transaction,
            }),
            case,
        )
        .await;
        let expected_inside: Vec<i64> = (1..=row).collect();
        assert_eq!(
            inside, expected_inside,
            "case {case}: the open transaction still holds its own write and what is \
             committed, got {inside:?}"
        );
        let (status, committed) = cloud
            .call(
                "/CommitTransaction",
                json!({
                    "resourceArn": cluster,
                    "secretArn": opener,
                    "transactionId": transaction,
                }),
            )
            .await;
        assert_eq!(
            (status, committed["transactionStatus"].as_str()),
            (200, Some("Transaction Committed")),
            "case {case}: the opening login still commits the transaction, got {status} \
             with {committed}"
        );
    }

    // Every transaction above committed exactly its own row, and none of the refused calls
    // wrote one of theirs.
    let committed = selected_ids(
        &cloud,
        json!({
            "resourceArn": cluster,
            "secretArn": managed,
            "database": DATABASE,
            "sql": "SELECT id FROM entries ORDER BY id",
        }),
        "after the commits",
    )
    .await;
    assert_eq!(
        committed,
        vec![1, 2, 3],
        "case after the commits: expected each transaction's own row and nothing a refused \
         call carried, got {committed:?}"
    );
}

/// RULE's other half: what the transaction belongs to is the LOGIN and not the secret's
/// ARN, so ANOTHER secret holding the same user name and password runs in that transaction
/// and ends it.
#[tokio::test]
async fn the_same_credentials_in_another_secret_are_the_same_transaction() {
    let cloud = Cloud::new();
    let (cluster, managed) = cloud
        .create_cluster_running("login-scoped-by-credentials", POSTGRESQL, true)
        .await;
    // Two secrets, one login: the same user name and the same password in both.
    let held = json!({"username": MASTER_USER, "password": SHARED_PASSWORD}).to_string();
    let opener = cloud.create_secret_holding("one-login-first", &held).await;
    let twin = cloud.create_secret_holding("one-login-second", &held).await;
    assert_ne!(
        opener, twin,
        "setup: the two secrets must be two secrets, both are {opener}"
    );
    cloud
        .run(json!({
            "resourceArn": cluster,
            "secretArn": managed,
            "database": DATABASE,
            "sql": "CREATE TABLE entries (id BIGINT PRIMARY KEY)",
        }))
        .await;

    let transaction = opened_with(&cloud, &cluster, &opener, "the shared login").await;
    // The twin secret's calls are this transaction's: its statement runs inside it and its
    // commit ends it.
    let (status, inserted) = cloud
        .execute(json!({
            "resourceArn": cluster,
            "secretArn": twin,
            "sql": "INSERT INTO entries (id) VALUES (11)",
            "transactionId": transaction,
        }))
        .await;
    assert_eq!(
        status, 200,
        "case a statement from the twin secret: expected it served inside the \
         transaction, got {status} with {inserted}"
    );
    let (status, committed) = cloud
        .call(
            "/CommitTransaction",
            json!({
                "resourceArn": cluster,
                "secretArn": twin,
                "transactionId": transaction,
            }),
        )
        .await;
    assert_eq!(
        (status, committed["transactionStatus"].as_str()),
        (200, Some("Transaction Committed")),
        "case the commit from the twin secret: expected the transaction committed, got \
         {status} with {committed}"
    );
    let ids = selected_ids(
        &cloud,
        json!({
            "resourceArn": cluster,
            "secretArn": managed,
            "database": DATABASE,
            "sql": "SELECT id FROM entries ORDER BY id",
        }),
        "after the twin's commit",
    )
    .await;
    assert_eq!(
        ids,
        vec![11],
        "case after the twin's commit: expected the row the transaction wrote, got {ids:?}"
    );
}

/// RULE's two neighbours, which it must not swallow: the SECRET is resolved before the
/// transaction, so a secret that is not a login at all is the secret refusal even for a
/// live id; and an id this cluster holds NO record for is answered for a transaction that
/// is not running, because nothing is known about which login opened a transaction nobody
/// holds.
#[tokio::test]
async fn the_secret_refusal_and_the_unknown_id_keep_their_own_classes() {
    let cloud = Cloud::new();
    let (cluster, managed) = cloud
        .create_cluster_running("login-scope-neighbours", POSTGRESQL, true)
        .await;
    let transaction = opened_with(&cloud, &cluster, &managed, "the open transaction").await;

    // A secret that is not a database login: refused as the SECRET it is, not as a
    // transaction of another login, whichever shape of that fault it carries.
    for (case, name, held, sentence) in [
        (
            "a secret holding no password",
            "scope-no-password",
            json!({"username": MASTER_USER}).to_string(),
            "The secret retrieved is missing the username or password.",
        ),
        (
            "a secret that is not JSON",
            "scope-not-json",
            format!("{MASTER_USER}:{SHARED_PASSWORD}"),
            "The secret retrieved isn't valid JSON.",
        ),
    ] {
        let unusable = cloud.create_secret_holding(name, &held).await;
        for (operation, path, body) in calls_quoting_an_id(&cluster, &unusable, &transaction, 21) {
            let (status, answered) = cloud.call(path, body).await;
            assert_eq!(
                (status, error_code(&answered), message(&answered)),
                (400, "InvalidSecretException", sentence),
                "case {case} on {operation}: expected the secret refusal, got {status} with \
                 {answered}"
            );
        }
    }

    // An id of the form this cluster issues that it holds no record for: the stranger
    // login says nothing about it, so the answer is the one a transaction that is not
    // running gets.
    let never_opened = a_sibling_id(&transaction);
    let stranger = cloud.create_secret("scope-stranger", MASTER_USER).await;
    for (operation, path, body) in calls_quoting_an_id(&cluster, &stranger, &never_opened, 31) {
        let (status, answered) = cloud.call(path, body).await;
        assert_eq!(
            (status, error_code(&answered), message(&answered)),
            (
                404,
                "TransactionNotFoundException",
                service_com_amazonaws_rdsdata_rdsdataservice::state::TRANSACTION_NOT_RUNNING_MESSAGE
            ),
            "case an id this cluster never issued on {operation}: expected the termination \
             sentence, got {status} with {answered}"
        );
    }

    // And the transaction every refusal above named is still open: its own login commits
    // it.
    let (status, committed) = cloud
        .call(
            "/CommitTransaction",
            json!({
                "resourceArn": cluster,
                "secretArn": managed,
                "transactionId": transaction,
            }),
        )
        .await;
    assert_eq!(
        (status, committed["transactionStatus"].as_str()),
        (200, Some("Transaction Committed")),
        "case the commit after the refusals: expected the transaction still open, got \
         {status} with {committed}"
    );
}
