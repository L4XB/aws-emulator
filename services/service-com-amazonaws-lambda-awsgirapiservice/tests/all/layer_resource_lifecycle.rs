// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the LAYER RESOURCE surface: `CreateLayer`, `GetLayer`,
//! `UpdateLayer` and `DeleteLayer`, and what the rest of the layer surface reports once a
//! name carries a layer resource.
//!
//! The rule under test is that a layer RESOURCE is a thing of its own, held beside the
//! versions published under the same name: `CreateLayer` creates it with the description and
//! tags the request stated, every read of the layer is a projection of that stored record,
//! and a name that has versions but NO layer resource carries none of it — which is what
//! `GetLayer`, `UpdateLayer` and `DeleteLayer` answer `ResourceNotFoundException` for, what
//! a listing leaves the description and the state out for, and what the `None` state filter
//! lists. The states a layer moves through are owed by the clock, so every suite waits for
//! the CONDITION it is about (`awaited_state`) and never for a span.
//!
//! Every suite drives real HTTP requests through the router, so the assertions are about the
//! wire behaviour (status, body); what a create or an update reports is checked by reading
//! the layer back, so no suite trusts one answer alone.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, which every minted ARN carries.
const REGION: &str = "us-east-1";

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// Where the layer operations are bound (`smithy_query(query="digest")`: `POST
/// /2018-10-31/layers`, and `/2018-10-31/layers/{LayerName}` for the three that address one).
const LAYERS_URI: &str = "/2018-10-31/layers";

/// Where the three tagging operations are bound (`/2017-03-31/tags/{Resource}`).
const TAGS_URI: &str = "/2017-03-31/tags";

/// How long a suite waiting for a clock-owed move looks for it before failing. GENEROUS on
/// purpose: the span the emulator chose is far shorter, and nothing here asserts on how long
/// anything took — only on the state the layer reaches.
const WAIT_LIMIT: Duration = Duration::from_secs(120);

/// How long a poll waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The `LayerState` values the model declares
/// (`smithy_query(query="shape", shape="LayerState")`: `Active | Deleting | Failed |
/// Pending`), and the `LayerStateFilter` value that names a name with no layer resource
/// (`smithy_query(query="shape", shape="LayerStateFilter")`).
const STATE_PENDING: &str = "Pending";
/// See [`STATE_PENDING`].
const STATE_ACTIVE: &str = "Active";
/// See [`STATE_PENDING`].
const STATE_DELETING: &str = "Deleting";
/// See [`STATE_PENDING`].
const STATE_FILTER_NONE: &str = "None";

/// The `LastUpdateStatus` values the model declares
/// (`smithy_query(query="shape", shape="LastUpdateStatus")`: `Successful | Failed |
/// InProgress`).
const UPDATE_IN_PROGRESS: &str = "InProgress";
/// See [`UPDATE_IN_PROGRESS`].
const UPDATE_SUCCESSFUL: &str = "Successful";

/// A SigV4 credential scope naming `lambda` in [`REGION`]. Neither the key id nor the
/// signature is a credential: this harness turns request authentication off below, exactly as
/// the emulator runs it unless started with authentication on, so nothing here is verified.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// One service mounted on its own engine, reached exactly the way the production router
/// reaches it.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::new(engine::InMemoryEngine::new())));
    router
}

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    /// The response body as JSON, or `Value::Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "expected a JSON body, got {error}: {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// The wire error code (`__type`, or the `x-amzn-errortype` header), with any namespace
    /// or trailing URL a client does not match on removed.
    fn error_code(&self) -> String {
        self.json()
            .get("__type")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                self.headers
                    .get("x-amzn-errortype")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| self.text())
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The error message member, however the envelope spells it.
    fn message(&self) -> String {
        let body = self.json();
        body.get("Message")
            .or_else(|| body.get("message"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| self.text())
    }

    /// The body text, for a failure message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// Dispatch one JSON request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let host = format!("lambda.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://{host}{uri}"))
        .header("host", host)
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// The ARN a layer of `name` carries in [`REGION`].
fn layer_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:layer:{name}")
}

/// `CreateLayer` with whatever body a case states.
async fn create_layer(router: &MultiServiceRouter, name: &str, body: &Value) -> Answer {
    let mut request = body.clone();
    request["LayerName"] = json!(name);
    call(router, "POST", LAYERS_URI, &request).await
}

