// SPDX-License-Identifier: CC0-1.0

//! What an ACTIVE dataset integration of the account does with the events a log group takes in
//! — end to end, with CloudWatch Observability Admin, IAM and CloudWatch Omni mounted beside
//! this service on ONE engine, so the integration is the record its own create made, the role is
//! the one IAM holds, and every forwarded event is read back through the Omni query API rather
//! than out of a store this suite wrote.
//!
//! RULE: while the account holds a dataset integration at the Region an ingestion arrives in,
//! every event `PutLogEvents` STORES in a log group that integration's execution role is allowed
//! `logs:IntegrateWithDataset` on becomes one record of the account's default dataset, readable
//! by a telemetry query over it: one row per forwarded event, carrying the log group it was
//! written to, the stream inside it, the message byte for byte as written, and the event's own
//! instant rendered as the calendar instant it names to the millisecond — and an aggregate over
//! the same window folds those records. An ingestion the integration does not cover is not
//! forwarded at all: a log group the role is not allowed the action on, and an ingestion that
//! happened while the account held no integration, leave the dataset as it was.
//!
//! The first test's rows differ along what the rule generalises over: the message bytes (plain
//! text, text carrying quotes, non-ASCII text, a long line), the stream inside the group, and the
//! millisecond part of the event's own instant — the recorded case is one row of it. The second
//! test's rows differ along WHY an ingestion is or is not covered: the granted group, a group the
//! same role is not granted, and the same granted group before the integration existed; it also
//! spans the two published ARN forms of one log group, since a grant written with either names
//! the same group.
//!
//! Nothing here waits on the clock: the forwarding is part of the ingestion, so a query that runs
//! after `PutLogEvents` answered reads what that ingestion wrote.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::get_telemetry_query_results::GetTelemetryQueryResults;
use omni::ops::start_telemetry_query::StartTelemetryQuery;
use omni::ops::start_telemetry_query_session::StartTelemetryQuerySession;
use omni::ops::types::{
    GetTelemetryQueryResultsInput, StartTelemetryQueryInput, StartTelemetryQuerySessionInput,
};
use omni::state::{
    DEFAULT_DATASTORE, QUERY_STATUS_COMPLETE, TELEMETRY_INSTANT_FIELD, TELEMETRY_LOG_GROUP_FIELD,
    TELEMETRY_LOG_STREAM_FIELD, TELEMETRY_MESSAGE_FIELD,
};

use crate::delivery_identity_authorization::form_encode;
use crate::delivery_role_trust_spellings::trust;
use crate::harness::{now_ms, REGION};

/// The action an integration's execution role has to allow on a log group for that group's
/// events to be routed into the dataset, as IAM names it.
///
/// `pub(crate)` here, and on the harness and the helpers below, because the suite about what
/// the integration's LIFECYCLE does to the forwarding
/// (`crate::dataset_integration_forwarding_lifecycle`) drives the same four services over the
/// same wire: one standing-up of a dataset integration in this target, not two.
pub(crate) const INTEGRATE_ACTION: &str = "logs:IntegrateWithDataset";

/// The principal a dataset integration's execution role trusts, in the global spelling a client
/// writes one for this service in.
pub(crate) const SERVICE_PRINCIPAL: &str = "logs.amazonaws.com";

/// The access-key id every call presents; nothing signs, so it only fills the credential scope
/// the Region is read from.
const ACCESS_KEY: &str = "AKIDEXAMPLE";

/// Milliseconds in one second, between the unit a log event states its instant in and the unit
/// the query language's own reading of an instant takes.
pub(crate) const MILLIS_PER_SECOND: i64 = 1_000;

