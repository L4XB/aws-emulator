// SPDX-License-Identifier: CC0-1.0

//! WHOSE identity the results location is verified with, before a submission is accepted.
//!
//! The rule under test: Athena verifies — or creates — the query-results location before the
//! query runs, and it makes that Amazon S3 call with the CALLER's own identity, exactly as it
//! reaches the Data Catalog and saves the results with it. So the verification is decided by
//! the two documents Amazon S3 would decide that call by: the identity-based documents in
//! force on the caller, and the destination bucket's own policy. A caller those documents do
//! not allow Amazon S3's own read of where the bucket resides has a location Athena cannot
//! verify, so the submission is refused — HTTP 400, `InvalidRequestException`,
//! `Unable to verify/create output bucket <bucket>` — and mints no execution, claims no
//! bucket and writes nothing, rather than being accepted and answered with a query execution
//! id AWS would never have created.
//!
//! Athena and Amazon S3 are mounted on ONE shared engine and driven over the wire the
//! production front door uses, with the IAM and STS stores carrying each row's own principal,
//! so each row signs as the principal its policies are written for and what is asserted is
//! what an SDK client observes.
//!
//! The suite is a table: the rows differ along the KIND of identity (the account's own
//! published credential, an IAM user, an assumed-role session), along how the documents in
//! force speak about the bucket-location read (not at all, by the exact action, by a wildcard
//! action, scoped to another bucket's ARN, explicitly denied over a wildcard grant, granted by
//! the destination's own policy, denied by it), and along whether the bucket the location
//! names is one the account already holds or a name nobody has claimed.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    DEFAULT_WORK_GROUP, RESULT_OBJECT_ROWS_SUFFIX,
};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_s3_amazons3::state::{self as s3_state, bucket_arn};
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

use super::query_result_objects::{create_bucket, object, succeeded};

/// The statement every row submits: the smallest one whose result is a row set, so an accepted
/// row leaves a `.csv` behind at the location it resolved.
const SQL: &str = "SELECT 1 AS n";

/// The prefix under each bucket a row's results land at.
const PREFIX: &str = "results";

/// The bucket the account HOLDS, which most rows point their location at: what decides those
/// rows is the caller's permission to have it verified, not whether it is there.
const HELD_BUCKET: &str = "athena-identity-verified-results";

/// A second bucket of the account's, for the row whose grant names a bucket OTHER than the one
/// its location resolves.
const OTHER_BUCKET: &str = "athena-identity-other-results";

/// The bucket whose own policy GRANTS one principal the bucket-location read and the object
/// write, for the row whose identity-based documents say nothing about Amazon S3.
const POLICY_BUCKET: &str = "athena-identity-granted-results";

/// The bucket whose own policy DENIES the bucket-location read to everybody.
const DENYING_BUCKET: &str = "athena-identity-denied-results";

/// A name NOBODY has claimed, for the row that proves a refused verification claims no bucket:
/// Athena creates an unclaimed results bucket for a caller it may verify the location for, and
/// this row's caller is not one.
const UNCLAIMED_BUCKET: &str = "athena-identity-unclaimed-results";

/// The session name every row's assumed-role session is minted under.
const SESSION_NAME: &str = "athena-verification";

/// How long the assumed-role sessions last: the shortest session `AssumeRole` mints
/// (`AssumeRole$DurationSeconds` is `range 900..43200`), far longer than this table takes.
const ROLE_SESSION_SECONDS: i32 = 900;

