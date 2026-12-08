// SPDX-License-Identifier: CC0-1.0

//! A constraint the `/revocations` route publishes on one of its members is refused at the
//! same point by BOTH endpoints that serve the route.
//!
//! RULE under test: a constraint the route's published contract declares on an input member
//! is judged by the request's boundary walk, which runs before the operation's handler — so
//! it preempts every rule that handler takes, its value rules and its authorization decision
//! alike, and a request that violates such a constraint beside anything else is refused for
//! the constraint, in the clause the boundary walk words, at either endpoint. The character
//! class of `platformId` is such a constraint: the data plane's copy of the operation
//! carries it as `@pattern`
//! (`smithy_query(query="operation", operation="GetRevocationStatus",
//! model_path="services/service-com-amazonaws-signerdata-signerdataplane/smithy-model/com-amazonaws-signerdata-signerdataplane.json")`
//! reads `"platformId": {… "pattern": "^[a-zA-Z0-9_-]+$"}`), while the control plane's copy
//! omits the trait (the same query on
//! `services/service-com-amazonaws-signer-wallabyservice/smithy-model/com-amazonaws-signer-wallabyservice.json`
//! reads `"platformId": {"target": "PlatformId", "httpQuery": "platformId",
//! "required": true}`), so that endpoint has to state the published class itself — and it
//! has to state it where the walk would have taken it, or one request is refused for two
//! different members at the two endpoints of the one route.
//!
//! Only a cross-service suite can pin this as a client meets it: `GET /revocations` is
//! served by Signer's control plane
//! (`services/service-com-amazonaws-signer-wallabyservice`), which holds the revocation
//! records, and by Signer's data plane
//! (`services/service-com-amazonaws-signerdata-signerdataplane`), which holds none of its
//! own; which of them answers a request is resolved from that request's credential scope,
//! and the authorization rows need IAM to hold the document and STS to mint the session the
//! call is signed with.
//!
//! The rows vary what the rule generalises over: WHICH character puts the `platformId`
//! outside the published class and where in the value it sits, WHICH other member of the
//! same request is miswritten beside it and which rule of the handler that member would
//! have earned (the timestamp rule, the two ARN rules, the certificate-identifier rule, the
//! batch cap), and HOW MANY of them are miswritten at once. The in-class rows are the
//! negative controls: with the published class satisfied the rules below decide, in the
//! order the model declares the members, at either endpoint.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The form-encoder every awsQuery suite of this crate shares, and the reader that pulls one
// element's text out of an XML answer: each written ONCE, in the sibling that owns it.
use crate::query_wire::{element, form_encode};

/// The region every request here is signed for and every ARN below carries.
const REGION: &str = "us-west-2";

/// AWS Signer's signing name, which is also its CONTROL plane's endpoint prefix.
const SIGNER: &str = "signer";

/// The endpoint prefix of Signer's DATA plane, which publishes the same `/revocations`
/// route behind its own endpoint.
const DATA_SIGNER: &str = "data-signer";

/// Both endpoints of the one route, so every row below is asked at each of them.
const ENDPOINTS: [&str; 2] = [SIGNER, DATA_SIGNER];

/// The long-term key every emulator publishes, which is the account's own credential. No IAM
/// document bounds it, so a request signed with it reaches the operation's own rules.
const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// `iam`'s and `sts`' own awsQuery API versions, the `Version` each setup call carries.
const IAM_API_VERSION: &str = "2010-05-08";
const STS_API_VERSION: &str = "2011-06-15";

/// The role the authorization rows' session is a session of, the name of its inline
/// document, and the name the session is minted under.
const ROLE: &str = "signer_reader";
const ROLE_POLICY_NAME: &str = "inline";
const SESSION_NAME: &str = "revocation-read-1";

/// The character class the route publishes for `platformId`, written out HERE rather than
/// read from a crate: the expression is quoted by the refusal, so it is the requirement, and
/// a drift in what either endpoint answers has to fail this suite instead of travelling with
/// it. Source: the `@pattern` the data plane's model declares on `PlatformId` (see this
/// module's header).
const PLATFORM_ID_PATTERN: &str = "^[a-zA-Z0-9_-]+$";

/// A `platformId` INSIDE the published class that the catalog publishes no platform for: the
/// value the negative-control rows carry, so with the class satisfied the rules below are
/// what decide.
const IN_CLASS_UNPUBLISHED_PLATFORM: &str = "Notation_OCI_2";

/// A `platformId` the catalog does publish, for the row every rule admits.
const PUBLISHED_PLATFORM: &str = "AWSLambda-SHA384-ECDSA";

