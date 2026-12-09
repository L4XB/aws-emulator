// SPDX-License-Identifier: CC0-1.0

//! What a polling configuration session is served once the bytes behind the DEPLOYED
//! configuration version are replaced in place.
//!
//! RULE: a poll of a configuration session is served the configuration in force for its
//! triple, and answers the modelled "the client already has the latest version" — an empty
//! payload and no `Version-Label` (`smithy_query(query="operation",
//! operation="GetLatestConfiguration")`) — only when the configuration in force IS the one
//! that session has already been served, its content included. A store's identity of a
//! version says WHICH version is in force and not what is in it: an object written into a
//! bucket whose versioning is not enabled is stored with no id of its own, is addressed as
//! the `null` version, and a later write of that key replaces those bytes while the id stays
//! `null` — so a poll resolving the same version with different content has a change to
//! deliver, and the live read it just made is what it must serve.
//!
//! Only a cross-service suite can state that end to end: Amazon S3 owns the bucket, the
//! object and whether a write of a key supersedes the stored version or replaces it, the
//! AppConfig control plane owns the configuration profile and the deployment that puts one
//! version in force, and what a running application receives is read where that application
//! reads it — out of the AppConfig DATA plane, through a session it keeps polling.
//! `appconfig_s3_sourced_configuration.rs` states the pinning half of the rule for a bucket
//! that DOES keep its superseded versions, where a write of the key mints a version no
//! deployment names.
//!
//! The rows differ along what the rule generalises over: whether the bucket keeps its
//! superseded versions (the last row does, and is the control), the shape of the object key,
//! the media type the object was written with (a type the write named, and none at all), the
//! bytes of each write, and the Region every call of the row is signed for.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::form_encode;

/// The Region most rows are signed for; one row uses [`OTHER_REGION`] instead, so nothing here
/// can pass by resolving a source at a Region the request never named.
const REGION: &str = "us-east-1";

/// See [`REGION`].
const OTHER_REGION: &str = "eu-west-2";

/// The media type a JSON body travels with.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The media type Amazon S3's own REST requests travel with.
const XML_CONTENT_TYPE: &str = "application/xml";

/// The namespace Amazon S3's own request documents carry.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The media type Amazon S3 describes an object stored by a write that named none by (the
/// default `Content-Type` of a stored object).
const DEFAULT_OBJECT_CONTENT_TYPE: &str = "binary/octet-stream";

/// How the one version of an object in a bucket that is not versioning-enabled is addressed:
/// such a write mints no id, and "all objects added to the bucket receive the version ID
/// null", so this is the selector a deployment of that object names.
const NULL_VERSION_ID: &str = "null";

/// The `DeploymentState` values a deployment can no longer leave
/// (`smithy_query(query="shape", shape="DeploymentState")`).
const TERMINAL_STATES: &[&str] = &["COMPLETE", "ROLLED_BACK", "REVERTED"];

/// How often work the clock owes — a deployment settling, a rollout reaching a session — is
/// looked for again, and how long the looking goes on.
///
/// Those spans belong to the services that own them, so nothing here sleeps on their behalf:
/// every wait is on the CONDITION, and each deadline is a ceiling on the WAIT and nothing
/// else, generous enough that a loaded host cannot decide any outcome. No assertion here is
/// about how long anything took.
const LOOK: Duration = Duration::from_millis(50);
/// See [`LOOK`].
const SETTLED_BY: Duration = Duration::from_secs(120);
/// See [`LOOK`].
const OBSERVED_BY: Duration = Duration::from_secs(60);

