// SPDX-License-Identifier: CC0-1.0

//! Resilience SCORING, end to end over HTTP: `PutScoringConfiguration` ->
//! `GetScoringConfiguration` -> `GetResilienceScore` -> `ListServiceScoreEvents`.
//!
//! The rules under test:
//!
//! * `PutScoringConfiguration` STORES the configuration it was asked for and answers it
//!   projected from that stored record alone — every member the request supplied echoed
//!   unchanged, `source` read off the scope it was written with, `updatedAt` from the write
//!   instant — so a later `GetScoringConfiguration` answers the same projection, and an
//!   account that has never written one is reported with scoring off rather than with no
//!   configuration at all.
//! * A `scoreThresholds` pair whose GOOD floor sits below its FAIR floor states two
//!   contradictory orders of the same bands, so it is refused `ValidationException` and
//!   writes nothing.
//! * `GetResilienceScore` computes a service's score under the account's configuration —
//!   reporting the signals that configuration enables, each measured from what the store
//!   holds behind it and `INSUFFICIENT_DATA` where it holds nothing — or under a PROPOSED
//!   configuration the request states, which it does not store. The same score is what
//!   `Service$resilienceScore` and `ServiceSummary$resilienceScore` report.
//! * Changing the account's configuration changes the basis of every service's score, so
//!   each service's SCORE event log gains one `SCORING_CONFIGURATION_CHANGED` entry — and a
//!   put that re-states the configuration already stored changes nothing, so it records
//!   nothing. `ListServiceScoreEvents` reports that log, filtered by the window the request
//!   names and paged by `maxResults`.
//! * An ARN naming no stored service is refused `ResourceNotFoundException` by both
//!   readers, rather than answered with a score or an empty log.
//!
//! Every suite drives the real wire path (`MultiServiceRouter::dispatch`), so the modelled
//! constraints, the restJson1 (de)serializers and the HTTP status codes are exercised
//! exactly as a client would exercise them.
//!
//! The suites are TABLES: each row is one input of the class the rule covers (which
//! optional blocks a configuration states, which signals it enables, each weight and each
//! threshold at the modelled bounds, each scope), not one recorded request.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_resiliencehubv2_ngrhservicecore::state::{
    SCORE_EVENT_SCORING_CONFIGURATION_CHANGED, SCORING_CONFIGURATION_CHANGED_TITLE,
    SCORING_DISABLED, SCORING_ENABLED, SCORING_SCOPE_ACCOUNT, SCORING_SCOPE_ORG_STANDARD,
    SCORING_SOURCE_ORG, SCORING_SOURCE_SELF, SIGNAL_STATUS_INSUFFICIENT_DATA,
};
use service_com_amazonaws_resiliencehubv2_ngrhservicecore::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The modelled routes these suites drive.
const PUT_SCORING_CONFIGURATION: &str = "/v2/put-scoring-configuration";
const GET_SCORING_CONFIGURATION: &str = "/v2/get-scoring-configuration";
const GET_RESILIENCE_SCORE: &str = "/v2/get-resilience-score";
const LIST_SERVICE_SCORE_EVENTS: &str = "/v2/list-service-score-events";
const CREATE_SERVICE: &str = "/v2/create-service";
const GET_SERVICE: &str = "/v2/get-service";
const LIST_SERVICES: &str = "/v2/list-services";

/// The Region these suites sign for.
const REGION: &str = "us-east-1";

/// An ARN of the modelled form naming no service this store holds.
const UNKNOWN_SERVICE_ARN: &str =
    "arn:aws:resiliencehub:us-east-1:000000000000:service/not-a-stored-service";

/// `SignalWeight`'s modelled range, which every signal's `weight` targets.
///
/// SOURCE: `smithy_query(query="shape", shape="FailureModeFindingSeveritySignal")` —
/// `weight` targets `SignalWeight`, `range {min: 0, max: 100}`.
const SIGNAL_WEIGHT_MIN: i64 = 0;
const SIGNAL_WEIGHT_MAX: i64 = 100;