/// The modelled error shape a refusal of a request's own values names, and the one an
/// unauthorized call names.
const VALIDATION: &str = "ValidationException";
const ACCESS_DENIED: &str = "AccessDeniedException";

/// A `certificateHashes` entry of the documented shape: hexadecimal, and between 128 and 256
/// characters — two digests end to end, the subject certificate's TBS hash followed by its
/// parent CA's.
fn well_formed_hash() -> String {
    "ab".repeat(96)
}

/// The four services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These cases exercise operation behaviour, not request signing.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_signer_wallabyservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_signerdata_signerdataplane::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name` and whose
/// credential is `access_key_id`: the router resolves which service serves a request from
/// that scope's service field, and each endpoint reads the caller and the region it answers
/// for from it. No signature is verified — request authentication is off on this router.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    )
}

/// One answer, as a client reads it: the status, the modelled shape its `__type` names, and
/// its `message` (both empty for a success).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answer {
    status: u16,
    code: String,
    message: String,
    body: String,
}

impl Answer {
    /// What two endpoints of one route owe one request alike: the status, the modelled shape
    /// and the sentence. The raw body is not compared — each endpoint's `__type` names the
    /// shape in ITS OWN model's namespace, which is a fact about which service answered and
    /// not about what the request was refused for.
    fn judgement(&self) -> (u16, &str, &str) {
        (self.status, self.code.as_str(), self.message.as_str())
    }
}

/// One `GET` at the endpoint `signing_name` names, signed with `access_key_id`.
async fn get(
    router: &MultiServiceRouter,
    access_key_id: &str,
    signing_name: &str,
    path: &str,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("authorization", authorization(access_key_id, signing_name))
        .body(bytes::Bytes::new())
        .expect("a well-formed restJson1 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = response.into_body();
    let parsed: Value = if answered.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&answered).unwrap_or(Value::Null)
    };
    let raw_code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Answer {
        status,
        code: raw_code
            .split('#')
            .next_back()
            .unwrap_or(raw_code)
            .to_string(),
        message: parsed
            .get("message")
            .or_else(|| parsed.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        body: parsed.to_string(),
    }
}

