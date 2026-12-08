// SPDX-License-Identifier: CC0-1.0

//! The STAGE RESPONSE CACHE of a deployed REST stage, and the two cache flushes, as a CLIENT OF
//! THE RUNNING EMULATOR reaches them: over a real TLS connection to the started binary, with no
//! credential at all, which is the position every client of a published invoke address is in.
//!
//! RULE: a method whose stage settings enable caching, on a cluster that is up, is answered from
//! the entry the cluster holds for the call rather than by performing its integration again
//! ("Specifies whether responses should be cached and returned for requests. A cache cluster must
//! be enabled on the stage for responses to be cached", `MethodSetting$cachingEnabled`) for as
//! long as that entry is held ("Specifies the time to live (TTL), in seconds, for cached
//! responses", `MethodSetting$cacheTtlInSeconds`) — so a run of identical requests carries ONE
//! answer whatever the integration would answer now. `FlushStageCache` "flushes a stage's cache",
//! so the entry it dropped is not served again however much of its time to live is left, and the
//! stage settles back on an `AVAILABLE` cluster; `FlushStageAuthorizersCache` empties a different
//! cache and leaves that cluster where it was.
//!
//! What makes the hold OBSERVABLE is a backend that answers a FRESH value per request: the backend
//! api's `MOCK` method renders `$context.requestId`, the id API Gateway names each request it
//! answers by, so two reads of the backend stage never carry one value. A run of front-stage
//! responses carrying the SAME value therefore did not reach that backend.
//!
//! Why a suite that STARTS the binary: the in-process siblings
//! ([`crate::apigateway_proxy_stage_cache_flush_inside_the_live_ttl`], and the service crate's own
//! `created_stage_response_cache`) pin the same rule with the router assembled inside the test's
//! process. What only the started process shows is that a client holding nothing but an invoke
//! address reaches a FRESHLY deployed stage over a real socket — the whole trajectory a client
//! walks in one go, control plane and data plane, each leg answered as it is made rather than
//! after a settle no caller can wait out.
//!
//! The rows differ along what the rule generalises over: how the client ADDRESSES each stage (the
//! api's own `execute-api` invoke host, and the prefixed path-style address this emulator
//! announces for a client that resolves no AWS host), WHEN the client waits for the cluster to be
//! up (before the patch that turns caching on, which is the order a client that reads the stage
//! back takes, and after it), the time to live the stage's settings name, and how many consecutive
//! requests one run is.
//!
//! Nothing here waits a span out or reads a clock to decide an outcome: every wait looks again for
//! the CONDITION — a cluster reporting `AVAILABLE`, a run of requests settling on one answer —
//! until a generous deadline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};

/// The resource and the stage of the BACKEND api, whose `MOCK` method answers the id of the
/// request it answered.
const BACKEND_PART: &str = "count";
const BACKEND_STAGE: &str = "b";

/// The resource and the stage of the FRONT api, whose method integrates with that stage.
const FRONT_PART: &str = "items";
const FRONT_STAGE: &str = "prod";

/// The cache cluster the front stage asks for, and the status an up cluster reports.
const CACHE_CLUSTER_SIZE: &str = "0.5";
const CACHE_CLUSTER_AVAILABLE: &str = "AVAILABLE";

/// The member the backend renders the id of the request it answered into.
const ID_MEMBER: &str = "reqId";

/// How long a look-again wait keeps looking, and how long between two looks. Generous: nothing
/// here is timed, and the deadline is only what stops a test whose condition will never hold. It
/// is far below every row's time to live, so a held answer is never one that aged out.
const BUDGET: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// How a client ADDRESSES a deployed stage of this emulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addressed {
    /// The api's own `execute-api` invoke host, which this data plane claims host-style.
    OwnHost,
    /// The prefixed path-style address this emulator announces to a client that resolves no AWS
    /// host: `/_aws/execute-api/{api-id}/{stage}/{path}` on the emulator's own endpoint.
    EmulatorEndpoint,
}

impl Addressed {
    /// The `Host` a request to `api` carries, and the path within that host that names `stage`'s
    /// `part`.
    fn target(self, emulator: &Started, api: &str, stage: &str, part: &str) -> (String, String) {
        match self {
            Self::OwnHost => (
                format!("{api}.execute-api.{REGION}.amazonaws.com"),
                format!("/{stage}/{part}"),
            ),
            Self::EmulatorEndpoint => (
                emulator.authority(),
                format!("/_aws/execute-api/{api}/{stage}/{part}"),
            ),
        }
    }