/// This service beside CloudWatch Observability Admin, IAM and CloudWatch Omni, all on ONE shared
/// engine, as the production router mounts them.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    /// The Omni service, for the identity a handler of it is driven under.
    omni_service: omni::EmulatedService<engine::InMemoryEngine>,
    /// The request metadata an Omni handler reads: the credential scope naming the Region and
    /// the caller a session and a query belong to.
    parts: http::request::Parts,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; the credential
        // scope is still carried, because it is what names the Region.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_observabilityadmin_observabilityadmin::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(omni::EmulatedService::new(Arc::clone(&engine)));
        Self {
            omni_service: omni::EmulatedService::new(Arc::clone(&engine)),
            parts: signed_parts(),
            engine,
            router,
        }
    }

    /// The `Authorization` header naming `signing_name`'s own credential scope.
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential={ACCESS_KEY}/20260101/{REGION}/{signing_name}\
             /aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
        )
    }

    /// One CloudWatch Logs call: its status and parsed body.
    async fn logs(&self, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("Logs_20140328.{operation}"))
            .header("authorization", Self::authorization("logs"))
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One CloudWatch Logs call that must succeed.
    pub(crate) async fn logs_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.logs(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} {body} must succeed, got {status} {parsed}"
        );
        parsed
    }

    /// One CloudWatch Observability Admin call over its restJson1 wire: its status and parsed
    /// body.
    pub(crate) async fn observability_admin(
        &self,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("/{operation}"))
            .header("host", format!("observabilityadmin.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", Self::authorization("observabilityadmin"))
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One `awsQuery` IAM action that must succeed, which is how the integration's execution
    /// role is written: through IAM's OWN API, so the documents this service reads are the ones
    /// IAM stored.
    pub(crate) async fn iam_ok(&self, case: &str, action: &str, parameters: &[(&str, String)]) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in parameters {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("https://iam.amazonaws.com/")
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", Self::authorization("iam"))
            .body(bytes::Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: the IAM {action} setup call must succeed, got {status} {text}"
        );
    }

    /// The request metadata an Omni handler is driven under.
    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.omni_service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    /// An open telemetry query session of the Omni service.
    pub(crate) async fn query_session(&self) -> String {
        StartTelemetryQuerySession::new(Arc::clone(&self.engine))
            .handle(
                StartTelemetryQuerySessionInput { session_name: None },
                &self.ctx(),
            )
            .await
            .expect("a telemetry query session")
            .session_id
    }

    /// The rows the telemetry query `query_string` answers, run in `session`.
    pub(crate) async fn rows_of(&self, case: &str, session: &str, query_string: &str) -> Vec<Row> {
        let submitted = StartTelemetryQuery::new(Arc::clone(&self.engine))
            .handle(
                StartTelemetryQueryInput {
                    query_string: query_string.to_string(),
                    session_id: session.to_string(),
                },
                &self.ctx(),
            )
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: {query_string} is admitted, got {error:?}")
            });
        let read = GetTelemetryQueryResults::new(Arc::clone(&self.engine))
            .handle(
                GetTelemetryQueryResultsInput {
                    query_id: submitted.query_id,
                    next_token: None,
                    max_results: None,
                },
                &self.ctx(),
            )
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the results are readable, got {error:?}")
            });
        assert_eq!(
            read.status, QUERY_STATUS_COMPLETE,
            "case {case:?}: expected a completed run, got {:?}",
            read.status
        );
        read.rows.unwrap_or_default()
    }
}

/// One result row as the wire carries one: a map of column to value.
pub(crate) type Row = HashMap<String, String>;

/// The request metadata every Omni handler call here is driven under.
fn signed_parts() -> http::request::Parts {
    let (parts, ()) = http::Request::builder()
        .method("POST")
        .uri("/service/CloudWatchOmniFrontend/operation/Unused")
        .header("authorization", Emulator::authorization("cloudwatch"))
        .body(())
        .expect("a well-formed request")
        .into_parts();
    parts
}

/// The ARN of the role IAM holds under `name`. An IAM ARN carries no Region.
pub(crate) fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// The ARN of the log group `log_group`, with the trailing `:*` that covers the streams under it
/// when `with_streams` is set — the two published forms of one group's name.
pub(crate) fn log_group_arn(log_group: &str, with_streams: bool) -> String {
    let streams = if with_streams { ":*" } else { "" };
    format!(
        "arn:aws:logs:{REGION}:{}:log-group:{log_group}{streams}",
        engine::emulator_account_id()
    )
}

/// The inline policy that allows an execution role to integrate `resources` with the dataset.
fn integration_policy(resources: &[String]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": INTEGRATE_ACTION,
            "Resource": resources,
        }],
    })
    .to_string()
}

/// Write the execution role `name` through IAM's own API: trusted by this service, and allowed
/// to integrate `resources` with the dataset.
pub(crate) async fn execution_role(
    aws: &Emulator,
    case: &str,
    name: &str,
    resources: &[String],
) -> String {
    aws.iam_ok(
        case,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust("Allow", "sts:AssumeRole", &format!("\"{SERVICE_PRINCIPAL}\""), ""),
            ),
        ],
    )
    .await;
    aws.iam_ok(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", "dataset-integration".to_string()),
            ("PolicyDocument", integration_policy(resources)),
        ],
    )
    .await;
    role_arn(name)
}