/// One row: the object a profile points at, whether its bucket keeps superseded versions, and
/// the two writes the row makes at that one key.
#[derive(Debug)]
struct Row {
    /// The row's name, which every assertion of it reports.
    case: &'static str,
    /// The Region every call of this row is signed for, and so the Region its bucket is
    /// created in and its session is polled at.
    region: &'static str,
    bucket: &'static str,
    /// The object key inside that bucket, which both writes of the row address.
    key: &'static str,
    /// Whether the bucket's versioning is turned on, which is what decides whether the second
    /// write supersedes the deployed version or replaces its bytes in place.
    versioned: bool,
    /// The `Content-Type` each write of the object carries; `None` for a write that names
    /// none, which the object store describes by its own default media type.
    content_type: Option<&'static str>,
    /// The media type a poll must report, which is the one the object carries.
    served_content_type: &'static str,
    /// The content of the write the deployment names.
    first: &'static str,
    /// The content written at the SAME key afterwards, with no deployment in between.
    second: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a JSON object at a top-level key of a bucket that is not versioning-enabled",
        region: REGION,
        bucket: "appconfigdata-replaced-json",
        key: "config.json",
        versioned: false,
        content_type: Some(JSON_CONTENT_TYPE),
        served_content_type: JSON_CONTENT_TYPE,
        first: r#"{"feature": "on"}"#,
        second: r#"{"feature": "off"}"#,
    },
    Row {
        case: "an object whose key carries separators, written with no media type, in another \
               Region",
        region: OTHER_REGION,
        bucket: "appconfigdata-replaced-nested",
        key: "my-app/eu-west-2/flags",
        versioned: false,
        content_type: None,
        served_content_type: DEFAULT_OBJECT_CONTENT_TYPE,
        first: "alpha,beta",
        second: "alpha,beta,gamma",
    },
    Row {
        case: "an object in a versioning-enabled bucket, where the write supersedes rather than \
               replaces",
        region: REGION,
        bucket: "appconfigdata-superseded-yaml",
        key: "config.yaml",
        versioned: true,
        content_type: Some("application/x-yaml"),
        served_content_type: "application/x-yaml",
        first: "feature: on\n",
        second: "feature: off\n",
    },
];

/// What the DEPLOYED version holds once the row's second write has been made: the bytes that
/// write left in place, unless the bucket keeps the superseded version, in which case the
/// deployed version is untouched and still holds the first write's bytes.
fn after_the_second_write(row: &Row) -> &'static str {
    if row.versioned {
        row.first
    } else {
        row.second
    }
}

/// The emulator as it is ASSEMBLED, on one engine: the object a profile points at is a record
/// of this emulator's own Amazon S3, and the configuration a client polls is the one
/// AppConfig's data plane resolves against it.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The suite exercises the services, not SigV4: each call carries a credential scope so the
    // router can name the target service, without a computed signature.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name` and `region`,
/// which is what routes the request and what each handler reads its Region from. The signature
/// is never checked: this router runs with request authentication off.
fn authorization(signing_name: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// What one dispatched request answered.
struct Answered {
    status: u16,
    headers: ::http::HeaderMap,
    body: Bytes,
}

impl Answered {
    /// The body as JSON, or `Value::Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&self.body).to_string()))
    }

    /// The body as text, which is also what an assertion's failure message quotes.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// One top-level string member of a JSON body.
    fn string(&self, member: &str) -> Option<String> {
        self.json()
            .get(member)
            .and_then(Value::as_str)
            .map(ToString::to_string)
    }

    /// One response header, as text.
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }
}

/// One call to make: the endpoint host it is addressed at, the credential scope that routes it
/// to the service claiming it and the Region it is signed for, and how that service's protocol
/// carries it.
struct Call<'a> {
    service: &'a str,
    signing_name: &'a str,
    region: &'a str,
    method: &'a str,
    uri: &'a str,
}

/// Dispatch one request at `call`'s endpoint, carrying `headers` and `body`.
async fn dispatch(
    router: &MultiServiceRouter,
    call: &Call<'_>,
    headers: &[(&str, String)],
    body: &[u8],
) -> Answered {
    let host = format!("{}.{}.amazonaws.com", call.service, call.region);
    let mut request = ::http::Request::builder()
        .method(call.method)
        .uri(format!("https://{host}{}", call.uri))
        .header("host", host.clone())
        .header(
            "authorization",
            authorization(call.signing_name, call.region),
        );
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_vec()))
                .expect("the test request is well formed"),
        )
        .await;
    let (parts, body) = response.into_parts();
    Answered {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// One call to Amazon S3's own REST wire, path-addressed.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    headers: &[(&str, String)],
    body: &[u8],
) -> Answered {
    dispatch(
        router,
        &Call {
            service: "s3",
            signing_name: "s3",
            region,
            method,
            uri,
        },
        headers,
        body,
    )
    .await
}

/// One AppConfig CONTROL-plane call carrying a JSON body.
async fn appconfig(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> Answered {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        body.to_string().into_bytes()
    };
    dispatch(
        router,
        &Call {
            service: "appconfig",
            signing_name: "appconfig",
            region,
            method,
            uri,
        },
        &[("content-type", JSON_CONTENT_TYPE.to_string())],
        &payload,
    )
    .await
}

