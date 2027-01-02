// SPDX-License-Identifier: CC0-1.0

//! Amazon Athena's published default-quota catalog, and the per-API rate classes its rows
//! share.

use super::*;

/// The `AWS/Usage` display name Amazon Athena publishes its usage under, which is the
/// `Service` dimension of every metered Athena quota.
const ATHENA_USAGE_SERVICE: &str = "Athena";

/// The REPLENISHMENT RATE of the token bucket ONE of Athena's APIs is served from: a
/// per-second rate, metered by that API's `AWS/Usage` `CallCount` metric.
///
/// The row's `Description` is the sentence Athena publishes for that class: the call rate
/// the quota caps, and then how the token bucket behind it fills and how far it
/// accumulates, with the row's OWN API named in it — so one constructor fills it and no row
/// of the class carries another API's sentence.
///
/// SOURCE: the recorded default-quota listing of `athena`, which publishes every row of
/// this class over a one-second window, metered by the call count of the API the row
/// names, and with exactly that sentence.
fn athena_replenishment_rate(code: &str, rate: f64, api_name: &str) -> QuotaRow {
    quota(format!("Replenishment rate of {api_name} API calls"), rate)
        .code(code)
        .period(1, "SECOND")
        .metric(call_count_metric(ATHENA_USAGE_SERVICE, api_name))
        .describe(&format!(
            "Maximum call rate per second for {api_name} API in this account in the \
             current Region. For this API, the service adds tokens to your account at a \
             fixed rate. One token allows you to make one API call. You accumulate tokens \
             for an API up to a maximum of (Replenishment rate quota of the API * Burst \
             multiplier quota of the API)"
        ))
}

/// The BURST MULTIPLIER on the replenishment rate of ONE of Athena's APIs, which AWS
/// publishes as not adjustable.
///
/// The row's `Description` is the sentence Athena publishes for that class, which states
/// the multiplier's arithmetic against the rate quota and then what the burst is, with the
/// row's OWN API named in each of its three places — so one constructor fills it and no row
/// of the class carries another API's sentence.
///
/// SOURCE: the recorded default-quota listing of `athena`, which publishes the burst
/// multiplier of its `ListQueryExecutions` calls with exactly that sentence.
fn athena_burst_multiplier(code: &str, burst: f64, api_name: &str) -> QuotaRow {
    quota(format!("Burst multiplier quota for {api_name} API"), burst)
        .code(code)
        .fixed()
        .describe(&format!(
            "Multiplier factor to scale burst capacity for {api_name} API based on the \
             rate quota (Burst = Rate * BurstMultiplierQuota). {api_name} Burst is the \
             maximum number of {api_name} API tokens you can accumulate in the account \
             in the region"
        ))
}

/// The pair of quotas Athena publishes for the calls of ONE of its APIs: the
/// [`athena_replenishment_rate`] of the token bucket those calls are served from and the
/// [`athena_burst_multiplier`] on it.
///
/// The two rows of an API are published under codes of their own, so an API whose pair the
/// recorded listing splits across the catalog — one of its two codes publishing another
/// quota entirely — is built from the two row constructors rather than from this one.
fn athena_api_call_rate(
    replenishment_code: &str,
    rate: f64,
    burst_code: &str,
    burst: f64,
    api_name: &str,
) -> [QuotaRow; 2] {
    [
        athena_replenishment_rate(replenishment_code, rate, api_name),
        athena_burst_multiplier(burst_code, burst, api_name),
    ]
}