/// `ScoreThresholds`' modelled range, which both of its bounds target.
///
/// SOURCE: `smithy_query(query="shape", shape="ScoreThresholds")` — `good` and `fair` are
/// `Integer`s with `range {min: 0, max: 100}`.
const SCORE_THRESHOLD_MIN: i64 = 0;
const SCORE_THRESHOLD_MAX: i64 = 100;

/// The values `ScoreSignalName` accepts on the wire, which are the signals a configuration
/// can enable.
///
/// SOURCE: `smithy_query(query="shape", shape="ScoreSignalName")`.
const SIGNAL_NAMES: [&str; 5] = [
    "FAILURE_MODE_ASSESSMENT_RECENCY",
    "FAILURE_MODE_FINDING_RESOLUTION_RATE",
    "FAILURE_MODE_FINDING_SEVERITY",
    "POLICY_ACHIEVABILITY",
    "TEST_RUN_SUCCESS_RATE",
];

/// `Uuid`'s modelled length, which `ServiceScoreEvent$eventId` targets.
///
/// SOURCE: `smithy_query(query="shape", shape="ServiceScoreEvent")` — `eventId` targets
/// `Uuid`, `length {min: 36, max: 36}`.
const UUID_LENGTH: usize = 36;

/// An emulator holding only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header whose credential scope names this service's signing name
/// (`resiliencehub`) and Region. Signature verification is off for these tests, so the
/// value only has to parse.
fn signed() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY00000000/20260101/{REGION}\
         /resiliencehub/aws4_request, SignedHeaders=host;x-amz-date, \
         Signature=0123456789abcdef"
    )
}

async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("a JSON body serializes"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", signed())
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The modelled error code of a refusal, from the restJson1 `__type` discriminator.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

async fn put_configuration(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", PUT_SCORING_CONFIGURATION, Some(body)).await
}

async fn get_configuration(router: &MultiServiceRouter) -> (u16, Value) {
    call(router, "GET", GET_SCORING_CONFIGURATION, None).await
}

async fn get_score(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", GET_RESILIENCE_SCORE, Some(body)).await
}

async fn list_score_events(router: &MultiServiceRouter, query: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("{LIST_SERVICE_SCORE_EVENTS}?{query}"),
        None,
    )
    .await
}

/// Create a service in `REGION` and answer its ARN.
async fn create_service(router: &MultiServiceRouter, name: &str) -> String {
    let body = json!({
        "name": name,
        "regions": [REGION],
        "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
    });
    let (status, answered) = call(router, "POST", CREATE_SERVICE, Some(body)).await;
    assert_eq!(
        status, 200,
        "creating service {name:?}: expected HTTP 200, got {status} {answered:?}"
    );
    answered["service"]["serviceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no service.serviceArn in {answered:?}"))
        .to_string()
}

/// The `scoringConfiguration` member of a successful put or read.
fn configuration_of(case: &str, status: u16, body: &Value) -> Value {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} {body:?}"
    );
    let configuration = &body["scoringConfiguration"];
    assert!(
        configuration.is_object(),
        "case {case:?}: the @required scoringConfiguration member is absent from {body:?}"
    );
    configuration.clone()
}

/// A configuration body enabling the two signals this store measures, weighted as stated.
fn two_signals(resolution_weight: i64, testing_weight: i64) -> Value {
    json!({
        "failureModeAssessment": {
            "failureModeFindingResolutionRate": {
                "status": SCORING_ENABLED,
                "weight": resolution_weight,
            },
        },
        "resilienceTesting": {
            "testRunSuccessRate": {"status": SCORING_ENABLED, "weight": testing_weight},
        },
    })
}

