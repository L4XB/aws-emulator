// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 location a HealthOmics sequence store falls back to, decided against the very
//! bucket policy Amazon S3 holds.
//!
//! The rule under test: **a sequence store is configured with a `fallbackLocation` only where
//! this emulator's own Amazon S3 establishes that HealthOmics may write there — the bucket is
//! one that object store holds and its policy allows the HealthOmics service principal the
//! object write at that location — and a configuration it does not establish that for is refused
//! with `ValidationException`, leaving no store and no changed record behind.**
//! `CreateSequenceStore$fallbackLocation` is "an S3 location that is used to store files that
//! have failed a direct upload": the service itself puts those objects there as its own service
//! principal, so what admits the write is a statement of the destination bucket's own policy.
//!
//! Two services have to agree for that, and BOTH are mounted here: Amazon S3 is already this
//! crate's own test dependency — the suites that read what a run leaves at its output location
//! mount it — so the hand-off is driven end to end in this target and the suite needs no service
//! only the router assembles.
//!
//! The rows differ along what the rule generalises over: whether the object store holds the
//! bucket at all, which principal the policy names, which location of the bucket its grant
//! covers, which account the grant is scoped to, and whether a location is configured at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// The account every emulated resource belongs to.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The service principal HealthOmics writes into a caller's bucket as, as the crate states it.
const OMICS_SERVICE_PRINCIPAL: &str =
    service_com_amazonaws_omics_omics::state::OMICS_SERVICE_PRINCIPAL;

/// The Amazon S3 action that write is made with, as the crate states it.
const WRITE_ACTION: &str = service_com_amazonaws_omics_omics::state::FALLBACK_LOCATION_WRITE_ACTION;

/// The key path every configured location below names under its bucket.
const FALLBACK_PREFIX: &str = "fallback/";

/// One emulator carrying both services over ONE shared engine, exactly as the production router
/// builds them: the HealthOmics that validates the location, and the Amazon S3 that holds the
/// bucket and its policy.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_omics_omics::EmulatedService::new(
        engine,
    ));
    router
}

/// One request to the service `signing_name` serves; answers its status and body bytes. The
/// SigV4 credential scope is the routing key, so it is what sends a request to one service
/// rather than another.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, Vec<u8>) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(bytes::Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.body().to_vec())
}

/// What one HealthOmics call answered: the HTTP status and the JSON body, with the modelled
/// error shape folded in from `x-amzn-errortype` when the body did not carry it.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`, possibly namespace-qualified), or the empty string on a
    /// success.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit(['#', ':'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The `message` of a failure body.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// One member of the answered body, or null when it carried none.
    fn at(&self, member: &str) -> Value {
        self.body.get(member).cloned().unwrap_or(Value::Null)
    }
}

/// One restJson1 call to the HealthOmics endpoint.
async fn omics(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map(Value::to_string).unwrap_or_default();
    let headers: &[(&str, &str)] = if payload.is_empty() {
        &[]
    } else {
        &[("content-type", "application/json")]
    };
    let host = format!("omics.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/omics/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(
            builder
                .body(bytes::Bytes::from(payload.into_bytes()))
                .expect("the test request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.body().to_vec();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    Answer {
        status,
        body: parsed,
    }
}

/// `PUT /<bucket>` — Amazon S3's own `CreateBucket`, in the Region this suite signs for.
async fn given_bucket(router: &MultiServiceRouter, bucket: &str) {
    let (status, answered) = send(
        router,
        "s3",
        "PUT",
        &format!("/{bucket}"),
        &[],
        format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}\
             </LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "setup: CreateBucket({bucket:?}) must succeed, got {status}: {}",
        String::from_utf8_lossy(&answered)
    );
}

/// `PUT /<bucket>?policy` — Amazon S3's own `PutBucketPolicy`.
async fn given_bucket_policy(router: &MultiServiceRouter, bucket: &str, document: &Value) {
    let (status, answered) = send(
        router,
        "s3",
        "PUT",
        &format!("/{bucket}?policy"),
        &[("content-type", "application/json")],
        document.to_string().into_bytes(),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "setup: PutBucketPolicy({bucket:?}) must attach {document}, got {status}: {}",
        String::from_utf8_lossy(&answered)
    );
}

/// A bucket policy with one statement granting `principal` the object write on `resource`,
/// scoped to `account` through the confused-deputy key a grant to a service principal carries.
fn write_grant(principal: &str, resource: &str, account: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": WRITE_ACTION,
            "Resource": resource,
            "Condition": { "StringEquals": { "aws:SourceAccount": account } },
        }],
    })
}

/// `POST /sequencestore` — `CreateSequenceStore`.
async fn create_store(router: &MultiServiceRouter, body: &Value) -> Answer {
    omics(router, "POST", "/sequencestore", Some(body)).await
}

/// `GET /sequencestore/{id}` — `GetSequenceStore`.
async fn get_store(router: &MultiServiceRouter, id: &str) -> Answer {
    omics(router, "GET", &format!("/sequencestore/{id}"), None).await
}

