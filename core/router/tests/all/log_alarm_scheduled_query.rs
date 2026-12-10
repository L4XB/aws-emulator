// SPDX-License-Identifier: CC0-1.0

//! A CloudWatch log alarm's service-managed scheduled query is readable in CloudWatch Logs.
//!
//! The rule under test: **"When you create a log alarm, the operation creates a service-managed
//! CloudWatch Logs scheduled query that runs the query string you provide on the schedule you
//! configure" (`PutLogAlarm`) — so the account holds a scheduled query no `CreateScheduledQuery`
//! created, held under the `aws/cloudwatch/` name that marks it service-managed, which
//! `GetScheduledQuery` reports under either form of its identifier (that name, or the `QueryARN`
//! the alarm's configuration names it by), carrying that alarm's query string, log groups,
//! schedule, aggregation expression, lookback offsets, execution role and creation instant, with
//! the `AWS_MANAGED` schedule type that distinguishes it from a query a caller created — and
//! which is gone once the alarm is.** Two crates have to agree for that to hold (CloudWatch owns
//! the alarm, CloudWatch Logs answers for the scheduled query), so the suite lives here: a
//! crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: how many log groups the alarm's query
//! reads (none, one, several), whether the lookback window states an end offset, which form the
//! schedule expression takes, and what the alarm aggregates its results by.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::log_alarm_queries::managed_scheduled_query_name;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request here is signed for.
const REGION: &str = "us-east-1";

/// CloudWatch Logs' `X-Amz-Target` prefix and the signing name its credential scope carries.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";
const LOGS_SIGNING_NAME: &str = "logs";

/// CloudWatch's `X-Amz-Target` prefix and signing name (`sigv4Name: monitoring`).
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH_SIGNING_NAME: &str = "monitoring";

/// The role CloudWatch runs a log alarm's managed query under
/// (`ScheduledQueryConfiguration$ScheduledQueryRoleARN`).
const QUERY_ROLE: &str = "arn:aws:iam::000000000000:role/cwl-scheduled-query";

/// The schedule type of a query the service manages for an alarm, and the one of a query a
/// caller created — the two values the model's `ScheduleType` enumerates.
const AWS_MANAGED: &str = "AWS_MANAGED";
const CUSTOMER_MANAGED: &str = "CUSTOMER_MANAGED";

/// The NAME a log alarm's managed scheduled query is held under, from the crate that owns the
/// rule (`state::log_alarm_queries::managed_scheduled_query_name`): the prefix that marks a
/// scheduled query CloudWatch-managed, and the alarm's own name as the variable part.
fn managed_name(alarm_name: &str) -> String {
    managed_scheduled_query_name(alarm_name)
}

/// The `endTimeOffset` a managed query reports when the alarm's schedule states none: "The
/// offset, in seconds, before the scheduled execution time at which the query time range ends.
/// [...] The default is 0." (`ScheduleConfiguration$EndTimeOffset`).
const END_TIME_OFFSET_DEFAULT: i64 = 0;

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// The SigV4 header a request carries, naming the signing name the router routes on.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
    )
}

/// Call one operation of either service over its awsJson wire.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    content_type: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", content_type)
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(
            serde_json::to_vec(request).expect("the request serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Call one CloudWatch Logs operation.
async fn logs_call(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    call(
        router,
        LOGS_SIGNING_NAME,
        LOGS_TARGET_PREFIX,
        "application/x-amz-json-1.1",
        operation,
        request,
    )
    .await
}

/// Call one CloudWatch Logs operation, requiring it to succeed.
async fn logs(router: &MultiServiceRouter, case: &str, operation: &str, request: &Value) -> Value {
    let (status, parsed) = logs_call(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from logs {operation}, got {status} with body {parsed}"
    );
    parsed
}

/// Call one CloudWatch operation, requiring it to succeed.
async fn cloudwatch(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let (status, parsed) = call(
        router,
        CLOUDWATCH_SIGNING_NAME,
        CLOUDWATCH_TARGET_PREFIX,
        "application/x-amz-json-1.0",
        operation,
        request,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudWatch {operation}, got {status} with body \
         {parsed}"
    );
    parsed
}

/// The wire error code of an awsJson error body (`__type`, which may carry a namespace).
fn error_code(body: &Value) -> String {
    let raw = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("an error body must carry __type, got {body}"));
    raw.rsplit(['#', '/']).next().unwrap_or(raw).to_string()
}

/// One log alarm to write: the parts of its managed query's configuration this row varies.
struct Row {
    /// What this row varies, named in every assertion.
    case: &'static str,
    alarm_name: &'static str,
    query_string: &'static str,
    schedule_expression: &'static str,
    start_time_offset: i64,
    end_time_offset: Option<i64>,
    log_group_identifiers: Option<&'static [&'static str]>,
    /// "The expression that defines how to aggregate query results into one or more scalar
    /// values for alarm evaluation. For example, `count(*)` or `avg(latency) by host | sort
    /// desc`" (`ScheduledQueryConfiguration$AggregationExpression`).
    aggregation_expression: &'static str,
}

