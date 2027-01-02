// SPDX-License-Identifier: CC0-1.0

//! WHICH sessions a CloudWatch-Logs-sourced batch evaluation accounts for, INCLUDING none.
//!
//! The rule under test: **a started batch evaluation leaves `PENDING` and settles in a terminal
//! `BatchEvaluationStatus` on the clock alone, and the sessions its `filterConfig.sessionIds`
//! selects out of the log groups its data source names are exactly the sessions it counts in
//! `evaluationResults`, summarises per evaluator and publishes a score for into the metrics
//! namespace its output configuration resolved to — so a filter that selects NO logged session
//! still settles terminal, with every counter at zero, no evaluator summary and an EMPTY metrics
//! namespace.**
//!
//! The negative half is the one a client cannot otherwise tell apart from a job that was never
//! run: "still queued" and "finished, nothing matched" both read zero counters, so the only thing
//! that distinguishes them is the status settling. It is asserted here beside the positive halves
//! — one selected session, both of them, and a filter naming a logged session beside one no span
//! names — so a row cannot pass either by rating everything in the group or by rating nothing.
//!
//! The rows differ along what the rule generalises over: how many of the logged sessions the
//! filter names (none, one, both), whether it names sessions the group holds no span for, and
//! whether the start states ground truth for the sessions it selects (met, and not met — the two
//! labels a measurement falls under).
//!
//! What sibling suites already assert and this one does not restate: the projections one score is
//! published under (`batch_evaluation_score_series_projections`), which namespace a job's scores
//! reach and which stay empty (`batch_evaluation_score_reads_back_from_its_namespace`), the
//! per-evaluator fold itself (`batch_evaluation_evaluator_summaries`) and the stop half of the
//! lifecycle (`batch_evaluation_lifecycle_reaches_a_terminal_status`).
//!
//! Three crates have to agree for one row to hold — CloudWatch Logs holds the agent spans, the
//! AgentCore data plane owns the job that reads and rates them, and CloudWatch holds the series
//! its scores are published into — and all three are mounted on one engine by the harness this
//! suite imports.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, with a generous deadline:
//! a row asserts that the move HAPPENS, not how fast this host runs.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::batch_evaluation_score_series_projections::{
    agentcore, build_router, cloudwatch, given_source_group, now_secs, once_settled, span, text,
};

/// The agent whose sessions every row evaluates.
const AGENT: &str = "catalogue-agent";

/// The evaluator every row runs, the one a trajectory-stating start is measured by.
const EVALUATOR: &str = "Builtin.TrajectoryExactOrderMatch";

/// The dimension naming the session a published score is of, spelled as the spans and the result
/// records spell it.
const SESSION_ID_DIMENSION: &str = "session.id";

/// The statuses a batch evaluation job has finished in (source: `smithy_query(query="shape",
/// shape="BatchEvaluationStatus")`).
const TERMINAL_STATUSES: [&str; 4] = ["COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED", "STOPPED"];

/// The two sessions every row's source group holds spans for, and the tools each of them called.
const FIRST_SESSION: &str = "session-logged-one";
const SECOND_SESSION: &str = "session-logged-two";
const FIRST_TRAJECTORY: [&str; 2] = ["search_catalogue", "place_order"];
const SECOND_TRAJECTORY: [&str; 1] = ["refund_order"];

/// A session no span of any row's source group names, which is what a filter selects nothing by.
const UNLOGGED_SESSION: &str = "session-never-logged";

/// How long a clock-owed move is waited for before a row gives up, and how often it looks again.
/// Generous on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// How close two scores have to be to be the same score.
const SCORE_TOLERANCE: f64 = 1e-9;

/// The spans every row's source group holds: two sessions of the same agent, each with the agent
/// invocation and the tool calls it made.
fn logged_spans() -> Vec<String> {
    let mut spans = vec![span(AGENT, FIRST_SESSION, "invoke_agent", None)];
    for tool in FIRST_TRAJECTORY {
        spans.push(span(AGENT, FIRST_SESSION, "execute_tool", Some(tool)));
    }
    spans.push(span(AGENT, SECOND_SESSION, "invoke_agent", None));
    for tool in SECOND_TRAJECTORY {
        spans.push(span(AGENT, SECOND_SESSION, "execute_tool", Some(tool)));
    }
    spans
}

/// One row of the table.
struct Row<'a> {
    case: &'a str,
    /// The sessions the start's `filterConfig.sessionIds` names.
    filtered_to: &'a [&'a str],
    /// The ground truth the start states, as `(session, the tools it expects in order)`.
    ground_truth: &'a [(&'a str, &'a [&'a str])],
    /// The sessions the job must account for, each with the score its measurement must come to —
    /// `NAN` where the row states no ground truth, since what an unstated measurement comes to is
    /// the sibling suites' rule rather than this one's.
    rated: &'a [(&'a str, f64)],
}