/// One AppConfig DATA-plane call, as a polling client makes one. Both of AppConfig's APIs sign
/// as `appconfig`, whichever endpoint a client addresses.
async fn appconfigdata(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> Answered {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        body.to_string().into_bytes()
    };
    dispatch(
        router,
        &Call {
            service: "appconfigdata",
            signing_name: "appconfig",
            region,
            method,
            uri,
        },
        &[("content-type", JSON_CONTENT_TYPE.to_string())],
        &payload,
    )
    .await
}

/// Create `bucket` in `region`, turning its versioning on only when the row asks for it: a
/// bucket left as created keeps no superseded version of a key, which is the state the rule
/// under test is about.
async fn given_bucket(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    versioned: bool,
) {
    // "If you don't specify a Region, the bucket is created in the US East (N. Virginia)
    // Region (us-east-1) by default" (`CreateBucketConfiguration$LocationConstraint`), and
    // that Region is named by the ABSENCE of a constraint rather than by its own code.
    let configuration = match region {
        "us-east-1" => String::new(),
        region => format!(
            "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\"><LocationConstraint>{region}\
             </LocationConstraint></CreateBucketConfiguration>"
        ),
    };
    let created = s3(
        router,
        region,
        "PUT",
        &format!("/{bucket}"),
        &[("content-type", XML_CONTENT_TYPE.to_string())],
        configuration.as_bytes(),
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: CreateBucket({bucket:?}) must succeed, got {} with {}",
        created.status,
        created.text()
    );
    if !versioned {
        return;
    }
    let versioning = s3(
        router,
        region,
        "PUT",
        &format!("/{bucket}?versioning"),
        &[("content-type", XML_CONTENT_TYPE.to_string())],
        format!(
            "<VersioningConfiguration xmlns=\"{S3_XMLNS}\"><Status>Enabled</Status>\
             </VersioningConfiguration>"
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(
        versioning.status,
        200,
        "case {case:?}: PutBucketVersioning({bucket:?}) must succeed, got {} with {}",
        versioning.status,
        versioning.text()
    );
}

/// Write `bucket`/`key` through Amazon S3's own wire, and answer the `VersionId` it minted —
/// `None` for a bucket that mints none, where the write replaces the one version the key has.
async fn put_object(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    key: &str,
    content_type: Option<&str>,
    body: &str,
) -> Option<String> {
    let headers: Vec<(&str, String)> = content_type
        .map(|value| vec![("content-type", value.to_string())])
        .unwrap_or_default();
    let written = s3(
        router,
        region,
        "PUT",
        &format!("/{bucket}/{key}"),
        &headers,
        body.as_bytes(),
    )
    .await;
    assert_eq!(
        written.status,
        200,
        "case {case:?}: PutObject({bucket:?}/{key:?}) must succeed, got {} with {}",
        written.status,
        written.text()
    );
    written.header("x-amz-version-id")
}

/// The bytes Amazon S3 itself serves for ONE version of `bucket`/`key` — the store of record
/// this suite's premise is read from, so nothing below passes against a version whose content
/// is not what the row expects.
async fn object_version(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    key: &str,
    version_id: &str,
) -> String {
    let read = s3(
        router,
        region,
        "GET",
        &format!("/{bucket}/{key}?versionId={}", form_encode(version_id)),
        &[],
        &[],
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: GetObject({bucket:?}/{key:?}, {version_id:?}) must succeed, got {} with \
         {}",
        read.status,
        read.text()
    );
    read.text()
}

/// One minted id out of a 201 answer.
fn minted_id(case: &str, what: &str, answered: &Answered) -> String {
    assert_eq!(
        answered.status,
        201,
        "case {case:?}: {what} must be created, got {} with {}",
        answered.status,
        answered.text()
    );
    answered
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: {what} answered no Id: {}", answered.text()))
}

/// The ARN of the role AppConfig reads an external source through. A `RetrievalRoleArn` is
/// "required for all other sources that store your configuration" (`smithy_query(query="doc",
/// shape="CreateConfigurationProfileRequest", member="RetrievalRoleArn")`), so every row
/// carries one.
fn retrieval_role_arn(suffix: &str) -> String {
    ::engine::emulator_arn("iam", "", &format!("role/appconfig-retrieval-{suffix}"))
}

/// One row's AppConfig hierarchy as the control plane minted it, with the Region its calls are
/// signed for: what a deployment is started against, and what a session polls.
struct Hierarchy {
    region: &'static str,
    application: String,
    environment: String,
    profile: String,
    strategy: String,
}

/// The AppConfig hierarchy a row deploys in: an application, an environment, a configuration
/// profile pointing at `location_uri`, and a strategy that reaches every target at once.
async fn given_hierarchy(
    router: &MultiServiceRouter,
    case: &str,
    region: &'static str,
    suffix: &str,
    location_uri: &str,
) -> Hierarchy {
    let application = minted_id(
        case,
        "the application",
        &appconfig(
            router,
            region,
            "POST",
            "/applications",
            &json!({"Name": format!("replaced-version-app-{suffix}")}),
        )
        .await,
    );
    let environment = minted_id(
        case,
        "the environment",
        &appconfig(
            router,
            region,
            "POST",
            &format!("/applications/{application}/environments"),
            &json!({"Name": format!("replaced-version-env-{suffix}")}),
        )
        .await,
    );
    let profile = minted_id(
        case,
        "the configuration profile",
        &appconfig(
            router,
            region,
            "POST",
            &format!("/applications/{application}/configurationprofiles"),
            &json!({
                "Name": format!("replaced-version-profile-{suffix}"),
                "LocationUri": location_uri,
                "RetrievalRoleArn": retrieval_role_arn(suffix),
                "Type": "AWS.Freeform",
            }),
        )
        .await,
    );
    let strategy = minted_id(
        case,
        "the deployment strategy",
        &appconfig(
            router,
            region,
            "POST",
            "/deploymentstrategies",
            &json!({
                "Name": format!("replaced-version-fast-{suffix}"),
                "DeploymentDurationInMinutes": 0,
                "FinalBakeTimeInMinutes": 0,
                "GrowthFactor": 100,
                "GrowthType": "LINEAR",
                "ReplicateTo": "NONE",
            }),
        )
        .await,
    );
    Hierarchy {
        region,
        application,
        environment,
        profile,
        strategy,
    }
}

/// Read one deployment until it reaches a state it can no longer leave, and answer the document
/// it was last reported with. The wait is on the CONDITION.
async fn settled_deployment(
    router: &MultiServiceRouter,
    case: &str,
    hierarchy: &Hierarchy,
    number: i64,
) -> Value {
    let deadline = Instant::now() + SETTLED_BY;
    loop {
        let read = appconfig(
            router,
            hierarchy.region,
            "GET",
            &format!(
                "/applications/{}/environments/{}/deployments/{number}",
                hierarchy.application, hierarchy.environment
            ),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetDeployment({number}) must succeed, got {} with {}",
            read.status,
            read.text()
        );
        let document = read.json();
        let state = document["State"].as_str().unwrap_or_default().to_string();
        if TERMINAL_STATES.contains(&state.as_str()) {
            return document;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: deployment {number} never reached a terminal state, it is still \
             {state:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Start a deployment of `version`, wait for it to settle, and answer the document that
/// reported it COMPLETE.
async fn deploy(
    router: &MultiServiceRouter,
    case: &str,
    hierarchy: &Hierarchy,
    number: i64,
    version: &str,
) -> Value {
    let started = appconfig(
        router,
        hierarchy.region,
        "POST",
        &format!(
            "/applications/{}/environments/{}/deployments",
            hierarchy.application, hierarchy.environment
        ),
        &json!({
            "DeploymentStrategyId": hierarchy.strategy,
            "ConfigurationProfileId": hierarchy.profile,
            "ConfigurationVersion": version,
        }),
    )
    .await;
    assert_eq!(
        started.status,
        201,
        "case {case:?}: StartDeployment({version:?}) must be accepted, got {} with {}",
        started.status,
        started.text()
    );
    let settled = settled_deployment(router, case, hierarchy, number).await;
    assert_eq!(
        settled["State"],
        json!("COMPLETE"),
        "case {case:?}: the deployment of version {version:?} must complete, got {settled}"
    );
    settled
}

/// Open one configuration session over a hierarchy's triple and answer its initial token.
async fn start_session(router: &MultiServiceRouter, case: &str, hierarchy: &Hierarchy) -> String {
    let session = appconfigdata(
        router,
        hierarchy.region,
        "POST",
        "/configurationsessions",
        &json!({
            "ApplicationIdentifier": hierarchy.application,
            "EnvironmentIdentifier": hierarchy.environment,
            "ConfigurationProfileIdentifier": hierarchy.profile,
        }),
    )
    .await;
    assert_eq!(
        session.status,
        201,
        "case {case:?}: StartConfigurationSession must succeed, got {} with {}",
        session.status,
        session.text()
    );
    session
        .string("InitialConfigurationToken")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: StartConfigurationSession answered no token: {}",
                session.text()
            )
        })
}

/// One poll of a session, presenting `token`.
async fn poll(router: &MultiServiceRouter, hierarchy: &Hierarchy, token: &str) -> Answered {
    appconfigdata(
        router,
        hierarchy.region,
        "GET",
        &format!("/configuration?configuration_token={}", form_encode(token)),
        &Value::Null,
    )
    .await
}

/// The successor token a served poll handed back, which the next poll of that chain presents.
fn next_token(case: &str, what: &str, answered: &Answered) -> String {
    answered
        .header("next-poll-configuration-token")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: {what} must hand back a Next-Poll-Configuration-Token, got the \
                 headers {:?}",
                answered.headers
            )
        })
}