/// The alarms this suite writes. Each row's managed query differs along what the rule
/// generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no log groups and no end offset",
            alarm_name: "errors-anywhere",
            query_string: "fields @message | filter @message like /ERROR/",
            schedule_expression: "rate(5 minutes)",
            start_time_offset: 360,
            end_time_offset: None,
            log_group_identifiers: None,
            aggregation_expression: "count(*)",
        },
        Row {
            case: "one log group",
            alarm_name: "errors-in-api",
            query_string: "fields @message | filter @message like /ERROR/ | stats count(*)",
            schedule_expression: "rate(1 minute)",
            start_time_offset: 120,
            end_time_offset: Some(0),
            log_group_identifiers: Some(&["/app/api"]),
            aggregation_expression: "avg(latency) by host | sort desc",
        },
        Row {
            case: "several log groups and a cron schedule",
            alarm_name: "errors-across-the-fleet",
            query_string: "fields @message | stats count(*) by host",
            schedule_expression: "cron(0 * * * ? *)",
            start_time_offset: 3_600,
            end_time_offset: Some(60),
            log_group_identifiers: Some(&["/app/api", "/app/worker", "/app/batch"]),
            aggregation_expression: "max(duration)",
        },
    ]
}

/// The `PutLogAlarm` request one row sends: every member the operation requires, with this
/// row's scheduled query configuration.
fn put_log_alarm_request(row: &Row) -> Value {
    let mut schedule = Map::new();
    schedule.insert(
        "ScheduleExpression".to_string(),
        json!(row.schedule_expression),
    );
    schedule.insert("StartTimeOffset".to_string(), json!(row.start_time_offset));
    if let Some(end) = row.end_time_offset {
        schedule.insert("EndTimeOffset".to_string(), json!(end));
    }

    let mut configuration = Map::new();
    configuration.insert("QueryString".to_string(), json!(row.query_string));
    configuration.insert("ScheduledQueryRoleARN".to_string(), json!(QUERY_ROLE));
    configuration.insert(
        "AggregationExpression".to_string(),
        json!(row.aggregation_expression),
    );
    configuration.insert(
        "ScheduleConfiguration".to_string(),
        Value::Object(schedule),
    );
    if let Some(identifiers) = row.log_group_identifiers {
        configuration.insert("LogGroupIdentifiers".to_string(), json!(identifiers));
    }

    json!({
        "AlarmName": row.alarm_name,
        "QueryResultsToEvaluate": 3,
        "QueryResultsToAlarm": 2,
        "Threshold": 10.0,
        "ComparisonOperator": "GreaterThanThreshold",
        "ScheduledQueryConfiguration": Value::Object(configuration),
    })
}

/// The one log alarm `DescribeAlarms` reports under `name`.
async fn log_alarm(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let body = cloudwatch(
        router,
        case,
        "DescribeAlarms",
        &json!({"AlarmNames": [name], "AlarmTypes": ["LogAlarm"]}),
    )
    .await;
    let alarms = body
        .get("LogAlarms")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        alarms.len(),
        1,
        "case {case:?}: expected exactly the log alarm {name}, got {alarms:?}"
    );
    alarms[0].clone()
}

/// One string member of a response, or `None` when the response omits it.
fn member(body: &Value, key: &str) -> Option<String> {
    body.get(key).and_then(Value::as_str).map(str::to_string)
}