    /// The `uri` an integration names `stage`'s `part` of `api` by, in this addressing.
    fn integration_uri(self, emulator: &Started, api: &str, stage: &str, part: &str) -> String {
        let (host, path) = self.target(emulator, api, stage, part);
        format!("https://{host}{path}")
    }
}

/// One signed API Gateway control-plane call that has to answer `expected`, and its body parsed.
fn apigw(
    emulator: &Started,
    what: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let (status, text) = emulator.call(
        "apigateway",
        method,
        path,
        &[("content-type", "application/json")],
        payload.into_bytes(),
    );
    assert_eq!(
        status, expected,
        "setup {what:?}: must answer HTTP {expected}, got {status} with {text}; the log:\n{}",
        emulator.log()
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// A required string member of a response body.
fn as_str(what: &str, body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {what:?}: expected a {member:?} member, got {body}"))
        .to_string()
}

/// The id a GET of a stage answered, or `None` for an answer that carries none — a refusal, or a
/// body that is not the object the backend renders.
fn answered_id(status: u16, body: &str) -> Option<String> {
    if status != 200 {
        return None;
    }
    serde_json::from_str::<Value>(body)
        .ok()?
        .get(ID_MEMBER)?
        .as_str()
        .map(str::to_string)
}

/// The BACKEND api of one row: `GET /count` on a `MOCK` integration — "for testing without
/// actually invoking the backend" (`IntegrationType`) — whose integration response renders the id
/// of the request it answered, deployed to [`BACKEND_STAGE`]. As the api id.
fn backend(emulator: &Started, name: &str) -> String {
    let created = apigw(
        emulator,
        "CreateRestApi(backend)",
        "POST",
        "/restapis",
        Some(json!({
            "name": name,
            "endpointConfiguration": { "types": ["REGIONAL"] },
        })),
        201,
    );
    let api = as_str("CreateRestApi(backend)", &created, "id");
    let root = as_str("CreateRestApi(backend)", &created, "rootResourceId");
    let resource = apigw(
        emulator,
        "CreateResource(backend)",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": BACKEND_PART })),
        201,
    );
    let resource = as_str("CreateResource(backend)", &resource, "id");
    let method = format!("/restapis/{api}/resources/{resource}/methods/GET");
    apigw(
        emulator,
        "PutMethod(backend)",
        "PUT",
        &method,
        Some(json!({ "authorizationType": "NONE" })),
        201,
    );
    apigw(
        emulator,
        "PutIntegration(backend)",
        "PUT",
        &format!("{method}/integration"),
        Some(json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": "{\"statusCode\":200}" },
        })),
        201,
    );
    apigw(
        emulator,
        "PutMethodResponse(backend)",
        "PUT",
        &format!("{method}/responses/200"),
        Some(json!({})),
        201,
    );
    apigw(
        emulator,
        "PutIntegrationResponse(backend)",
        "PUT",
        &format!("{method}/integration/responses/200"),
        Some(json!({
            "selectionPattern": "",
            "responseTemplates": {
                "application/json": format!("{{\"{ID_MEMBER}\":\"$context.requestId\"}}"),
            },
        })),
        201,
    );
    apigw(
        emulator,
        "CreateDeployment(backend)",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": BACKEND_STAGE })),
        201,
    );
    api
}