/// Establish the account's dataset integration under `role`, through that service's own create,
/// and read it back through its own get — so the integration the forwarding reads is the record
/// a client can see. Answers the ARN the create minted, which is how a caller addresses it.
pub(crate) async fn dataset_integration(aws: &Emulator, case: &str, role: &str) -> String {
    let (status, created) = aws
        .observability_admin("CreateDatasetIntegration", &json!({"RoleArn": role}))
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: the dataset integration create must succeed, got {status} {created}"
    );
    let arn = created["Arn"].as_str().unwrap_or_else(|| {
        panic!("case {case:?}: the create answers the integration's ARN, got {created}")
    });
    let (status, read) = aws
        .observability_admin("GetDatasetIntegration", &json!({"Arn": arn}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the integration reads back, got {status} {read}"
    );
    assert_eq!(
        read["RoleArn"].as_str(),
        Some(role),
        "case {case:?}: the integration holds the role the create named, got {read}"
    );
    arn.to_string()
}

/// Create `log_group` with the streams `streams`.
pub(crate) async fn log_group(aws: &Emulator, case: &str, log_group: &str, streams: &[&str]) {
    aws.logs_ok(case, "CreateLogGroup", &json!({"logGroupName": log_group}))
        .await;
    for stream in streams {
        aws.logs_ok(
            case,
            "CreateLogStream",
            &json!({"logGroupName": log_group, "logStreamName": stream}),
        )
        .await;
    }
}

/// Ingest one event of `message` at `timestamp_ms` into the stream `stream` of `log_group`.
pub(crate) async fn put_event(
    aws: &Emulator,
    case: &str,
    log_group: &str,
    stream: &str,
    timestamp_ms: i64,
    message: &str,
) {
    aws.logs_ok(
        case,
        "PutLogEvents",
        &json!({
            "logGroupName": log_group,
            "logStreamName": stream,
            "logEvents": [{"timestamp": timestamp_ms, "message": message}],
        }),
    )
    .await;
}

/// The calendar instant `timestamp_ms` names, to the millisecond, as a reader of the dataset
/// reads a record's own instant back.
///
/// Rendered by the maintained calendar crate this target already reads instants with, so the
/// expectation is computed independently of the emulator's own rendering.
fn instant_text(timestamp_ms: i64) -> String {
    ::chrono::DateTime::from_timestamp_millis(timestamp_ms)
        .expect("the instant is one the calendar holds")
        .format("%Y-%m-%dT%H:%M:%S%.3f")
        .to_string()
}

/// The query that reads every record of `log_group` in the window `[from_ms, to_ms]`, ordered by
/// the instant each record carries.
pub(crate) fn readback_query(log_group: &str, from_ms: i64, to_ms: i64) -> String {
    format!(
        "SELECT `{TELEMETRY_INSTANT_FIELD}`, `{TELEMETRY_LOG_GROUP_FIELD}`, \
         `{TELEMETRY_LOG_STREAM_FIELD}`, `{TELEMETRY_MESSAGE_FIELD}` FROM {DEFAULT_DATASTORE} \
         WHERE `{TELEMETRY_INSTANT_FIELD}` BETWEEN to_timestamp({}) AND to_timestamp({}) AND \
         `{TELEMETRY_LOG_GROUP_FIELD}` = '{log_group}' ORDER BY `{TELEMETRY_INSTANT_FIELD}`",
        from_ms / MILLIS_PER_SECOND,
        to_ms / MILLIS_PER_SECOND + 1
    )
}

/// The aggregate that counts the records of `log_group` per stream over the same window.
fn aggregate_query(log_group: &str, from_ms: i64, to_ms: i64) -> String {
    format!(
        "SELECT `{TELEMETRY_LOG_STREAM_FIELD}` AS stream, count(*) AS n FROM {DEFAULT_DATASTORE} \
         WHERE `{TELEMETRY_INSTANT_FIELD}` BETWEEN to_timestamp({}) AND to_timestamp({}) AND \
         `{TELEMETRY_LOG_GROUP_FIELD}` = '{log_group}' GROUP BY `{TELEMETRY_LOG_STREAM_FIELD}` \
         ORDER BY stream",
        from_ms / MILLIS_PER_SECOND,
        to_ms / MILLIS_PER_SECOND + 1
    )
}