/// One awsQuery form call to `signing_name`, signed with the account's own credential,
/// reported as `(status, the XML text the wire carried)`. Used by the setup the
/// authorization rows need.
async fn query(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(AMBIENT_KEY, signing_name))
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// The query string `GetRevocationStatus` binds its five `@required` members to, with the
/// list member repeated once per entry — the wire form of an `@httpQuery` list. Each value
/// is percent-encoded the way an SDK sends one, through the encoder this test crate keeps
/// once ([`crate::query_wire::form_encode`]): a value outside the unreserved set — a space,
/// a `+`, an ARN's `:` and `/`, a character outside ASCII — is escaped, so each endpoint
/// sees exactly the bytes the case names.
fn revocation_query(
    signature_timestamp: &str,
    platform_id: &str,
    profile_version_arn: &str,
    job_arn: &str,
    hashes: &[String],
) -> String {
    let mut parameters: Vec<(&str, String)> = vec![
        ("signatureTimestamp", signature_timestamp.to_string()),
        ("platformId", platform_id.to_string()),
        ("profileVersionArn", profile_version_arn.to_string()),
        ("jobArn", job_arn.to_string()),
    ];
    for hash in hashes {
        parameters.push(("certificateHashes", hash.clone()));
    }
    let query = parameters
        .iter()
        .map(|(name, value)| format!("{name}={}", form_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    format!("/revocations?{query}")
}

/// An instant the present has long passed, as a `@httpQuery` timestamp renders it: a
/// signature is made before its revocation is checked.
fn past_instant() -> String {
    DateTime::from_secs(1_700_000_000)
        .fmt(Format::DateTime)
        .expect("an epoch-based instant renders as date-time")
}

/// An instant the service's present time has not reached, which names no signature that can
/// exist — the value the timestamp rule refuses.
fn future_instant() -> String {
    let ahead = SystemTime::now() + Duration::from_secs(3_600);
    DateTime::from(ahead)
        .fmt(Format::DateTime)
        .expect("an instant an hour ahead renders as date-time")
}

/// A well-formed signing-profile VERSION ARN of this account and region. Shape is all either
/// endpoint judges, so it names no profile anything created.
fn profile_version_arn(profile: &str) -> String {
    format!(
        "arn:aws:signer:{REGION}:{}:/signing-profiles/{profile}/aaaaaaaaaa",
        ::engine::emulator_account_id()
    )
}

/// A well-formed signing-job ARN of this account and region, in the same resource form.
fn job_arn(job_id: &str) -> String {
    format!(
        "arn:aws:signer:{REGION}:{}:/signing-jobs/{job_id}",
        ::engine::emulator_account_id()
    )
}

/// The whole refusal a `platformId` outside the published class takes, as the boundary walk
/// words a constraint violation: the envelope over one clause, naming the member path,
/// echoing the rejected value, and quoting the expression it had to satisfy.
fn pattern_refusal(value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'platformId' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {PLATFORM_ID_PATTERN}"
    )
}

/// What a row's refusal must say: the whole sentence, for the clause this rule is about, or
/// the text it must carry, for a rule whose own wording other suites pin.
#[derive(Debug, Clone)]
enum Refusal {
    Whole(String),
    Carries(String),
}

/// One request that miswrites its `platformId`, or does not, beside another member — and the
/// refusal both endpoints owe it.
struct Row {
    case: &'static str,
    platform_id: String,
    signature_timestamp: String,
    profile_version_arn: String,
    job_arn: String,
    hashes: Vec<String>,
    refusal: Refusal,
}

#[tokio::test]
async fn a_published_constraint_is_refused_before_every_value_rule_at_either_endpoint() {
    let router = build_router();
    let good_profile = profile_version_arn("release_profile");
    let good_job = job_arn("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
    let good_hash = well_formed_hash();
    // Values a rule of the handler refuses: a value of the modelled length (20..2048) that
    // is no ARN at all, an ARN of another service, an entry that is no pair of digests, and
    // a batch past the cap one request may ask about.
    let not_an_arn = "a".repeat(68);
    let another_services_arn = format!(
        "arn:aws:iam::{}:user/not-a-signing-job",
        ::engine::emulator_account_id()
    );
    let bad_hash = "not-a-digest".to_string();
    let oversized_batch: Vec<String> = (0..6)
        .map(|ordinal| format!("{}{ordinal:02}", "cd".repeat(95)))
        .collect();

    let rows: Vec<Row> = vec![
        Row {
            case: "a space in the platform id beside a future timestamp",
            platform_id: "bad id".to_string(),
            signature_timestamp: future_instant(),
            profile_version_arn: good_profile.clone(),
            job_arn: good_job.clone(),
            hashes: vec![good_hash.clone()],
            refusal: Refusal::Whole(pattern_refusal("bad id")),
        },
        Row {
            case: "a dot in the platform id beside a profileVersionArn that is no ARN",
            platform_id: "plat.form".to_string(),
            signature_timestamp: past_instant(),
            profile_version_arn: not_an_arn.clone(),
            job_arn: good_job.clone(),
            hashes: vec![good_hash.clone()],
            refusal: Refusal::Whole(pattern_refusal("plat.form")),
        },
        Row {
            case: "a plus in the platform id beside a jobArn of another service",
            platform_id: "Notation+OCI".to_string(),
            signature_timestamp: past_instant(),
            profile_version_arn: good_profile.clone(),
            job_arn: another_services_arn.clone(),
            hashes: vec![good_hash.clone()],
            refusal: Refusal::Whole(pattern_refusal("Notation+OCI")),
        },
        Row {
            case: "a published platform id with a space in it beside a malformed hash",
            platform_id: "AWSLambda SHA384-ECDSA".to_string(),
            signature_timestamp: past_instant(),
            profile_version_arn: good_profile.clone(),
            job_arn: good_job.clone(),
            hashes: vec![bad_hash.clone()],
            refusal: Refusal::Whole(pattern_refusal("AWSLambda SHA384-ECDSA")),
        },
        Row {
            case: "a slash in the platform id beside a batch past the cap",
            platform_id: "a/b".to_string(),
            signature_timestamp: past_instant(),
            profile_version_arn: good_profile.clone(),
            job_arn: good_job.clone(),
            hashes: oversized_batch.clone(),
            refusal: Refusal::Whole(pattern_refusal("a/b")),
        },
        Row {
            case: "a platform id outside ASCII beside three other miswritten values",
            platform_id: "plätform".to_string(),
            signature_timestamp: future_instant(),
            profile_version_arn: not_an_arn.clone(),
            job_arn: another_services_arn.clone(),
            hashes: vec![bad_hash.clone()],
            refusal: Refusal::Whole(pattern_refusal("plätform")),
        },
        // The negative controls: the published class is satisfied, so the rules below decide
        // in the order the model declares the members — the timestamp first, then the
        // platform catalog, then the two ARNs, then the entries.
        Row {
            case: "an in-class platform id beside a future timestamp",
            platform_id: IN_CLASS_UNPUBLISHED_PLATFORM.to_string(),
            signature_timestamp: future_instant(),
            profile_version_arn: good_profile.clone(),
            job_arn: good_job.clone(),
            hashes: vec![good_hash.clone()],
            refusal: Refusal::Carries("Invalid signatureTimestamp:".to_string()),
        },
        Row {
            case: "an in-class platform id the catalog publishes nothing for",
            platform_id: IN_CLASS_UNPUBLISHED_PLATFORM.to_string(),
            signature_timestamp: past_instant(),
            profile_version_arn: not_an_arn.clone(),
            job_arn: good_job.clone(),
            hashes: vec![bad_hash.clone()],
            refusal: Refusal::Carries(format!(
                "Invalid platformId: {IN_CLASS_UNPUBLISHED_PLATFORM}"
            )),
        },
        Row {
            case: "a published platform id beside a profileVersionArn that is no ARN",
            platform_id: PUBLISHED_PLATFORM.to_string(),
            signature_timestamp: past_instant(),
            profile_version_arn: not_an_arn.clone(),
            job_arn: good_job.clone(),
            hashes: vec![good_hash.clone()],
            refusal: Refusal::Carries(format!("Invalid profileVersionArn: {not_an_arn}")),
        },
        Row {
            case: "a published platform id beside a malformed certificate hash",
            platform_id: PUBLISHED_PLATFORM.to_string(),
            signature_timestamp: past_instant(),
            profile_version_arn: good_profile.clone(),
            job_arn: good_job.clone(),
            hashes: vec![bad_hash.clone()],
            refusal: Refusal::Carries("Certificate hash not-a-digest".to_string()),
        },
    ];

    for row in &rows {
        let path = revocation_query(
            &row.signature_timestamp,
            &row.platform_id,
            &row.profile_version_arn,
            &row.job_arn,
            &row.hashes,
        );
        let mut answers = Vec::with_capacity(ENDPOINTS.len());
        for endpoint in ENDPOINTS {
            let case = format!("{} at {endpoint}", row.case);
            let answer = get(&router, AMBIENT_KEY, endpoint, &path).await;
            assert_eq!(
                (answer.status, answer.code.as_str()),
                (400, VALIDATION),
                "case {case:?}: expected the modelled 400 {VALIDATION}, got {} {} ({})",
                answer.status,
                answer.code,
                answer.body
            );
            match &row.refusal {
                Refusal::Whole(expected) => assert_eq!(
                    &answer.message, expected,
                    "case {case:?}: expected the refusal {expected:?}, got {:?}",
                    answer.message
                ),
                Refusal::Carries(expected) => assert!(
                    answer.message.contains(expected.as_str()),
                    "case {case:?}: the refusal must carry {expected:?}, got {:?}",
                    answer.message
                ),
            }
            answers.push(answer);
        }
        assert_eq!(
            answers[0].judgement(),
            answers[1].judgement(),
            "case {:?}: both endpoints of the one route must refuse one request alike, got \
             {:?} at {SIGNER} and {:?} at {DATA_SIGNER}",
            row.case,
            answers[0],
            answers[1]
        );
    }
}

/// A role trust policy admitting this account's own principals to `sts:AssumeRole`.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
            "Action": "sts:AssumeRole",
        }],
    })
}