/// One integer member of a response, or `None` when the response omits it.
fn number(body: &Value, key: &str) -> Option<i64> {
    body.get(key).and_then(Value::as_i64)
}

/// Every log alarm's managed scheduled query is reported by CloudWatch Logs — under the alarm's
/// name and under the ARN its configuration names the query by alike — carrying that alarm's
/// configuration and the `AWS_MANAGED` schedule type.
#[tokio::test]
async fn a_log_alarms_managed_scheduled_query_is_reported_by_cloudwatch_logs() {
    let router = build_router();

    for row in rows() {
        let case = row.case;
        cloudwatch(&router, case, "PutLogAlarm", &put_log_alarm_request(&row)).await;

        let alarm = log_alarm(&router, case, row.alarm_name).await;
        let configuration = alarm
            .get("ScheduledQueryConfiguration")
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the alarm reports its scheduled query configuration")
            });
        let query_arn = member(&configuration, "QueryARN").unwrap_or_else(|| {
            panic!("case {case:?}: the alarm names the managed query's ARN, got {configuration}")
        });
        // "The time stamp of the last update to the alarm configuration", which CloudWatch puts
        // on the wire as epoch seconds.
        let configured_at_secs = alarm
            .get("AlarmConfigurationUpdatedTimestamp")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the alarm reports when its configuration was written")
            });

        // Both forms of `ScheduledQueryIdentifier` name the same managed query: the name that
        // marks it managed, and the ARN the alarm's configuration names it by.
        for (under, identifier) in [
            ("name", managed_name(row.alarm_name)),
            ("ARN", query_arn.clone()),
        ] {
            let read = logs(
                &router,
                case,
                "GetScheduledQuery",
                &json!({"identifier": identifier}),
            )
            .await;

            assert_eq!(
                member(&read, "name"),
                Some(managed_name(row.alarm_name)),
                "case {case:?} read by {under}: the managed query carries the managed name of the \
                 alarm it backs, got {read}"
            );
            assert_eq!(
                member(&read, "scheduledQueryArn").as_deref(),
                Some(query_arn.as_str()),
                "case {case:?} read by {under}: the managed query carries the ARN the alarm \
                 names it by, got {read}"
            );
            assert_eq!(
                member(&read, "queryString").as_deref(),
                Some(row.query_string),
                "case {case:?} read by {under}: the managed query runs the alarm's query \
                 string, got {read}"
            );
            assert_eq!(
                member(&read, "scheduleExpression").as_deref(),
                Some(row.schedule_expression),
                "case {case:?} read by {under}: the managed query runs on the alarm's \
                 schedule, got {read}"
            );
            assert_eq!(
                member(&read, "executionRoleArn").as_deref(),
                Some(QUERY_ROLE),
                "case {case:?} read by {under}: the managed query runs under the alarm's \
                 query role, got {read}"
            );
            assert_eq!(
                number(&read, "startTimeOffset"),
                Some(row.start_time_offset),
                "case {case:?} read by {under}: the lookback window is the alarm's, got {read}"
            );
            assert_eq!(
                number(&read, "endTimeOffset"),
                Some(row.end_time_offset.unwrap_or(END_TIME_OFFSET_DEFAULT)),
                "case {case:?} read by {under}: the end offset is the alarm's, or the documented \
                 default when the alarm states none, got {read}"
            );
            assert_eq!(
                member(&read, "aggregationExpression").as_deref(),
                Some(row.aggregation_expression),
                "case {case:?} read by {under}: the managed query aggregates by the alarm's \
                 expression, got {read}"
            );
            let expected_groups = row.log_group_identifiers.map(|groups| json!(groups));
            assert_eq!(
                read.get("logGroupIdentifiers").cloned(),
                expected_groups,
                "case {case:?} read by {under}: the managed query reads the alarm's log \
                 groups, expected {expected_groups:?}, got {read}"
            );
            assert_eq!(
                member(&read, "scheduleType").as_deref(),
                Some(AWS_MANAGED),
                "case {case:?} read by {under}: a query the service manages is {AWS_MANAGED}, \
                 got {read}"
            );
            assert_eq!(
                member(&read, "state").as_deref(),
                Some("ENABLED"),
                "case {case:?} read by {under}: the managed query of a configured alarm is \
                 enabled, got {read}"
            );

            let last_updated = number(&read, "lastUpdatedTime").unwrap_or_else(|| {
                panic!("case {case:?} read by {under}: the managed query reports when it was last updated, got {read}")
            });
            let expected_ms = (configured_at_secs * 1_000.0).round() as i64;
            assert_eq!(
                last_updated, expected_ms,
                "case {case:?} read by {under}: the managed query was last written when the \
                 alarm's configuration was ({expected_ms}), got {last_updated}"
            );
            // The alarm's configuration was written by the same call that created its managed
            // query, so a query no later write has reconfigured was last updated when it was
            // created.
            assert_eq!(
                number(&read, "creationTime"),
                Some(expected_ms),
                "case {case:?} read by {under}: the managed query reports the instant the write \
                 that created the alarm created it, got {read}"
            );
        }
    }
}

