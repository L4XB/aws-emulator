// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the scheduled query CloudWatch MANAGES for a log alarm, as
//! `GetScheduledQuery` reports it.
//!
//! The rule under test: **a scheduled query this service holds for another service's resource is
//! held under the managed name that marks it so — the `aws/cloudwatch/` prefix followed by that
//! resource's own name — and every member of the query the owning resource states is reported
//! from the owner's state: the expression its results are aggregated by, the instant the write
//! that created the owner created it, and both ends of its lookback window, the far end being the
//! documented default when the owner states none.** A caller cannot tell a managed query from one
//! it created, cannot read back what the query aggregates, cannot tell when it was created and
//! dereferences nothing where a long is expected, unless all of that holds.
//!
//! The alarm that owns such a query belongs to CloudWatch, which this target does not mount, so
//! the alarm is seeded on the shared engine the way the neighbouring scheduled-query suites seed
//! one; everything asserted here goes over the wire like any client's call.
//!
//! The rows differ along what the rule generalises over: whether the owner states an end offset
//! (none, zero, a middling one, the published maximum), what it aggregates by (a bare count, an
//! expression that groups and sorts, none at all), whether it records the instant its query was
//! created, whether it names an ARN of its own, and the shape of the owning alarm's name.

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;
use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::{
    log_alarm_queries::{managed_scheduled_query_name, MANAGED_QUERY_NAME_PREFIX},
    scheduled_query_arn, scheduled_query_not_found_message,
};

use crate::harness::{Logs, REGION};

/// The reader under test and the enumeration that must agree with it.
const GET: &str = "GetScheduledQuery";
const LIST: &str = "ListScheduledQueries";
const CREATE: &str = "CreateScheduledQuery";

/// The code answered when the resource a request names is not there.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The `ScheduleType` of a query the service manages, one of the two the model's `ScheduleType`
/// enumerates.
const AWS_MANAGED: &str = "AWS_MANAGED";

/// The role the alarm's configuration runs its managed query under
/// (`ScheduledQueryConfiguration$ScheduledQueryRoleARN`).
const QUERY_ROLE: &str = "arn:aws:iam::000000000000:role/cwl-scheduled-query";

/// The published bounds of the far end of a managed query's lookback window. Source:
/// `ScheduleConfiguration$EndTimeOffset` carries `@range(min: 0, max: 2592000)` and its
/// documentation states "The default is 0."
const END_TIME_OFFSET_DEFAULT: i64 = 0;
const END_TIME_OFFSET_CEILING: i64 = 2_592_000;

/// The schedule and near end of the lookback window every row's alarm states, which this suite
/// does not vary.
const SCHEDULE: &str = "rate(5 minutes)";
const START_TIME_OFFSET: i64 = 2_592_000;

/// One log alarm to seed: the parts of its managed query's configuration this row varies.
struct Row {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The alarm's own name, which is the variable part of its managed query's name.
    alarm: &'static str,
    /// The ARN the alarm's configuration names its managed query by, when it names one.
    query_arn: Option<&'static str>,
    /// `ScheduleConfiguration$EndTimeOffset`, when the alarm states one.
    end_time_offset: Option<i64>,
    /// `ScheduledQueryConfiguration$AggregationExpression`; the empty string is an alarm whose
    /// configuration states none at all.
    aggregation_expression: &'static str,
    /// The instant, in epoch seconds, at which the write that created the alarm created its
    /// managed query, when the alarm records one.
    created_secs: Option<f64>,
    /// The instant the alarm's configuration was last written, in epoch milliseconds.
    updated_ms: i64,
}

/// The alarms this suite seeds.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no end offset and a bare count",
            alarm: "orders-errors",
            query_arn: None,
            end_time_offset: None,
            aggregation_expression: "count(*)",
            created_secs: Some(1_700_000_000.5),
            updated_ms: 1_700_000_060_000,
        },
        Row {
            case: "an end offset of zero and an expression that groups and sorts",
            alarm: "latency.by-host_1",
            query_arn: Some("arn:aws:logs:eu-west-2:000000000000:scheduled-query:minted-by-cw"),
            end_time_offset: Some(0),
            aggregation_expression: "avg(latency) by host | sort desc",
            created_secs: Some(1_699_000_000.0),
            updated_ms: 1_699_000_000_000,
        },
        Row {
            case: "a middling end offset and no aggregation stated",
            alarm: "a",
            query_arn: None,
            end_time_offset: Some(45),
            aggregation_expression: "",
            created_secs: None,
            updated_ms: 1_698_000_000_000,
        },
        Row {
            case: "the published maximum end offset",
            alarm: "fleet-wide-errors",
            query_arn: None,
            end_time_offset: Some(END_TIME_OFFSET_CEILING),
            aggregation_expression: "max(duration)",
            created_secs: Some(1_697_000_000.125),
            updated_ms: 1_697_000_000_125,
        },
    ]
}