/// `CreateLayer` that must be accepted, answering the layer it created.
async fn created_layer(router: &MultiServiceRouter, name: &str, body: &Value) -> Value {
    let answer = create_layer(router, name, body).await;
    assert_eq!(
        answer.status,
        202,
        "case {name:?}: expected 202 from CreateLayer, got {} {}",
        answer.status,
        answer.text()
    );
    answer.json()
}

/// `GetLayer` on a layer name or ARN.
async fn get_layer(router: &MultiServiceRouter, named: &str) -> Answer {
    call(router, "GET", &format!("{LAYERS_URI}/{named}"), &Value::Null).await
}

/// `GetLayer` that must answer 200, answering the layer it reported.
async fn read_layer(router: &MultiServiceRouter, named: &str) -> Value {
    let answer = get_layer(router, named).await;
    assert_eq!(
        answer.status,
        200,
        "case {named:?}: expected 200 from GetLayer, got {} {}",
        answer.status,
        answer.text()
    );
    answer.json()
}

/// `UpdateLayer` on a layer name, with the body a case states.
async fn update_layer(router: &MultiServiceRouter, name: &str, body: &Value) -> Answer {
    call(router, "PUT", &format!("{LAYERS_URI}/{name}"), body).await
}

/// `DeleteLayer` on a layer name.
async fn delete_layer(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("{LAYERS_URI}/{name}"),
        &Value::Null,
    )
    .await
}

/// `PublishLayerVersion` with a small inline archive, answering the version it stored.
async fn publish_version(router: &MultiServiceRouter, name: &str) -> Value {
    let archive: Vec<u8> = (0..64u16)
        .map(|byte| u8::try_from(byte % 251).unwrap_or(0))
        .collect();
    let body = json!({
        "Content": { "ZipFile": base64::engine::general_purpose::STANDARD.encode(&archive) },
    });
    let answer = call(
        router,
        "POST",
        &format!("{LAYERS_URI}/{name}/versions"),
        &body,
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "case {name:?}: expected 201 from PublishLayerVersion, got {} {}",
        answer.status,
        answer.text()
    );
    answer.json()
}

/// `GetLayerVersion` on one version of a layer.
async fn get_layer_version(router: &MultiServiceRouter, name: &str, version: i64) -> Answer {
    call(
        router,
        "GET",
        &format!("{LAYERS_URI}/{name}/versions/{version}"),
        &Value::Null,
    )
    .await
}