/// A policy allowing every action of this service everywhere, with `action` denied: the
/// shape of the control a client fences one call off with.
fn allow_all_but(action: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": format!("{SIGNER}:*"), "Resource": "*" },
            { "Effect": "Deny", "Action": action, "Resource": "*" },
        ],
    })
}

/// The access key id one session was minted under: the credential a later request signs
/// with, whose principal the denying document is in force on.
async fn given_denied_session(router: &MultiServiceRouter, action: &str) -> String {
    let (status, created) = query(
        router,
        "iam",
        format!(
            "Action=CreateRole&Version={IAM_API_VERSION}&RoleName={ROLE}\
             &AssumeRolePolicyDocument={}",
            form_encode(&trust_policy().to_string())
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup CreateRole({ROLE:?}): expected 200, got {status} {created}"
    );

    let (status, stored) = query(
        router,
        "iam",
        format!(
            "Action=PutRolePolicy&Version={IAM_API_VERSION}&RoleName={ROLE}\
             &PolicyName={ROLE_POLICY_NAME}&PolicyDocument={}",
            form_encode(&allow_all_but(action).to_string())
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup PutRolePolicy({ROLE:?}): expected 200, got {status} {stored}"
    );

    let role_arn = format!("arn:aws:iam::{}:role/{ROLE}", ::engine::emulator_account_id());
    let (status, assumed) = query(
        router,
        "sts",
        format!(
            "Action=AssumeRole&Version={STS_API_VERSION}&RoleArn={}\
             &RoleSessionName={SESSION_NAME}",
            form_encode(&role_arn)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup AssumeRole({ROLE:?}): expected 200, got {status} {assumed}"
    );
    element(&assumed, "AccessKeyId")
}

#[tokio::test]
async fn a_published_constraint_is_refused_before_the_authorization_decision_at_either_endpoint()
{
    let router = build_router();
    let action = format!("{SIGNER}:GetRevocationStatus");
    let denied_key = given_denied_session(&router, &action).await;
    let good_profile = profile_version_arn("release_profile");
    let good_job = job_arn("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
    let good_hash = well_formed_hash();

    // (case, the platformId the request carries, the status and shape it is answered with,
    // and the refusal the published constraint owes it where it is violated)
    type DecidedRow = (&'static str, &'static str, u16, &'static str, Option<String>);
    let rows: Vec<DecidedRow> = vec![
        // The control: the published class is satisfied, so the request reaches the
        // handler and the caller's own document decides it.
        (
            "a published platform id under a denying document",
            PUBLISHED_PLATFORM,
            403,
            ACCESS_DENIED,
            None,
        ),
        // The same caller, the same document, one member outside the published class: the
        // boundary walk refuses it before the handler decides anything.
        (
            "a platform id outside the published class under a denying document",
            "bad id",
            400,
            VALIDATION,
            Some(pattern_refusal("bad id")),
        ),
        (
            "a platform id the class excludes for its last character",
            "Notation-OCI-SHA384-ECDSA!",
            400,
            VALIDATION,
            Some(pattern_refusal("Notation-OCI-SHA384-ECDSA!")),
        ),
    ];

    for (case, platform_id, expected_status, expected_code, expected_message) in rows {
        let path = revocation_query(
            &past_instant(),
            platform_id,
            &good_profile,
            &good_job,
            std::slice::from_ref(&good_hash),
        );
        let mut answers = Vec::with_capacity(ENDPOINTS.len());
        for endpoint in ENDPOINTS {
            let at = format!("{case} at {endpoint}");
            let answer = get(&router, &denied_key, endpoint, &path).await;
            assert_eq!(
                (answer.status, answer.code.as_str()),
                (expected_status, expected_code),
                "case {at:?}: expected {expected_status} {expected_code}, got {} {} ({})",
                answer.status,
                answer.code,
                answer.body
            );
            if let Some(expected) = &expected_message {
                assert_eq!(
                    &answer.message, expected,
                    "case {at:?}: expected the refusal {expected:?}, got {:?}",
                    answer.message
                );
            }
            answers.push(answer);
        }
        assert_eq!(
            answers[0].judgement(),
            answers[1].judgement(),
            "case {case:?}: both endpoints of the one route must answer one request alike, got \
             {:?} at {SIGNER} and {:?} at {DATA_SIGNER}",
            answers[0],
            answers[1]
        );
    }
}

#[tokio::test]
async fn a_request_every_published_constraint_and_rule_admits_is_served_at_either_endpoint() {
    let router = build_router();
    let good_hash = well_formed_hash();

    // The rows differ in how many certificate identifiers the request carries beside the two
    // entities it asks about, which is what the list member generalises over.
    let batches: Vec<Vec<String>> = vec![
        vec![good_hash.clone()],
        vec![good_hash.clone(), "ef".repeat(64)],
        vec![good_hash.clone(), "ef".repeat(64), "12".repeat(128)],
    ];

    for (ordinal, hashes) in batches.iter().enumerate() {
        let path = revocation_query(
            &past_instant(),
            PUBLISHED_PLATFORM,
            &profile_version_arn("release_profile"),
            &job_arn("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
            hashes,
        );
        for endpoint in ENDPOINTS {
            let case = format!("{} certificate hashes at {endpoint}", hashes.len());
            let answer = get(&router, AMBIENT_KEY, endpoint, &path).await;
            assert_eq!(
                (answer.status, answer.code.as_str()),
                (200, ""),
                "case {case:?} (row {ordinal}): a request every rule admits must be served, got \
                 {} {} ({})",
                answer.status,
                answer.code,
                answer.body
            );
            // Nothing the request names is revoked, and the member reports that as an empty
            // list rather than as an absent member.
            assert_eq!(
                answer.body, "{\"revokedEntities\":[]}",
                "case {case:?} (row {ordinal}): expected an empty revokedEntities, got {}",
                answer.body
            );
        }
    }
}