impl Row {
    /// The name the managed query of this row's alarm is held under.
    fn managed_name(&self) -> String {
        managed_scheduled_query_name(self.alarm)
    }

    /// The ARN a reader reports for it: the one the alarm's configuration names, or the one this
    /// service builds from the query's own name when the configuration names none.
    fn expected_arn(&self) -> String {
        self.query_arn
            .map(str::to_string)
            .unwrap_or_else(|| scheduled_query_arn(REGION, &self.managed_name()))
    }

    /// The `endTimeOffset` the query reports: the offset the alarm states, or the documented
    /// default when it states none.
    fn expected_end_time_offset(&self) -> i64 {
        self.end_time_offset.unwrap_or(END_TIME_OFFSET_DEFAULT)
    }

    /// The `aggregationExpression` the query reports, and `None` for an alarm stating none.
    fn expected_aggregation(&self) -> Option<&'static str> {
        (!self.aggregation_expression.is_empty()).then_some(self.aggregation_expression)
    }

    /// The `creationTime` the query reports, in epoch milliseconds, and `None` for an alarm
    /// recording no such instant.
    fn expected_creation_ms(&self) -> Option<i64> {
        #[allow(clippy::cast_possible_truncation)]
        self.created_secs.map(|secs| (secs * 1_000.0).round() as i64)
    }

    /// Every `ScheduledQueryIdentifier` that reaches this query: its own name, and the ARN a
    /// reader reports for it.
    fn identifiers(&self) -> Vec<(&'static str, String)> {
        vec![
            ("its managed name", self.managed_name()),
            ("the ARN it is reported under", self.expected_arn()),
        ]
    }
}

/// Put one row's log alarm in the CloudWatch store, so the account holds the scheduled query
/// CloudWatch manages for it.
fn seed(logs: &Logs, row: &Row) {
    let state = logs
        .engine()
        .state::<cloudwatch::state::ComAmazonawsCloudwatchGraniteserviceversion20100801State>();
    let mut store = state.lock();
    store.log_alarms.insert(
        row.alarm.to_string(),
        cloudwatch::state::StoredLogAlarm {
            alarm: cloudwatch::ops::types::LogAlarm {
                alarm_name: Some(row.alarm.to_string()),
                alarm_configuration_updated_timestamp: Some(
                    ::aws_smithy_types::DateTime::from_millis(row.updated_ms),
                ),
                scheduled_query_configuration: Some(
                    cloudwatch::ops::types::ScheduledQueryConfiguration {
                        query_string: "fields @message | stats count() by bin(5m)".to_string(),
                        log_group_identifiers: Some(vec!["/aws/lambda/orders".to_string()]),
                        query_arn: row.query_arn.map(str::to_string),
                        scheduled_query_role_arn: QUERY_ROLE.to_string(),
                        schedule_configuration: cloudwatch::ops::types::ScheduleConfiguration {
                            schedule_expression: SCHEDULE.to_string(),
                            start_time_offset: START_TIME_OFFSET,
                            end_time_offset: row.end_time_offset,
                        },
                        aggregation_expression: row.aggregation_expression.to_string(),
                        ..cloudwatch::ops::types::ScheduledQueryConfiguration::default()
                    },
                ),
                ..cloudwatch::ops::types::LogAlarm::default()
            },
            tags: Vec::new(),
            query_created_secs: row.created_secs,
            ..cloudwatch::state::StoredLogAlarm::default()
        },
    );
}

/// One string member of a response, or `None` when the response omits it.
fn member(body: &Value, key: &str) -> Option<String> {
    body.get(key).and_then(Value::as_str).map(str::to_string)
}

/// One integer member of a response, or `None` when the response omits it.
fn number(body: &Value, key: &str) -> Option<i64> {
    body.get(key).and_then(Value::as_i64)
}