/// The FRONT api of one row: `GET /items` on an `HTTP_PROXY` integration addressing `backend_uri`,
/// deployed to a [`FRONT_STAGE`] `CreateStage` created with a cache cluster, whose settings then
/// cache that method for `ttl_seconds`. As the api id.
/// `settle_before_the_patch` waits for the cluster to report `AVAILABLE` BEFORE the patch that
/// turns caching on, rather than after it: a client reads the stage back as soon as it has asked
/// for a cluster, and the patch that follows is the last thing it does before its first request.
fn front(
    emulator: &Started,
    case: &str,
    name: &str,
    backend_uri: &str,
    ttl_seconds: i64,
    settle_before_the_patch: bool,
) -> String {
    let created = apigw(
        emulator,
        "CreateRestApi(front)",
        "POST",
        "/restapis",
        Some(json!({
            "name": name,
            "endpointConfiguration": { "types": ["REGIONAL"] },
        })),
        201,
    );
    let api = as_str("CreateRestApi(front)", &created, "id");
    let root = as_str("CreateRestApi(front)", &created, "rootResourceId");
    let resource = apigw(
        emulator,
        "CreateResource(front)",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": FRONT_PART })),
        201,
    );
    let resource = as_str("CreateResource(front)", &resource, "id");
    let method = format!("/restapis/{api}/resources/{resource}/methods/GET");
    apigw(
        emulator,
        "PutMethod(front)",
        "PUT",
        &method,
        Some(json!({ "authorizationType": "NONE" })),
        201,
    );
    // `integrationHttpMethod` travels on the wire under the integration record's own member name
    // (`PutIntegration$integrationHttpMethod` carries `jsonName: httpMethod`), which is the verb
    // the backend is called with.
    apigw(
        emulator,
        "PutIntegration(front)",
        "PUT",
        &format!("{method}/integration"),
        Some(json!({ "type": "HTTP_PROXY", "httpMethod": "GET", "uri": backend_uri })),
        201,
    );
    let deployment = apigw(
        emulator,
        "CreateDeployment(front)",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({})),
        201,
    );
    let deployment = as_str("CreateDeployment(front)", &deployment, "id");
    apigw(
        emulator,
        "CreateStage(front)",
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({
            "stageName": FRONT_STAGE,
            "deploymentId": deployment,
            "cacheClusterEnabled": true,
            "cacheClusterSize": CACHE_CLUSTER_SIZE,
        })),
        201,
    );
    if settle_before_the_patch {
        settled_cluster(emulator, case, &api);
    }
    let patched = apigw(
        emulator,
        "UpdateStage(front)",
        "PATCH",
        &format!("/restapis/{api}/stages/{FRONT_STAGE}"),
        Some(json!({ "patchOperations": [
            {
                "op": "replace",
                "path": format!("/~1{FRONT_PART}/GET/caching/enabled"),
                "value": "true",
            },
            {
                "op": "replace",
                "path": format!("/~1{FRONT_PART}/GET/caching/ttlInSeconds"),
                "value": ttl_seconds.to_string(),
            },
        ]})),
        200,
    );
    let setting = &patched["methodSettings"][format!("~1{FRONT_PART}/GET")];
    assert_eq!(
        setting["cachingEnabled"],
        json!(true),
        "case {case:?}: expected the stage to report caching enabled for the method, got \
         {setting:?}"
    );
    assert_eq!(
        setting["cacheTtlInSeconds"],
        json!(ttl_seconds),
        "case {case:?}: expected the stage to report the time to live the patch set, got \
         {setting:?}"
    );
    api
}