/// What AppConfig's data plane serves ONE fresh client right now: a session of its own, then
/// the configuration that session is handed.
async fn served(router: &MultiServiceRouter, case: &str, hierarchy: &Hierarchy) -> Answered {
    let token = start_session(router, case, hierarchy).await;
    poll(router, hierarchy, &token).await
}

/// What a fresh client is served once the deployment's rollout has reached it: read again
/// through a NEW session until the bytes are `expected` or the deadline passes, then answer the
/// last read, which is what the caller asserts on.
async fn serving(
    router: &MultiServiceRouter,
    case: &str,
    hierarchy: &Hierarchy,
    expected: &str,
) -> Answered {
    let deadline = Instant::now() + OBSERVED_BY;
    loop {
        let read = served(router, case, hierarchy).await;
        if read.body.as_ref() == expected.as_bytes() || Instant::now() >= deadline {
            return read;
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// RULE: a poll serves the configuration in force unless it is the one the session has already
/// been served, content and all — so when the store a profile points at replaces the bytes
/// behind the deployed version in place, the poll of a chain that has been running serves those
/// new bytes, and only a poll that finds nothing changed answers with an empty payload.
#[tokio::test]
async fn a_poll_serves_the_content_the_deployed_version_holds_now() {
    let router = build_router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let suffix = format!("rep{index}");
        given_bucket(&router, case, row.region, row.bucket, row.versioned).await;

        // The object as its own clients write it, and the version a deployment of it names:
        // the id the write minted, or — for a bucket that mints none — the `null` version the
        // key's one stored version is addressed as.
        let minted = put_object(
            &router,
            case,
            row.region,
            row.bucket,
            row.key,
            row.content_type,
            row.first,
        )
        .await;
        assert_eq!(
            minted.is_some(),
            row.versioned,
            "case {case:?}: a write of {:?} must mint a version id only where the bucket keeps \
             its superseded versions, got {minted:?}",
            row.key
        );
        let deployed_version = minted.unwrap_or_else(|| NULL_VERSION_ID.to_string());
        let held = object_version(
            &router,
            case,
            row.region,
            row.bucket,
            row.key,
            &deployed_version,
        )
        .await;
        assert_eq!(
            held, row.first,
            "case {case:?}: Amazon S3 must hold the first write's bytes at version \
             {deployed_version:?}, expected {:?}, got {held:?}",
            row.first
        );

        let location_uri = format!("s3://{}/{}", row.bucket, row.key);
        let hierarchy = given_hierarchy(&router, case, row.region, &suffix, &location_uri).await;
        let settled = deploy(&router, case, &hierarchy, 1, &deployed_version).await;
        assert_eq!(
            settled["ConfigurationVersion"],
            json!(deployed_version),
            "case {case:?}: the deployment must record the object version it deployed, got \
             {settled}"
        );

        // A session is opened once the rollout has reached a client of this triple, so the
        // chain under test starts from the configuration the deployment put in force.
        let reached = serving(&router, case, &hierarchy, row.first).await;
        assert_eq!(
            reached.text(),
            row.first,
            "case {case:?}: a fresh session must be served the deployed bytes {:?}, got {:?}",
            row.first,
            reached.text()
        );

        let initial = start_session(&router, case, &hierarchy).await;
        let first_poll = poll(&router, &hierarchy, &initial).await;
        assert_eq!(
            first_poll.status,
            200,
            "case {case:?}: the first poll must be served, got {} with {}",
            first_poll.status,
            first_poll.text()
        );
        assert_eq!(
            first_poll.text(),
            row.first,
            "case {case:?}: the first poll must serve the deployed bytes {:?}, got {:?}",
            row.first,
            first_poll.text()
        );
        let media_type = first_poll.header("content-type").unwrap_or_default();
        assert_eq!(
            media_type, row.served_content_type,
            "case {case:?}: the first poll must report the object's media type {:?}, got \
             {media_type:?}",
            row.served_content_type
        );
        let successor = next_token(case, "the first poll", &first_poll);

        // The SAME key written again, with no deployment in between: for a bucket that keeps no
        // superseded version this replaces the deployed version's bytes while its id stays the
        // same, and for the control row it mints a version of its own that no deployment names.
        let rewritten = put_object(
            &router,
            case,
            row.region,
            row.bucket,
            row.key,
            row.content_type,
            row.second,
        )
        .await;
        assert_eq!(
            rewritten.is_some(),
            row.versioned,
            "case {case:?}: the second write must mint a version id only where the bucket keeps \
             its superseded versions, got {rewritten:?}"
        );
        let expected = after_the_second_write(row);
        let now_held = object_version(
            &router,
            case,
            row.region,
            row.bucket,
            row.key,
            &deployed_version,
        )
        .await;
        assert_eq!(
            now_held, expected,
            "case {case:?}: Amazon S3 must hold {expected:?} at the deployed version \
             {deployed_version:?} after the second write, got {now_held:?}"
        );

        // The next poll of the chain that has been running: the configuration in force is what
        // it is served, and "the client already has the latest version" is the answer only
        // where nothing behind the deployed version changed.
        let after = poll(&router, &hierarchy, &successor).await;
        assert_eq!(
            after.status,
            200,
            "case {case:?}: the poll after the second write must be served, got {} with {}",
            after.status,
            after.text()
        );
        if row.versioned {
            assert_eq!(
                after.text(),
                "",
                "case {case:?}: the deployed version is untouched, so the poll must report no \
                 change with an empty payload, got {:?}",
                after.text()
            );
            let label = after.header("version-label");
            assert_eq!(
                label, None,
                "case {case:?}: a no-change poll must carry no Version-Label, got {label:?}"
            );
        } else {
            assert_eq!(
                after.text(),
                expected,
                "case {case:?}: the deployed version's bytes were replaced, so the poll must \
                 serve {expected:?}, got {:?}",
                after.text()
            );
            let media_type = after.header("content-type").unwrap_or_default();
            assert_eq!(
                media_type, row.served_content_type,
                "case {case:?}: that poll must report the object's media type {:?}, got \
                 {media_type:?}",
                row.served_content_type
            );
            // And the poll after it, with nothing written in between, is the no-change one: the
            // client now holds what is in force.
            let unchanged = poll(
                &router,
                &hierarchy,
                &next_token(case, "the poll after the second write", &after),
            )
            .await;
            assert_eq!(
                unchanged.status,
                200,
                "case {case:?}: the following poll must be served, got {} with {}",
                unchanged.status,
                unchanged.text()
            );
            assert_eq!(
                unchanged.text(),
                "",
                "case {case:?}: with nothing changed since, the following poll must report no \
                 change with an empty payload, got {:?}",
                unchanged.text()
            );
            let label = unchanged.header("version-label");
            assert_eq!(
                label, None,
                "case {case:?}: that no-change poll must carry no Version-Label either, got \
                 {label:?}"
            );
        }

        // Two readers of one configuration agree: a session started now is served exactly what
        // the chain that has been polling was just served.
        let fresh = served(&router, case, &hierarchy).await;
        assert_eq!(
            fresh.text(),
            expected,
            "case {case:?}: a session started after the second write must be served {expected:?}, \
             got {:?}",
            fresh.text()
        );
    }
}