/// A write that replaces a log alarm reconfigures the query it already created rather than
/// creating another one: the aggregation, the lookback and the schedule it reports are the
/// replacing configuration's, the instant it was created does not move, and the instant it was
/// last updated is no earlier than that.
#[tokio::test]
async fn replacing_the_alarm_reconfigures_the_query_it_already_created() {
    let router = build_router();
    const ALARM: &str = "replaced-log-alarm";
    let case = "a replaced log alarm";

    let first = Row {
        case,
        alarm_name: ALARM,
        query_string: "fields @message",
        schedule_expression: "rate(5 minutes)",
        start_time_offset: 300,
        end_time_offset: None,
        log_group_identifiers: None,
        aggregation_expression: "count(*)",
    };
    let replacement = Row {
        case,
        alarm_name: ALARM,
        query_string: "fields @message | filter @message like /ERROR/",
        schedule_expression: "cron(0 * * * ? *)",
        start_time_offset: 1_200,
        end_time_offset: Some(30),
        log_group_identifiers: Some(&["/app/api"]),
        aggregation_expression: "avg(latency) by host",
    };

    cloudwatch(&router, case, "PutLogAlarm", &put_log_alarm_request(&first)).await;
    let identifier = managed_name(ALARM);
    let before = logs(
        &router,
        case,
        "GetScheduledQuery",
        &json!({"identifier": &identifier}),
    )
    .await;
    let created = number(&before, "creationTime").unwrap_or_else(|| {
        panic!("case {case:?}: the managed query reports when it was created, got {before}")
    });

    cloudwatch(
        &router,
        case,
        "PutLogAlarm",
        &put_log_alarm_request(&replacement),
    )
    .await;
    let after = logs(
        &router,
        case,
        "GetScheduledQuery",
        &json!({"identifier": &identifier}),
    )
    .await;

    assert_eq!(
        number(&after, "creationTime"),
        Some(created),
        "case {case:?}: the replacing write reconfigures the query it already created, so the \
         instant it was created does not move, got {after}"
    );
    assert_eq!(
        member(&after, "name"),
        Some(identifier.clone()),
        "case {case:?}: the managed query keeps the managed name of its alarm, got {after}"
    );
    assert_eq!(
        member(&after, "aggregationExpression").as_deref(),
        Some(replacement.aggregation_expression),
        "case {case:?}: the aggregation is the replacing configuration's, got {after}"
    );
    assert_eq!(
        member(&after, "queryString").as_deref(),
        Some(replacement.query_string),
        "case {case:?}: the query string is the replacing configuration's, got {after}"
    );
    assert_eq!(
        number(&after, "startTimeOffset"),
        Some(replacement.start_time_offset),
        "case {case:?}: the lookback is the replacing configuration's, got {after}"
    );
    assert_eq!(
        number(&after, "endTimeOffset"),
        replacement.end_time_offset,
        "case {case:?}: the end offset is the replacing configuration's, got {after}"
    );
    let last_updated = number(&after, "lastUpdatedTime").unwrap_or_else(|| {
        panic!("case {case:?}: the managed query reports when it was last updated, got {after}")
    });
    assert!(
        last_updated >= created,
        "case {case:?}: a query is not updated before it is created, got lastUpdatedTime \
         {last_updated} and creationTime {created}"
    );
}