fn rows() -> Vec<Row<'static>> {
    vec![
        Row {
            case: "a filter naming a session no logged span names",
            filtered_to: &[UNLOGGED_SESSION],
            ground_truth: &[],
            rated: &[],
        },
        Row {
            case: "a filter naming one logged session, which met the trajectory stated for it",
            filtered_to: &[FIRST_SESSION],
            ground_truth: &[(FIRST_SESSION, &FIRST_TRAJECTORY)],
            rated: &[(FIRST_SESSION, 1.0)],
        },
        Row {
            case: "a filter naming both logged sessions",
            filtered_to: &[FIRST_SESSION, SECOND_SESSION],
            ground_truth: &[],
            rated: &[(FIRST_SESSION, f64::NAN), (SECOND_SESSION, f64::NAN)],
        },
        Row {
            case: "a filter naming a logged session beside one that was never logged, whose \
                   trajectory was not the one stated for it",
            filtered_to: &[SECOND_SESSION, UNLOGGED_SESSION],
            ground_truth: &[(SECOND_SESSION, &FIRST_TRAJECTORY)],
            rated: &[(SECOND_SESSION, 0.0)],
        },
    ]
}

/// Every `session.id` a series of `namespace` is dimensioned by, read the way a client discovers
/// what a namespace holds (`ListMetrics`).
async fn sessions_with_a_series(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
) -> BTreeSet<String> {
    let (status, payload) = cloudwatch(router, "ListMetrics", &json!({"Namespace": namespace})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch ListMetrics, got {status} with {payload}"
    );
    let mut named = BTreeSet::new();
    for metric in payload["Metrics"].as_array().cloned().unwrap_or_default() {
        for dimension in metric["Dimensions"].as_array().cloned().unwrap_or_default() {
            if text(&dimension, "Name") == SESSION_ID_DIMENSION {
                named.insert(text(&dimension, "Value").to_string());
            }
        }
    }
    named
}

/// How many series `namespace` holds at all, which is what the negative half reads: a namespace a
/// job published nothing into holds no metric of any measure or dimension.
async fn series_in_namespace(router: &MultiServiceRouter, case: &str, namespace: &str) -> usize {
    let (status, payload) = cloudwatch(router, "ListMetrics", &json!({"Namespace": namespace})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch ListMetrics, got {status} with {payload}"
    );
    payload["Metrics"].as_array().map_or(0, Vec::len)
}