/// A configuration body enabling every modelled signal at `weight`.
fn every_signal(weight: i64) -> Value {
    json!({
        "failureModeAssessment": {
            "failureModeFindingSeverity": {"status": SCORING_ENABLED, "weight": weight},
            "failureModeFindingResolutionRate": {
                "status": SCORING_ENABLED,
                "weight": weight,
                "resolutionTargetDays": 30,
            },
            "policyAchievability": {"status": SCORING_ENABLED, "weight": weight},
            "failureModeAssessmentRecency": {
                "status": SCORING_ENABLED,
                "weight": weight,
                "stalenessThresholdDays": 90,
            },
        },
        "resilienceTesting": {
            "testRunSuccessRate": {"status": SCORING_ENABLED, "weight": weight},
        },
    })
}

/// One row of the configuration table: the body of a single `PutScoringConfiguration` call.
struct Row {
    case: &'static str,
    body: Value,
}

/// The configuration table.
///
/// Rows differ along the enablement status, the scope (both modelled values), which
/// optional blocks are present (neither, one, both), which signals are enabled, each
/// weight at both ends and the middle of `SignalWeight`'s range, and each threshold at
/// both ends of its range.
fn configuration_rows() -> Vec<Row> {
    vec![
        Row {
            case: "only the two required members",
            body: json!({"status": SCORING_ENABLED, "scope": SCORING_SCOPE_ACCOUNT}),
        },
        Row {
            case: "scoring disabled for the account",
            body: json!({"status": SCORING_DISABLED, "scope": SCORING_SCOPE_ACCOUNT}),
        },
        Row {
            case: "the organization's standard, thresholds only",
            body: json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ORG_STANDARD,
                "scoreThresholds": {"good": 80, "fair": 50},
            }),
        },
        Row {
            case: "signals only, at the weight range's ends",
            body: json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": two_signals(SIGNAL_WEIGHT_MIN, SIGNAL_WEIGHT_MAX),
            }),
        },
        Row {
            case: "every signal enabled, thresholds at the range's ends",
            body: json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ORG_STANDARD,
                "signals": every_signal(50),
                "scoreThresholds": {"good": SCORE_THRESHOLD_MAX, "fair": SCORE_THRESHOLD_MIN},
            }),
        },
        Row {
            case: "one signal disabled beside an enabled one",
            body: json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": {
                    "failureModeAssessment": {
                        "policyAchievability": {"status": SCORING_DISABLED, "weight": 10},
                    },
                    "resilienceTesting": {
                        "testRunSuccessRate": {"status": SCORING_ENABLED, "weight": 90},
                    },
                },
            }),
        },
        Row {
            case: "an empty signals block",
            body: json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": {},
            }),
        },
    ]
}

/// RULE: a put stores the configuration it was asked for and answers it from the stored
/// record; a later read answers the same projection, with `source` read off the scope it
/// was written with.
#[tokio::test]
async fn a_put_configuration_reads_back_as_it_was_written() {
    for row in configuration_rows() {
        let router = emulator();
        let case = row.case;
        let (status, answered) = put_configuration(&router, row.body.clone()).await;
        let written = configuration_of(case, status, &answered);

        for member in ["status", "scope", "signals", "scoreThresholds"] {
            let supplied = &row.body[member];
            if supplied.is_null() {
                continue;
            }
            assert_eq!(
                &written[member], supplied,
                "case {case:?}: expected {member} to be echoed as {supplied:?}, got {:?}",
                written[member]
            );
        }
        let expected_source = if row.body["scope"] == json!(SCORING_SCOPE_ORG_STANDARD) {
            SCORING_SOURCE_ORG
        } else {
            SCORING_SOURCE_SELF
        };
        assert_eq!(
            written["source"],
            json!(expected_source),
            "case {case:?}: a configuration written with scope {:?} has source \
             {expected_source:?}, got {:?}",
            row.body["scope"],
            written["source"]
        );
        assert!(
            written["updatedAt"].is_number(),
            "case {case:?}: the write instant is reported, got {:?}",
            written["updatedAt"]
        );

        let (status, answered) = get_configuration(&router).await;
        let read = configuration_of(case, status, &answered);
        assert_eq!(
            read, written,
            "case {case:?}: a read answers the stored configuration the put answered"
        );
    }
}