/// Which IAM entity a row's credential speaks for.
enum Identity {
    /// The account's own published credential, which the IAM store holds no record for.
    Account,
    /// An IAM user of the account, by name.
    User(&'static str),
    /// An assumed-role session of a role of the account, by the role's name.
    RoleSession(&'static str),
}

/// One caller under test: the credential it signs with, the documents in force on it, the
/// bucket its results location names, and whether Athena may verify that bucket for it.
struct Caller {
    /// What the row is.
    case: &'static str,
    /// The access key id the row signs with.
    key: &'static str,
    /// The entity that key speaks for.
    identity: Identity,
    /// The statements of the entity's inline policy, beside the grants every row holds.
    statements: Vec<Value>,
    /// The bucket the row's results location names.
    bucket: &'static str,
    /// Whether the policies in force let Athena verify that bucket for this caller.
    verified: bool,
}

/// Athena and Amazon S3 mounted on ONE shared engine, the way the router mounts every service,
/// answering the engine too so the IAM and STS records each row signs with can be held in it.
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

/// An `Allow` of `action` on `resource`.
fn allow(action: &str, resource: &str) -> Value {
    json!({ "Effect": "Allow", "Action": action, "Resource": resource })
}

/// The ARN of the IAM user `name`, as this account holds it.
fn user_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:user/{name}", engine::emulator_account_id())
}

/// Hold `row`'s principal in the IAM store, with the documents the row is judged on, and — for
/// an assumed-role session — the STS session its key speaks for.
fn hold_principal(engine: &Arc<engine::InMemoryEngine>, row: &Caller) {
    let minted = ::aws_smithy_types::DateTime::from_secs(0);
    // Beside the row's own statements: the Athena actions any caller needs to submit at all,
    // and the object write a query's results are saved by — which Athena performs with the
    // caller's identity too, so a role that runs queries holds it the way AWS's own Athena
    // policy grants it. What each row varies is the VERIFICATION half of the decision.
    let mut statements = vec![allow("athena:*", "*"), allow("s3:PutObject", "*")];
    statements.extend(row.statements.iter().cloned());
    let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
    let inline = BTreeMap::from([(
        iam::name_key("inline"),
        iam::InlinePolicy {
            policy_name: "inline".to_string(),
            policy_document: document,
        },
    )]);

    let iam_store = iam::service_state(&**engine).expect("setup: the IAM store");
    match row.identity {
        Identity::Account => {}
        Identity::User(name) => {
            let mut store = iam_store.lock();
            store.users.insert(
                iam::name_key(name),
                ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
                    path: "/".to_string(),
                    user_name: name.to_string(),
                    user_id: format!("AIDAEXAMPLE{}", name.to_ascii_uppercase().replace('-', "")),
                    arn: user_arn(name),
                    create_date: minted,
                    password_last_used: None,
                    permissions_boundary: None,
                    tags: None,
                },
            );
            store.user_inline_policies.insert(iam::name_key(name), inline);
            store.access_keys.insert(
                row.key.to_string(),
                iam::AccessKeyRecord {
                    user_key: iam::name_key(name),
                    status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
                    create_date: minted,
                },
            );
        }
        Identity::RoleSession(name) => {
            let role_arn = format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id());
            let role_id = format!("AROAEXAMPLE{}", name.to_ascii_uppercase().replace('-', ""));
            {
                let mut store = iam_store.lock();
                store.roles.insert(
                    iam::name_key(name),
                    ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
                        path: "/".to_string(),
                        role_name: name.to_string(),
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
                store.role_inline_policies.insert(iam::name_key(name), inline);
            }
            let session_arn =
                service_common::iam_role::assumed_role_session_arn(&role_arn, SESSION_NAME);
            let session = sts::NewSession {
                role_arn: Some(role_arn),
                role_id: Some(role_id.clone()),
                ..sts::NewSession::new(
                    sts::Identity {
                        user_id: format!("{role_id}:{SESSION_NAME}"),
                        account: engine::emulator_account_id().to_string(),
                        arn: session_arn,
                    },
                    sts::SessionKind::AssumedRole,
                    ROLE_SESSION_SECONDS,
                )
            }
            .into_session(row.key, ::std::time::SystemTime::now());
            sts::service_state(&**engine)
                .expect("setup: the STS store")
                .lock()
                .sessions
                .insert(row.key.to_string(), session);
        }
    }
}

/// Whether the object store holds a bucket named `bucket` at all — which is how a refused
/// submission is shown to have claimed nothing.
fn holds_bucket(engine: &Arc<engine::InMemoryEngine>, bucket: &str) -> bool {
    let state = s3_state::service_state(&**engine).expect("the object store");
    let store = state.lock();
    store.bucket(bucket).is_some()
}

/// The ids `DEFAULT_WORK_GROUP`'s query history holds, which a refused submission may not grow.
async fn history(router: &MultiServiceRouter) -> Vec<String> {
    crate::harness::history(router, DEFAULT_WORK_GROUP).await
}

