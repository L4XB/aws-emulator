// SPDX-License-Identifier: CC0-1.0

//! What a deployed stage SENDS for the two refusals its admission steps raise — the rate
//! shed and the metering period spent — once the api has customized the gateway responses
//! they are answered through.
//!
//! The RULE under test, one level above the recorded case (one api, a method throttled to
//! rate 0 / burst 0 and a daily quota of one request, both customized):
//!
//! > A refusal the `execute-api` plane answers is answered THROUGH a gateway response type,
//! > and the api's own customization of that type decides what the caller sees: the stored
//! > `statusCode` replaces the status the type is answered with, each
//! > `gatewayresponse.header.<name>` entry of `responseParameters` is written as that
//! > response header, and the `responseTemplates` entry for the negotiated media type is
//! > rendered as the body with `$context.error.responseType` bound to the type's own name and
//! > `$context.error.messageString` to the quoted default message of that class. A member the
//! > customization does not carry keeps the type's own default — the generated status, the
//! > default template `{"message":$context.error.messageString}`, no header — and a type the
//! > api has not customized at all keeps its whole default answer and carries none of another
//! > type's headers.
//!
//! Every case drives the real wire path — the control plane over `restJson1` through the
//! multi-service router, the invokes against the api's own `execute-api` host — so what is
//! asserted is what a client of the published invoke URL sees. The emulator, the `MOCK`
//! method stand-up, the deployment, the invoke reader, the api key and the usage plan are
//! this crate's existing harness.
//!
//! The rows differ along what the rule generalises over: WHICH step raises the refusal (the
//! stage's own `methodSettings` throttle, the metering plan's throttle, the metering plan's
//! quota, the method's API-KEY gate), the response TYPE it is answered through, which members
//! the customization carries (a status alone, a template alone, a header alone, all three),
//! and the status code it moves the answer to.
//!
//! Beside that, one api customizing BOTH metering classes at once shows that the two are told
//! apart: a request the stage's own throttle sheds is answered through `THROTTLED` and one past
//! the plan's budget through `QUOTA_EXCEEDED`, each with its own status, header and message,
//! over every period a quota may be counted in and every budget it may state for one.
//!
//! Nothing here waits on the clock: every throttled row either admits nothing at all
//! (burst 0) or refills at a thousandth of a request per second, so a shed request is a fact
//! about the bucket and not about how fast the host runs.

use serde_json::{json, Value};

use crate::api_key_lifecycle::create_key;
use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response, put_integration,
    put_method, Invoked,
};
use crate::gateway_response::{get_gateway_response, put_gateway_response};
use crate::rest_api_lifecycle::{create_api, resource_under, string_member, Gateway};
use crate::usage_plan_key_lifecycle::create_usage_plan_key;
use crate::usage_plan_lifecycle::create_usage_plan;

/// The stage every row deploys to.
const STAGE: &str = "shaped";

/// The path the refused method sits on.
const ROUTE: &str = "metered";

/// The path of the method no limit is in force for: what proves a limit is the serving
/// method's and not the stage's.
const OPEN_ROUTE: &str = "open";

/// The path of the method the stage's own throttle closes outright.
const SHED_ROUTE: &str = "shed";

/// That resource path as a `methodSettings` pointer writes it: "any slash ("/") character
/// appearing in path names must be escaped with "~1"" (`PatchOperation$path`).
const ESCAPED_ROUTE: &str = "~1metered";

/// The media type the customizations are written for and the integration answers.
const JSON: &str = "application/json";

/// What the `MOCK` integration behind the route answers a request it serves — what proves a
/// request was SERVED, so no refusal may carry it.
const SERVED: &str = r#"{"served":true}"#;

/// The one key type a `UsagePlanKey` takes: "Currently, the valid key type is `API_KEY`"
/// (`smithy_query(query="doc", shape="UsagePlanKey", member="type")`).
const API_KEY_TYPE: &str = "API_KEY";

/// The header every customization below maps, spelled as a developer writes it.
const REFUSAL_HEADER: &str = "X-Refusal";