/// RULE: an account that has never configured scoring has it off — the `@required` status
/// reports that state, and nothing about how scoring is configured is reported, because
/// nothing has configured it.
#[tokio::test]
async fn an_account_that_never_configured_scoring_has_it_off() {
    let router = emulator();
    let (status, answered) = get_configuration(&router).await;
    let configuration = configuration_of("never configured", status, &answered);
    assert_eq!(
        configuration["status"],
        json!(SCORING_DISABLED),
        "case \"never configured\": expected status {SCORING_DISABLED}, got {configuration:?}"
    );
    for member in ["scope", "source", "signals", "scoreThresholds", "updatedAt"] {
        assert!(
            configuration[member].is_null(),
            "case \"never configured\": nothing configured scoring, so {member} is not \
             reported, got {:?}",
            configuration[member]
        );
    }
}

/// RULE: a `scoreThresholds` pair whose GOOD floor sits below its FAIR floor is refused
/// `ValidationException`, and the refused put writes nothing — by either writer of a
/// configuration (the put itself, or a preview a score request proposes).
#[tokio::test]
async fn contradictory_thresholds_are_refused_and_write_nothing() {
    let cases: [(&str, i64, i64); 3] = [
        ("GOOD one below FAIR", 49, 50),
        ("GOOD at the floor, FAIR at the ceiling", SCORE_THRESHOLD_MIN, SCORE_THRESHOLD_MAX),
        ("GOOD well below FAIR", 10, 90),
    ];
    for (case, good, fair) in cases {
        let router = emulator();
        let (status, answered) = put_configuration(
            &router,
            json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "scoreThresholds": {"good": good, "fair": fair},
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {answered:?}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {answered:?}"
        );

        // Nothing was written: the account still has scoring off.
        let (status, read) = get_configuration(&router).await;
        let configuration = configuration_of(case, status, &read);
        assert_eq!(
            configuration["status"],
            json!(SCORING_DISABLED),
            "case {case:?}: a refused put leaves the configuration that was there, got \
             {configuration:?}"
        );

        // And a score request proposing the same pair is refused the same way.
        let service_arn = create_service(&router, "payments").await;
        let (status, answered) = get_score(
            &router,
            json!({
                "serviceArn": service_arn,
                "scoreThresholds": {"good": good, "fair": fair},
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: a previewed configuration is refused the same way, got \
             {status} {answered:?}"
        );
    }
}

/// RULE: a service's score reports the signals the account's configuration enables, each
/// measured from what the store holds behind it — `INSUFFICIENT_DATA` with no sub-score
/// where it holds nothing — and there is no score at all while the configuration does not
/// enable scoring. The same score is what a read of the service reports.
#[tokio::test]
async fn a_score_reports_the_signals_the_configuration_enables() {
    let cases: [(&str, Option<Value>, Vec<&str>); 4] = [
        ("scoring never configured", None, Vec::new()),
        (
            "scoring disabled for the account",
            Some(json!({
                "status": SCORING_DISABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": every_signal(20),
            })),
            Vec::new(),
        ),
        (
            "two signals enabled",
            Some(json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": two_signals(40, 60),
            })),
            vec![
                "FAILURE_MODE_FINDING_RESOLUTION_RATE",
                "TEST_RUN_SUCCESS_RATE",
            ],
        ),
        (
            "every signal enabled",
            Some(json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ORG_STANDARD,
                "signals": every_signal(20),
                "scoreThresholds": {"good": 80, "fair": 50},
            })),
            SIGNAL_NAMES.to_vec(),
        ),
    ];
    for (case, configuration, expected) in cases {
        let router = emulator();
        if let Some(configuration) = configuration {
            let (status, answered) = put_configuration(&router, configuration).await;
            assert_eq!(
                status, 200,
                "case {case:?}: configuring scoring: expected HTTP 200, got {status} \
                 {answered:?}"
            );
        }
        let service_arn = create_service(&router, "payments").await;

        let (status, answered) = get_score(&router, json!({"serviceArn": service_arn})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {answered:?}"
        );
        assert_eq!(
            answered["serviceArn"],
            json!(service_arn),
            "case {case:?}: the @required serviceArn is the service asked about, got {:?}",
            answered["serviceArn"]
        );
        let score = &answered["resilienceScore"];
        if expected.is_empty() {
            assert!(
                score.is_null(),
                "case {case:?}: scoring is not enabled, so there is no score, got {score:?}"
            );
            continue;
        }
        let mut reported: Vec<&str> = score["signals"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no signals in {score:?}"))
            .iter()
            .map(|signal| signal["name"].as_str().unwrap_or("<unnamed>"))
            .collect();
        reported.sort_unstable();
        let mut wanted = expected.clone();
        wanted.sort_unstable();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the signals {wanted:?}, got {reported:?}"
        );
        for signal in score["signals"].as_array().unwrap_or(&Vec::new()) {
            assert_eq!(
                signal["status"],
                json!(SIGNAL_STATUS_INSUFFICIENT_DATA),
                "case {case:?}: a freshly created service has no findings and no test runs, \
                 so {:?} has nothing to measure, got {signal:?}",
                signal["name"]
            );
            assert!(
                signal["subScore"].is_null() && signal["details"].is_null(),
                "case {case:?}: an unmeasured signal reports no sub-score and no data, got \
                 {signal:?}"
            );
        }
        assert!(
            score["score"].is_null() && score["band"].is_null(),
            "case {case:?}: no signal was measured, so there is no score and no band, got \
             {score:?}"
        );

        // The service's own read answers the same score, and a listing its summary form.
        let (status, service) = call(
            &router,
            "GET",
            &format!("{GET_SERVICE}?serviceArn={service_arn}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: reading the service: expected HTTP 200, got {status} {service:?}"
        );
        assert_eq!(
            service["service"]["resilienceScore"], *score,
            "case {case:?}: a read of the service reports the score the score reader \
             computes, got {:?}",
            service["service"]["resilienceScore"]
        );
        let (status, listed) = call(&router, "GET", LIST_SERVICES, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: listing services: expected HTTP 200, got {status} {listed:?}"
        );
        let summary = &listed["serviceSummaries"][0]["resilienceScore"];
        assert!(
            summary.is_object(),
            "case {case:?}: a summary reports the service's score, got {summary:?}"
        );
        assert_eq!(
            (&summary["score"], &summary["band"]),
            (&score["score"], &score["band"]),
            "case {case:?}: a summary reports the same score and band, got {summary:?}"
        );
    }
}