/// What ONE session's series of `namespace` holds: the observations and their sum, read over a
/// window the whole suite falls in.
async fn session_series(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    session_id: &str,
) -> (f64, f64) {
    let now = now_secs();
    let (status, payload) = cloudwatch(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": namespace,
            "MetricName": EVALUATOR,
            "Dimensions": [{"Name": SESSION_ID_DIMENSION, "Value": session_id}],
            "StartTime": now - 3_600.0,
            "EndTime": now + 3_600.0,
            "Period": 3_600,
            "Statistics": ["SampleCount", "Sum"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch GetMetricStatistics, got {status} with \
         {payload}"
    );
    let datapoints = payload["Datapoints"].as_array().cloned().unwrap_or_default();
    (
        datapoints
            .iter()
            .map(|point| point["SampleCount"].as_f64().unwrap_or_default())
            .sum(),
        datapoints
            .iter()
            .map(|point| point["Sum"].as_f64().unwrap_or_default())
            .sum(),
    )
}

/// The same read, looked at again until the session's series carries its observation or the
/// deadline passes.
async fn session_series_once_published(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    session_id: &str,
) -> (f64, f64) {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let read = session_series(router, case, namespace, session_id).await;
        if read.0 >= 1.0 || Instant::now() >= giving_up_at {
            return read;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// RULE: the sessions a `sessionIds` filter selects are exactly the sessions the job counts,
/// summarises and publishes a score for, and a job settles in a terminal status whether that set
/// holds several sessions, one, or none at all.
#[tokio::test]
async fn a_session_filter_selects_what_a_job_counts_rates_and_publishes() {
    let router = build_router();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let log_group = format!("/acme/filters/source-{index}");
        let namespace = format!("Sim2Real/filters-{index}");
        given_source_group(&router, case, &log_group, &logged_spans()).await;

        let mut start = json!({
            // A batch evaluation job is a named resource of the account, so each row starts its
            // own under a name of its own.
            "batchEvaluationName": format!("filter_row_{index}"),
            "evaluators": [{"evaluatorId": EVALUATOR}],
            "dataSourceConfig": {"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": [log_group],
                "filterConfig": {"sessionIds": row.filtered_to},
            }},
            "outputConfig": {"cloudWatchConfig": {
                "logGroupName": format!("/acme/filters/results-{index}"),
                "metricsNamespace": namespace,
            }},
        });
        if !row.ground_truth.is_empty() {
            let stated: Vec<Value> = row
                .ground_truth
                .iter()
                .map(|(session_id, tool_names)| {
                    json!({
                        "sessionId": session_id,
                        "groundTruth": {"inline": {
                            "expectedTrajectory": {"toolNames": tool_names},
                        }},
                    })
                })
                .collect();
            start["evaluationMetadata"] = json!({"sessionMetadata": stated});
        }

        let (status, started) =
            agentcore(&router, "POST", "/evaluations/batch-evaluate", Some(&start)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        // 202 Accepted: the job is announced in the status it was accepted in, which is the
        // transient side of the lifecycle a caller reading it straight back still sees.
        assert_eq!(
            text(&started, "status"),
            "PENDING",
            "case {case:?}: expected the accepted job to be announced PENDING, got {started}"
        );
        let id = text(&started, "batchEvaluationId").to_string();

        let selected = i64::try_from(row.rated.len()).unwrap_or(0);
        let settled = once_settled(&router, case, &id, selected).await;
        assert!(
            TERMINAL_STATUSES.contains(&text(&settled, "status")),
            "case {case:?}: expected the job to leave PENDING and settle in a terminal status, \
             got {settled}"
        );
        assert_eq!(
            text(&settled, "status"),
            "COMPLETED",
            "case {case:?}: expected a job whose every selected session was rated to settle \
             COMPLETED, got {settled}"
        );

        // The counters account for exactly the sessions the filter selected: none is left in
        // flight, none failed and none was ignored by a job that ran to its end.
        let counters = &settled["evaluationResults"];
        assert_eq!(
            (
                counters["totalNumberOfSessions"].as_i64(),
                counters["numberOfSessionsCompleted"].as_i64(),
                counters["numberOfSessionsInProgress"].as_i64(),
                counters["numberOfSessionsFailed"].as_i64(),
                counters["numberOfSessionsIgnored"].as_i64(),
            ),
            (
                Some(selected),
                Some(selected),
                Some(0),
                Some(0),
                Some(0),
            ),
            "case {case:?}: expected the {selected} session(s) the filter selected to be counted \
             as completed and nothing else, got {settled}"
        );

        // The job reports WHEN it last changed, and a settled job changed after it was started:
        // both instants are rendered in the same date-time form, which orders lexicographically.
        let created_at = text(&settled, "createdAt").to_string();
        let updated_at = text(&settled, "updatedAt").to_string();
        assert!(
            !created_at.is_empty() && updated_at > created_at,
            "case {case:?}: expected the settled job to report an updatedAt after its createdAt, \
             got {settled}"
        );

        // One summary per evaluator that rated a session, and none at all for a job that had no
        // session to rate.
        let summaries = counters["evaluatorSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if row.rated.is_empty() {
            assert_eq!(
                counters.get("evaluatorSummaries"),
                None,
                "case {case:?}: expected no per-evaluator summary for a job whose filter selected \
                 no session, got {settled}"
            );
        } else {
            assert_eq!(
                summaries.len(),
                1,
                "case {case:?}: expected one summary for the evaluator the job ran, got {settled}"
            );
            assert_eq!(
                (
                    text(&summaries[0], "evaluatorId"),
                    summaries[0]["totalEvaluated"].as_i64(),
                    summaries[0]["totalFailed"].as_i64(),
                ),
                (EVALUATOR, Some(selected), Some(0)),
                "case {case:?}: expected {EVALUATOR} to have rated the selected sessions and \
                 failed none, got {settled}"
            );
        }

        // The run that publishes the scores is over before the job can settle, so the namespace
        // is read for exactly the sessions the filter selected — and for NOTHING where it
        // selected none.
        if row.rated.is_empty() {
            assert_eq!(
                series_in_namespace(&router, case, &namespace).await,
                0,
                "case {case:?}: expected the metrics namespace of a job that rated no session to \
                 hold no series at all"
            );
        }
        for (session_id, score) in row.rated {
            let (samples, total) =
                session_series_once_published(&router, case, &namespace, session_id).await;
            assert!(
                (samples - 1.0).abs() < SCORE_TOLERANCE,
                "case {case:?}: expected one observation of {session_id} in {namespace}, got \
                 {samples}"
            );
            if score.is_finite() {
                assert!(
                    (total - score).abs() < SCORE_TOLERANCE,
                    "case {case:?}: expected {session_id}'s score in {namespace} to be the {score} \
                     its measurement against the stated trajectory comes to, got {total}"
                );
            }
        }
        let published_for = sessions_with_a_series(&router, case, &namespace).await;
        let expected_for: BTreeSet<String> = row
            .rated
            .iter()
            .map(|(session_id, _)| (*session_id).to_string())
            .collect();
        assert_eq!(
            published_for, expected_for,
            "case {case:?}: expected {namespace} to carry a series for exactly the sessions the \
             filter selected"
        );
    }
}