/// Every member of a managed query that its OWNER states is reported from the owner's state, and
/// the query is held under the managed name that marks it service-managed — whichever identifier
/// reaches it.
#[tokio::test]
async fn a_managed_query_is_reported_under_its_managed_name_with_the_owners_members() {
    let logs = Logs::new();
    for row in rows() {
        seed(&logs, &row);
    }

    for row in rows() {
        let case = row.case;
        let managed_name = row.managed_name();
        assert_eq!(
            managed_name,
            format!("{MANAGED_QUERY_NAME_PREFIX}{}", row.alarm),
            "case {case:?}: the managed name is the prefix and the owner's name"
        );

        for (under, identifier) in row.identifiers() {
            let read = logs.ok(GET, &json!({"identifier": identifier})).await;

            assert_eq!(
                member(&read, "name"),
                Some(managed_name.clone()),
                "case {case:?} read by {under}: the managed query is named for the alarm it \
                 backs, under the managed prefix, got {read}"
            );
            assert_eq!(
                member(&read, "scheduledQueryArn"),
                Some(row.expected_arn()),
                "case {case:?} read by {under}: expected the ARN {}, got {read}",
                row.expected_arn()
            );
            assert_eq!(
                member(&read, "scheduleType").as_deref(),
                Some(AWS_MANAGED),
                "case {case:?} read by {under}: a query the service manages is {AWS_MANAGED}, \
                 got {read}"
            );
            assert_eq!(
                number(&read, "startTimeOffset"),
                Some(START_TIME_OFFSET),
                "case {case:?} read by {under}: the near end of the lookback is the alarm's, \
                 got {read}"
            );
            assert_eq!(
                number(&read, "endTimeOffset"),
                Some(row.expected_end_time_offset()),
                "case {case:?} read by {under}: expected the end offset {}, got {read}",
                row.expected_end_time_offset()
            );
            assert_eq!(
                member(&read, "aggregationExpression").as_deref(),
                row.expected_aggregation(),
                "case {case:?} read by {under}: expected the aggregation {:?}, got {read}",
                row.expected_aggregation()
            );
            assert_eq!(
                number(&read, "creationTime"),
                row.expected_creation_ms(),
                "case {case:?} read by {under}: expected the creation instant {:?}, got {read}",
                row.expected_creation_ms()
            );
            assert_eq!(
                number(&read, "lastUpdatedTime"),
                Some(row.updated_ms),
                "case {case:?} read by {under}: the managed query was last written when its \
                 alarm's configuration was, got {read}"
            );
        }
    }
}

/// The enumeration reports every managed query under the same name the single-query read does, so
/// a client that filters the managed ones out by the prefix sees them all.
#[tokio::test]
async fn the_enumeration_reports_every_managed_query_under_its_managed_name() {
    let logs = Logs::new();
    for row in rows() {
        seed(&logs, &row);
    }

    let page = logs.ok(LIST, &json!({})).await;
    let reported: Vec<String> = page
        .get("scheduledQueries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("a page reports scheduledQueries, got {page}"))
        .iter()
        .filter_map(|query| member(query, "name"))
        .collect();

    let mut expected: Vec<String> = rows().iter().map(Row::managed_name).collect();
    expected.sort();
    let mut managed: Vec<String> = reported
        .iter()
        .filter(|name| name.starts_with(MANAGED_QUERY_NAME_PREFIX))
        .cloned()
        .collect();
    managed.sort();
    assert_eq!(
        managed, expected,
        "case \"every managed query\": the prefix selects exactly the managed queries, expected \
         {expected:?}, got {reported:?}"
    );
}

/// A query a CALLER created states no aggregation of its own, so it reports none — the member
/// belongs to a query whose owner states one.
#[tokio::test]
async fn a_caller_created_query_reports_no_aggregation_expression() {
    let logs = Logs::new();
    const NAME: &str = "orders-nightly";

    logs.ok(
        CREATE,
        &json!({
            "name": NAME,
            "queryLanguage": "CWLI",
            "queryString": "fields @message",
            "scheduleExpression": "cron(0 * * * ? *)",
            "executionRoleArn": QUERY_ROLE,
        }),
    )
    .await;

    let read = logs.ok(GET, &json!({"identifier": NAME})).await;
    assert_eq!(
        read.get("aggregationExpression"),
        None,
        "case \"a query a caller created\": no member of a create states an aggregation, so none \
         is reported, got {read}"
    );
    assert!(
        number(&read, "creationTime").is_some(),
        "case \"a query a caller created\": the create records the instant it minted the query, \
         got {read}"
    );
}

/// Reading a managed query reports it rather than changing it, and an identifier no alarm of the
/// account owns a query under is refused as a scheduled query that is not there.
#[tokio::test]
async fn reading_a_managed_query_changes_nothing_and_an_unheld_one_is_refused() {
    let logs = Logs::new();
    let row = &rows()[0];
    seed(&logs, row);

    let identifier = row.managed_name();
    let first = logs.ok(GET, &json!({"identifier": &identifier})).await;
    let second = logs.ok(GET, &json!({"identifier": &identifier})).await;
    assert_eq!(
        first, second,
        "case \"two reads of one managed query\": a read reports the store rather than changing \
         it, got {first} then {second}"
    );

    // The prefix alone names no resource, the managed name of an alarm the account does not
    // hold names none, and neither does the bare name of an alarm that DOES own a managed
    // query: that name is the alarm's, and the query's own name is the managed one.
    for unheld in [
        MANAGED_QUERY_NAME_PREFIX.to_string(),
        managed_scheduled_query_name("no-such-alarm"),
        scheduled_query_arn(REGION, &managed_scheduled_query_name("no-such-alarm")),
        row.alarm.to_string(),
    ] {
        let (code, message) = logs.refusal(GET, &json!({"identifier": &unheld})).await;
        assert_eq!(
            code, NOT_FOUND,
            "case {unheld:?}: expected {NOT_FOUND}, got {code} {message:?}"
        );
        assert_eq!(
            message,
            scheduled_query_not_found_message(&unheld),
            "case {unheld:?}: the refusal names the identifier the request asked for, got \
             {message:?}"
        );
    }
}