/// RULE: a score request that states a proposed configuration is scored under that
/// proposal — even while the account's own scoring is off — and the proposal is not
/// stored: a preview is a reading.
#[tokio::test]
async fn a_preview_scores_under_the_proposal_and_stores_nothing() {
    let cases: [(&str, Value, Vec<&str>); 3] = [
        (
            "proposed signals while the account has none",
            json!({"signals": two_signals(40, 60)}),
            vec![
                "FAILURE_MODE_FINDING_RESOLUTION_RATE",
                "TEST_RUN_SUCCESS_RATE",
            ],
        ),
        (
            "proposed thresholds alone",
            json!({"scoreThresholds": {"good": 80, "fair": 50}}),
            Vec::new(),
        ),
        (
            "a proposal enabling every signal",
            json!({
                "signals": every_signal(20),
                "scoreThresholds": {"good": 80, "fair": 50},
            }),
            SIGNAL_NAMES.to_vec(),
        ),
    ];
    for (case, proposal, expected) in cases {
        let router = emulator();
        let service_arn = create_service(&router, "payments").await;
        let mut body = proposal.clone();
        body["serviceArn"] = json!(service_arn);

        let (status, answered) = get_score(&router, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {answered:?}"
        );
        let score = &answered["resilienceScore"];
        let no_signals: Vec<Value> = Vec::new();
        let mut reported: Vec<&str> = score["signals"]
            .as_array()
            .unwrap_or(&no_signals)
            .iter()
            .map(|signal| signal["name"].as_str().unwrap_or("<unnamed>"))
            .collect();
        reported.sort_unstable();
        let mut wanted = expected.clone();
        wanted.sort_unstable();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the proposed signals {wanted:?}, got {reported:?}"
        );

        // Nothing of the proposal was stored.
        let (status, read) = get_configuration(&router).await;
        let configuration = configuration_of(case, status, &read);
        assert_eq!(
            configuration["status"],
            json!(SCORING_DISABLED),
            "case {case:?}: a preview stores nothing, got {configuration:?}"
        );
        let (status, answered) = list_score_events(&router, &format!("serviceArn={service_arn}"))
            .await;
        assert_eq!(
            (status, answered["events"].as_array().map(Vec::len)),
            (200, Some(0)),
            "case {case:?}: a preview changes nothing, so it records no score event, got \
             {status} {answered:?}"
        );
    }
}