/// The `Layers` a `ListLayers` with `query` reported (`""` for no query at all).
async fn listed_layers(router: &MultiServiceRouter, query: &str) -> Vec<Value> {
    let answer = call(
        router,
        "GET",
        &format!("{LAYERS_URI}{query}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {query:?}: expected 200 from ListLayers, got {} {}",
        answer.status,
        answer.text()
    );
    answer
        .json()
        .get("Layers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `LayerName`s a `ListLayers` with `query` reported, in the order it reported them.
async fn listed_names(router: &MultiServiceRouter, query: &str) -> Vec<String> {
    listed_layers(router, query)
        .await
        .iter()
        .filter_map(|entry| {
            entry
                .get("LayerName")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect()
}

/// The one listed entry for `name`, or `None` when the listing does not hold it.
async fn listed_layer(router: &MultiServiceRouter, query: &str, name: &str) -> Option<Value> {
    listed_layers(router, query)
        .await
        .into_iter()
        .find(|entry| entry.get("LayerName").and_then(Value::as_str) == Some(name))
}

/// The tags `ListTags` reports for a resource ARN.
async fn listed_tags(router: &MultiServiceRouter, resource: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("{TAGS_URI}/{resource}"),
        &Value::Null,
    )
    .await
}

/// One member of a JSON object, as a string, or `None` when the member is absent.
fn member(body: &Value, name: &str) -> Option<String> {
    body.get(name).and_then(Value::as_str).map(str::to_string)
}

/// Assert one member is present with `expected`, or absent when `expected` is `None`.
fn assert_member(case: &str, body: &Value, name: &str, expected: Option<&str>) {
    let actual = member(body, name);
    assert_eq!(
        actual.as_deref(),
        expected,
        "case {case:?}: expected {name} {expected:?}, got {actual:?} in {body:?}"
    );
}

/// Look again until `GetLayer` reports `state`, answering the layer it then reported.
///
/// The CONDITION is what is waited for, not a span: the move it waits for is one the clock
/// owes, so this polls until the layer reports it or [`WAIT_LIMIT`] passes.
async fn awaited_state(router: &MultiServiceRouter, name: &str, state: &str) -> Value {
    let deadline = Instant::now() + WAIT_LIMIT;
    loop {
        let answer = get_layer(router, name).await;
        let body = answer.json();
        if answer.status == 200 && member(&body, "State").as_deref() == Some(state) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {name:?}: expected the layer to reach the state {state:?}, got {} {}",
            answer.status,
            answer.text()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look again until `GetLayer` reports `status` as the layer's `LastUpdateStatus`.
async fn awaited_update_status(router: &MultiServiceRouter, name: &str, status: &str) -> Value {
    let deadline = Instant::now() + WAIT_LIMIT;
    loop {
        let answer = get_layer(router, name).await;
        let body = answer.json();
        if answer.status == 200 && member(&body, "LastUpdateStatus").as_deref() == Some(status) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {name:?}: expected the layer to report the update status {status:?}, got {} {}",
            answer.status,
            answer.text()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look again until `GetLayer` reports that the account holds no such layer.
async fn awaited_removal(router: &MultiServiceRouter, name: &str) {
    let deadline = Instant::now() + WAIT_LIMIT;
    loop {
        let answer = get_layer(router, name).await;
        if answer.status == 404 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {name:?}: expected the layer to be removed, got {} {}",
            answer.status,
            answer.text()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row of the create table: what the request states, and what the layer therefore
/// carries.
struct CreateCase {
    /// The case name, which is also the layer name.
    name: &'static str,
    /// The `Description` the request states, when it states one.
    description: Option<&'static str>,
    /// The `Tags` the request states.
    tags: &'static [(&'static str, &'static str)],
    /// Whether a version is published under the name BEFORE the layer is created.
    published_first: bool,
}

/// RULE: `CreateLayer` persists the layer resource the request describes, and every read of
/// the layer — the create's own answer, `GetLayer`, a `ListLayers` entry and `ListTags` —
/// reports that one record.
#[tokio::test]
async fn a_created_layer_is_reported_the_same_way_by_every_read_of_it() {
    // One row per form the rule generalises over: the optional members stated or not (a
    // description, tags, both, neither), how many tags there are, and whether the name
    // already had a version published under it when the layer resource was created.
    let cases = &[
        CreateCase {
            name: "bare",
            description: None,
            tags: &[],
            published_first: false,
        },
        CreateCase {
            name: "described",
            description: Some("shared helpers"),
            tags: &[],
            published_first: false,
        },
        CreateCase {
            name: "tagged",
            description: None,
            tags: &[("env", "prod")],
            published_first: false,
        },
        CreateCase {
            name: "described-and-tagged",
            description: Some("parsers for the ingest pipeline"),
            tags: &[("env", "prod"), ("owner", "platform"), ("tier", "")],
            published_first: false,
        },
        CreateCase {
            name: "over-existing-versions",
            description: Some("a layer that had versions first"),
            tags: &[("env", "staging")],
            published_first: true,
        },
    ];

    let router = router();
    for case in cases {
        // `then_some` would publish for every row: the call is an argument, so it is made
        // whether or not the row asks for it.
        let published = if case.published_first {
            Some(publish_version(&router, case.name).await)
        } else {
            None
        };

        let mut body = json!({});
        if let Some(description) = case.description {
            body["Description"] = json!(description);
        }
        if !case.tags.is_empty() {
            body["Tags"] = Value::Object(
                case.tags
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), json!(value)))
                    .collect(),
            );
        }
        let created = created_layer(&router, case.name, &body).await;

        // The create answers the layer it created: its identity, the description the request
        // stated and the state a layer that is still being stood up is in. "CreateLayer
        // doesn't return this value" is the model's own word on `LastUpdateStatus`.
        assert_member(case.name, &created, "LayerName", Some(case.name));
        assert_member(
            case.name,
            &created,
            "LayerArn",
            Some(&layer_arn(case.name)),
        );
        assert_member(case.name, &created, "Description", case.description);
        assert_member(case.name, &created, "State", Some(STATE_PENDING));
        assert_member(case.name, &created, "LastUpdateStatus", None);
        assert!(
            member(&created, "LastModified").is_some(),
            "case {:?}: expected a LastModified, got {created:?}",
            case.name
        );
        for absent in [
            "StateReason",
            "StateReasonCode",
            "LastUpdateStatusReason",
            "LastUpdateStatusReasonCode",
        ] {
            assert_member(case.name, &created, absent, None);
        }

        // Read back: the same record, by the bare name and by the layer's own ARN.
        for named in [case.name.to_string(), layer_arn(case.name)] {
            let read = read_layer(&router, &named).await;
            assert_eq!(
                read, created,
                "case {:?}: expected GetLayer on {named:?} to report the created layer \
                 {created:?}, got {read:?}",
                case.name
            );
        }

        // The listing entry is the same record: the resource's description and state, with
        // the newest version the name holds beside them.
        let entry = listed_layer(&router, "", case.name)
            .await
            .unwrap_or_else(|| panic!("case {:?}: expected the layer to be listed", case.name));
        assert_member(case.name, &entry, "LayerArn", Some(&layer_arn(case.name)));
        assert_member(case.name, &entry, "Description", case.description);
        assert_member(case.name, &entry, "State", Some(STATE_PENDING));
        let latest = entry.get("LatestMatchingVersion");
        match &published {
            Some(published) => {
                let version = latest.unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected the published version in the entry, got {entry:?}",
                        case.name
                    )
                });
                assert_eq!(
                    version.get("LayerVersionArn"),
                    published.get("LayerVersionArn"),
                    "case {:?}: expected the entry to report the published version {published:?}, \
                     got {version:?}",
                    case.name
                );
            }
            None => assert!(
                latest.is_none(),
                "case {:?}: a layer with no version has no latest matching version, got {latest:?}",
                case.name
            ),
        }

        // The tags of the create are the layer's own, which the tagging surface reads back
        // under the layer's ARN.
        let tags = listed_tags(&router, &layer_arn(case.name)).await;
        assert_eq!(
            tags.status,
            200,
            "case {:?}: expected 200 from ListTags on the layer, got {} {}",
            case.name,
            tags.status,
            tags.text()
        );
        let reported: BTreeMap<String, String> = tags
            .json()
            .get("Tags")
            .and_then(Value::as_object)
            .map(|held| {
                held.iter()
                    .map(|(key, value)| {
                        (key.clone(), value.as_str().unwrap_or_default().to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected: BTreeMap<String, String> = case
            .tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {:?}: expected the layer's tags {expected:?}, got {reported:?}",
            case.name
        );
    }

    // Every created layer reaches the state the create said it was heading for.
    for case in cases {
        let active = awaited_state(&router, case.name, STATE_ACTIVE).await;
        assert_member(case.name, &active, "Description", case.description);
    }
}

/// RULE: a second `CreateLayer` for a name that already has a layer resource conflicts —
/// one layer resource is one layer — and the first layer keeps the description it had.
#[tokio::test]
async fn a_second_create_of_one_layer_conflicts() {
    let router = router();
    let name = "created-twice";
    let created = created_layer(&router, name, &json!({ "Description": "the first one" })).await;

    for case in ["the same description", "another description"] {
        let answer = create_layer(
            &router,
            name,
            &json!({ "Description": format!("{case} entirely") }),
        )
        .await;
        assert_eq!(
            answer.status,
            409,
            "case {case:?}: expected 409 from the second CreateLayer, got {} {}",
            answer.status,
            answer.text()
        );
        assert_eq!(
            answer.error_code(),
            "ResourceConflictException",
            "case {case:?}: expected the conflict error, got {}",
            answer.text()
        );
        assert_eq!(
            answer.message(),
            format!("Layer already exists: {}", layer_arn(name)),
            "case {case:?}: expected the conflict to name the layer's ARN, got {:?}",
            answer.message()
        );
    }

    let read = read_layer(&router, name).await;
    assert_eq!(
        read, created,
        "case \"after the refused creates\": expected the first layer unchanged {created:?}, got \
         {read:?}"
    );
}

/// RULE: a layer NAME that has versions but no layer resource carries no layer at all — the
/// three operations that address a layer resource each answer that the resource does not
/// exist, and a listing leaves the resource's own members out of its entry.
#[tokio::test]
async fn a_name_with_versions_and_no_layer_resource_carries_no_layer() {
    let router = router();
    let with_versions = "versions-only";
    publish_version(&router, with_versions).await;

    // One row per way a name can hold no layer resource: versions published under it and no
    // `CreateLayer`, and a name this account has never used at all.
    let names = &[with_versions, "never-used-at-all"];
    /// One of the three operations that address a layer resource: its wire name, its method
    /// and the body it carries.
    type LayerOperation = (&'static str, &'static str, fn() -> Value);
    let operations: &[LayerOperation] = &[
        ("GetLayer", "GET", Value::default),
        ("UpdateLayer", "PUT", || json!({ "Description": "anything" })),
        ("DeleteLayer", "DELETE", Value::default),
    ];

    for name in names {
        for (operation, method, body) in operations {
            let case = format!("{operation} on {name}");
            let answer = call(&router, method, &format!("{LAYERS_URI}/{name}"), &body()).await;
            assert_eq!(
                answer.status,
                404,
                "case {case:?}: expected 404, got {} {}",
                answer.status,
                answer.text()
            );
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: expected the not-found error, got {}",
                answer.text()
            );
            assert_eq!(
                answer.message(),
                "The resource you requested does not exist.",
                "case {case:?}: expected this service's own sentence for an absent resource, got \
                 {:?}",
                answer.message()
            );
        }
    }

    // The versions under the name are untouched by all of that, and the listing reports the
    // name with its newest version and with neither of the resource's own members.
    let version = get_layer_version(&router, with_versions, 1).await;
    assert_eq!(
        version.status,
        200,
        "case \"the version under the name\": expected 200 from GetLayerVersion, got {} {}",
        version.status,
        version.text()
    );
    let entry = listed_layer(&router, "", with_versions)
        .await
        .expect("the name with versions is listed");
    assert_member("versions-only entry", &entry, "Description", None);
    assert_member("versions-only entry", &entry, "State", None);
    assert!(
        entry.get("LatestMatchingVersion").is_some(),
        "case \"versions-only entry\": expected the newest version in the entry, got {entry:?}"
    );
}

/// RULE: the `States` filter lists the layers whose own state it names, and its `None` value
/// lists the names that have versions but no layer resource; a request naming no state lists
/// every layer.
#[tokio::test]
async fn the_states_filter_lists_the_layers_in_the_states_it_names() {
    let router = router();
    let resourced = "a-layer-resource";
    let versions_only = "b-versions-only";
    created_layer(&router, resourced, &json!({})).await;
    publish_version(&router, versions_only).await;

    // (case, the query, the names it must report)
    let rows: &[(&str, String, Vec<&str>)] = &[
        ("no filter at all", String::new(), vec![resourced, versions_only]),
        (
            "the state the layer is in",
            format!("?States={STATE_PENDING}"),
            vec![resourced],
        ),
        (
            "the no-resource filter",
            format!("?States={STATE_FILTER_NONE}"),
            vec![versions_only],
        ),
        (
            "a state nothing is in",
            format!("?States={STATE_DELETING}"),
            vec![],
        ),
        (
            "two states, one of them the layer's",
            format!("?States={STATE_DELETING}&States={STATE_PENDING}"),
            vec![resourced],
        ),
        (
            "both halves at once",
            format!("?States={STATE_FILTER_NONE}&States={STATE_PENDING}"),
            vec![resourced, versions_only],
        ),
    ];

    for (case, query, expected) in rows {
        let listed = listed_names(&router, query).await;
        assert_eq!(
            listed, *expected,
            "case {case:?}: expected the layers {expected:?}, got {listed:?}"
        );
    }

    // The filter is matched against the state the layer HOLDS, so once the clock has made the
    // activation due the same request reports it under the state it moved into.
    awaited_state(&router, resourced, STATE_ACTIVE).await;
    let listed = listed_names(&router, &format!("?States={STATE_ACTIVE}")).await;
    assert_eq!(
        listed,
        vec![resourced.to_string()],
        "case \"after the activation\": expected the active layer, got {listed:?}"
    );
    let listed = listed_names(&router, &format!("?States={STATE_PENDING}")).await;
    assert!(
        listed.is_empty(),
        "case \"after the activation\": expected no pending layer, got {listed:?}"
    );
}

/// One row of the update table: what the request states about the description, and what the
/// layer therefore holds once the update has been applied.
struct UpdateCase {
    /// The case name, which is also the layer name.
    name: &'static str,
    /// The `Description` the update states, when it states one.
    description: Option<&'static str>,
    /// The description the layer holds afterwards.
    expected: Option<&'static str>,
}

/// RULE: `UpdateLayer` takes the description its member states — keeping the current one when
/// it states none and removing it for the empty string — and opens the update window the
/// clock closes.
#[tokio::test]
async fn an_update_states_the_description_and_opens_the_window_the_clock_closes() {
    // One row per form the member admits (`UpdateLayerRequest$Description`: "If you don't
    // specify a description, Lambda keeps the current one. To remove the description, specify
    // an empty string").
    let cases = &[
        UpdateCase {
            name: "a-new-description",
            description: Some("the second description"),
            expected: Some("the second description"),
        },
        UpdateCase {
            name: "b-empty-description",
            description: Some(""),
            expected: None,
        },
        UpdateCase {
            name: "c-no-description",
            description: None,
            expected: Some("the first description"),
        },
    ];

    let router = router();
    for case in cases {
        created_layer(
            &router,
            case.name,
            &json!({ "Description": "the first description" }),
        )
        .await;
    }
    // "The layer must be in the Active state": every layer is waited for before any of them
    // is updated, so the three windows below are opened on layers that admit a change.
    for case in cases {
        awaited_state(&router, case.name, STATE_ACTIVE).await;
    }

    for case in cases {
        let mut body = json!({});
        if let Some(description) = case.description {
            body["Description"] = json!(description);
        }
        let answer = update_layer(&router, case.name, &body).await;
        assert_eq!(
            answer.status,
            202,
            "case {:?}: expected 202 from UpdateLayer, got {} {}",
            case.name,
            answer.status,
            answer.text()
        );
        let updated = answer.json();
        assert_member(case.name, &updated, "Description", case.expected);
        assert_member(case.name, &updated, "State", Some(STATE_ACTIVE));
        assert_member(
            case.name,
            &updated,
            "LastUpdateStatus",
            Some(UPDATE_IN_PROGRESS),
        );

        // "Another operation is in progress": a second update inside the window is refused,
        // and the description the first one stated is the one the layer keeps.
        let again = update_layer(&router, case.name, &json!({ "Description": "a third" })).await;
        assert_eq!(
            again.status,
            409,
            "case {:?}: expected 409 from an update inside the window, got {} {}",
            case.name,
            again.status,
            again.text()
        );
        assert_eq!(
            again.error_code(),
            "ResourceConflictException",
            "case {:?}: expected the conflict error, got {}",
            case.name,
            again.text()
        );
    }

    // The clock closes each window, and the description the update stated is what the layer
    // then reports.
    for case in cases {
        let settled = awaited_update_status(&router, case.name, UPDATE_SUCCESSFUL).await;
        assert_member(case.name, &settled, "Description", case.expected);
        assert_member(case.name, &settled, "State", Some(STATE_ACTIVE));
        let entry = listed_layer(&router, "", case.name)
            .await
            .unwrap_or_else(|| panic!("case {:?}: expected the layer to be listed", case.name));
        assert_member(case.name, &entry, "Description", case.expected);
    }
}

/// RULE: `DeleteLayer` is accepted rather than performed — the layer enters `Deleting`, every
/// read reports that state, a second delete answers the same acceptance, and the clock takes
/// the layer, its versions and its tags away.
#[tokio::test]
async fn a_delete_is_accepted_and_the_clock_takes_the_layer_away() {
    let router = router();
    let name = "deleted-layer";
    created_layer(
        &router,
        name,
        &json!({ "Description": "about to go", "Tags": { "env": "prod" } }),
    )
    .await;
    let published = publish_version(&router, name).await;
    let version = published
        .get("Version")
        .and_then(Value::as_i64)
        .expect("the publish reports the version it minted");
    awaited_state(&router, name, STATE_ACTIVE).await;

    let accepted = delete_layer(&router, name).await;
    assert_eq!(
        accepted.status,
        202,
        "case \"the delete\": expected 202 from DeleteLayer, got {} {}",
        accepted.status,
        accepted.text()
    );
    let accepted = accepted.json();
    assert_member("the delete", &accepted, "LayerName", Some(name));
    assert_member("the delete", &accepted, "LayerArn", Some(&layer_arn(name)));
    assert_member("the delete", &accepted, "State", Some(STATE_DELETING));
    assert_member("the delete", &accepted, "Description", Some("about to go"));

    // Every read of the layer reports the state the delete put it in, and the listing leaves
    // the newest version out of the entry while the layer is being deleted.
    let read = read_layer(&router, name).await;
    assert_member("the read during the delete", &read, "State", Some(STATE_DELETING));
    let entry = listed_layer(&router, &format!("?States={STATE_DELETING}"), name)
        .await
        .expect("a layer being deleted is listed under the deleting filter");
    assert_member("the entry during the delete", &entry, "State", Some(STATE_DELETING));
    assert!(
        entry.get("LatestMatchingVersion").is_none(),
        "case \"the entry during the delete\": a layer being deleted reports no latest matching \
         version, got {entry:?}"
    );

    // "Lambda also deletes ... the tags of the layer": the accepted delete took them.
    let tags = listed_tags(&router, &layer_arn(name)).await;
    assert_eq!(
        tags.json().get("Tags").and_then(Value::as_object),
        Some(&serde_json::Map::new()),
        "case \"the tags during the delete\": expected the layer's tags to be gone, got {}",
        tags.text()
    );

    // `@idempotent`: a second delete answers the same accepted deletion rather than refusing.
    let again = delete_layer(&router, name).await;
    assert_eq!(
        again.status,
        202,
        "case \"the second delete\": expected 202 again, got {} {}",
        again.status,
        again.text()
    );
    assert_member("the second delete", &again.json(), "State", Some(STATE_DELETING));

    // The clock performs the removal: the layer, the versions published under its name and
    // the name itself all go.
    awaited_removal(&router, name).await;
    let gone = get_layer_version(&router, name, version).await;
    assert_eq!(
        gone.status,
        404,
        "case \"the version after the removal\": expected 404 from GetLayerVersion, got {} {}",
        gone.status,
        gone.text()
    );
    let listed = listed_names(&router, "").await;
    assert!(
        !listed.contains(&name.to_string()),
        "case \"the listing after the removal\": expected the layer to be gone, got {listed:?}"
    );

    // The name is free again, and the layer created under it is a new layer: no description,
    // no tags, and the state a create answers.
    let created = created_layer(&router, name, &json!({})).await;
    assert_member("the recreated layer", &created, "Description", None);
    assert_member("the recreated layer", &created, "State", Some(STATE_PENDING));
}

/// RULE: a layer still being stood up is not one a change can be applied to — "the layer must
/// be in the Active state" — so an update inside that window is refused and the layer keeps
/// the description the create gave it.
#[tokio::test]
async fn an_update_of_a_layer_that_is_still_pending_is_refused() {
    let router = router();
    let name = "still-pending";
    created_layer(&router, name, &json!({ "Description": "as created" })).await;

    let answer = update_layer(&router, name, &json!({ "Description": "too early" })).await;
    assert_eq!(
        answer.status,
        409,
        "case \"the update while pending\": expected 409, got {} {}",
        answer.status,
        answer.text()
    );
    assert_eq!(
        answer.error_code(),
        "ResourceConflictException",
        "case \"the update while pending\": expected the conflict error, got {}",
        answer.text()
    );
    assert_eq!(
        answer.message(),
        format!(
            "The operation cannot be performed at this time. The layer is currently in the \
             following state: {STATE_PENDING}"
        ),
        "case \"the update while pending\": expected the state to be named, got {:?}",
        answer.message()
    );

    let read = read_layer(&router, name).await;
    assert_member("after the refused update", &read, "Description", Some("as created"));
    assert_member("after the refused update", &read, "LastUpdateStatus", None);
}