/// A query a caller created and a query the service manages are both reported, and the schedule
/// type is what tells them apart. An identifier neither of them answers to is refused.
#[tokio::test]
async fn managed_and_caller_created_queries_are_distinguished_and_unknown_ones_refused() {
    let router = build_router();
    const ALARM: &str = "managed-vs-created-alarm";
    const CREATED: &str = "managed-vs-created-query";

    cloudwatch(
        &router,
        "both kinds",
        "PutLogAlarm",
        &put_log_alarm_request(&Row {
            case: "both kinds",
            alarm_name: ALARM,
            query_string: "fields @message",
            schedule_expression: "rate(5 minutes)",
            start_time_offset: 300,
            end_time_offset: None,
            log_group_identifiers: None,
            aggregation_expression: "count(*)",
        }),
    )
    .await;
    logs(
        &router,
        "both kinds",
        "CreateScheduledQuery",
        &json!({
            "name": CREATED,
            "queryLanguage": "CWLI",
            "queryString": "fields @message",
            "scheduleExpression": "cron(0 * * * ? *)",
            "executionRoleArn": QUERY_ROLE,
        }),
    )
    .await;

    // (the identifier, the schedule type the query reported under it carries)
    for (identifier, expected) in [
        (managed_name(ALARM), AWS_MANAGED),
        (CREATED.to_string(), CUSTOMER_MANAGED),
    ] {
        let read = logs(
            &router,
            &identifier,
            "GetScheduledQuery",
            &json!({"identifier": &identifier}),
        )
        .await;
        assert_eq!(
            member(&read, "scheduleType").as_deref(),
            Some(expected),
            "case {identifier:?}: expected schedule type {expected}, got {read}"
        );
    }

    let (status, body) = logs_call(
        &router,
        "GetScheduledQuery",
        &json!({"identifier": "neither-an-alarm-nor-a-query"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"an identifier nothing holds\": expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "case \"an identifier nothing holds\": expected the missing-resource refusal, got {body}"
    );
}

/// The managed query belongs to its alarm, so deleting the alarm takes the query with it while
/// a query a caller created outlives it.
#[tokio::test]
async fn deleting_the_alarm_takes_its_managed_query_with_it() {
    let router = build_router();
    const ALARM: &str = "transient-log-alarm";
    const CREATED: &str = "surviving-scheduled-query";

    cloudwatch(
        &router,
        "deletion",
        "PutLogAlarm",
        &put_log_alarm_request(&Row {
            case: "deletion",
            alarm_name: ALARM,
            query_string: "fields @message",
            schedule_expression: "rate(5 minutes)",
            start_time_offset: 300,
            end_time_offset: None,
            log_group_identifiers: None,
            aggregation_expression: "count(*)",
        }),
    )
    .await;
    logs(
        &router,
        "deletion",
        "CreateScheduledQuery",
        &json!({
            "name": CREATED,
            "queryLanguage": "SQL",
            "queryString": "SELECT count(*) FROM `/app/api`",
            "scheduleExpression": "cron(0 * * * ? *)",
            "executionRoleArn": QUERY_ROLE,
        }),
    )
    .await;
    logs(
        &router,
        "deletion",
        "GetScheduledQuery",
        &json!({"identifier": managed_name(ALARM)}),
    )
    .await;

    cloudwatch(
        &router,
        "deletion",
        "DeleteAlarms",
        &json!({"AlarmNames": [ALARM]}),
    )
    .await;

    let (status, body) = logs_call(
        &router,
        "GetScheduledQuery",
        &json!({"identifier": managed_name(ALARM)}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"the alarm's query after the alarm is deleted\": expected HTTP 400, got {status} \
         {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "case \"the alarm's query after the alarm is deleted\": the managed query goes with its \
         alarm, got {body}"
    );

    let read = logs(
        &router,
        "deletion",
        "GetScheduledQuery",
        &json!({"identifier": CREATED}),
    )
    .await;
    assert_eq!(
        member(&read, "name").as_deref(),
        Some(CREATED),
        "case \"a created query after an alarm is deleted\": it is the alarm's query that goes, \
         got {read}"
    );
}