/// That header's name as HTTP names compare, which is how an answer is read for it.
const REFUSAL_HEADER_LOWER: &str = "x-refusal";

/// A `throttle` far above the rate these tests send at, for the rows that isolate the quota.
fn unthrottled() -> Value {
    json!({ "burstLimit": 5_000, "rateLimit": 5_000.0 })
}

/// The response template every row that carries one writes: the refusal's own type and the
/// quoted default message of its class, beside a literal, so an answer says which type it was
/// rendered for.
fn refusal_template(literal: &str) -> Value {
    json!({
        JSON: format!(
            "{{\"refusal\":\"{literal}\",\"type\":\"$context.error.responseType\",\
             \"detail\":$context.error.messageString}}"
        ),
    })
}

/// How a row provokes the refusal its customization reshapes.
#[derive(Clone, Copy, Debug)]
enum Source {
    /// The stage's own `methodSettings` throttle for the served method, at rate 0 and
    /// burst 0 — the pair that admits nothing, so the first request is already shed.
    StageMethodThrottle,
    /// The metering usage plan's `throttle`, at a burst of one request: the key's second
    /// request is shed.
    PlanThrottle,
    /// The metering usage plan's `quota`, at a budget of one request in the period: the key's
    /// second request is past it.
    PlanQuota,
    /// The method's own API-KEY gate, with no key presented at all.
    MissingKey,
}

impl Source {
    /// Whether the method under test declares `apiKeyRequired`.
    fn keyed(self) -> bool {
        !matches!(self, Source::StageMethodThrottle)
    }

    /// Whether a usage plan meters the key.
    fn metered(self) -> bool {
        matches!(self, Source::PlanThrottle | Source::PlanQuota)
    }

    /// How many requests of the route the row sends before the one it asserts on; each of
    /// them must be SERVED.
    fn served_first(self) -> usize {
        usize::from(self.metered())
    }
}

/// One row: the refusal, the api's customization of the type it is answered through, and
/// what the type's own uncustomized answer is.
struct Row {
    case: &'static str,
    source: Source,
    /// The `GatewayResponseType` the refusal is answered through.
    response_type: &'static str,
    /// The status that type is answered with when the customization sets none, and the
    /// sentence its uncustomized body carries.
    default_answer: (u16, &'static str),
    /// The `statusCode` the customization stores, `None` for one that sets none.
    status_code: Option<&'static str>,
    /// Whether the customization maps [`REFUSAL_HEADER`].
    maps_header: bool,
    /// Whether the customization carries a response template of its own.
    renders_template: bool,
}

/// The default status and message of each response type a row is answered through.
///
/// Source: the API Gateway Developer Guide's gateway response table ("Setting up gateway
/// responses to customize error responses"), which lists each response type beside the status
/// code and the body of the response API Gateway returns for it — `THROTTLED` 429 "Too Many
/// Requests", `QUOTA_EXCEEDED` 429 "Limit Exceeded", `INVALID_API_KEY` 403 "Forbidden",
/// `MISSING_AUTHENTICATION_TOKEN` 403 "Missing Authentication Token". The Smithy model
/// carries the type's values only (`smithy_query(query="shape",
/// shape="com.amazonaws.apigateway#GatewayResponseType")`), so these are written out here
/// rather than read from the service.
const THROTTLED: (u16, &str) = (429, "Too Many Requests");
const QUOTA_EXCEEDED: (u16, &str) = (429, "Limit Exceeded");
const INVALID_API_KEY: (u16, &str) = (403, "Forbidden");
const MISSING_AUTHENTICATION_TOKEN: (u16, &str) = (403, "Missing Authentication Token");

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "a THROTTLED customization on the request the stage's own method throttle sheds",
        source: Source::StageMethodThrottle,
        response_type: "THROTTLED",
        default_answer: THROTTLED,
        status_code: Some("503"),
        maps_header: true,
        renders_template: true,
    },
    Row {
        case: "the same THROTTLED customization on the request the metering plan's throttle \
               sheds",
        source: Source::PlanThrottle,
        response_type: "THROTTLED",
        default_answer: THROTTLED,
        status_code: Some("503"),
        maps_header: true,
        renders_template: true,
    },
    Row {
        case: "a QUOTA_EXCEEDED customization on the request past the period's budget",
        source: Source::PlanQuota,
        response_type: "QUOTA_EXCEEDED",
        default_answer: QUOTA_EXCEEDED,
        status_code: Some("402"),
        maps_header: true,
        renders_template: true,
    },
    // The three rows that carry ONE member each: every other member keeps the type's own
    // default, so each is applied on its own rather than as a package.
    Row {
        case: "a QUOTA_EXCEEDED customization that stores a status alone",
        source: Source::PlanQuota,
        response_type: "QUOTA_EXCEEDED",
        default_answer: QUOTA_EXCEEDED,
        status_code: Some("402"),
        maps_header: false,
        renders_template: false,
    },
    Row {
        case: "a THROTTLED customization that renders a template alone",
        source: Source::StageMethodThrottle,
        response_type: "THROTTLED",
        default_answer: THROTTLED,
        status_code: None,
        maps_header: false,
        renders_template: true,
    },
    Row {
        case: "a THROTTLED customization that maps a header alone",
        source: Source::PlanThrottle,
        response_type: "THROTTLED",
        default_answer: THROTTLED,
        status_code: None,
        maps_header: true,
        renders_template: false,
    },
    // A refusal of ANOTHER step, answered through another type: the rule is the gateway
    // response layer's and not the metering steps'.
    Row {
        case: "an INVALID_API_KEY customization on the request the method's key gate refuses",
        source: Source::MissingKey,
        response_type: "INVALID_API_KEY",
        default_answer: INVALID_API_KEY,
        status_code: Some("451"),
        maps_header: true,
        renders_template: true,
    },
];

