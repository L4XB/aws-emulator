// SPDX-License-Identifier: CC0-1.0

//! Whether the CALLER may write a query's results where its submission resolved they go.
//!
//! The rule under test: Athena "stores query results and metadata information for each query
//! that runs in a query result location that you can specify", and that location is a bucket
//! of the caller's own account — so the object write that saves a query's results is made
//! with the CALLER's permissions and is decided by exactly the two documents Amazon S3 would
//! decide it by: the identity-based policies in force on the caller, and the destination
//! bucket's own policy. An explicit `Deny` in either refuses the write whatever any grant
//! says; otherwise the write needs an `Allow` in one of them. A write the policies in force
//! refuse is a write that does not happen, so the execution settles FAILED carrying Athena's
//! own sentence for the HALF that refused it — the location it could not write when the
//! caller's own permissions do not cover the write, and the url the write addressed followed by
//! the three remediation sentences when the destination's own policy denied the write Athena
//! made — and leaves no object behind, rather than
//! reporting a success whose results were never persisted.
//!
//! Athena and Amazon S3 are mounted on ONE shared engine and driven over the wire the
//! production front door uses, with the IAM store carrying each row's own principal, so each
//! row signs as the principal its policies are written for and what is asserted is what an
//! SDK client observes of both services.
//!
//! The suite is a table: the rows differ along where the decision comes from (the identity's
//! documents, the bucket's policy, both, neither), what the write itself CARRIES — the
//! server-side-encryption headers the resolved result configuration asks for, which a bucket
//! policy may be written over — and which way the decision goes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED,
};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket whose results the rows write, which carries no policy of its own.
const BUCKET: &str = "athena-write-results";

/// A bucket whose own policy GRANTS one principal the object write.
const GRANTING_BUCKET: &str = "athena-write-granted";

/// A bucket whose own policy DENIES the object write to everybody.
const DENYING_BUCKET: &str = "athena-write-denied";

/// A bucket whose own policy DENIES an object write that does not carry the
/// server-side-encryption header — the guardrail a bucket that mandates encryption carries.
const HEADER_BUCKET: &str = "athena-write-sse-header";

/// The prefix under each bucket a row's results land at.
const PREFIX: &str = "results";

/// The access key id of a caller neither STS nor IAM holds a record for, which is the
/// position the account's own published credential is in.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// The statement every row runs: one the catalog resolves nothing for, so what decides each
/// row is the result write alone.
const SQL: &str = "SELECT 1 AS n";

/// How long a poll waits for a started query to settle. Generous: what is asserted is the
/// state the execution reaches, never how fast the host reached it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll sleeps before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long the assumed-role sessions of the role table last: the shortest session
/// `AssumeRole` mints (`AssumeRole$DurationSeconds` is `range 900..43200`), which is
/// far longer than the table takes and so never expires under it.
const ROLE_SESSION_SECONDS: i32 = 900;

/// A SigV4 `Authorization` header naming `service` in its credential scope, signed with
/// `access_key_id` — which is what names the principal the request speaks for. Nothing is
/// verified: this harness turns request authentication off.
fn authorization(service: &str, access_key_id: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=not-verified"
    )
}

/// Athena and Amazon S3 mounted on ONE shared engine, the way the router mounts every
/// service.
fn emulator() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (engine, router)
}

/// One Athena call signed with `access_key_id`.
async fn athena_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = crate::harness::athena_request(access_key_id, operation, body);
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Amazon S3 request as the account, and its status and body as text.
async fn s3(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3", ACCOUNT_KEY_ID))
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The ARN of the IAM user `name`, as this account holds it.
fn user_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{}:user/{name}",
        engine::emulator_account_id()
    )
}

/// One principal under test: the key it signs with, the documents in force on it, the bucket
/// it writes its results into, and whether the write is permitted.
struct Writer {
    /// What the row is.
    case: &'static str,
    /// The access key id the row signs with.
    key: &'static str,
    /// The IAM user the key belongs to, or `None` for the account's own published
    /// credential, which the IAM store holds no record for.
    name: Option<&'static str>,
    /// The statements of the user's inline policy, beside the `athena:*` grant every row
    /// needs to submit at all.
    statements: Vec<Value>,
    /// The bucket the row's results go to.
    bucket: &'static str,
    /// The `EncryptionOption` the submission's result configuration names, or `None` for one
    /// that asks for no encryption of its own — which decides which encryption headers the
    /// result write carries, and so what a policy written over them makes of it.
    encryption: Option<&'static str>,
    /// Whether the policies in force permit the result write.
    permitted: bool,
    /// For a row the policies REFUSE: whether it is the CALLER's own permissions that do not
    /// cover the write, rather than the destination's own policy denying it — which is what
    /// decides how Athena words the failure.
    refused_by_caller: bool,
}