/// RULE: a change to the account's configuration changes the basis of every stored
/// service's score, so each service's score log gains one `SCORING_CONFIGURATION_CHANGED`
/// entry; a put that re-states the configuration already stored changes nothing and
/// records nothing.
#[tokio::test]
async fn each_change_to_the_configuration_is_recorded_against_every_service() {
    let router = emulator();
    let first = create_service(&router, "payments").await;
    let second = create_service(&router, "checkout").await;

    // Rows: each put, and how many entries each service's log holds afterwards.
    let puts: [(&str, Value, usize); 4] = [
        (
            "the first configuration",
            json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": two_signals(40, 60),
            }),
            1,
        ),
        (
            "the same configuration again",
            json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": two_signals(40, 60),
            }),
            1,
        ),
        (
            "one weight moved",
            json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": two_signals(41, 59),
            }),
            2,
        ),
        (
            "scoring turned off",
            json!({
                "status": SCORING_DISABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": two_signals(41, 59),
            }),
            3,
        ),
    ];
    for (case, body, expected) in puts {
        let (status, answered) = put_configuration(&router, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {answered:?}"
        );
        for service_arn in [&first, &second] {
            let (status, answered) =
                list_score_events(&router, &format!("serviceArn={service_arn}")).await;
            assert_eq!(
                status, 200,
                "case {case:?}: listing score events: expected HTTP 200, got {status} \
                 {answered:?}"
            );
            let events = answered["events"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no events in {answered:?}"));
            assert_eq!(
                events.len(),
                expected,
                "case {case:?}: expected {expected} entries in {service_arn}'s log, got \
                 {events:?}"
            );
            for event in events {
                assert_eq!(
                    event["eventType"],
                    json!(SCORE_EVENT_SCORING_CONFIGURATION_CHANGED),
                    "case {case:?}: expected {SCORE_EVENT_SCORING_CONFIGURATION_CHANGED}, \
                     got {event:?}"
                );
                assert_eq!(
                    event["serviceArn"],
                    json!(service_arn),
                    "case {case:?}: an entry belongs to the service whose log it sits in, \
                     got {event:?}"
                );
                assert_eq!(
                    event["eventId"].as_str().map(str::len),
                    Some(UUID_LENGTH),
                    "case {case:?}: eventId is a Uuid of {UUID_LENGTH} characters, got {event:?}"
                );
                assert_eq!(
                    event["eventDetails"]["title"],
                    json!(SCORING_CONFIGURATION_CHANGED_TITLE),
                    "case {case:?}: expected the event class's fixed title, got {event:?}"
                );
                assert!(
                    event["timestamp"].is_number(),
                    "case {case:?}: an entry reports when it was recorded, got {event:?}"
                );
            }
        }
    }
}