/// The literal a row's template and header carry: the response type as a developer would
/// slug it, so the assertion can tell WHICH customization rendered the answer.
fn literal_of(response_type: &str) -> String {
    response_type.to_ascii_lowercase()
}

/// The customization request body for `row`.
fn customization(row: &Row) -> Value {
    let mut request = serde_json::Map::new();
    if let Some(status) = row.status_code {
        request.insert("statusCode".to_string(), json!(status));
    }
    let literal = literal_of(row.response_type);
    if row.maps_header {
        request.insert(
            "responseParameters".to_string(),
            json!({ format!("gatewayresponse.header.{REFUSAL_HEADER}"): format!("'{literal}'") }),
        );
    }
    if row.renders_template {
        request.insert("responseTemplates".to_string(), refusal_template(&literal));
    }
    Value::Object(request)
}

/// One `MOCK` `GET` on `route` under `root`, answering `body` when it is served; `keyed` is
/// the method's own `apiKeyRequired`.
///
/// The one stand-up every case in this suite builds a route from: the shared
/// [`crate::execute_api_data_plane::mock_method`] declares neither of the two things a case
/// here needs — the method's `apiKeyRequired` and the `MOCK` integration's own
/// `requestTemplates`, which is what selects the integration response a served request is
/// answered through.
async fn mock_route(gateway: &Gateway, api: &str, root: &str, route: &str, keyed: bool, body: &str) {
    let resource = resource_under(gateway, api, root, route).await;
    put_method(
        gateway,
        api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE", "apiKeyRequired": keyed }),
    )
    .await;
    put_integration(
        gateway,
        api,
        &resource,
        "GET",
        json!({ "type": "MOCK", "requestTemplates": { JSON: r#"{"statusCode": 200}"# } }),
    )
    .await;
    method_response(gateway, api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "GET",
        "200",
        json!({ "responseTemplates": json_template(body) }),
    )
    .await;
}

/// `UpdateStage` for [`STAGE`] of `api` with `operations`, asserting the modelled 200.
async fn update_stage(gateway: &Gateway, api: &str, case: &str, operations: Vec<Value>) {
    let answer = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/stages/{STAGE}"),
            Some(json!({ "patchOperations": operations })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from UpdateStage, got {} with {:?}",
        answer.status, answer.body
    );
}

/// An api carrying one `MOCK` `GET` on [`ROUTE`], the row's customization of its response
/// type, deployed to [`STAGE`] with whatever the row's source needs; answers the api id and
/// the key value a metered row presents.
async fn stood_up(gateway: &Gateway, row: &Row) -> (String, Option<String>) {
    let (api, root) = create_api(gateway, "throttle-quota-customization").await;
    mock_route(gateway, &api, &root, ROUTE, row.source.keyed(), SERVED).await;

    // Customized BEFORE the deployment: a stage answers from the snapshot it serves.
    let customized =
        put_gateway_response(gateway, &api, row.response_type, customization(row)).await;
    assert_eq!(
        customized.status, 201,
        "case {:?}: expected 201 from PutGatewayResponse({}), got {} with {:?}",
        row.case, row.response_type, customized.status, customized.body
    );
    deploy(gateway, &api, STAGE).await;

    if matches!(row.source, Source::StageMethodThrottle) {
        // The pair AWS publishes as the way to admit nothing through a method.
        update_stage(
            gateway,
            &api,
            row.case,
            vec![
                json!({
                    "op": "replace",
                    "path": format!("/{ESCAPED_ROUTE}/GET/throttling/rateLimit"),
                    "value": "0",
                }),
                json!({
                    "op": "replace",
                    "path": format!("/{ESCAPED_ROUTE}/GET/throttling/burstLimit"),
                    "value": "0",
                }),
            ],
        )
        .await;
    }

    if !row.source.metered() {
        return (api, None);
    }

    // The key, and the plan metering it over this api's stage. A plan row isolates ONE of
    // the plan's two limits: the other is left wide enough that it cannot be what refuses.
    let value = "k".repeat(40);
    let created = create_key(
        gateway,
        row.case,
        json!({ "name": "shaped", "value": value, "enabled": true }),
    )
    .await;
    let key_id = string_member(&created, "id", row.case);
    let (quota, throttle) = match row.source {
        Source::PlanQuota => (
            json!({ "limit": 1, "offset": 0, "period": "DAY" }),
            unthrottled(),
        ),
        // A thousandth of a request per second: no refill can fall inside this burst
        // however long the requests take on the machine running them.
        _ => (
            json!({ "limit": 1_000, "offset": 0, "period": "DAY" }),
            json!({ "burstLimit": 1, "rateLimit": 0.001 }),
        ),
    };
    let plan = create_usage_plan(
        gateway,
        row.case,
        json!({
            "name": format!("plan-{}", row.response_type),
            "apiStages": [{ "apiId": api, "stage": STAGE }],
            "quota": quota,
            "throttle": throttle,
        }),
    )
    .await;
    let plan = string_member(&plan, "id", row.case);
    let bound = create_usage_plan_key(gateway, &plan, &key_id, API_KEY_TYPE).await;
    assert_eq!(
        bound.status, 201,
        "case {:?}: expected 201 from CreateUsagePlanKey, got {} with {:?}",
        row.case, bound.status, bound.body
    );
    (api, Some(value))
}

/// One `GET` of the route, presenting `key` when the row has one.
async fn send(gateway: &Gateway, api: &str, key: Option<&str>) -> Invoked {
    let headers: Vec<(&str, &str)> = match key {
        Some(key) => vec![("x-api-key", key)],
        None => Vec::new(),
    };
    invoke(gateway, api, "GET", &format!("/{STAGE}/{ROUTE}"), &headers).await
}

#[tokio::test]
async fn a_customized_gateway_response_reshapes_the_refusal_its_type_is_answered_through() {
    for row in ROWS {
        // One emulator per row: a bucket and a metering period belong to their api's stage,
        // so a row must not inherit what another row's key already spent.
        let gateway = Gateway::new();
        let (api, key) = stood_up(&gateway, row).await;

        // The requests the step admits ahead of the one under test are served by the
        // integration, so the refusal below is the step's and not the route's.
        for sent in 0..row.source.served_first() {
            let answered = send(&gateway, &api, key.as_deref()).await;
            assert_eq!(
                (answered.status, answered.body.as_str()),
                (200, SERVED),
                "case {:?}: request {} is admitted, so it must be served, got {} with {:?}",
                row.case,
                sent + 1,
                answered.status,
                answered.body
            );
        }

        let refused = send(&gateway, &api, key.as_deref()).await;
        let literal = literal_of(row.response_type);
        let (default_status, default_message) = row.default_answer;

        // The status: the stored `statusCode` where the customization carries one, else the
        // type's own.
        let expected_status: u16 = row.status_code.map_or(default_status, |status| {
            status
                .parse()
                .unwrap_or_else(|_| panic!("case {:?}: {status:?} must be a status", row.case))
        });
        assert_eq!(
            refused.status, expected_status,
            "case {:?}: expected the refusal to be answered {expected_status}, got {} with {:?}",
            row.case, refused.status, refused.body
        );

        // The body: the customization's own template rendered with the type's name and the
        // quoted default message of its class — served as the template wrote it — else the
        // type's own default body, which ends at the document it renders.
        let expected_body = if row.renders_template {
            format!(
                "{{\"refusal\":\"{literal}\",\"type\":\"{}\",\"detail\":\"{default_message}\"}}",
                row.response_type
            )
        } else {
            format!("{{\"message\":\"{default_message}\"}}")
        };
        assert_eq!(
            refused.body, expected_body,
            "case {:?}: expected the body {expected_body:?}, got {:?}",
            row.case, refused.body
        );

        // The mapped header, and nothing where the customization maps none.
        let header = refused.header(REFUSAL_HEADER_LOWER);
        let expected_header = row.maps_header.then_some(literal.as_str());
        assert_eq!(
            header, expected_header,
            "case {:?}: expected the header {REFUSAL_HEADER}: {expected_header:?}, got \
             {header:?}",
            row.case
        );

        // Nothing of the integration's own answer reached the caller: the refusal is an
        // admission step, so the method was never performed for it.
        assert!(
            !refused.body.contains("served"),
            "case {:?}: expected nothing of the integration's answer, got {:?}",
            row.case,
            refused.body
        );
    }
}

#[tokio::test]
async fn an_uncustomized_type_keeps_its_default_answer_beside_the_customized_ones() {
    // One api customizing THROTTLED and QUOTA_EXCEEDED, with a route the stage's throttle
    // closes outright beside a route it serves: the customizations reach the refusals they
    // are written for and nothing else.
    let case = "a customized THROTTLED beside an uncustomized MISSING_AUTHENTICATION_TOKEN";
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "throttle-quota-uncustomized").await;
    for route in [OPEN_ROUTE, ROUTE] {
        mock_route(
            &gateway,
            &api,
            &root,
            route,
            false,
            &format!("{{\"at\":\"{route}\"}}"),
        )
        .await;
    }
    for (response_type, status) in [("THROTTLED", "503"), ("QUOTA_EXCEEDED", "402")] {
        let literal = literal_of(response_type);
        let answer = put_gateway_response(
            &gateway,
            &api,
            response_type,
            json!({
                "statusCode": status,
                "responseParameters": {
                    format!("gatewayresponse.header.{REFUSAL_HEADER}"): format!("'{literal}'"),
                },
                "responseTemplates": refusal_template(&literal),
            }),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case:?}: expected 201 from PutGatewayResponse({response_type}), got {} with \
             {:?}",
            answer.status, answer.body
        );
    }
    deploy(&gateway, &api, STAGE).await;
    update_stage(
        &gateway,
        &api,
        case,
        vec![
            json!({
                "op": "replace",
                "path": format!("/{ESCAPED_ROUTE}/GET/throttling/rateLimit"),
                "value": "0",
            }),
            json!({
                "op": "replace",
                "path": format!("/{ESCAPED_ROUTE}/GET/throttling/burstLimit"),
                "value": "0",
            }),
        ],
    )
    .await;

    // The route no throttle is in force for is served, and carries no customization's header.
    let served = invoke(&gateway, &api, "GET", &format!("/{STAGE}/{OPEN_ROUTE}"), &[]).await;
    assert_eq!(
        (served.status, served.body.as_str()),
        (200, r#"{"at":"open"}"#),
        "case {case:?}: expected the served route's own answer, got {} with {:?}",
        served.status,
        served.body
    );
    assert_eq!(
        served.header(REFUSAL_HEADER_LOWER),
        None,
        "case {case:?}: expected no refusal header on a served request, got {:?}",
        served.header(REFUSAL_HEADER_LOWER)
    );

    // The closed route is shed through the CUSTOMIZED `THROTTLED` response.
    let shed = send(&gateway, &api, None).await;
    assert_eq!(
        (shed.status, shed.body.as_str()),
        (
            503,
            r#"{"refusal":"throttled","type":"THROTTLED","detail":"Too Many Requests"}"#
        ),
        "case {case:?}: expected the customized THROTTLED answer, got {} with {:?}",
        shed.status,
        shed.body
    );
    assert_eq!(
        shed.header(REFUSAL_HEADER_LOWER),
        Some("throttled"),
        "case {case:?}: expected the mapped header, got {:?}",
        shed.header(REFUSAL_HEADER_LOWER)
    );

    // A path the deployment holds no method for is answered through a type this api has NOT
    // customized, so it keeps its whole default answer and carries neither customization's
    // header.
    let unmapped = invoke(&gateway, &api, "GET", &format!("/{STAGE}/nowhere"), &[]).await;
    let (status, message) = MISSING_AUTHENTICATION_TOKEN;
    // The default body of this response type: the rendered document, which is where it ends,
    // just as a customized template's rendering above ends where the template does.
    let default_body = format!("{{\"message\":\"{message}\"}}");
    assert_eq!(
        (unmapped.status, unmapped.body.as_str()),
        (status, default_body.as_str()),
        "case {case:?}: expected the uncustomized default answer, got {} with {:?}",
        unmapped.status,
        unmapped.body
    );
    assert_eq!(
        unmapped.header(REFUSAL_HEADER_LOWER),
        None,
        "case {case:?}: expected no refusal header on an uncustomized type, got {:?}",
        unmapped.header(REFUSAL_HEADER_LOWER)
    );

    // And the control plane reports what was stored: a customized type reports its own
    // `statusCode` and is no longer the default response, while one nothing was written for
    // reports the generated status and still is.
    for (response_type, status, default_response) in [
        ("THROTTLED", "503", false),
        ("QUOTA_EXCEEDED", "402", false),
        ("MISSING_AUTHENTICATION_TOKEN", "403", true),
    ] {
        let read = get_gateway_response(&gateway, &api, response_type).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from GetGatewayResponse({response_type}), got {} with \
             {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["statusCode"],
            json!(status),
            "case {case:?}: expected GetGatewayResponse({response_type}) to report the status \
             {status:?}, got {:?}",
            read.body["statusCode"]
        );
        assert_eq!(
            read.body["defaultResponse"],
            json!(default_response),
            "case {case:?}: expected GetGatewayResponse({response_type}) to report \
             defaultResponse {default_response}, got {:?}",
            read.body["defaultResponse"]
        );
    }
}

/// The periods a usage plan's quota may be stated for, each of which the metering period is
/// counted over.
///
/// Source: `smithy_query(query="shape", shape="QuotaPeriodType")`, whose values are DAY, WEEK
/// and MONTH, read by `QuotaSettings$period` ("The time period in which the limit applies").
///
/// Beside each period is the BUDGET the plan states for it — "the target maximum number of
/// requests that can be made in a given time period" (`QuotaSettings$limit`) — which the rows
/// also differ along, so a row is passed only by a plan that COUNTS the key's requests rather
/// than by one that refuses the second of them whatever the budget.
const QUOTA_BUDGETS: [(&str, usize); 3] = [("DAY", 1), ("WEEK", 2), ("MONTH", 3)];

/// The two customizations an api carries below: each metering refusal's own type beside the
/// status its customization moves the answer to.
const BOTH_CLASSES: [(&str, &str); 2] = [("THROTTLED", "503"), ("QUOTA_EXCEEDED", "402")];

/// What a row's template renders for `response_type`: the type's own name and the quoted
/// default message of that class.
fn rendered_refusal(response_type: &str, message: &str) -> String {
    format!(
        "{{\"refusal\":\"{}\",\"type\":\"{response_type}\",\"detail\":\"{message}\"}}",
        literal_of(response_type)
    )
}

/// RULE, over the two refusals of the metering steps answered by ONE api that customizes both:
/// the rate shed is answered through `THROTTLED` and the spent metering period through
/// `QUOTA_EXCEEDED`, so each carries its OWN customization's status, header and rendered body,
/// with `$context.error.messageString` bound to that class's own default message — the two are
/// never answered as one another, and a method no limit is in force for is still served.
///
/// The rows differ along the period the quota is counted over and along the budget it states
/// for that period ([`QUOTA_BUDGETS`]): every request within the budget is served and the one
/// past it is refused, so the count is what decides the refusal.
#[tokio::test]
async fn the_two_metering_refusals_are_distinguished_on_one_customizing_api() {
    for (period, budget) in QUOTA_BUDGETS {
        // One emulator per row: a bucket and a metering period belong to their api's stage.
        let case = format!("a quota of {budget} request(s) per {period} beside a closed method");
        let case = case.as_str();
        let gateway = Gateway::new();
        let (api, root) = create_api(&gateway, "throttle-quota-classes").await;
        for (route, keyed) in [(OPEN_ROUTE, false), (SHED_ROUTE, false), (ROUTE, true)] {
            mock_route(
                &gateway,
                &api,
                &root,
                route,
                keyed,
                &format!("{{\"at\":\"{route}\"}}"),
            )
            .await;
        }

        // Both classes customized, each to a status of its own, before the deployment.
        for (response_type, status) in BOTH_CLASSES {
            let literal = literal_of(response_type);
            let answer = put_gateway_response(
                &gateway,
                &api,
                response_type,
                json!({
                    "statusCode": status,
                    "responseParameters": {
                        format!("gatewayresponse.header.{REFUSAL_HEADER}"): format!("'{literal}'"),
                    },
                    "responseTemplates": refusal_template(&literal),
                }),
            )
            .await;
            assert_eq!(
                answer.status, 201,
                "case {case:?}: expected 201 from PutGatewayResponse({response_type}), got {} \
                 with {:?}",
                answer.status, answer.body
            );
        }
        deploy(&gateway, &api, STAGE).await;

        // The pair AWS publishes as the way to admit nothing through one method, in force for
        // the shed route alone.
        update_stage(
            &gateway,
            &api,
            case,
            vec![
                json!({
                    "op": "replace",
                    "path": format!("/~1{SHED_ROUTE}/GET/throttling/rateLimit"),
                    "value": "0",
                }),
                json!({
                    "op": "replace",
                    "path": format!("/~1{SHED_ROUTE}/GET/throttling/burstLimit"),
                    "value": "0",
                }),
            ],
        )
        .await;

        // An enabled key metered over this api's stage, with the row's budget for the period
        // and a throttle far above the rate this test sends at, so what refuses the request
        // past the budget is the QUOTA and not a rate.
        let value = "q".repeat(40);
        let created = create_key(
            &gateway,
            case,
            json!({ "name": "classes", "value": value, "enabled": true }),
        )
        .await;
        let key_id = string_member(&created, "id", case);
        let plan = create_usage_plan(
            &gateway,
            case,
            json!({
                "name": format!("plan-{period}"),
                "apiStages": [{ "apiId": api, "stage": STAGE }],
                "quota": { "limit": budget, "offset": 0, "period": period },
                "throttle": unthrottled(),
            }),
        )
        .await;
        let plan = string_member(&plan, "id", case);
        let bound = create_usage_plan_key(&gateway, &plan, &key_id, API_KEY_TYPE).await;
        assert_eq!(
            bound.status, 201,
            "case {case:?}: expected 201 from CreateUsagePlanKey, got {} with {:?}",
            bound.status, bound.body
        );

        // The method no limit is in force for is served, and carries no refusal's header.
        let served = invoke(&gateway, &api, "GET", &format!("/{STAGE}/{OPEN_ROUTE}"), &[]).await;
        assert_eq!(
            (served.status, served.body.as_str(), served.header(REFUSAL_HEADER_LOWER)),
            (200, r#"{"at":"open"}"#, None),
            "case {case:?}: expected the open method served with no refusal header, got {} with \
             {:?} and {:?}",
            served.status,
            served.body,
            served.header(REFUSAL_HEADER_LOWER)
        );

        // The closed method is shed through the THROTTLED customization.
        let shed = invoke(&gateway, &api, "GET", &format!("/{STAGE}/{SHED_ROUTE}"), &[]).await;
        let (_, throttled_message) = THROTTLED;
        assert_eq!(
            (shed.status, shed.body.as_str(), shed.header(REFUSAL_HEADER_LOWER)),
            (
                503,
                rendered_refusal("THROTTLED", throttled_message).as_str(),
                Some("throttled")
            ),
            "case {case:?}: expected the customized THROTTLED answer, got {} with {:?} and {:?}",
            shed.status,
            shed.body,
            shed.header(REFUSAL_HEADER_LOWER)
        );

        // The keyed method: every request within the period's budget is served, and the one
        // past it is answered through the OTHER type, with that class's own message.
        for spent in 0..budget {
            let served = send(&gateway, &api, Some(&value)).await;
            assert_eq!(
                (
                    served.status,
                    served.body.as_str(),
                    served.header(REFUSAL_HEADER_LOWER)
                ),
                (200, r#"{"at":"metered"}"#, None),
                "case {case:?}: expected request {} of the period's budget served, got {} with \
                 {:?} and {:?}",
                spent + 1,
                served.status,
                served.body,
                served.header(REFUSAL_HEADER_LOWER)
            );
        }
        let spent = send(&gateway, &api, Some(&value)).await;
        let (_, quota_message) = QUOTA_EXCEEDED;
        assert_eq!(
            (spent.status, spent.body.as_str(), spent.header(REFUSAL_HEADER_LOWER)),
            (
                402,
                rendered_refusal("QUOTA_EXCEEDED", quota_message).as_str(),
                Some("quota_exceeded")
            ),
            "case {case:?}: expected the customized QUOTA_EXCEEDED answer, got {} with {:?} and \
             {:?}",
            spent.status,
            spent.body,
            spent.header(REFUSAL_HEADER_LOWER)
        );

        // The two are told apart by what the gateway response bound to the type's own message:
        // a spent budget is never worded as a rate shed.
        assert_ne!(
            spent.body, shed.body,
            "case {case:?}: expected the spent budget worded as its own class, got the shed \
             answer {:?}",
            spent.body
        );

        // A path the deployment holds no method for is answered through a type this api did
        // NOT customize, so it keeps its own default answer and carries neither header.
        let unmapped = invoke(&gateway, &api, "GET", &format!("/{STAGE}/nowhere"), &[]).await;
        let (missing_status, missing_message) = MISSING_AUTHENTICATION_TOKEN;
        // The default body of this response type: the rendered document, which is where it
        // ends, as the sibling case above pins.
        let default_body = format!("{{\"message\":\"{missing_message}\"}}");
        assert_eq!(
            (
                unmapped.status,
                unmapped.body.as_str(),
                unmapped.header(REFUSAL_HEADER_LOWER)
            ),
            (missing_status, default_body.as_str(), None),
            "case {case:?}: expected the uncustomized default answer, got {} with {:?} and {:?}",
            unmapped.status,
            unmapped.body,
            unmapped.header(REFUSAL_HEADER_LOWER)
        );

        // And the control plane reports each customized type's own stored status, no longer as
        // the default response.
        for (response_type, status) in BOTH_CLASSES {
            let read = get_gateway_response(&gateway, &api, response_type).await;
            assert_eq!(
                (
                    read.status,
                    read.body["statusCode"].clone(),
                    read.body["defaultResponse"].clone()
                ),
                (200, json!(status), json!(false)),
                "case {case:?}: expected GetGatewayResponse({response_type}) to report \
                 {status:?} and defaultResponse false, got {} with {:?}",
                read.status,
                read.body
            );
        }
    }
}