/// Amazon Athena's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `athena` service code (the
/// "Service Quotas" page of the Amazon Athena User Guide): the query quotas, plus the API
/// call-rate pair every throttled Athena API publishes.
///
/// The recorded default-quota listing of that code states, for the rows it names: the
/// burst multiplier on `CreateNamedQuery` calls is the row published under `L-7A12A1E6`
/// and its multiplier is four; the burst multiplier on `GetQueryResults` calls is the row
/// published under `L-3702C1C1` and its multiplier is five; the burst multiplier on
/// `DeleteNamedQuery` calls is the row published under `L-136E993A` and the one on
/// `GetNamedQuery` calls the row published under `L-CC64F7CE`, each at a multiplier of
/// four; the active-DDL-query plane is published over a ONE-SECOND window and metered by
/// the DDL class of the service's active-query count, SUMMED over that window; the codes
/// the query timeouts and `L-56A94400` publish are published as NOT adjustable; and two of the
/// API pairs are published the other way round from the class default — the replenishment
/// rate NOT adjustable, or the burst multiplier beside it adjustable.
///
/// That listing also states the quota published under five codes this catalog had bound to
/// a row of the per-API class: the WORKGROUP plane of an account is the row published under
/// `L-FD9D80C2`, at the limit it states for it, with the sentence it states for the plane
/// and metered by the `AWS/Usage` `ResourceCount` of the service's `WorkGroup` resource
/// over no window of its own; the replenishment rate of `ListNamedQueries` calls is the row
/// published under `L-82E47245`, at the rate it states for it; the replenishment rate of
/// `CreateNamedQuery` calls is the row published under `L-76AFE6F2`; and the burst
/// multiplier on `BatchGetNamedQuery` calls is the row published under `L-AC64E3A0`.
///
/// It states two more such bindings, and one code this catalog published no row for at all:
/// the replenishment rate of `StartQueryExecution` calls is the row published under
/// `L-4FF11DD3`, at the rate it states for that code and over the class's window and series;
/// the ON-DEMAND DPUs of an account are the quota published under `L-E20AD6B8`, at the
/// default it states for it, over no window of its own and with the sentence it states for
/// the plane; and `L-B13EED8E` is a code this
/// catalog has to publish a row under, since a code AWS publishes that resolves to nothing
/// makes a quota that exists look nonexistent, and the row it publishes carries a window and
/// a usage metric.
///
/// That listing states three further bindings of its own: the burst multiplier on
/// `ListNamedQueries` calls is the row published under `L-A6257554`, at the multiplier it
/// states for that code; the replenishment rate of `BatchGetNamedQuery` calls is the row
/// published under `L-076245C0`, metered by that API's own call count; and the multiplier on
/// `GetQueryExecution` calls is published at the multiplier it states for `L-C60BEAE0`.
///
/// That listing states three further bindings, each of which takes a plane to the code it
/// names and leaves the code that plane came from carrying the plane the binding displaced:
/// the replenishment rate of `DeleteNamedQuery` calls is the row published under
/// `L-41075247`, at the rate and over the window, series and sentence it states for it; the
/// burst multiplier on `GetQueryExecution` calls is the row published under `L-C60BEAE0`,
/// with the sentence it states for the class around that API's own name; and the
/// active-DML-query plane is the row published under `L-FC5F6546`, over the one-second
/// window and under the `AWS/Usage` series it states for that code, metered by the DML
/// class of the service's active-query count as the DDL plane is metered by the DDL class,
/// at the limit it states for the code and with the sentence it states under it — which
/// names the statements DML covers and then that the limit varies by Region.
///
/// It states two more: the replenishment rate of `StopQueryExecution` calls is the row
/// published under `L-EFB619E3`, at the rate and over the window and series it states for
/// it, and the replenishment rate of `GetNamedQuery` calls is the row published under
/// `L-D0D8C912`, over that same window and metered by that API's own call count.
///
/// The codes this listing states no quota for keep the row they have carried, as the module
/// header states: `L-70FD91F7`, `L-E80DC288` and
/// `L-B13EED8E`, the codes the bindings above vacated or left to fill, carry the
/// `GetQueryExecution` replenishment rate, the Region's DATA CATALOG count and the
/// `ListQueryExecutions` replenishment rate those bindings displaced — the rate under
/// `L-B13EED8E`, whose row that listing states carries a window and a metric, and the count
/// under `L-E80DC288`, whose row it states carries neither — each at the limit its own code
/// has carried, since the limit a code publishes is a member of its row rather than of the
/// API the row names. The three bindings above vacate three more such codes, and each
/// carries the plane its own binding displaced, at its own code's limit and adjustability:
/// `L-D8C0E3AF` the `BatchGetQueryExecution` replenishment rate, `L-9D86AA19` the
/// `GetWorkGroup` replenishment rate (a row its code's recorded listing states
/// carries a window and a metric, which is what that rate class publishes and what no row of
/// the multiplier class does) and
/// `L-56A94400` the prepared statements of ONE workgroup (a row that listing states carries
/// neither, which is what a counted plane publishes). It states two further bindings: the
/// DPU plane of APACHE SPARK is the quota published under `L-5A8D5237`, at the limit it
/// states for it, and the BURST MULTIPLIER on `StartQueryExecution` calls the quota
/// published under `L-722F8D5C`, at the multiplier it states for it. Four planes
/// are left with no code of their own and so are published under NO row rather than under a
/// minted code: the DML query timeout and the `GetWorkGroup` burst multiplier (the codes
/// those two had carried are the Spark DPU plane's and the `StartQueryExecution`
/// multiplier's), the `BatchGetQueryExecution` burst
/// multiplier (the code it had carried is the `BatchGetNamedQuery` multiplier's) and the
/// `StopQueryExecution` burst multiplier, whose code is the workgroup plane's.
///
/// That listing states three further bindings of its own, each naming the plane or the text a
/// code publishes: the REPLENISHMENT RATE of the `BatchGetQueryExecution` token bucket is the
/// quota published under `L-52EFA794` (at the rate, over the window, under the `AWS/Usage`
/// call count and with the class sentence it states for the row), the QUEUED TASKS of the
/// service the quota published under `L-D66AE652` (under the name and at the limit it states,
/// a code this catalog published no row at all for) and the SENTENCE of the Spark DPU plane
/// (`L-5A8D5237`) the one it states under that code, which replaces the class wording that
/// row had carried. The named queries of ONE workgroup the first binding displaced are
/// carried by `L-D8C0E3AF`, the code that binding took the rate from, at that code's own
/// limit and adjustability.
pub(in crate::state) fn athena_quotas() -> Vec<QuotaRow> {
    let mut quotas = vec![
        // The quota THIS code publishes is one nothing available here names: the recorded
        // listing publishes neither a window nor a usage metric under it, and the
        // active-DML-query plane it had carried is metered over one (see `L-FC5F6546`
        // below). So the row carries the plane that binding displaced — the prepared
        // statements of ONE workgroup, at the limit this service publishes for it — at the
        // adjustability this code is published with. It is not a claim that AWS publishes
        // that plane under this code (see the module header) and it is replaced the moment
        // the quota this code publishes can be sourced.
        quota("Prepared statements per workgroup", 1000.0)
            .code("L-56A94400")
            .fixed(),
        quota("DDL query timeout", 600.0)
            .code("L-0F303755")
            .unit("Minutes")
            .fixed(),
        // The DPU plane of Apache Spark, published under the code, under the name, at the
        // limit and with the SENTENCE the recorded listing states for it: the data processing
        // units a Spark workload may run on concurrently, counted in the `None` a count is
        // published in and at this code's published adjustability. The DML query timeout this
        // code had carried names no code that listing states, so this catalog publishes no
        // row for it (see the module header).
        quota("Apache Spark DPU concurrency", 160.0)
            .code("L-5A8D5237")
            .fixed()
            .describe(
                "The maximum number of DPUs you can consume concurrently for Apache Spark \
                 calculations.",
            ),
        // The active-DDL-query plane: a count published over a one-second window and
        // metered by the DDL class of the service's active-query count, which the
        // recorded listing publishes as the SUM over that window rather than as the
        // largest count seen in it.
        quota("Active DDL queries", 20.0)
            .code("L-3CE0BBA0")
            .period(1, "SECOND")
            .metric(aws_usage_metric(
                "ResourceCount",
                "Sum",
                ATHENA_USAGE_SERVICE,
                &[
                    ("Class", "DDL"),
                    ("Resource", "ActiveQueryCount"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "The number of active DDL queries. DDL queries include CREATE TABLE and \
                 ALTER TABLE ADD PARTITION queries.",
            ),
        // The active-DML-query plane, which the recorded listing publishes under THIS
        // code: a count over a one-second window, metered by the DML class of the
        // service's active-query count and SUMMED over that window, as the DDL plane above
        // is — the members that listing states for this code's row (its window, its
        // namespace, its service dimension and its statistic) beside the DML class, series
        // and resource type its own plane is counted on. Its limit is this service's
        // published default for concurrent DML queries, and its adjustability is the one
        // this code is published with. The `StopQueryExecution` rate this code had carried
        // is published under `L-9D86AA19`, the code the sourced burst-multiplier binding
        // below vacated.
        quota("Active DML queries", 150.0)
            .code("L-FC5F6546")
            .period(1, "SECOND")
            .metric(aws_usage_metric(
                "ResourceCount",
                "Sum",
                ATHENA_USAGE_SERVICE,
                &[
                    ("Class", "DML"),
                    ("Resource", "ActiveQueryCount"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "The number of active DML queries. DML queries include SELECT, CREATE \
                 TABLE AS (CTAS), and INSERT INTO queries. The specific quotas vary by \
                 AWS Region.",
            ),
        // The REPLENISHMENT RATE of the `BatchGetQueryExecution` token bucket, which the
        // recorded default-quota listing publishes under THIS code: at the rate it states for
        // it, over the one-second window, under the `AWS/Usage` call count of that API and
        // with the class's token-bucket sentence naming it, all of which that listing states
        // for the row. The named queries of ONE workgroup this code had carried are published
        // under `L-D8C0E3AF` below, the code this binding displaced that rate from.
        athena_replenishment_rate("L-52EFA794", 10.0, "BatchGetQueryExecution"),
        // The ON-DEMAND DPUs of an account, which the recorded listing publishes under THIS
        // code, at its published default, over no window of its own and with the sentence it
        // states for the plane — which names the Spark workloads the DPUs are active across
        // and the engine version the limit applies to. The
        // `ListQueryExecutions` rate this code had carried is published under `L-B13EED8E`
        // below, the code this catalog had left without a row.
        quota("On-demand DPUs per account", 4.0)
            .code("L-E20AD6B8")
            .describe(
                "The maximum number of DPUs (Data Processing Units) that can be active \
                 across all Spark workloads in this account. This limit applies only to \
                 Athena Spark Version 3.5 and does not affect Athena Engine Version 3.",
            ),
        // The DATA CATALOGS of a Region, the plane the sourced `StartQueryExecution`
        // binding below displaced, under the code that binding vacated. It is not a claim
        // that AWS publishes that plane under this code — see the module header.
        quota("Data catalogs per Region", 1000.0).code("L-E80DC288"),
        // The QUEUED TASKS of the service, which the recorded default-quota listing publishes
        // under THIS code, under the name and at the limit it states for the plane — a code
        // this catalog published no row at all for, and a code AWS publishes that resolves to
        // nothing makes a quota that exists look nonexistent. That listing states neither a
        // window, a usage metric nor a sentence for the row, so it carries none of the three.
        quota("Athena Queued Tasks", 3000.0).code("L-D66AE652"),
    ];
    for pair in [
        // The replenishment rate of `CreateNamedQuery` calls, under the code the recorded
        // listing binds it to; the `DeleteNamedQuery` rate that binding displaced is
        // published under `L-076245C0`, the code it vacated.
        athena_api_call_rate("L-76AFE6F2", 5.0, "L-7A12A1E6", 4.0, "CreateNamedQuery"),
        // The two API pairs whose burst multiplier the recorded listing publishes at four
        // rather than at the class's two are each SPLIT across the catalog, so their
        // multipliers are built beside their own rates below (`L-CC64F7CE` with
        // `L-D0D8C912`, `L-136E993A` with `L-41075247`).
        //
        // The one API pair whose burst multiplier the recorded listing publishes above
        // the class's two, under `L-3702C1C1`.
        athena_api_call_rate("L-07F4444F", 100.0, "L-3702C1C1", 5.0, "GetQueryResults"),
        // The `ListQueryExecutions` pair: its rate under the code this catalog had
        // published no row at all for, which the recorded listing states publishes a row
        // carrying a window and a usage metric, and its multiplier under the code it has
        // been published under.
        athena_api_call_rate("L-B13EED8E", 20.0, "L-FE3693EE", 2.0, "ListQueryExecutions"),
    ] {
        quotas.extend(pair);
    }
    // The `ListNamedQueries` pair is SPLIT across the catalog: the recorded listing publishes
    // its replenishment rate under the code below, at the rate it states for that code, and
    // its burst MULTIPLIER under `L-A6257554`, so each half is built from its own row
    // constructor rather than from the pair constructor.
    quotas.push(athena_replenishment_rate("L-82E47245", 5.0, "ListNamedQueries"));
    // The burst multiplier on `ListNamedQueries` calls, which the recorded listing publishes
    // under THIS code, at the multiplier it states for it and with the sentence it states for
    // the class around that API's own name — and, like every sourced row of the multiplier
    // class, over no window and under no usage metric. The `BatchGetQueryExecution`
    // replenishment rate this code had carried is published under `L-52EFA794`, the code the
    // recorded default-quota listing states that rate for.
    quotas.push(athena_burst_multiplier("L-A6257554", 2.0, "ListNamedQueries"));
    // The NAMED QUERIES of one workgroup, the plane the sourced `BatchGetQueryExecution`
    // rate binding above displaced, under the code that binding took the rate from and at the
    // limit and adjustability that code has carried — the limit a code publishes being a
    // member of its row rather than of the plane the row names. It is not a claim that AWS
    // publishes that plane under this code — see the module header — so the row carries
    // neither a window nor a usage metric, which is what a counted plane publishes, and no
    // sentence either.
    quotas.push(
        quota("Named queries per workgroup", 2.0)
            .code("L-D8C0E3AF")
            .fixed(),
    );
    // The replenishment rate of `DeleteNamedQuery` calls, which the recorded listing
    // publishes under THIS code: at the rate it states for it, over the class's one-second
    // window, metered by that API's own `AWS/Usage` call count and with the class's
    // token-bucket sentence naming that API. Its multiplier stays under the code the
    // listing binds it to.
    quotas.push(athena_replenishment_rate("L-41075247", 5.0, "DeleteNamedQuery"));
    quotas.push(athena_burst_multiplier("L-136E993A", 4.0, "DeleteNamedQuery"));
    // The `BatchGetNamedQuery` replenishment rate, which the recorded listing publishes
    // under THIS code: at the limit this code has carried, over the class's one-second
    // window, metered by that API's own `AWS/Usage` call count — the `Resource` dimension
    // naming the row's own API — and with the class's token-bucket sentence naming it. The
    // `GetWorkGroup` rate this code had carried is published under `L-9D86AA19`, the code
    // the sourced `StopQueryExecution` rate binding vacated.
    quotas.push(athena_replenishment_rate("L-076245C0", 5.0, "BatchGetNamedQuery"));
    quotas.push(
        quota("Maximum number of workgroups per account", 1000.0)
            .code("L-FD9D80C2")
            .fixed()
            .describe("The maximum number of workgroups that can be created in an account.")
            .metric_without_period(usage_metric(
                ATHENA_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "WorkGroup"),
                    ("Type", "Resource"),
                ],
            )),
    );
    // The burst multiplier on `GetQueryExecution` calls, which the recorded listing
    // publishes under THIS code, with the sentence it states for the class around that
    // API's own name and at the multiplier it states for the code — and, like every
    // sourced row of the multiplier class, over no window and under no usage metric. The
    // `GetWorkGroup` rate this code had carried is published under `L-9D86AA19`, and the
    // `StopQueryExecution` rate under `L-EFB619E3`, the code the recorded listing binds it
    // to.
    quotas.push(athena_burst_multiplier("L-C60BEAE0", 1.0, "GetQueryExecution"));
    // The burst multiplier on `StartQueryExecution` calls, which the recorded listing
    // publishes under THIS code, at the multiplier it states for it and with the sentence it
    // states for the class around that API's own name. The `GetWorkGroup` multiplier this
    // code had carried names no code that listing states, so this catalog publishes no row
    // for it (see the module header).
    quotas.push(athena_burst_multiplier("L-722F8D5C", 5.0, "StartQueryExecution"));
    // The `GetWorkGroup` replenishment rate, the rate plane this catalog had left with no
    // code of its own, under the code the sourced `StopQueryExecution` rate binding below
    // vacated and at the limit that code has carried. The recorded listing states the row
    // under this code carries a window and a usage metric, which is what every row of the
    // rate class carries and what no row of the multiplier class does. It is not a claim that
    // AWS publishes that plane under this code — see the module header.
    quotas.push(athena_replenishment_rate("L-9D86AA19", 20.0, "GetWorkGroup"));
    quotas.push(athena_burst_multiplier("L-CC64F7CE", 4.0, "GetNamedQuery"));
    // The `GetQueryExecution` replenishment rate, under the code the sourced `GetNamedQuery`
    // rate binding below vacated and at the limit that code has carried — the limit a code
    // publishes being a member of its row rather than of the API the row names. It is not a
    // claim that AWS publishes that rate under this code — see the module header.
    quotas.push(athena_replenishment_rate("L-70FD91F7", 5.0, "GetQueryExecution"));
    // The burst multiplier on `BatchGetNamedQuery` calls, under the code the recorded
    // listing binds it to. That API's REPLENISHMENT rate is published under `L-076245C0`
    // above, the code that listing binds it to.
    quotas.push(athena_burst_multiplier("L-AC64E3A0", 2.0, "BatchGetNamedQuery"));
    // The `GetNamedQuery` replenishment rate, which the recorded listing publishes under
    // THIS code: over the class's one-second window, metered by that API's own `AWS/Usage`
    // call count — the `Resource` dimension naming the row's own API — and with the class's
    // token-bucket sentence naming it, at the limit this code has carried. The
    // `GetQueryExecution` rate this code had carried is published under `L-70FD91F7`, the
    // code this binding vacated.
    quotas.push(athena_replenishment_rate("L-D0D8C912", 5.0, "GetNamedQuery"));
    // The `StartQueryExecution` pair: its rate under the code the recorded listing binds it
    // to and at the rate it states for that code. The MULTIPLIER of that API — the one this
    // listing publishes as ADJUSTABLE — is left with no code of its own now that listing
    // binds `L-EFB619E3` to the `StopQueryExecution` rate, so it is published under NO row
    // rather than under a minted code (see the module header).
    quotas.push(athena_replenishment_rate("L-4FF11DD3", 100.0, "StartQueryExecution"));
    // The `StopQueryExecution` replenishment rate, which the recorded listing publishes
    // under THIS code: at the rate it states for it, over the class's one-second window,
    // metered by that API's own `AWS/Usage` call count and with the class's token-bucket
    // sentence naming that API.
    quotas.push(athena_replenishment_rate("L-EFB619E3", 50.0, "StopQueryExecution"));
    quotas
}