/// RULE: the log is reported in the order its entries were recorded, filtered by the
/// window the request names and paged by `maxResults`, whose token resumes the same scan.
#[tokio::test]
async fn the_score_log_is_filtered_and_paged() {
    let router = emulator();
    let service_arn = create_service(&router, "payments").await;
    // Three changes, so the log holds three entries.
    for weight in [10, 20, 30] {
        let (status, answered) = put_configuration(
            &router,
            json!({
                "status": SCORING_ENABLED,
                "scope": SCORING_SCOPE_ACCOUNT,
                "signals": two_signals(weight, 100 - weight),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "configuring scoring at weight {weight}: expected HTTP 200, got {status} \
             {answered:?}"
        );
    }

    // A window around every possible recording instant holds the whole log; one that ends
    // before this emulator ever ran, or starts after it, holds none of it.
    let cases: [(&str, String, usize); 4] = [
        ("no window at all", format!("serviceArn={service_arn}"), 3),
        (
            "a window around the recording instants",
            format!("serviceArn={service_arn}&startTime=2000-01-01T00:00:00Z&endTime=2100-01-01T00:00:00Z"),
            3,
        ),
        (
            "a window that ends before the entries",
            format!("serviceArn={service_arn}&endTime=2000-01-01T00:00:00Z"),
            0,
        ),
        (
            "a window that starts after the entries",
            format!("serviceArn={service_arn}&startTime=2100-01-01T00:00:00Z"),
            0,
        ),
    ];
    for (case, query, expected) in cases {
        let (status, answered) = list_score_events(&router, &query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {answered:?}"
        );
        assert_eq!(
            answered["events"].as_array().map(Vec::len),
            Some(expected),
            "case {case:?}: expected {expected} entries, got {answered:?}"
        );
    }

    // Paged one entry at a time, the pages walk the whole log once and the last carries no
    // token.
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..4 {
        let query = match token.as_deref() {
            None => format!("serviceArn={service_arn}&maxResults=1"),
            Some(token) => format!("serviceArn={service_arn}&maxResults=1&nextToken={token}"),
        };
        let (status, answered) = list_score_events(&router, &query).await;
        assert_eq!(
            status, 200,
            "page {page}: expected HTTP 200, got {status} {answered:?}"
        );
        let events = answered["events"]
            .as_array()
            .unwrap_or_else(|| panic!("page {page}: no events in {answered:?}"));
        assert_eq!(
            events.len(),
            1,
            "page {page}: a page of one holds one entry, got {events:?}"
        );
        seen.push(events[0]["eventId"].as_str().unwrap_or_default().to_string());
        token = answered["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        seen.len(),
        3,
        "paging one at a time walks the three entries once, saw {seen:?}"
    );
    let mut unique = seen.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique.len(),
        seen.len(),
        "no entry is reported twice across the pages, saw {seen:?}"
    );
    assert!(
        token.is_none(),
        "the last page carries no token, got {token:?}"
    );
}

/// RULE: an ARN naming no stored service is refused `ResourceNotFoundException` by both
/// readers — not answered with a score, or with an empty log, which would claim the service
/// exists.
#[tokio::test]
async fn an_unknown_service_is_refused_by_both_readers() {
    let router = emulator();
    // Configured and enabled, so a 404 is about the service rather than about scoring.
    let (status, answered) = put_configuration(
        &router,
        json!({
            "status": SCORING_ENABLED,
            "scope": SCORING_SCOPE_ACCOUNT,
            "signals": two_signals(50, 50),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "configuring scoring: expected HTTP 200, got {status} {answered:?}"
    );

    let (status, answered) = get_score(&router, json!({"serviceArn": UNKNOWN_SERVICE_ARN})).await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (404, "ResourceNotFoundException"),
        "case \"score of an unknown service\": got {status} {answered:?}"
    );

    let (status, answered) =
        list_score_events(&router, &format!("serviceArn={UNKNOWN_SERVICE_ARN}")).await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (404, "ResourceNotFoundException"),
        "case \"score log of an unknown service\": got {status} {answered:?}"
    );
}