/// One row of the fidelity table: what a failing assertion calls it, the stream the event is
/// written to, the offset in milliseconds from the suite's base instant, and the message.
type Forwarded = (&'static str, &'static str, i64, &'static str);

#[tokio::test]
async fn an_ingested_event_of_a_granted_group_reads_back_from_the_dataset() {
    const GROUP: &str = "/aws/emulator/dataset-integration/forwarded";
    const STREAMS: &[&str] = &["orders", "carts"];

    let aws = Emulator::new();
    let case = "a granted log group";
    let role = execution_role(
        &aws,
        case,
        "DatasetIntegrationForwarding",
        &[log_group_arn(GROUP, true)],
    )
    .await;
    dataset_integration(&aws, case, &role).await;
    log_group(&aws, case, GROUP, STREAMS).await;

    // The base instant is on a whole second, so each row's offset IS the millisecond part the
    // record reports — and every instant is inside the window `PutLogEvents` ingests at all.
    let base = now_ms() / MILLIS_PER_SECOND * MILLIS_PER_SECOND;
    // Rows differ along the message BYTES, the stream inside the group, and the millisecond part
    // of the event's own instant.
    let forwarded: &[Forwarded] = &[
        ("plain text", "orders", 0, "order=1 status=placed"),
        ("text carrying quotes", "orders", 7, "order=2 note=\"it's late\""),
        ("non-ASCII text", "carts", 250, "cart=3 user=Ünïcødé ✓"),
        (
            "a long line",
            "orders",
            987,
            "order=4 payload=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ),
    ];
    for &(row, stream, offset, message) in forwarded {
        put_event(&aws, row, GROUP, stream, base + offset, message).await;
    }

    let session = aws.query_session().await;
    let read = aws
        .rows_of(case, &session, &readback_query(GROUP, base, base + 1_000))
        .await;
    let expected: Vec<Row> = forwarded
        .iter()
        .map(|&(_, stream, offset, message)| {
            [
                (
                    TELEMETRY_INSTANT_FIELD.to_string(),
                    instant_text(base + offset),
                ),
                (TELEMETRY_LOG_GROUP_FIELD.to_string(), GROUP.to_string()),
                (TELEMETRY_LOG_STREAM_FIELD.to_string(), stream.to_string()),
                (TELEMETRY_MESSAGE_FIELD.to_string(), message.to_string()),
            ]
            .into_iter()
            .collect()
        })
        .collect();
    assert_eq!(
        read, expected,
        "case {case:?}: expected one row per forwarded event, got {read:?}"
    );

    // The same records folded: one row per stream, the count serialized as a string the way
    // every result value is.
    let counted = aws
        .rows_of(case, &session, &aggregate_query(GROUP, base, base + 1_000))
        .await;
    let expected: Vec<Row> = vec![
        [
            ("stream".to_string(), "carts".to_string()),
            ("n".to_string(), "1".to_string()),
        ]
        .into_iter()
        .collect(),
        [
            ("stream".to_string(), "orders".to_string()),
            ("n".to_string(), "3".to_string()),
        ]
        .into_iter()
        .collect(),
    ];
    assert_eq!(
        counted, expected,
        "case {case:?}: expected the per-stream count of the forwarded records, got {counted:?}"
    );
}

#[tokio::test]
async fn only_what_an_active_integration_covers_reaches_the_dataset() {
    const GRANTED: &str = "/aws/emulator/dataset-integration/granted";
    const WITHHELD: &str = "/aws/emulator/dataset-integration/withheld";
    const STREAM: &str = "app";

    let aws = Emulator::new();
    let setup = "the account's integration";
    log_group(&aws, setup, GRANTED, &[STREAM]).await;
    log_group(&aws, setup, WITHHELD, &[STREAM]).await;

    let base = now_ms() / MILLIS_PER_SECOND * MILLIS_PER_SECOND;
    // Ingested while the account holds NO integration: there is nothing to route it.
    put_event(
        &aws,
        "before any integration",
        GRANTED,
        STREAM,
        base,
        "event before-integration",
    )
    .await;

    // The grant names the group by its BARE ARN form, which names the same group as the form
    // that ends in the wildcard covering its streams.
    let role = execution_role(
        &aws,
        setup,
        "DatasetIntegrationScope",
        &[log_group_arn(GRANTED, false)],
    )
    .await;
    dataset_integration(&aws, setup, &role).await;

    put_event(&aws, "the granted group", GRANTED, STREAM, base + 1, "event granted").await;
    put_event(
        &aws,
        "the withheld group",
        WITHHELD,
        STREAM,
        base + 2,
        "event withheld",
    )
    .await;

    let session = aws.query_session().await;
    // Rows differ along WHY an ingestion is or is not covered by the integration.
    for (case, group, expected) in [
        (
            "a group the role is granted, ingested while the integration is active",
            GRANTED,
            vec!["event granted".to_string()],
        ),
        (
            "a group the same role is not granted",
            WITHHELD,
            Vec::new(),
        ),
    ] {
        let read = aws
            .rows_of(case, &session, &readback_query(group, base, base + 1_000))
            .await;
        let messages: Vec<String> = read
            .iter()
            .map(|row| {
                row.get(TELEMETRY_MESSAGE_FIELD)
                    .cloned()
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(
            messages, expected,
            "case {case:?}: expected {expected:?} in the dataset, got {read:?}"
        );
    }
}