/// RULE: the results location is verified with the CALLER's identity, so a submission whose
/// caller the documents in force do not allow Amazon S3's own read of where the output bucket
/// resides is refused with `InvalidRequestException` naming that bucket and mints no execution,
/// while a caller those documents do allow it for has its submission accepted and its results
/// written at the location it resolved.
#[tokio::test]
async fn the_output_bucket_is_verified_with_the_callers_own_identity() {
    let (engine, router) = emulator();
    for bucket in [HELD_BUCKET, OTHER_BUCKET, POLICY_BUCKET, DENYING_BUCKET] {
        create_bucket(&router, bucket).await;
    }

    let rows: Vec<Caller> = vec![
        Caller {
            case: "the account's own published credential, which no document bounds",
            key: crate::harness::ACCOUNT_ACCESS_KEY_ID,
            identity: Identity::Account,
            statements: Vec::new(),
            bucket: HELD_BUCKET,
            verified: true,
        },
        Caller {
            case: "a principal allowed the bucket-location read on the destination's own ARN",
            key: "AKIAEXAMPLELOCATIONARN",
            identity: Identity::User("results-location-arn"),
            statements: vec![allow("s3:GetBucketLocation", &bucket_arn(HELD_BUCKET))],
            bucket: HELD_BUCKET,
            verified: true,
        },
        Caller {
            case: "a principal allowed every Amazon S3 read action by wildcard",
            key: "AKIAEXAMPLELOCATIONGLOB",
            identity: Identity::User("results-location-glob"),
            statements: vec![allow("s3:Get*", "*")],
            bucket: HELD_BUCKET,
            verified: true,
        },
        Caller {
            case: "a principal allowed every Amazon S3 action with the bucket-location read \
                   denied explicitly",
            key: "AKIAEXAMPLELOCATIONDENY",
            identity: Identity::User("results-location-deny"),
            statements: vec![
                allow("s3:*", "*"),
                json!({
                    "Effect": "Deny",
                    "Action": "s3:GetBucketLocation",
                    "Resource": "*",
                }),
            ],
            bucket: HELD_BUCKET,
            verified: false,
        },
        Caller {
            case: "a principal holding no Amazon S3 statement beyond the object write",
            key: "AKIAEXAMPLELOCATIONNONE",
            identity: Identity::User("results-location-none"),
            statements: Vec::new(),
            bucket: HELD_BUCKET,
            verified: false,
        },
        Caller {
            case: "a principal holding the object actions and only the bucket LISTING on the \
                   bucket itself",
            key: "AKIAEXAMPLELOCATIONLIST",
            identity: Identity::User("results-location-list"),
            statements: vec![
                allow("s3:GetObject", &format!("{}/*", bucket_arn(HELD_BUCKET))),
                allow("s3:ListBucket", &bucket_arn(HELD_BUCKET)),
            ],
            bucket: HELD_BUCKET,
            verified: false,
        },
        Caller {
            case: "a principal allowed the bucket-location read on another bucket's ARN",
            key: "AKIAEXAMPLELOCATIONOTHER",
            identity: Identity::User("results-location-other"),
            statements: vec![allow("s3:GetBucketLocation", &bucket_arn(OTHER_BUCKET))],
            bucket: HELD_BUCKET,
            verified: false,
        },
        Caller {
            case: "an assumed-role session whose role allows the bucket-location read",
            key: "AKIAEXAMPLESESSIONALLOWED",
            identity: Identity::RoleSession("results-location-session"),
            statements: vec![allow("s3:GetBucketLocation", &bucket_arn(HELD_BUCKET))],
            bucket: HELD_BUCKET,
            verified: true,
        },
        Caller {
            case: "an assumed-role session whose role holds no bucket-location read, naming a \
                   bucket nobody has claimed",
            key: "AKIAEXAMPLESESSIONREFUSED",
            identity: Identity::RoleSession("results-location-unclaimed"),
            statements: Vec::new(),
            bucket: UNCLAIMED_BUCKET,
            verified: false,
        },
        Caller {
            case: "a principal the destination bucket's own policy allows the read",
            key: "AKIAEXAMPLELOCATIONPOLICY",
            identity: Identity::User("results-location-policy"),
            statements: Vec::new(),
            bucket: POLICY_BUCKET,
            verified: true,
        },
        Caller {
            case: "a destination bucket whose policy denies the read to everybody",
            key: "AKIAEXAMPLELOCATIONBLOCKED",
            identity: Identity::User("results-location-blocked"),
            statements: vec![allow("s3:*", "*")],
            bucket: DENYING_BUCKET,
            verified: false,
        },
    ];

    // The IAM and STS records are written before any bucket policy is installed, because a
    // policy naming a principal is stored only for one this account holds.
    for row in &rows {
        hold_principal(&engine, row);
    }
    for (bucket, document) in [
        (
            POLICY_BUCKET,
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "AWS": user_arn("results-location-policy") },
                    "Action": "s3:GetBucketLocation",
                    "Resource": bucket_arn(POLICY_BUCKET),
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
                    "Action": "s3:GetBucketLocation",
                    "Resource": bucket_arn(DENYING_BUCKET),
                }],
            }),
        ),
    ] {
        let request = http::Request::builder()
            .method("PUT")
            .uri(format!("/{bucket}?policy"))
            .header("host", "s3.us-east-1.amazonaws.com")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={}/20260101/us-east-1/s3/aws4_request, \
                     SignedHeaders=host, Signature=not-verified",
                    crate::harness::ACCOUNT_ACCESS_KEY_ID
                ),
            )
            .body(bytes::Bytes::from(document.to_string()))
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        assert!(
            response.status().is_success(),
            "setup: the policy of s3://{bucket} must be stored, got {}",
            response.status()
        );
    }

    // Every row is submitted before any accepted one is read back, so the span a completion is
    // owed after elapses once for the whole table rather than once per row.
    let mut started: Vec<(&Caller, String)> = Vec::new();
    for row in &rows {
        let case = row.case;
        let before = history(&router).await;
        let (status, answer) = crate::harness::call_as(
            &router,
            row.key,
            "StartQueryExecution",
            &json!({
                "QueryString": SQL,
                "ResultConfiguration": {
                    "OutputLocation": format!("s3://{}/{PREFIX}/", row.bucket)
                },
            }),
        )
        .await;

        if !row.verified {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the submission refused, got {status} with {answer}"
            );
            let expected = format!("Unable to verify/create output bucket {}", row.bucket);
            assert_eq!(
                answer["Message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected the message {expected:?}, got {answer}"
            );
            assert!(
                answer["__type"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("InvalidRequestException"),
                "case {case:?}: expected InvalidRequestException, got {answer}"
            );
            let after = history(&router).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused submission mints no execution, had {before:?} and got \
                 {after:?}"
            );
            assert_eq!(
                holds_bucket(&engine, row.bucket),
                row.bucket != UNCLAIMED_BUCKET,
                "case {case:?}: a refused verification claims no bucket, so {:?} must be there \
                 only if the account already held it",
                row.bucket
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the submission accepted, got {status} with {answer}"
        );
        let id = answer["QueryExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a query execution id, got {answer}"))
            .to_string();
        let after = history(&router).await;
        assert!(
            after.contains(&id) && after.len() == before.len() + 1,
            "case {case:?}: the accepted submission must be the one execution added, had \
             {before:?} and got {after:?}"
        );
        started.push((row, id));
    }

    // And what an accepted submission leaves behind: the execution reports the location it
    // resolved, and the results object is really there — so a verification the policies in
    // force permit is one the query runs and saves through.
    for (row, id) in &started {
        let case = row.case;
        let reported = succeeded(&router, case, id).await;
        let location = format!("s3://{}/{PREFIX}/{id}{RESULT_OBJECT_ROWS_SUFFIX}", row.bucket);
        assert_eq!(
            reported["ResultConfiguration"]["OutputLocation"].as_str(),
            Some(location.as_str()),
            "case {case:?}: expected the results at {location:?}, got {reported}"
        );
        let key = format!("{PREFIX}/{id}{RESULT_OBJECT_ROWS_SUFFIX}");
        let (served, body) = object(&router, row.bucket, &key).await;
        assert_eq!(
            served, 200,
            "case {case:?}: the results object s3://{}/{key} must be served, got {served} with \
             {body}",
            row.bucket
        );
    }
}
