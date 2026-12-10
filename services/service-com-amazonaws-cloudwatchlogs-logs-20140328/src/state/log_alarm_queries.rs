// SPDX-License-Identifier: CC0-1.0

//! The scheduled query CloudWatch manages on a LOG ALARM's behalf.
//!
//! "When you create a log alarm, the operation creates a service-managed CloudWatch Logs
//! scheduled query that runs the query string you provide on the schedule you configure"
//! (`PutLogAlarm`), and that alarm's configuration names it by the ARN CloudWatch minted for
//! it (`ScheduledQueryConfiguration$QueryARN`). So this account holds a scheduled query no
//! `CreateScheduledQuery` call ever created, and a reader of scheduled queries must report it.
//!
//! The alarm is the ONE home of that query's configuration — the query string, the log groups,
//! the schedule and the role are members of the alarm's own `ScheduledQueryConfiguration`,
//! stored in the CloudWatch alarm store and reached through the shared engine, the same way an
//! ingested Embedded Metric Format event reaches the metric store ([`super::emf`]). This
//! module therefore DERIVES the query from the alarm rather than keeping a second copy of it
//! beside the queries callers create: one write to the alarm cannot leave the two disagreeing.
//!
//! The RUNS of such a query are CloudWatch's too — the alarm's state is what their aggregates
//! make it — so they are derived from the alarm as well, which is what a reader of the managed
//! query's trigger history reports.
//!
//! The alarm store is read with no log-store guard held, so the two services' stores are never
//! locked at once.

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;

use super::{scheduled_query_name_from_identifier, ScheduledQueryRecord};

/// The schedule type of a query the service manages for a log alarm: the other of the two
/// values the model's `ScheduleType` enumerates (`CUSTOMER_MANAGED` | `AWS_MANAGED`), because
/// the schedule belongs to the alarm CloudWatch created the query for and no caller created it.
pub const SCHEDULE_TYPE_AWS_MANAGED: &str = "AWS_MANAGED";

/// The prefix the NAME of a scheduled query CloudWatch manages carries, ahead of the name of the
/// resource the query was created for.
///
/// RECORDED BEHAVIOUR: neither this service's model nor its published documentation states the
/// name such a query is held under, and the recorded service names the query backing a log alarm
/// by this prefix followed by that alarm's name. The prefix is what marks a scheduled query as
/// managed by CloudWatch rather than created by a caller, so a client that enumerates scheduled
/// queries tells the managed ones apart by it.
pub const MANAGED_QUERY_NAME_PREFIX: &str = "aws/cloudwatch/";

/// The NAME the scheduled query CloudWatch manages for the log alarm `alarm_name` is held under:
/// [`MANAGED_QUERY_NAME_PREFIX`] and the alarm's own name, which is the only variable part.
pub fn managed_scheduled_query_name(alarm_name: &str) -> String {
    format!("{MANAGED_QUERY_NAME_PREFIX}{alarm_name}")
}

/// The LOG ALARM whose managed query a `ScheduledQueryIdentifier` NAMES, or `None` when the
/// identifier is no managed query's name.
///
/// "The ARN or name of the scheduled query": a managed query's name is its owner's under the
/// managed prefix ([`managed_scheduled_query_name`]), so the owner is what is left once that
/// prefix is stripped — from the identifier itself, and from the resource segment of a
/// scheduled-query ARN of this service's own form ([`super::scheduled_query_arn`]), which carries
/// that name. An identifier carrying no such prefix names no managed query: the alarm's own name
/// is the alarm's, not the query's.
fn managed_query_owner(identifier: &str) -> Option<&str> {
    scheduled_query_name_from_identifier(identifier).strip_prefix(MANAGED_QUERY_NAME_PREFIX)
}

/// The `endTimeOffset` a managed query reports when the alarm's schedule states none: "The
/// offset, in seconds, before the scheduled execution time at which the query time range ends.
/// [...] The default is 0." (`ScheduleConfiguration$EndTimeOffset`).
const MANAGED_END_TIME_OFFSET_DEFAULT: i64 = 0;