/// Read `api`'s `stage` back until its cache cluster reports `AVAILABLE`, which is what "a cache
/// cluster must be enabled on the stage for responses to be cached"
/// (`MethodSetting$cachingEnabled`) needs of it. A cluster coming up, and its return from a flush,
/// are transitions the CLOCK owes, so this waits for the CONDITION by looking again.
fn settled_cluster(emulator: &Started, case: &str, api: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = apigw(
            emulator,
            "GetStage",
            "GET",
            &format!("/restapis/{api}/stages/{FRONT_STAGE}"),
            None,
            200,
        );
        let status = read["cacheClusterStatus"].as_str().unwrap_or_default();
        if status == CACHE_CLUSTER_AVAILABLE {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the front stage's cache cluster to be up, last saw \
             {status:?}"
        );
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// One unsigned GET of `api`'s `stage`, as a client holding nothing but the invoke address makes
/// it: the status and the body text.
fn invoke(
    emulator: &Started,
    addressed: Addressed,
    api: &str,
    stage: &str,
    part: &str,
) -> (u16, String) {
    let (host, path) = addressed.target(emulator, api, stage, part);
    emulator.unsigned(&host, "GET", &path, &[], Vec::new())
}

/// Invoke `api`'s front stage until `run` consecutive requests all carry ONE id, and answer that
/// id.
///
/// This is what a client priming a cache observes: the first request fills the entry and the ones
/// after it are answered from it, so the run settles. A run that never settles is a stage
/// performing its integration for every request, which is what the deadline reports.
fn settled_run(
    emulator: &Started,
    case: &str,
    addressed: Addressed,
    api: &str,
    run: usize,
) -> String {
    let deadline = Instant::now() + BUDGET;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let (status, body) = invoke(emulator, addressed, api, FRONT_STAGE, FRONT_PART);
        match answered_id(status, &body) {
            Some(id) => seen.push(id),
            None => seen.clear(),
        }
        if let Some(tail) = seen.len().checked_sub(run) {
            let recent = &seen[tail..];
            if recent.iter().all(|id| id == &recent[0]) {
                return recent[0].clone();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the front stage's cache cluster to settle on one answer for \
             {run} consecutive requests, last saw {status} {body:?} after {} request(s); the \
             log:\n{}",
            seen.len(),
            emulator.log()
        );
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// One row: how the client addresses the two stages, the time to live the front stage's settings
/// name, and how many consecutive requests one run is.
struct Row {
    case: &'static str,
    addressed: Addressed,
    /// Whether the client waits for the cluster BEFORE the patch that turns caching on.
    settle_before_the_patch: bool,
    ttl_seconds: i64,
    run: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded case: both stages on their own execute-api invoke hosts, the cluster \
               waited for before the patch, held for five minutes",
        addressed: Addressed::OwnHost,
        settle_before_the_patch: true,
        ttl_seconds: 300,
        run: 5,
    },
    Row {
        case: "both stages at the prefixed path-style address this emulator announces, the \
               cluster waited for after the patch, held for an hour",
        addressed: Addressed::EmulatorEndpoint,
        settle_before_the_patch: false,
        ttl_seconds: 3_600,
        run: 3,
    },
];

/// RULE: the running emulator serves a freshly deployed stage to a client that holds nothing but
/// its invoke address, answers a caching method from the cluster's own entry, and drops that entry
/// on `FlushStageCache` while its time to live is still live.
#[test]
fn a_started_emulator_serves_its_stage_cache_and_a_flush_inside_the_live_ttl() {
    let emulator = Started::start();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let back = backend(&emulator, &format!("started-cache-backend-{index}"));

        // The control: reading the backend twice never carries one id, so an identical run at the
        // front cannot be the backend answering twice. Each read is the FIRST request this client
        // makes of that stage, so a stage that is not served as soon as it is deployed fails here.
        let mut control: Vec<String> = Vec::new();
        for round in 0..2 {
            let (status, body) = invoke(
                &emulator,
                row.addressed,
                &back,
                BACKEND_STAGE,
                BACKEND_PART,
            );
            let id = answered_id(status, &body).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the backend stage to answer an id (round {round}), \
                     got {status} with {body:?}; the log:\n{}",
                    emulator.log()
                )
            });
            control.push(id);
        }
        assert_ne!(
            control[0], control[1],
            "case {case:?}: expected the backend stage to answer a fresh id per request, got \
             {control:?}"
        );

        let front_api = front(
            &emulator,
            case,
            &format!("started-cache-front-{index}"),
            &row.addressed
                .integration_uri(&emulator, &back, BACKEND_STAGE, BACKEND_PART),
            row.ttl_seconds,
            row.settle_before_the_patch,
        );
        if !row.settle_before_the_patch {
            settled_cluster(&emulator, case, &front_api);
        }

        let held = settled_run(&emulator, case, row.addressed, &front_api, row.run);
        assert!(
            !control.contains(&held),
            "case {case:?}: expected the entry to hold an answer of its own, got the control id \
             {held:?}"
        );

        // `FlushStageCache` "flushes a stage's cache": the entry it dropped is not served again,
        // so the stage settles on ANOTHER answer — with the entry's own time to live nowhere near
        // passing, since every row's TTL is far longer than this suite's whole deadline.
        let (status, text) = emulator.call(
            "apigateway",
            "DELETE",
            &format!("/restapis/{front_api}/stages/{FRONT_STAGE}/cache/data"),
            &[],
            Vec::new(),
        );
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from FlushStageCache, got {status} with {text}"
        );
        let refreshed = settled_run(&emulator, case, row.addressed, &front_api, row.run);
        assert_ne!(
            refreshed, held,
            "case {case:?}: expected the flushed cluster to send the next request to the \
             integration, so an answer other than {held:?}"
        );

        // The flushed cluster settles back to `AVAILABLE` — a flush empties a cluster, it does not
        // take one away — and the AUTHORIZER cache is a different cache: flushing it is accepted
        // back to back and leaves the response cache cluster where it was.
        settled_cluster(&emulator, case, &front_api);
        for round in 0..2 {
            let (status, text) = emulator.call(
                "apigateway",
                "DELETE",
                &format!("/restapis/{front_api}/stages/{FRONT_STAGE}/cache/authorizers"),
                &[],
                Vec::new(),
            );
            assert_eq!(
                status, 202,
                "case {case:?}: expected 202 from FlushStageAuthorizersCache (round {round}), got \
                 {status} with {text}"
            );
        }
        let read = apigw(
            &emulator,
            "GetStage",
            "GET",
            &format!("/restapis/{front_api}/stages/{FRONT_STAGE}"),
            None,
            200,
        );
        assert_eq!(
            read["cacheClusterStatus"].as_str(),
            Some(CACHE_CLUSTER_AVAILABLE),
            "case {case:?}: expected the response cache cluster left where it was, got {read}"
        );
    }
}
