// SPDX-License-Identifier: CC0-1.0

//! @op GetResourceMetrics
//! IMPLEMENTED: computes the aligned window, the effective period, the metric
//! keys and the data-point grid of a request from the REQUEST and the service's
//! own clock — so this read persists nothing and repeating it answers with the
//! same series.
//!
//! Both bounds of the reported window are the REQUESTED window aligned outward.
//! `AlignedStartTime` is the requested `StartTime` floored to the effective
//! period and `AlignedEndTime` is the requested `EndTime` raised to the next
//! period boundary, which is what each member's own documentation guarantees of
//! it (see [`crate::state::aligned_window`]). What the service's own clock bounds
//! is the SERIES over that window: no data point is reported for a period the
//! clock has not entered.
//!
//! The series it returns is the GRID the window holds: one `DataPoint` per
//! period from `AlignedStartTime` up to the requested window's own aligned end,
//! never past the latest boundary the service reports through, stamped at that
//! period's start or end as `PeriodAlignment` asks. `DataPoint$Value` is
//! `@required` in the model, so a point cannot omit it, and WHAT a point values
//! follows the metric it is a point of:
//!
//! * the Active Session History load series (`db.load`, `db.sampledload`) is
//!   measured: the engines the database services in this emulator serve record
//!   what each statement of each session cost them, so a point reports the
//!   average active sessions that recorded activity accounts for in its period
//!   — the same figure `DescribeDimensionKeys` totals its dimension keys by
//!   ([`crate::state::activity`]), which is what keeps the two operations from
//!   disagreeing about how busy a resource was;
//! * every other metric is an engine or OS COUNTER of a running engine's own
//!   internals, which this emulator does not instrument, so its points are zero
//!   — a report of absence, not a magnitude invented to look measured.
//!
//! A query that asks for a DIMENSION-GROUPED series (`MetricQuery.GroupBy`) is
//! answered with its own ungrouped total AND one series per dimension key of the
//! group it named, keyed by that group's dimensions and valued from the same
//! recorded activity — the sessions that share the key, period by period, in the
//! order the keys accounted for the load and cut to `GroupBy.Limit`. The group
//! itself must be one the addressed data source publishes
//! ([`crate::state::dimension_groups`], the catalog
//! `ListAvailableResourceDimensions` enumerates); a name outside it is refused
//! with the modelled `InvalidArgumentException`, and so is a `GroupBy.Dimensions`
//! entry that group does not hold — the member is "a list of specific dimensions
//! from a dimension group", so a name of another group, or of no group at all,
//! names nothing a series could be keyed by. A FILTERED query
//! (`MetricQuery.Filter`) is SELECTED: the query is answered from the sampled
//! sessions whose recorded dimension values the filter names and from no others —
//! "return only those data points that match your criteria (Filter)" — so its
//! ungrouped total and each grouped series under it report the load of the
//! selected sessions alone, through the same selection `DescribeDimensionKeys`
//! performs for its own `Filter` ([`crate::state::metric_filters`]). A filter key
//! must name a dimension the addressed data source publishes, or the query asks to
//! select on an attribute no session has and is refused with the modelled
//! `InvalidArgumentException`; a key outside the map key shape's own `@length` and
//! `@pattern` violates a modelled constraint the boundary validation stage cannot
//! see (it walks map values, never map keys), so it is answered as that stage
//! words its refusals, at that member's own path.
//!
//! A metric a query names must carry its aggregate function (`.avg`, `.min`,
//! `.max` or `.sum`), as `MetricQueries` documents; one that does not is
//! refused with the modelled `InvalidArgumentException` before any window
//! arithmetic runs.
//!
//! The answer carries one entry per `MetricQueries` element, plus the grouped
//! entries a query that named a `GroupBy` draws — the WHOLE queried set, in one
//! response. Every series this operation reports is computed from the request,
//! the clock and the recorded activity rather than read a record at a time out of
//! a store, so the request's own query list is the whole of the answer and there
//! is never a remainder to continue onto: `MaxResults` does not truncate the
//! series set, no `NextToken` is issued, and a `NextToken` presented here — which
//! this operation never handed out — selects nothing, so the same request is
//! answered with the same `Identifier`, the same aligned window and the same
//! series with or without it. The operations that DO hand out a cursor are the
//! ones paging a stored record set (`DescribeDimensionKeys`, the analysis-report
//! listings), which refuse a cursor they did not issue
//! ([`crate::state::INVALID_PAGE_TOKEN_MESSAGE`]).
//!
//! A request that addresses no data source this account may see is refused with
//! the modelled `NotAuthorizedException`, the uniform answer the real service
//! gives for an absent, another account's or a wrong-`ServiceType` data source
//! (see [`crate::state::is_data_source_identifier`]); a CALLER whose
//! identity-based policies do not allow `pi:GetResourceMetrics` is refused
//! before any of that, with `AccessDeniedException`
//! ([`crate::state::identity_based_denial`]).
//!
//! Two bounds are this emulator's own rather than AWS's, and both are checked
//! before anything is allocated for the answer. The grid's SIZE is the one part
//! of a response a caller chooses — the window, the period and the number of
//! metric queries are all request members — so the whole response is held to
//! [`crate::state::MAX_DATA_POINTS_PER_RESPONSE`] data points and a request past
//! it is refused with the modelled `InvalidArgumentException` naming the members
//! that bring it back inside. The documented 7-day-to-2-year `StartTime`
//! retention bound, by contrast, is deliberately NOT enforced, because this
//! emulator monitors no resource that has been retaining anything; the
//! data-point budget is what keeps an unbounded-looking window from costing an
//! unbounded answer.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `GetResourceMetrics::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetResourceMetrics`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-pi-performanceinsightsv20180227/smithy-model/com-amazonaws-pi-performanceinsightsv20180227.json")
//! ```
//!
//! Retrieve Performance Insights metrics for a set of data sources over a time period. You
//! can provide specific dimension groups and dimensions, and provide filtering criteria for
//! each group. You must specify an aggregate function for each metric. Each response
//! element returns a maximum of 500 bytes. For larger elements, such as SQL statements,
//! only the first 500 bytes are returned.
//!
//! ## Input
//!
//! * `EndTime` (ISOTimestamp) **required** — The date and time specifying the end of the
//!   requested time series query range. The value specified is exclusive. Thus, the command
//!   returns data points less than (but not equal to) EndTime. The value for EndTime must be
//!   later than the value for StartTime.
//! * `Identifier` (IdentifierString, len 0..256, pattern ^[a-zA-Z0-9-]+$) **required** — An
//!   immutable identifier for a data source that is unique for an Amazon Web Services Region.
//!   Performance Insights gathers metrics from this data source. In the console, the
//!   identifier is shown as ResourceID. When you call DescribeDBInstances, the identifier is
//!   returned as DbiResourceId. To use a DB instance as a data source, specify its
//!   DbiResourceId value. For example, specify db-ABCDEFGHIJKLMNOPQRSTU1VW2X.
//! * `MaxResults` (MaxResults, range 0..25) — The maximum number of items to return in the
//!   response.
//! * `MetricQueries` (MetricQueryList, len 1..15) **required** — An array of one or more
//!   queries to perform. Each query must specify a Performance Insights metric and specify an
//!   aggregate function, and you can provide filtering criteria. You must append the
//!   aggregate function to the metric. For example, to find the average for the metric
//!   db.load you must use db.load.avg. Valid values for aggregate functions include .avg,
//!   .min, .max, and .sum.
//! * `NextToken` (NextToken, len 1..8192, pattern ^[a-zA-Z0-9_=-]+$) — An optional pagination
//!   token provided by a previous request. If this parameter is specified, the response
//!   includes only records beyond the token, up to the value specified by MaxRecords.
//! * `PeriodAlignment` (PeriodAlignment, one of: END_TIME | START_TIME) — The returned
//!   timestamp which is the start or end time of the time periods. The default value is
//!   END_TIME.
//! * `PeriodInSeconds` (Integer) — The granularity, in seconds, of the data points returned
//!   from Performance Insights. A period can be as short as one second, or as long as one day
//!   (86400 seconds). Valid values are: 1 (one second) 60 (one minute) 300 (five minutes)
//!   3600 (one hour) 86400 (twenty-four hours) If you don't specify PeriodInSeconds, then
//!   Performance Insights will choose a value for you, with a goal of returning roughly
//!   100-200 data points in the response.
//! * `ServiceType` (ServiceType, one of: DOCDB | RDS) **required** — The Amazon Web Services
//!   service for which Performance Insights returns metrics. Valid values are as follows: RDS
//!   DOCDB
//! * `StartTime` (ISOTimestamp) **required** — The date and time specifying the beginning of
//!   the requested time series query range. You can't specify a StartTime that is earlier
//!   than 7 days ago. By default, Performance Insights has 7 days of retention, but you can
//!   extend this range up to 2 years. The value specified is inclusive. Thus, the command
//!   returns data points equal to or greater than StartTime. The value for StartTime must be
//!   earlier than the value for EndTime.
//!
//! ## Output
//!
//! * `AlignedEndTime` (ISOTimestamp) — The end time for the returned metrics, after alignment
//!   to a granular boundary (as specified by PeriodInSeconds). AlignedEndTime will be greater
//!   than or equal to the value of the user-specified Endtime.
//! * `AlignedStartTime` (ISOTimestamp) — The start time for the returned metrics, after
//!   alignment to a granular boundary (as specified by PeriodInSeconds). AlignedStartTime
//!   will be less than or equal to the value of the user-specified StartTime.
//! * `Identifier` (String, len 0..256, pattern \S) — An immutable identifier for a data
//!   source that is unique for an Amazon Web Services Region. Performance Insights gathers
//!   metrics from this data source. In the console, the identifier is shown as ResourceID.
//!   When you call DescribeDBInstances, the identifier is returned as DbiResourceId.
//! * `MetricList` (MetricKeyDataPointsList) — An array of metric results, where each array
//!   element contains all of the data points for a particular dimension.
//! * `NextToken` (NextToken, len 1..8192, pattern ^[a-zA-Z0-9_=-]+$) — An optional pagination
//!   token provided by a previous request. If this parameter is specified, the response
//!   includes only records beyond the token, up to the value specified by MaxRecords.
//!
//! ## Errors
//!
//! * `InternalServiceError` (HTTP 500) — The request failed due to an unknown error.
//! * `InvalidArgumentException` (HTTP 400) — One of the arguments provided is invalid for
//!   this request.
//! * `NotAuthorizedException` (HTTP 400) — The user is not authorized to perform this
//!   request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetResourceMetricsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-pi-performanceinsightsv20180227.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetResourceMetricsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.pi#GetResourceMetrics")]
#[derive(Debug)]
pub enum GetResourceMetricsErrorModeled {
    InternalServiceError(InternalServiceError),
    InvalidArgumentException(InvalidArgumentException),
    NotAuthorizedException(NotAuthorizedException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_resource_metrics::GetResourceMetricsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetResourceMetricsError = crate::scaffolded::Scaffolded<GetResourceMetricsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetResourceMetricsErrorModeled> for GetResourceMetricsError {
    fn from(modeled: GetResourceMetricsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetResourceMetrics` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetResourceMetrics<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetResourceMetrics<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetResourceMetrics<Eng>
{
    type Input = GetResourceMetricsInput;
    type Output = GetResourceMetricsOutput;
    type Error = GetResourceMetricsError;

    const NAME: &'static str = "GetResourceMetrics";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_RESOURCE_METRICS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_RESOURCE_METRICS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // A request whose `MetricQuery.Filter` carries a key outside the map's
        // KEY shape is a violation of a constraint the MODEL declares, but the
        // boundary validation stage does not see it: that walk visits map values,
        // never map keys. So this service states it, in the stage's own words, at
        // the path the stage spells for the member — the offending query's 1-based
        // position inside `MetricQueries`, then the member that failed
        // ([`crate::state::metric_filters`]). It answers before anything else the
        // handler decides, as the stage itself does.
        for (position, query) in input.metric_queries.iter().enumerate() {
            if crate::state::metric_filters::key_outside_the_key_shape(query.filter.as_ref())
                .is_some()
            {
                let member = format!("metricQueries.{}.member.filter", position + 1);
                return Err(crate::scaffolded::Scaffolded::validation(
                    crate::service::validation_message(&[&member]),
                ));
            }
        }

        // IAM evaluates the caller's identity-based policies in FRONT of the
        // service, so this is the first question and its answer depends on
        // nothing the request names existing.
        if let Some(denial) = crate::state::identity_based_denial(
            &*self.engine,
            ctx,
            Self::NAME,
            &crate::state::metrics_resource(ctx.parts(), &input.service_type, &input.identifier),
        ) {
            return Err(crate::scaffolded::Scaffolded::access_denied(denial));
        }

        // Documented on `StartTime`: "The value for StartTime must be earlier than
        // the value for EndTime." The RULE is the model's; the sentence is the
        // service-wide one every handler enforcing it shares (see
        // [`crate::service::TIME_RANGE_ORDERING_MESSAGE`]).
        let start_key = crate::state::timestamp_key(input.start_time);
        let end_key = crate::state::timestamp_key(input.end_time);
        if start_key >= end_key {
            return Err(invalid_argument(crate::service::TIME_RANGE_ORDERING_MESSAGE));
        }

        // Documented on `MetricQueries`: "Each query must specify a Performance
        // Insights metric and specify an aggregate function... You must append
        // the aggregate function to the metric." A metric name that names no
        // aggregate function asks for a series the service does not define, so
        // it is refused here rather than answered under a key the real service
        // would never return.
        for query in &input.metric_queries {
            if !crate::state::names_an_aggregate_function(&query.metric) {
                return Err(invalid_argument(crate::state::UNKNOWN_STATISTIC_MESSAGE));
            }
        }

        // Nothing about the data source is answered until the request is
        // authorized for it: a caller reading metrics for a data source this
        // account does not monitor gets the modelled refusal, not an
        // authoritative-looking success with an empty series. The argument
        // checks above run FIRST, so a request whose values do not hold
        // together is still answered as the argument error it is rather than
        // disappearing behind this gate.
        // The `ServiceType` must be the service that OWNS the addressed data
        // source: a resource id of one service's namespace, queried under the
        // other's, names no data source, so there is no series to compute for it
        // (see [`crate::state::service_type_refusal`]).
        if let Some(message) = crate::state::service_type_refusal(
            &*self.engine,
            &input.service_type,
            &input.identifier,
        ) {
            return Err(invalid_argument(message));
        }
        if !crate::state::is_data_source_identifier(&input.identifier) {
            return Err(not_authorized());
        }

        // A `GroupBy` must name a dimension group the addressed data source
        // publishes: the catalog `ListAvailableResourceDimensions` enumerates,
        // scoped by the `ServiceType` resolved above
        // ([`crate::state::dimension_groups`]). A name outside it — one the
        // service has no group under, one it publishes only for the other
        // service type, or a dimension name presented as a group — is refused
        // with the modelled 400 rather than answered with an empty series under
        // a key the real service would never return.
        //
        // `GroupBy.Dimensions` is judged against that same group: the member is "a
        // list of specific dimensions from a dimension group", so an entry the
        // group does not hold — a dimension of another group, or no dimension at
        // all — names nothing the series could be keyed by, and is refused with the
        // modelled 400 under the service's one unknown-dimension sentence.
        for query in &input.metric_queries {
            if let Some(group_by) = &query.group_by {
                let Some(group) = crate::state::dimension_groups::published_group(
                    &input.service_type,
                    &group_by.group,
                ) else {
                    return Err(invalid_argument(
                        crate::state::dimension_groups::UNKNOWN_GROUP_MESSAGE,
                    ));
                };
                if group_by
                    .dimensions
                    .iter()
                    .flatten()
                    .any(|name| !group.holds_dimension(name))
                {
                    return Err(invalid_argument(
                        crate::state::dimension_groups::UNKNOWN_DIMENSION_MESSAGE,
                    ));
                }
            }
        }

        // A FILTERED query selects among the sampled sessions by the dimension
        // values they had, so every key of its filter must name a dimension the
        // addressed data source publishes — the catalog
        // `ListAvailableResourceDimensions` enumerates, scoped by the resolved
        // `ServiceType`. A key that names no dimension names no attribute of a
        // session to select on, so it is refused with the modelled 400 rather than
        // answered with a series nothing was selected for.
        for query in &input.metric_queries {
            if crate::state::metric_filters::unknown_dimension(
                &input.service_type,
                query.filter.as_ref(),
            )
            .is_some()
            {
                return Err(invalid_argument(
                    crate::state::metric_filters::UNKNOWN_DIMENSION_MESSAGE,
                ));
            }
        }

        // The window, the effective period and the point count all come from
        // the request and the service's own clock. `aligned_window` is what
        // bounds them: it refuses a timestamp the arithmetic could not hold and
        // a `PeriodInSeconds` outside the documented set {1, 60, 300, 3600,
        // 86400}, each with the modelled 400. How many points the window holds
        // is this handler's own question, because this handler is what allocates
        // them.
        let window = crate::state::aligned_window(
            input.start_time,
            input.end_time,
            input.period_in_seconds,
            crate::state::now(),
        )
        .map_err(invalid_argument)?;

        // How many series the answer carries: one per metric query the request
        // named, plus — for a query that asks for a GROUPED series — up to
        // `GroupBy.Limit` more, one per dimension key the window holds (see the
        // module docs on `MaxResults` and `NextToken`). The grid is the one part
        // of a response whose SIZE the caller chooses, so the whole response's
        // data-point budget is checked here, before a single point is
        // allocated, against the most series the request could draw. The check
        // is total: it refuses every window whose own period count is past the
        // budget, whatever the key count (see
        // [`crate::state::data_point_budget_refusal`]).
        let series: usize = input
            .metric_queries
            .iter()
            .map(|query| 1 + grouped_series_ceiling(query))
            .sum();
        if let Some(refusal) = crate::state::data_point_budget_refusal(window, series) {
            return Err(invalid_argument(refusal));
        }

        // One entry per requested metric, keyed by that query's metric, each
        // carrying the whole grid the aligned window holds: one point per
        // period, stamped as `PeriodAlignment` asks. The grid is what a client
        // charts, aggregates or waits on.
        //
        // What each point VALUES depends on the metric. The Active Session History load
        // series (`db.load`, `db.sampledload`) is measured from the activity the data
        // source's engine recorded ([`crate::state::activity`]), period by period, which is
        // the figure `DescribeDimensionKeys` totals its keys by — so the two operations
        // cannot disagree about how busy a resource was. Every other metric is a counter
        // this emulator measures nothing for ([`UNMONITORED_PERIOD_VALUE`]).
        //
        // A query that asks for a GROUPED series is answered with that same ungrouped
        // total AND one series per dimension key of its group, in the order the keys
        // accounted for the load — "the top N dimension keys for a metric" — cut to
        // `GroupBy.Limit`. Each grouped series is the load of the sessions that share
        // that key, so the keys of one window add up to its total.
        //
        // A query that names a FILTER is answered from the sessions that filter selects
        // and from no others — "return only those data points that match your criteria
        // (Filter)" — so its ungrouped total, and every grouped series drawn under it,
        // report the load of the selected sessions alone. The filter is a property of the
        // QUERY, not of the request, so the selection is taken per query.
        let periods_end = window.start + window.period_count() * window.period;
        let samples = crate::state::activity::sampled_activity(
            &*self.engine,
            &input.identifier,
            window.start as f64,
            periods_end as f64,
        );
        let unmonitored = data_point_grid(window, input.period_alignment.as_deref())?;
        let mut metric_list: Vec<MetricKeyDataPoints> = Vec::with_capacity(series);
        for query in &input.metric_queries {
            let measured = crate::state::activity::names_the_load_series(&query.metric);
            let selection = crate::state::metric_filters::selection(query.filter.as_ref());
            let selected: Vec<_> = samples
                .iter()
                .filter(|sample| {
                    crate::state::activity::matches_dimensions(sample, &selection)
                })
                .cloned()
                .collect();
            metric_list.push(MetricKeyDataPoints {
                key: Some(ResponseResourceMetricKey {
                    metric: query.metric.clone(),
                    dimensions: None,
                }),
                data_points: Some(match measured {
                    true => load_grid(window, input.period_alignment.as_deref(), &selected),
                    false => unmonitored.clone(),
                }),
            });
            // Only the load series is broken down by dimension: the dimension groups this
            // service publishes are published for `db.load`
            // ([`crate::state::dimension_groups`]), and a counter of an engine's own
            // internals is not a figure any session accounts for a share of. A counter
            // query that names a group is therefore answered with its own series alone,
            // rather than with per-key counters nothing measured.
            let Some(group_by) = query.group_by.as_ref().filter(|_| measured) else {
                continue;
            };
            let span = (periods_end - window.start) as f64;
            let keys = crate::state::activity::dimension_keys(
                &selected,
                &group_by.group,
                group_by.dimensions.as_deref(),
                &[],
                span,
            );
            for key in keys.into_iter().take(grouped_series_ceiling(query)) {
                let inside: Vec<_> = selected
                    .iter()
                    .filter(|sample| {
                        crate::state::activity::matches_dimensions(sample, &key.dimensions)
                    })
                    .cloned()
                    .collect();
                metric_list.push(MetricKeyDataPoints {
                    key: Some(ResponseResourceMetricKey {
                        metric: query.metric.clone(),
                        dimensions: Some(key.dimensions.into_iter().collect()),
                    }),
                    data_points: Some(load_grid(
                        window,
                        input.period_alignment.as_deref(),
                        &inside,
                    )),
                });
            }
        }

        Ok(GetResourceMetricsOutput {
            aligned_start_time: Some(::aws_smithy_types::DateTime::from_secs(window.start)),
            aligned_end_time: Some(::aws_smithy_types::DateTime::from_secs(window.end)),
            identifier: Some(input.identifier.clone()),
            metric_list: Some(metric_list),
            // No cursor: the answer above holds every series the request asked
            // for, so there is no further page to continue onto.
            next_token: None,
        })
    }
}

/// How many GROUPED series one metric query may draw, beside its own ungrouped
/// total: none for a query that names no `GroupBy`, and otherwise the caller's
/// `GroupBy.Limit` — "the maximum number of items to fetch for this dimension
/// group" — held to the bound the model gives that member and the key listing
/// applies ([`crate::state::activity::MAX_REPORTED_KEYS`]).
///
/// Read from the REQUEST alone, so the response's data-point budget can be taken
/// before any series is computed: the window may hold fewer keys than this, and
/// then fewer series are returned, but never more.
fn grouped_series_ceiling(query: &MetricQuery) -> usize {
    let Some(group_by) = &query.group_by else {
        return 0;
    };
    group_by
        .limit
        .and_then(|limit| usize::try_from(limit).ok())
        .unwrap_or(crate::state::activity::MAX_REPORTED_KEYS)
        .min(crate::state::activity::MAX_REPORTED_KEYS)
}

/// The value every data point of a series carries for a metric this emulator
/// measures nothing for.
///
/// Performance Insights reports the activity a running DB engine had in each
/// period. The engine COUNTERS (`os.*`, `db.*`) are counters of a running
/// engine's own internals, which this emulator does not instrument, so no
/// period of any window holds a reading for one, and the measurement of "how
/// much happened" over a period in which nothing was measured is zero. The
/// model makes `DataPoint$Value` `@required`, so a point cannot leave it out:
/// this is the report of that absence, and deliberately NOT a plausible-looking
/// magnitude a client could not tell from a counter something measured.
///
/// The Active Session History load series is NOT one of them: the sessions this
/// emulator's engines run are recorded as they run, so `db.load` and
/// `db.sampledload` report what those sessions actually cost
/// ([`load_grid`]).
const UNMONITORED_PERIOD_VALUE: f64 = 0.0;

/// The series the ACTIVE SESSION HISTORY load holds over `window`: one point per period,
/// valuing the average active sessions the samples inside that period account for.
///
/// Each point covers the period it is stamped for — `[start + i × period, start + (i+1) ×
/// period)` — whatever end of it `PeriodAlignment` stamps the point with, so the value and
/// the timestamp describe the same span; the last point of a window that reaches the present
/// covers the period the clock is inside, and values what has been measured in it so far. The
/// grid itself is [`data_point_grid`]'s, so a load series and a counter series over one
/// window carry the same timestamps and the same count of points — and it is built only after
/// that function has taken the response's data-point budget
/// ([`crate::state::data_point_budget_refusal`]), so the number of points here is already
/// bounded by it rather than by the window a caller asked for.
fn load_grid(
    window: crate::state::AlignedWindow,
    alignment: Option<&str>,
    samples: &[::service_common::db_activity_samples::ActivitySample],
) -> Vec<DataPoint> {
    let period = window.period as f64;
    (0..window.period_count())
        .map(|index| {
            let from = (window.start + index * window.period) as f64;
            let until = from + period;
            let inside = samples
                .iter()
                .filter(|sample| {
                    sample.at_epoch_seconds >= from && sample.at_epoch_seconds < until
                });
            DataPoint {
                timestamp: ::aws_smithy_types::DateTime::from_secs(
                    window.period_timestamp(index, alignment),
                ),
                value: crate::state::activity::average_active_sessions(inside, period),
            }
        })
        .collect()
}

/// The series an aligned window holds: one point per period from
/// `AlignedStartTime` up to the window's series end (its requested end aligned
/// to a boundary, never past the latest boundary the service reports through), in
/// time order.
///
/// Built once per request and shared by every metric key in the answer, because
/// the grid depends on the window and the alignment only — never on which
/// metric was asked for.
///
/// SELF-BOUNDING: it asks the response budget itself before it allocates, so
/// the number of points it reserves capacity for is at most
/// [`crate::state::MAX_DATA_POINTS_PER_RESPONSE`] whatever its caller checked.
/// The caller's own check is the multiplicative one (points × keys); this one
/// makes the allocation independent of it, so no request-derived count can
/// reach `Vec::with_capacity` unchecked.
fn data_point_grid(
    window: crate::state::AlignedWindow,
    alignment: Option<&str>,
) -> Result<Vec<DataPoint>, GetResourceMetricsError> {
    if let Some(refusal) = crate::state::data_point_budget_refusal(window, 1) {
        return Err(invalid_argument(refusal));
    }
    let periods = window.period_count();
    let mut grid = Vec::with_capacity(usize::try_from(periods).unwrap_or(0));
    grid.extend((0..periods).map(|index| DataPoint {
        timestamp: ::aws_smithy_types::DateTime::from_secs(
            window.period_timestamp(index, alignment),
        ),
        value: UNMONITORED_PERIOD_VALUE,
    }));
    Ok(grid)
}

/// `InvalidArgumentException` (HTTP 400), this operation's modelled refusal for a
/// request whose values do not hold together.
fn invalid_argument(message: impl Into<String>) -> GetResourceMetricsError {
    GetResourceMetricsErrorModeled::InvalidArgumentException(InvalidArgumentException {
        message: Some(message.into()),
    })
    .into()
}

/// `NotAuthorizedException` (HTTP 400), the uniform refusal for a request that
/// addresses a data source this account may not read.
fn not_authorized() -> GetResourceMetricsError {
    GetResourceMetricsErrorModeled::NotAuthorizedException(NotAuthorizedException {
        message: Some(crate::state::NOT_AUTHORIZED_MESSAGE.to_string()),
    })
    .into()
}