/// The service-managed scheduled query `identifier` names, or `None` when no log alarm of this
/// account owns one under that name — including when the alarm store is not mounted at all.
///
/// A `ScheduledQueryIdentifier` is "The ARN or name of the scheduled query", and both forms
/// resolve here exactly as they resolve through the store for a query a caller created. The name
/// form is the managed name of the alarm the query belongs to, which
/// [`managed_query_owner`] reaches that alarm by; the ARN form is whatever ARN the query is
/// REPORTED under — the one the alarm's own configuration names it by
/// (`ScheduledQueryConfiguration$QueryARN`) is whatever CloudWatch minted and so need carry no
/// segment of this service's form, which is why an identifier that is no managed name is matched
/// against each derived query's own ARN: a reader cannot answer with an ARN it then refuses.
///
/// `region` is the one the reading request was signed for, used only for an alarm whose
/// configuration names no ARN of its own.
pub fn service_managed_scheduled_query<Eng: Send + Sync + 'static>(
    engine: &Eng,
    identifier: &str,
    region: &str,
) -> Option<ScheduledQueryRecord> {
    let state = cloudwatch::state::service_state(engine)?;
    let store = state.lock();
    if let Some(query) = managed_query_owner(identifier)
        .and_then(|owner| store.log_alarms.get(owner))
        .and_then(|stored| derived(stored, region))
        .filter(|query| query.name == identifier)
    {
        return Some(query);
    }
    store
        .log_alarms
        .values()
        .filter_map(|stored| derived(stored, region))
        .find(|query| query.arn == identifier)
}

/// EVERY service-managed scheduled query this account holds — one per log alarm whose
/// configuration names one — in ascending name order, which is the order their managed names
/// ([`managed_scheduled_query_name`]) put them in.
///
/// A reader that enumerates scheduled queries must report these beside the ones callers
/// created, because they are scheduled queries of this account that no `CreateScheduledQuery`
/// call created. The alarm store is a hash map, so the derived queries are ordered here rather
/// than left in the store's own iteration order: an enumeration a client pages through must not
/// depend on it.
///
/// Empty when the alarm store is not mounted at all. `region` is used only for an alarm whose
/// configuration names no ARN of its own, exactly as in
/// [`service_managed_scheduled_query`].
pub fn service_managed_scheduled_queries<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
) -> Vec<ScheduledQueryRecord> {
    let Some(state) = cloudwatch::state::service_state(engine) else {
        return Vec::new();
    };
    let store = state.lock();
    let mut queries: Vec<ScheduledQueryRecord> = store
        .log_alarms
        .values()
        .filter_map(|stored| derived(stored, region))
        .collect();
    queries.sort_by(|left, right| left.name.cmp(&right.name));
    queries
}

/// The refusal CloudWatch Logs answers a WRITE of a scheduled query the service manages for a
/// log alarm with.
///
/// The alarm's own `ScheduledQueryConfiguration` is the one home of such a query's
/// configuration — which is why its schedule type is [`SCHEDULE_TYPE_AWS_MANAGED`] rather than
/// the caller's — so the query the identifier names is not one a caller's write of a scheduled
/// query configures: the configuration is written by writing the alarm. The message names the
/// query the request asked for, taken from the record derived for it.
///
/// UNVERIFIED WORDING: neither this service's model nor its published documentation states a
/// sentence for this refusal class, so the text below is this emulator's own statement of the
/// rule rather than one taken from the service. Replace it with the service's own sentence when
/// that becomes known.
pub fn managed_query_not_writable_message(name: &str) -> String {
    managed_query_refusal_message(name, "updated")
}

/// The refusal CloudWatch Logs answers a DELETE of a scheduled query the service manages for a
/// log alarm with.
///
/// The same rule as [`managed_query_not_writable_message`], for the write that would remove the
/// query rather than reconfigure it: the query exists because the alarm's
/// `ScheduledQueryConfiguration` states it, so it stops existing when that alarm stops stating
/// it and not because a caller's delete of a scheduled query named it.
///
/// UNVERIFIED WORDING: see [`managed_query_not_writable_message`].
pub fn managed_query_not_deletable_message(name: &str) -> String {
    managed_query_refusal_message(name, "deleted")
}

/// The ONE sentence both refusals above state, so a caller's write of a service-managed query is
/// refused in the same words whichever write it was; `attempted` names what the request asked of
/// the query.
fn managed_query_refusal_message(name: &str, attempted: &str) -> String {
    format!("The scheduled query {name} is managed by CloudWatch and cannot be {attempted}.")
}