/// `PATCH /sequencestore/{id}` — `UpdateSequenceStore`.
async fn update_store(router: &MultiServiceRouter, id: &str, body: &Value) -> Answer {
    omics(
        router,
        "PATCH",
        &format!("/sequencestore/{id}"),
        Some(body),
    )
    .await
}

/// The names `ListSequenceStores` reports for the stores matching the `name` filter — the read
/// that shows a refused create left no store behind.
async fn listed_names(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let answered = omics(
        router,
        "POST",
        "/sequencestores",
        Some(&json!({ "filter": { "name": name } })),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "ListSequenceStores({name:?}) must answer 200, got {:?}",
        answered.body
    );
    answered
        .at("sequenceStores")
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The sentence a configuration this service may not write into is refused with, as the crate
/// states it for the member the value arrives in.
fn refusal_message() -> String {
    service_com_amazonaws_omics_omics::state::invalid_input_message(
        service_com_amazonaws_omics_omics::state::FALLBACK_LOCATION_MEMBER,
    )
}

/// One row of the table: how the destination bucket is prepared, what the store is pointed at,
/// and whether the configuration is accepted.
struct Case {
    case: &'static str,
    /// The bucket the row prepares, or `None` for a row that names no bucket of the store at
    /// all.
    bucket: Option<&'static str>,
    /// Whether the object store HOLDS that bucket.
    held: bool,
    /// The policy attached to it, when the row attaches one.
    policy: Option<Value>,
    /// The `fallbackLocation` the create configures, or `None` for a create that names none.
    location: Option<String>,
    /// Whether the create must be accepted.
    accepted: bool,
}

fn cases() -> Vec<Case> {
    let granted_everywhere = |bucket: &str| {
        write_grant(
            OMICS_SERVICE_PRINCIPAL,
            &format!("arn:aws:s3:::{bucket}/*"),
            ACCOUNT,
        )
    };
    vec![
        Case {
            case: "a bucket the object store holds that carries no policy at all",
            bucket: Some("omics-fallback-unpolicied"),
            held: true,
            policy: None,
            location: Some(format!("s3://omics-fallback-unpolicied/{FALLBACK_PREFIX}")),
            accepted: false,
        },
        Case {
            case: "a bucket the object store does not hold",
            bucket: Some("omics-fallback-absent"),
            held: false,
            policy: None,
            location: Some(format!("s3://omics-fallback-absent/{FALLBACK_PREFIX}")),
            accepted: false,
        },
        Case {
            case: "a policy granting another service principal the same write",
            bucket: Some("omics-fallback-other-principal"),
            held: true,
            policy: Some(write_grant(
                "ecs.amazonaws.com",
                "arn:aws:s3:::omics-fallback-other-principal/*",
                ACCOUNT,
            )),
            location: Some(format!(
                "s3://omics-fallback-other-principal/{FALLBACK_PREFIX}"
            )),
            accepted: false,
        },
        Case {
            case: "a grant covering another location of the same bucket",
            bucket: Some("omics-fallback-other-prefix"),
            held: true,
            policy: Some(write_grant(
                OMICS_SERVICE_PRINCIPAL,
                "arn:aws:s3:::omics-fallback-other-prefix/elsewhere/*",
                ACCOUNT,
            )),
            location: Some(format!("s3://omics-fallback-other-prefix/{FALLBACK_PREFIX}")),
            accepted: false,
        },
        Case {
            case: "a grant scoped to another account",
            bucket: Some("omics-fallback-other-account"),
            held: true,
            policy: Some(write_grant(
                OMICS_SERVICE_PRINCIPAL,
                "arn:aws:s3:::omics-fallback-other-account/*",
                "210987654321",
            )),
            location: Some(format!(
                "s3://omics-fallback-other-account/{FALLBACK_PREFIX}"
            )),
            accepted: false,
        },
        Case {
            case: "a grant of this service's write over the whole bucket",
            bucket: Some("omics-fallback-granted"),
            held: true,
            policy: Some(granted_everywhere("omics-fallback-granted")),
            location: Some(format!("s3://omics-fallback-granted/{FALLBACK_PREFIX}")),
            accepted: true,
        },
        Case {
            case: "a grant covering exactly the configured location",
            bucket: Some("omics-fallback-granted-prefix"),
            held: true,
            policy: Some(write_grant(
                OMICS_SERVICE_PRINCIPAL,
                &format!("arn:aws:s3:::omics-fallback-granted-prefix/{FALLBACK_PREFIX}*"),
                ACCOUNT,
            )),
            location: Some(format!(
                "s3://omics-fallback-granted-prefix/{FALLBACK_PREFIX}"
            )),
            accepted: true,
        },
        Case {
            case: "a granted bucket the store falls back to at its root",
            bucket: Some("omics-fallback-granted-root"),
            held: true,
            policy: Some(granted_everywhere("omics-fallback-granted-root")),
            location: Some("s3://omics-fallback-granted-root".to_string()),
            accepted: true,
        },
        Case {
            case: "a create that configures no fallback location at all",
            bucket: None,
            held: false,
            policy: None,
            location: None,
            accepted: true,
        },
        Case {
            // The modelled `FallbackLocation` pattern admits the empty string, which configures
            // no location, so there is nothing to resolve for it.
            case: "the empty location the modelled pattern admits",
            bucket: None,
            held: false,
            policy: None,
            location: Some(String::new()),
            accepted: true,
        },
    ]
}

#[tokio::test]
async fn a_fallback_location_is_configured_only_where_amazon_s3_admits_this_services_write() {
    let router = emulator();
    let expected_message = refusal_message();

    for row in cases() {
        let case = row.case;
        if let Some(bucket) = row.bucket {
            if row.held {
                given_bucket(&router, bucket).await;
                if let Some(document) = &row.policy {
                    given_bucket_policy(&router, bucket, document).await;
                }
            }
        }
        let name = format!("store for {case}");
        let mut body = json!({ "name": name, "clientToken": case });
        if let Some(location) = &row.location {
            body["fallbackLocation"] = json!(location);
        }
        let answered = create_store(&router, &body).await;

        if row.accepted {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: expected 200 from CreateSequenceStore, got {:?}",
                answered.body
            );
            let id = answered
                .at("id")
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the create reported no id"))
                .to_string();
            // The store reads back carrying exactly the location it was configured with.
            let read = get_store(&router, &id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected 200 from GetSequenceStore, got {:?}",
                read.body
            );
            let reported = read.at("fallbackLocation");
            let expected = row
                .location
                .clone()
                .map_or(Value::Null, |location| json!(location));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected fallbackLocation {expected:?}, got {reported:?}"
            );
            assert_eq!(
                listed_names(&router, &name).await,
                vec![name.clone()],
                "case {case:?}: the accepted store must be listed"
            );
        } else {
            assert_eq!(
                answered.status, 400,
                "case {case:?}: expected 400 from CreateSequenceStore, got {:?}",
                answered.body
            );
            assert_eq!(
                answered.error_code(),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {:?}",
                answered.body
            );
            assert_eq!(
                answered.message(),
                expected_message,
                "case {case:?}: expected {expected_message:?}, got {:?}",
                answered.message()
            );
            // The refused create wrote nothing: no store of that name exists.
            let listed = listed_names(&router, &name).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: expected no store of that name, got {listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_update_follows_the_same_rule_and_leaves_the_record_as_it_stood_when_refused() {
    let router = emulator();
    let granted = "omics-update-granted";
    let elsewhere = "omics-update-granted-later";
    let ungranted = "omics-update-ungranted";
    for bucket in [granted, elsewhere, ungranted] {
        given_bucket(&router, bucket).await;
    }
    for bucket in [granted, elsewhere] {
        given_bucket_policy(
            &router,
            bucket,
            &write_grant(
                OMICS_SERVICE_PRINCIPAL,
                &format!("arn:aws:s3:::{bucket}/*"),
                ACCOUNT,
            ),
        )
        .await;
    }

    let configured = format!("s3://{granted}/{FALLBACK_PREFIX}");
    let created = create_store(
        &router,
        &json!({ "name": "updated store", "fallbackLocation": configured }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: the create into a granted bucket must succeed, got {:?}",
        created.body
    );
    let id = created
        .at("id")
        .as_str()
        .expect("the create reported an id")
        .to_string();

    // An update pointing the store at a bucket nothing opens to this service is refused, and
    // the record keeps the location it was created with.
    let refused = update_store(
        &router,
        &id,
        &json!({ "fallbackLocation": format!("s3://{ungranted}/{FALLBACK_PREFIX}") }),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case \"an update into an ungranted bucket\": expected 400, got {:?}",
        refused.body
    );
    assert_eq!(
        refused.error_code(),
        "ValidationException",
        "case \"an update into an ungranted bucket\": expected ValidationException, got {:?}",
        refused.body
    );
    assert_eq!(
        refused.message(),
        refusal_message(),
        "case \"an update into an ungranted bucket\": expected the service's own sentence, got {:?}",
        refused.message()
    );
    let read = get_store(&router, &id).await;
    assert_eq!(
        read.at("fallbackLocation"),
        json!(configured),
        "case \"an update into an ungranted bucket\": the record must keep its location, got {:?}",
        read.body
    );
    assert_eq!(
        read.at("updateTime"),
        Value::Null,
        "case \"an update into an ungranted bucket\": a refused update stamps nothing, got {:?}",
        read.body
    );

    // An update pointing it at a bucket that DOES open itself to this service is applied.
    let moved = format!("s3://{elsewhere}/{FALLBACK_PREFIX}");
    let applied = update_store(&router, &id, &json!({ "fallbackLocation": moved })).await;
    assert_eq!(
        applied.status, 200,
        "case \"an update into a granted bucket\": expected 200, got {:?}",
        applied.body
    );
    let read = get_store(&router, &id).await;
    assert_eq!(
        read.at("fallbackLocation"),
        json!(moved),
        "case \"an update into a granted bucket\": expected the new location, got {:?}",
        read.body
    );
}