/// The `AthenaError$ErrorType` Athena publishes for a result write the permissions in force
/// refused: the class whose cause is a permission rather than the statement.
const ERROR_TYPE_RESULT_WRITE_DENIED: i64 = 1500;

/// A query's results are written with the CALLER's permissions: the identity-based documents
/// in force on it and the destination bucket's own policy decide the write, and a query whose
/// result object the caller may not write settles FAILED naming that object and leaves
/// nothing behind.
#[tokio::test]
async fn a_query_whose_result_object_the_caller_may_not_write_fails_and_saves_nothing() {
    let (engine, router) = emulator();
    for bucket in [BUCKET, GRANTING_BUCKET, DENYING_BUCKET, HEADER_BUCKET] {
        let (status, body) = s3(&router, "PUT", &format!("/{bucket}"), b"").await;
        assert!(
            (200..300).contains(&status),
            "setup: creating s3://{bucket} must succeed, got {status} with {body}"
        );
    }

    let writers: Vec<Writer> = vec![
        Writer {
            case: "the account's own published credential",
            key: ACCOUNT_KEY_ID,
            name: None,
            statements: Vec::new(),
            bucket: BUCKET,
            encryption: None,
            permitted: true,
            refused_by_caller: false,
        },
        Writer {
            case: "a principal allowed the object write",
            key: "AKIAEXAMPLEWRITEALLOWED",
            name: Some("results-allowed"),
            statements: vec![
                json!({ "Effect": "Allow", "Action": "s3:PutObject", "Resource": "*" }),
            ],
            bucket: BUCKET,
            encryption: None,
            permitted: true,
            refused_by_caller: false,
        },
        Writer {
            case: "a principal holding no object write at all",
            key: "AKIAEXAMPLEWRITENONE",
            name: Some("results-none"),
            statements: Vec::new(),
            bucket: BUCKET,
            encryption: None,
            permitted: false,
            refused_by_caller: true,
        },
        Writer {
            case: "a principal whose policy denies the object write explicitly",
            key: "AKIAEXAMPLEWRITEDENIED",
            name: Some("results-denied"),
            statements: vec![
                json!({ "Effect": "Allow", "Action": "s3:*", "Resource": "*" }),
                json!({ "Effect": "Deny", "Action": "s3:PutObject", "Resource": "*" }),
            ],
            bucket: BUCKET,
            encryption: None,
            permitted: false,
            refused_by_caller: true,
        },
        Writer {
            case: "a principal the destination bucket's own policy allows",
            key: "AKIAEXAMPLEWRITEGRANTED",
            name: Some("results-granted"),
            statements: Vec::new(),
            bucket: GRANTING_BUCKET,
            encryption: None,
            permitted: true,
            refused_by_caller: false,
        },
        Writer {
            case: "a destination bucket whose policy denies the write to everybody",
            key: "AKIAEXAMPLEWRITEBLOCKED",
            name: Some("results-blocked"),
            statements: vec![
                json!({ "Effect": "Allow", "Action": "s3:PutObject", "Resource": "*" }),
            ],
            bucket: DENYING_BUCKET,
            encryption: None,
            permitted: false,
            refused_by_caller: false,
        },
        // The destination that mandates encryption: the write Athena makes carries the
        // headers the resolved result configuration asks for, so the policy admits the
        // submission that asks for server-side encryption and refuses the one that does not.
        Writer {
            case: "a header-requiring destination and a submission asking for SSE_S3",
            key: "AKIAEXAMPLEWRITESEALED",
            name: Some("results-sealed"),
            statements: vec![
                json!({ "Effect": "Allow", "Action": "s3:PutObject", "Resource": "*" }),
            ],
            bucket: HEADER_BUCKET,
            encryption: Some("SSE_S3"),
            permitted: true,
            refused_by_caller: false,
        },
        Writer {
            case: "a header-requiring destination and a submission asking for no encryption",
            key: "AKIAEXAMPLEWRITEPLAIN",
            name: Some("results-plain"),
            statements: vec![
                json!({ "Effect": "Allow", "Action": "s3:PutObject", "Resource": "*" }),
            ],
            bucket: HEADER_BUCKET,
            encryption: None,
            permitted: false,
            refused_by_caller: false,
        },
    ];

    // Each row signs as its OWN principal, so one emulator carries every document under
    // test. The IAM records are written before any bucket policy is installed, because a
    // policy naming a principal is stored only for one this account holds.
    {
        let minted = ::aws_smithy_types::DateTime::from_secs(0);
        let store = iam::service_state(&*engine).expect("the IAM store");
        let mut store = store.lock();
        for writer in &writers {
            let Some(name) = writer.name else { continue };
            store.users.insert(
                iam::name_key(name),
                ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
                    path: "/".to_string(),
                    user_name: name.to_string(),
                    user_id: format!(
                        "AIDAEXAMPLE{}",
                        name.to_ascii_uppercase().replace('-', "")
                    ),
                    arn: user_arn(name),
                    create_date: minted,
                    password_last_used: None,
                    permissions_boundary: None,
                    tags: None,
                },
            );
            let mut statements = vec![
                json!({ "Effect": "Allow", "Action": "athena:*", "Resource": "*" }),
                // Athena verifies the results location with the CALLER's identity before it
                // accepts a submission, so every row holds that read — the permission AWS's
                // own Athena policy grants beside the service's own actions. What the rows
                // vary is the decision on the WRITE.
                json!({ "Effect": "Allow", "Action": "s3:GetBucketLocation", "Resource": "*" }),
            ];
            statements.extend(writer.statements.iter().cloned());
            store.user_inline_policies.insert(
                iam::name_key(name),
                BTreeMap::from([(
                    iam::name_key("inline"),
                    iam::InlinePolicy {
                        policy_name: "inline".to_string(),
                        policy_document: json!({
                            "Version": "2012-10-17",
                            "Statement": statements,
                        })
                        .to_string(),
                    },
                )]),
            );
            store.access_keys.insert(
                writer.key.to_string(),
                iam::AccessKeyRecord {
                    user_key: iam::name_key(name),
                    status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
                    create_date: minted,
                },
            );
        }
    }

    // The bucket whose policy GRANTS the write names the one principal it grants it to, and
    // the bucket whose policy DENIES it names every principal.
    for (bucket, document) in [
        (
            GRANTING_BUCKET,
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "AWS": user_arn("results-granted") },
                    "Action": "s3:PutObject",
                    "Resource": format!("arn:aws:s3:::{GRANTING_BUCKET}/*"),
                }],
            }),
        ),
        (
            DENYING_BUCKET,
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "s3:PutObject",
                    "Resource": format!("arn:aws:s3:::{DENYING_BUCKET}/*"),
                }],
            }),
        ),
        // The condition key is the one Amazon S3 publishes for the write's own
        // `x-amz-server-side-encryption` header, and the clause HOLDS exactly when the write
        // carries no such header.
        (
            HEADER_BUCKET,
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "s3:PutObject",
                    "Resource": format!("arn:aws:s3:::{HEADER_BUCKET}/*"),
                    "Condition": {
                        "Null": { "s3:x-amz-server-side-encryption": "true" },
                    },
                }],
            }),
        ),
    ] {
        let (status, body) = s3(
            &router,
            "PUT",
            &format!("/{bucket}?policy"),
            document.to_string().as_bytes(),
        )
        .await;
        assert!(
            (200..300).contains(&status),
            "setup: the policy of s3://{bucket} must be stored, got {status} with {body}"
        );
    }

    // Every row's query is started before any of them is read back, so the span a
    // completion is owed after elapses once for the whole table.
    let mut started: Vec<(&Writer, String)> = Vec::new();
    for writer in &writers {
        let mut result_configuration = json!({
            "OutputLocation": format!("s3://{}/{PREFIX}/", writer.bucket)
        });
        if let (Some(members), Some(option)) =
            (result_configuration.as_object_mut(), writer.encryption)
        {
            members.insert(
                "EncryptionConfiguration".to_string(),
                json!({ "EncryptionOption": option }),
            );
        }
        let (status, answer) = athena_as(
            &router,
            writer.key,
            "StartQueryExecution",
            &json!({
                "QueryString": SQL,
                "ResultConfiguration": result_configuration,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: StartQueryExecution must be accepted, got {status} with {answer}",
            writer.case
        );
        let id = answer["QueryExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {:?}: expected a query execution id, got {answer}", writer.case)
            })
            .to_string();
        started.push((writer, id));
    }

    for (writer, id) in &started {
        let case = writer.case;
        let object = format!("{PREFIX}/{id}.csv");
        let status = settled_status(&router, case, id).await;
        let state = status["State"].as_str().unwrap_or_default();
        let (served, body) =
            s3(&router, "GET", &format!("/{}/{object}", writer.bucket), b"").await;
        if writer.permitted {
            assert_eq!(
                state, QUERY_STATE_SUCCEEDED,
                "case {case:?}: a permitted write must leave the query successful, got {status}"
            );
            assert_eq!(
                served, 200,
                "case {case:?}: the result object s3://{}/{object} must be served, got {served} \
                 with {body}",
                writer.bucket
            );
            continue;
        }
        assert_eq!(
            state, QUERY_STATE_FAILED,
            "case {case:?}: a refused write must fail the query, got {status}"
        );
        let expected = if writer.refused_by_caller {
            // The CALLER's own permissions do not cover the write: Athena states the location
            // it could not write, and nothing about a destination that answered.
            format!(
                "Access denied when writing to location: s3://{}/{object}",
                writer.bucket
            )
        } else {
            // The DESTINATION denied the write Athena made: the lead-in, the url and the three
            // remediation sentences, because that answer tells the conditions apart for nobody.
            format!(
                "Access denied when writing output to url: s3://{}/{object} . Please ensure you \
                 are allowed to access the S3 bucket. If specifying an expected bucket owner, \
                 confirm the bucket is owned by the expected account. If you are encrypting \
                 query results with KMS key, please ensure you are allowed to access your KMS \
                 key",
                writer.bucket
            )
        };
        assert_eq!(
            status["StateChangeReason"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the reason {expected:?}, got {status}"
        );
        assert_eq!(
            status["AthenaError"]["ErrorMessage"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: the error carries that same reason, got {status}"
        );
        // The CLASS the refusal belongs to, which a client branches on instead of reading the
        // message: the caller's own category, of Athena's type for a permission the result
        // write needed and the caller does not hold.
        assert_eq!(
            (
                status["AthenaError"]["ErrorCategory"].as_i64(),
                status["AthenaError"]["ErrorType"].as_i64(),
            ),
            (Some(2), Some(ERROR_TYPE_RESULT_WRITE_DENIED)),
            "case {case:?}: expected the refused-write error class, got {status}"
        );
        assert_eq!(
            served, 404,
            "case {case:?}: a refused write leaves no object at s3://{}/{object}, got {served} \
             with {body}",
            writer.bucket
        );
    }
}

/// A destination whose OWN policy refuses the result write, and how that guardrail is
/// written: the principal its `Deny` names, and the condition the `Deny` holds under.
struct Destination {
    /// What the row is.
    case: &'static str,
    /// The bucket the row's policy is attached to.
    bucket: &'static str,
    /// The prefix the submission the policy REFUSES writes its results under.
    prefix: &'static str,
    /// The `Principal` element the `Deny` names.
    principal: Value,
    /// The `Condition` the `Deny` holds under.
    condition: Value,
}

/// The prefix the submission the policy ADMITS writes its results under, which is the
/// positive control of every row: the same statement, asking for the server-side encryption
/// the destination mandates.
const SEALED_PREFIX: &str = "sealed";

/// Athena's own sentence for a result write the DESTINATION denied: the lead-in, the url the
/// write addressed, and the three remediation sentences naming what the caller has to check —
/// because the denied write tells those conditions apart for nobody.
fn destination_denied_reason(uri: &str) -> String {
    format!(
        "Access denied when writing output to url: {uri} . Please ensure you are allowed to \
         access the S3 bucket. If specifying an expected bucket owner, confirm the bucket is \
         owned by the expected account. If you are encrypting query results with KMS key, \
         please ensure you are allowed to access your KMS key"
    )
}

/// A result write the DESTINATION's own policy denies settles the execution FAILED carrying
/// Athena's access-denied sentence for the url the write addressed, whichever way the bucket's
/// guardrail is spelled, while the submission the same policy admits still succeeds.
///
/// The rows differ along how the `Deny` names the principal — the account's root ARN as a bare
/// element, the bare account id under `AWS`, and a list naming the root — along the condition
/// form a bucket mandating encryption carries (the test for the header's PRESENCE and the
/// comparison against its VALUE), and along how deep the refused prefix is. Every row signs as
/// the account's own published credential, so nothing identity-based can decide it and the
/// destination is the only half that answers.
#[tokio::test]
async fn a_destination_denying_the_write_states_the_access_denied_url_sentence() {
    let (_engine, router) = emulator();
    let root = format!("arn:aws:iam::{}:root", engine::emulator_account_id());
    let no_header = json!({ "Null": { "s3:x-amz-server-side-encryption": "true" } });
    let not_the_algorithm =
        json!({ "StringNotEquals": { "s3:x-amz-server-side-encryption": "AES256" } });
    let rows = vec![
        Destination {
            case: "the account's root principal, by the header's presence",
            bucket: "athena-denied-root",
            prefix: "plain",
            principal: json!(root),
            condition: no_header.clone(),
        },
        Destination {
            case: "the bare account id, by the header's value",
            bucket: "athena-denied-account",
            prefix: "nested/deep",
            principal: json!({ "AWS": engine::emulator_account_id() }),
            condition: not_the_algorithm,
        },
        Destination {
            case: "a list naming the account's root principal, by the header's presence",
            bucket: "athena-denied-list",
            prefix: "ledger",
            principal: json!({ "AWS": [root] }),
            condition: no_header,
        },
    ];

    for row in &rows {
        let (status, body) = s3(&router, "PUT", &format!("/{}", row.bucket), b"").await;
        assert!(
            (200..300).contains(&status),
            "case {:?}: creating s3://{} must succeed, got {status} with {body}",
            row.case,
            row.bucket
        );
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Deny",
                "Principal": row.principal,
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{}/*", row.bucket),
                "Condition": row.condition,
            }],
        });
        let (status, body) = s3(
            &router,
            "PUT",
            &format!("/{}?policy", row.bucket),
            document.to_string().as_bytes(),
        )
        .await;
        assert!(
            (200..300).contains(&status),
            "case {:?}: the policy of s3://{} must be stored, got {status} with {body}",
            row.case,
            row.bucket
        );
    }

    // Both submissions of every row are started before any of them is read back, so the span a
    // completion is owed after elapses once for the whole table.
    let mut started: Vec<(&Destination, String, String)> = Vec::new();
    for row in &rows {
        let refused = athena_as(
            &router,
            ACCOUNT_KEY_ID,
            "StartQueryExecution",
            &json!({
                "QueryString": SQL,
                "ResultConfiguration": {
                    "OutputLocation": format!("s3://{}/{}/", row.bucket, row.prefix),
                },
            }),
        )
        .await;
        let admitted = athena_as(
            &router,
            ACCOUNT_KEY_ID,
            "StartQueryExecution",
            &json!({
                "QueryString": SQL,
                "ResultConfiguration": {
                    "OutputLocation": format!("s3://{}/{SEALED_PREFIX}/", row.bucket),
                    "EncryptionConfiguration": { "EncryptionOption": "SSE_S3" },
                },
            }),
        )
        .await;
        let mut ids = Vec::new();
        for (label, (status, answer)) in [("refused", refused), ("admitted", admitted)] {
            assert_eq!(
                status, 200,
                "case {:?}: the {label} submission must be accepted, got {status} with {answer}",
                row.case
            );
            ids.push(
                answer["QueryExecutionId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {:?}: the {label} submission must mint an id, got {answer}",
                            row.case
                        )
                    })
                    .to_string(),
            );
        }
        let admitted_id = ids.pop().expect("the admitted submission's id");
        let refused_id = ids.pop().expect("the refused submission's id");
        started.push((row, refused_id, admitted_id));
    }

    for (row, refused_id, admitted_id) in &started {
        let case = row.case;
        let object = format!("{}/{refused_id}.csv", row.prefix);
        let status = settled_status(&router, case, refused_id).await;
        assert_eq!(
            status["State"].as_str(),
            Some(QUERY_STATE_FAILED),
            "case {case:?}: the denied write must fail the query, got {status}"
        );
        let expected = destination_denied_reason(&format!("s3://{}/{object}", row.bucket));
        assert_eq!(
            status["StateChangeReason"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the reason {expected:?}, got {status}"
        );
        assert_eq!(
            status["AthenaError"]["ErrorMessage"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: the error carries that same reason, got {status}"
        );
        assert_eq!(
            (
                status["AthenaError"]["ErrorCategory"].as_i64(),
                status["AthenaError"]["ErrorType"].as_i64(),
            ),
            (Some(2), Some(ERROR_TYPE_RESULT_WRITE_DENIED)),
            "case {case:?}: expected the refused-write error class, got {status}"
        );
        let (served, body) = s3(&router, "GET", &format!("/{}/{object}", row.bucket), b"").await;
        assert_eq!(
            served, 404,
            "case {case:?}: a denied write leaves no object at s3://{}/{object}, got {served} \
             with {body}",
            row.bucket
        );

        // The positive control: the same policy admits the submission that asks for the
        // encryption it mandates, so that query succeeds and its results are there.
        let sealed = settled_status(&router, case, admitted_id).await;
        assert_eq!(
            sealed["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {case:?}: the admitted write must leave the query successful, got {sealed}"
        );
        let sealed_object = format!("{SEALED_PREFIX}/{admitted_id}.csv");
        let (served, body) = s3(
            &router,
            "GET",
            &format!("/{}/{sealed_object}", row.bucket),
            b"",
        )
        .await;
        assert_eq!(
            served, 200,
            "case {case:?}: the result object s3://{}/{sealed_object} must be served, got \
             {served} with {body}",
            row.bucket
        );
    }
}

/// The bucket every row of the ROLE table may write: the destination each row's role is
/// granted the object write on, which is the positive control of that table.
const ROLE_ALLOWED_BUCKET: &str = "athena-role-allowed";

/// The session name every row's assumed-role session is minted under.
const ROLE_SESSION_NAME: &str = "athena-results";

/// One ROLE under test: the session credential that signs for it, the destination its own
/// policy does not let it write, and how its policy refuses that destination.
struct RoleWriter {
    /// What the row is.
    case: &'static str,
    /// The role's name, which is also the name its session ARN carries.
    role: &'static str,
    /// The access key id the row's assumed-role session signs with.
    key: &'static str,
    /// The bucket the row's role may NOT write its results into.
    denied_bucket: &'static str,
    /// The prefix under that bucket the refused submission's results would have gone to.
    denied_prefix: &'static str,
    /// The statements the role's inline policy carries ABOUT that destination, beside the
    /// `athena:*` grant every row needs to submit at all and the grant of the object write
    /// on [`ROLE_ALLOWED_BUCKET`] every row's positive control needs.
    statements: Vec<Value>,
}

/// Athena's own sentence for a result write the CALLER's own permissions do not cover: the
/// lead-in and the url the write addressed, and nothing after it — no destination answered,
/// so there is nothing to advise the caller to check.
fn caller_denied_reason(uri: &str) -> String {
    format!("Access denied when writing to location: {uri}")
}

/// RULE: a result write the CALLER's own identity-based documents do not cover settles the
/// execution FAILED with Athena's location sentence for the result object the submission
/// resolved — whether those documents refuse it by an explicit `Deny` or by granting no
/// `Allow` that covers the destination, and whichever principal they are in force on, an
/// assumed-role session's included. The destination's own wording, which names what the
/// caller has to check about the bucket, belongs to the other half and is not stated here.
///
/// The rows differ along how the role's policy refuses the destination (an explicit deny of
/// the object write on the bucket's objects, one of every object action, one scoped to the
/// very prefix the results go under, and no grant covering the bucket at all) and along how
/// deep the prefix under it is. Every row signs as an ASSUMED-ROLE session, so the documents
/// in force are the role's, and every row carries its own positive control: the same session
/// writing into the bucket its policy does grant, which succeeds and leaves its result object
/// there.
#[tokio::test]
async fn a_result_write_an_assumed_roles_policy_refuses_states_the_location_sentence() {
    let (engine, router) = emulator();
    let rows: Vec<RoleWriter> = vec![
        RoleWriter {
            case: "an explicit deny of the object write on the destination's objects",
            role: "athena-results-denied-put",
            key: "AKIAEXAMPLEROLEDENYPUT",
            denied_bucket: "athena-role-deny-put",
            denied_prefix: "results",
            statements: vec![
                json!({ "Effect": "Allow", "Action": "s3:*", "Resource": "*" }),
                json!({
                    "Effect": "Deny",
                    "Action": "s3:PutObject",
                    "Resource": "arn:aws:s3:::athena-role-deny-put/*",
                }),
            ],
        },
        RoleWriter {
            case: "an explicit deny of every object action on the destination",
            role: "athena-results-denied-all",
            key: "AKIAEXAMPLEROLEDENYALL",
            denied_bucket: "athena-role-deny-all",
            denied_prefix: "a/b/c",
            statements: vec![
                json!({ "Effect": "Allow", "Action": "s3:*", "Resource": "*" }),
                json!({
                    "Effect": "Deny",
                    "Action": "s3:*",
                    "Resource": "arn:aws:s3:::athena-role-deny-all/*",
                }),
            ],
        },
        RoleWriter {
            case: "a deny scoped to the very prefix the results go under",
            role: "athena-results-denied-prefix",
            key: "AKIAEXAMPLEROLEDENYPREFIX",
            denied_bucket: "athena-role-deny-prefix",
            denied_prefix: "ledger/day",
            statements: vec![
                json!({ "Effect": "Allow", "Action": "s3:*", "Resource": "*" }),
                json!({
                    "Effect": "Deny",
                    "Action": "s3:PutObject",
                    "Resource": "arn:aws:s3:::athena-role-deny-prefix/ledger/day/*",
                }),
            ],
        },
        RoleWriter {
            case: "no grant covering the destination at all",
            role: "athena-results-unqranted",
            key: "AKIAEXAMPLEROLENOGRANT",
            denied_bucket: "athena-role-no-grant",
            denied_prefix: "out",
            // Only the grant on the allowed bucket below, so the write to this destination
            // falls to IAM's default deny rather than to a statement about it.
            statements: Vec::new(),
        },
    ];

    for bucket in ::std::iter::once(ROLE_ALLOWED_BUCKET)
        .chain(rows.iter().map(|row| row.denied_bucket))
    {
        let (status, body) = s3(&router, "PUT", &format!("/{bucket}"), b"").await;
        assert!(
            (200..300).contains(&status),
            "setup: creating s3://{bucket} must succeed, got {status} with {body}"
        );
    }

    // Each row's role is a role of the account, and each row's credential is an assumed-role
    // SESSION of it — the credential a caller holds after assuming the role — so the
    // documents a submission it signs is judged on are the role's own.
    {
        let minted = ::aws_smithy_types::DateTime::from_secs(0);
        let now = ::std::time::SystemTime::now();
        let iam_store = iam::service_state(&*engine).expect("the IAM store");
        let sts_store = sts::service_state(&*engine).expect("the STS store");
        for row in &rows {
            let role_arn = format!(
                "arn:aws:iam::{}:role/{}",
                engine::emulator_account_id(),
                row.role
            );
            let role_id = format!(
                "AROAEXAMPLE{}",
                row.role.to_ascii_uppercase().replace('-', "")
            );
            let mut statements = vec![
                json!({ "Effect": "Allow", "Action": "athena:*", "Resource": "*" }),
                // The bucket-location read every submission is verified with, held by every
                // row for the reason above: what these rows vary is the WRITE.
                json!({ "Effect": "Allow", "Action": "s3:GetBucketLocation", "Resource": "*" }),
                json!({
                    "Effect": "Allow",
                    "Action": "s3:PutObject",
                    "Resource": format!("arn:aws:s3:::{ROLE_ALLOWED_BUCKET}/*"),
                }),
            ];
            statements.extend(row.statements.iter().cloned());
            {
                let mut store = iam_store.lock();
                store.roles.insert(
                    iam::name_key(row.role),
                    ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
                        path: "/".to_string(),
                        role_name: row.role.to_string(),
                        role_id: role_id.clone(),
                        arn: role_arn.clone(),
                        create_date: minted,
                        assume_role_policy_document: Some(
                            json!({
                                "Version": "2012-10-17",
                                "Statement": [{
                                    "Effect": "Allow",
                                    "Principal": {
                                        "AWS": format!(
                                            "arn:aws:iam::{}:root",
                                            engine::emulator_account_id()
                                        ),
                                    },
                                    "Action": "sts:AssumeRole",
                                }],
                            })
                            .to_string(),
                        ),
                        description: None,
                        max_session_duration: None,
                        max_signin_session_duration: None,
                        permissions_boundary: None,
                        tags: None,
                        role_last_used: None,
                        source_role_template: None,
                    },
                );
                store.role_inline_policies.insert(
                    iam::name_key(row.role),
                    BTreeMap::from([(
                        iam::name_key("inline"),
                        iam::InlinePolicy {
                            policy_name: "inline".to_string(),
                            policy_document: json!({
                                "Version": "2012-10-17",
                                "Statement": statements,
                            })
                            .to_string(),
                        },
                    )]),
                );
            }
            let session_arn =
                service_common::iam_role::assumed_role_session_arn(&role_arn, ROLE_SESSION_NAME);
            let session = sts::NewSession {
                role_arn: Some(role_arn),
                role_id: Some(role_id.clone()),
                ..sts::NewSession::new(
                    sts::Identity {
                        user_id: format!("{role_id}:{ROLE_SESSION_NAME}"),
                        account: engine::emulator_account_id().to_string(),
                        arn: session_arn,
                    },
                    sts::SessionKind::AssumedRole,
                    ROLE_SESSION_SECONDS,
                )
            }
            .into_session(row.key, now);
            sts_store
                .lock()
                .sessions
                .insert(row.key.to_string(), session);
        }
    }

    // Both submissions of every row are started before any of them is read back, so the span
    // a completion is owed after elapses once for the whole table.
    let mut started: Vec<(&RoleWriter, String, String)> = Vec::new();
    for row in &rows {
        let mut ids = Vec::new();
        for (label, location) in [
            (
                "refused",
                format!("s3://{}/{}/", row.denied_bucket, row.denied_prefix),
            ),
            ("allowed", format!("s3://{ROLE_ALLOWED_BUCKET}/{PREFIX}/")),
        ] {
            let (status, answer) = athena_as(
                &router,
                row.key,
                "StartQueryExecution",
                &json!({
                    "QueryString": SQL,
                    "ResultConfiguration": { "OutputLocation": location },
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: the {label} submission must be accepted, got {status} with {answer}",
                row.case
            );
            ids.push(
                answer["QueryExecutionId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {:?}: the {label} submission must mint an id, got {answer}",
                            row.case
                        )
                    })
                    .to_string(),
            );
        }
        let allowed_id = ids.pop().expect("the allowed submission's id");
        let refused_id = ids.pop().expect("the refused submission's id");
        started.push((row, refused_id, allowed_id));
    }

    for (row, refused_id, allowed_id) in &started {
        let case = row.case;
        let object = format!("{}/{refused_id}.csv", row.denied_prefix);
        let uri = format!("s3://{}/{object}", row.denied_bucket);
        let status = settled_status(&router, case, refused_id).await;
        assert_eq!(
            status["State"].as_str(),
            Some(QUERY_STATE_FAILED),
            "case {case:?}: a write the role's own policy refuses must fail the query, got \
             {status}"
        );
        let expected = caller_denied_reason(&uri);
        assert_eq!(
            status["StateChangeReason"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the reason {expected:?}, got {status}"
        );
        assert_eq!(
            status["AthenaError"]["ErrorMessage"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: the error carries that same reason, got {status}"
        );
        // The DESTINATION's wording belongs to the other half: no bucket answered this
        // write, so none of what that sentence advises the caller to check is stated.
        let stated = status["StateChangeReason"].as_str().unwrap_or_default();
        assert!(
            !stated.contains("Please ensure you are allowed to access the S3 bucket"),
            "case {case:?}: the caller's half states none of the destination's remediation \
             sentences, got {stated:?}"
        );
        assert_eq!(
            (
                status["AthenaError"]["ErrorCategory"].as_i64(),
                status["AthenaError"]["ErrorType"].as_i64(),
            ),
            (Some(2), Some(ERROR_TYPE_RESULT_WRITE_DENIED)),
            "case {case:?}: expected the refused-write error class, got {status}"
        );
        let (served, body) = s3(
            &router,
            "GET",
            &format!("/{}/{object}", row.denied_bucket),
            b"",
        )
        .await;
        assert_eq!(
            served, 404,
            "case {case:?}: a refused write leaves no object at {uri}, got {served} with {body}"
        );

        // The positive control: the SAME session writing into the bucket its role is granted
        // the object write on, which succeeds and leaves its results there — so what decided
        // the row above is the destination the policy spoke about, not the principal.
        let allowed = settled_status(&router, case, allowed_id).await;
        assert_eq!(
            allowed["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {case:?}: the granted write must leave the query successful, got {allowed}"
        );
        let allowed_object = format!("{PREFIX}/{allowed_id}.csv");
        let (served, body) = s3(
            &router,
            "GET",
            &format!("/{ROLE_ALLOWED_BUCKET}/{allowed_object}"),
            b"",
        )
        .await;
        assert_eq!(
            served, 200,
            "case {case:?}: the result object s3://{ROLE_ALLOWED_BUCKET}/{allowed_object} must \
             be served, got {served} with {body}"
        );
    }
}

/// The `Status` of `id` once the execution is TERMINAL, polled until it is or
/// [`SETTLE_DEADLINE`] passes — the completion is owed a span after the submit, so what is
/// waited for is the condition and never a fixed time.
async fn settled_status(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let started = Instant::now();
    loop {
        let (status, body) = athena_as(
            router,
            ACCOUNT_KEY_ID,
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetQueryExecution must answer 200, got {status} with {body}"
        );
        let reported = body["QueryExecution"]["Status"].clone();
        let state = reported["State"].as_str().unwrap_or_default().to_string();
        if state == QUERY_STATE_SUCCEEDED || state == QUERY_STATE_FAILED {
            return reported;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the execution never reached a terminal state, last saw {reported}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}