/// The scheduled query one log alarm's configuration describes, or `None` when that alarm has
/// no scheduled query configuration (so no managed query belongs to it).
///
/// The ONE derivation both readers above share, so a query reported by a lookup and the same
/// query reported by an enumeration cannot disagree.
fn derived(
    stored: &cloudwatch::state::StoredLogAlarm,
    region: &str,
) -> Option<ScheduledQueryRecord> {
    let alarm = &stored.alarm;
    let alarm_name = alarm.alarm_name.as_deref()?;
    let configuration = alarm.scheduled_query_configuration.as_ref()?;
    let schedule = &configuration.schedule_configuration;

    // A query CloudWatch manages is named for the alarm it was created for, under the prefix
    // that marks it managed ([`managed_scheduled_query_name`]).
    let name = managed_scheduled_query_name(alarm_name);

    let mut query = ScheduledQueryRecord::managed(
        &name,
        // The ARN is the one the alarm's configuration names the managed query by; an alarm
        // whose configuration carries none leaves the query named by nothing but the alarm, so
        // the ARN that names it is the one this service builds from the query's own name.
        configuration
            .query_arn
            .clone()
            .unwrap_or_else(|| super::scheduled_query_arn(region, &name)),
        // The query string the alarm evaluates, which is "the query string you provide".
        &configuration.query_string,
        &schedule.schedule_expression,
        // "The ARN of the IAM role CloudWatch assumes to run the scheduled query"
        // (`ScheduledQueryConfiguration$ScheduledQueryRoleARN`) is the role this query is
        // executed under.
        &configuration.scheduled_query_role_arn,
    );
    query.log_group_identifiers = configuration.log_group_identifiers.clone().unwrap_or_default();
    // `ScheduleConfiguration` states the lookback window as offsets in seconds, which is what
    // the scheduled query's own offsets are.
    query.start_time_offset = Some(schedule.start_time_offset);
    // Both ends of that window are offsets the query HAS: a schedule stating no end offset ends
    // its range at the execution instant, which is the documented default rather than an unknown
    // ([`MANAGED_END_TIME_OFFSET_DEFAULT`]).
    query.end_time_offset = Some(
        schedule
            .end_time_offset
            .unwrap_or(MANAGED_END_TIME_OFFSET_DEFAULT),
    );
    // "The expression that defines how to aggregate query results into one or more scalar values
    // for alarm evaluation" (`ScheduledQueryConfiguration$AggregationExpression`) is what this
    // query aggregates with, and the alarm is required to state one — so a configuration carrying
    // none states nothing to report.
    query.aggregation_expression = (!configuration.aggregation_expression.is_empty())
        .then(|| configuration.aggregation_expression.clone());
    // The RUNS of this query are the ones CloudWatch made for the alarm, held on the alarm
    // beside the configuration that describes them: "a record of a scheduled query execution,
    // including execution status, timestamp" (`TriggerHistoryRecord`), which is what
    // `GetScheduledQueryHistory` reports and what `lastTriggeredTime` / `lastExecutionStatus`
    // name the newest of. Derived here rather than copied into this store, for the same reason
    // the configuration is: one write to the alarm cannot leave the two disagreeing.
    query.trigger_history = executions(stored);
    if let Some(newest) = query.trigger_history.last() {
        query.last_triggered_time_ms = Some(newest.triggered_ms);
        query.last_execution_status = Some(newest.status.clone());
    }
    // "The time stamp of the last update to the alarm configuration"
    // (`LogAlarm$AlarmConfigurationUpdatedTimestamp`) is the instant the managed query was last
    // written, because the alarm's configuration IS that query's configuration. The alarm
    // records no instant of its own creation, so the query reports none either rather than
    // reporting an update instant as one.
    query.last_updated_time_ms = alarm
        .alarm_configuration_updated_timestamp
        .as_ref()
        .and_then(|stamp| stamp.to_millis().ok());
    // "the operation creates a service-managed CloudWatch Logs scheduled query" — the write that
    // created the alarm created this query, and the alarm keeps the instant it did
    // (`StoredLogAlarm::query_created_secs`) in epoch seconds; a query of this service states its
    // instants in epoch milliseconds, as its runs do.
    #[allow(clippy::cast_possible_truncation)]
    {
        query.creation_time_ms = stored
            .query_created_secs
            .map(|secs| (secs * 1_000.0).round() as i64);
    }

    Some(query)
}

/// The runs of one log alarm's managed query as THIS service reports them: the alarm's own
/// record of each execution, as the `TriggerHistoryRecord` a reader of the query's history
/// answers with.
///
/// CloudWatch runs these executions and keeps what each one produced on the alarm, so a run is
/// already over by the time it is reported here: its results are recorded and there is no
/// destination for this service to process, which is why each record lands claimed and settled.
fn executions(
    stored: &cloudwatch::state::StoredLogAlarm,
) -> Vec<super::ScheduledQueryExecution> {
    stored
        .query_executions
        .iter()
        .map(|execution| super::ScheduledQueryExecution {
            query_id: execution.query_id.clone(),
            // The alarm keeps the instant in epoch seconds; a stored execution of this service
            // keeps it in the epoch milliseconds its own history orders runs by.
            #[allow(clippy::cast_possible_truncation)]
            triggered_ms: (execution.triggered_secs * 1_000.0) as i64,
            status: execution.status.clone(),
            error_message: execution.error_message.clone(),
            // "Information about destination processing for this query execution"
            // (`TriggerHistoryRecord$destinations`) — the query CloudWatch manages for an alarm
            // delivers to the alarm's own evaluation rather than to a destination of its own, so
            // it reports none.
            destinations: Vec::new(),
            run_landed: true,
            run_claimed: true,
        })
        .collect()
}
