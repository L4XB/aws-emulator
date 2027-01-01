// SPDX-License-Identifier: CC0-1.0

//! AWS CloudTrail's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name CloudTrail publishes its call counts under.
const CLOUDTRAIL_USAGE_SERVICE: &str = "CloudTrail";

/// The sentence CloudTrail publishes on EVERY row of its per-API throttle class.
///
/// The class describes the throttle itself rather than the operation it throttles, so the
/// text names no API and is one string for the whole class: a row's API is named by its
/// `QuotaName` and by the `Resource` dimension of its usage metric.
///
/// SOURCE: the recorded default-quota listing of `cloudtrail`, which carries this sentence
/// on the throttle rows of that service.
const API_THROTTLE_DESCRIPTION: &str =
    "The maximum number of operation requests you can make per second without being \
     throttled.";

/// The transactions per second CloudTrail accepts for one of its management APIs.
///
/// CloudTrail publishes a throttle per API operation, and every member but the operation's
/// own name and the value is the same across the class: the window is one second, the usage
/// metric is that operation's `AWS/Usage` `CallCount` under the service's own dimension,
/// the rate is NOT adjustable — a per-second API throttle is a property of the service, not
/// a ceiling an account can have raised — and the `Description` is the class's one sentence
/// ([`API_THROTTLE_DESCRIPTION`]). One constructor fills them, so two rows of the class
/// cannot drift apart.
fn api_throttle(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    quota(
        format!("Transactions per second (TPS) for the {api_name} API"),
        per_second,
    )
    .code(code)
    .fixed()
    .period(1, "SECOND")
    .metric(call_count_metric(CLOUDTRAIL_USAGE_SERVICE, api_name))
    .describe(API_THROTTLE_DESCRIPTION)
}

/// Every API CloudTrail publishes a per-second throttle for, with the code AWS publishes
/// that throttle under and the transactions per second it allows.
///
/// SOURCE: AWS's published Service Quotas data for the `cloudtrail` service code, whose
/// rows are dominated by this class — one per management API — and the recorded
/// default-quota listing of that code for which `QuotaCode` names which API's throttle and
/// for the rate each allows. `LookupEvents`, the trail-logging APIs, the event-selector
/// write and the event-data-store ingestion start are the ones AWS publishes a lower rate
/// for.
///
/// The recorded listing names the code of the `AddTags` throttle (`L-0DE8FCE1`, at ONE
/// transaction per second), of the `GetEventDataStore` one (`L-33C67BE1`), of the
/// `PutEventSelectors` one (`L-2A4525B6`, at one transaction per second) and of the
/// `StartEventDataStoreIngestion` one (`L-EA524270`, likewise), so those rows are published
/// under those codes; the throttles and the plane those bindings displaced are published
/// under the codes they vacated and are marked where they are built.
///
/// It also states the API nine further codes throttle and the rate each is published at: the
/// `CreateTrail` throttle is published under `L-C9DC023A` at ONE transaction per second, the
/// `CreateEventDataStore` one under `L-46286FE1`, likewise, the `GetInsightSelectors` one
/// under `L-E2417ECC` and the `ListImports` one under `L-AFFDFD7B`; the `LookupEvents`
/// throttle is published under `L-6826A2E9` at TWO transactions per second and the
/// `GenerateQuery` one under `L-CA6CC904` at four transactions per MINUTE; and the writes of
/// the event-data-store, dashboard, trail and channel planes are published one transaction a
/// second apiece — `StopEventDataStoreIngestion` under `L-4964C79E`, `CreateDashboard` under
/// `L-961309DE`, `UpdateTrail` under `L-865ADF4E` and `UpdateChannel` under `L-9B1A1B4A` —
/// beside the `DeregisterOrganizationDelegatedAdmin` throttle under `L-BEA14027`. The
/// `GetResourcePolicy` throttle the first displaced is published under the code it vacated;
/// the event-selector plane the second displaced is published under the code it vacated; the
/// `StopImport` and `RemoveTags` throttles the next two displaced are published under the
/// codes those bindings vacated, and the concurrent-query plane the `LookupEvents` binding
/// displaced is published under the code that throttle vacated ([`cloudtrail_quotas`]).
/// Each throttle the five plane-write bindings displaced is published under the code its own
/// binding vacated and is marked where it is built.
///
/// It states three further throttle bindings and one plane binding: the `GetChannel` throttle
/// is published under `L-7A3F9D4B`, the `ListTags` one under `L-AD66B35A`, the
/// `PutInsightSelectors` one under `L-8719FDD4` at ONE transaction per second \u2014 the rate this
/// service publishes its other plane WRITES at \u2014 and the account's CHANNEL plane under
/// `L-422D51DD` ([`cloudtrail_quotas`]). The `GetTrail`, `RegisterOrganizationDelegatedAdmin`
/// and `ListPublicKeys` throttles the first three displaced are published under the codes
/// those bindings vacated, and the `StartDashboardRefresh` throttle the channel plane
/// displaced under the code that plane vacated.
///
/// It states three more bindings of this class and one more plane: the `ListQueries` throttle
/// is published under `L-D0872747` and the `UpdateEventDataStore` one under `L-82338BB4` \u2014
/// each with the `Resource` usage dimension naming that same API \u2014 and the EVENT DATA STORE
/// plane of the Region under `L-FAC66D2D` ([`cloudtrail_quotas`]). The `StartQuery`,
/// `ListDashboards` and `RemoveTags` throttles those three bindings displaced are published
/// under the codes they vacated and are marked where they are built.
///
/// It states five further bindings of this class: the `UpdateDashboard` throttle is published
/// under `L-531B4597` at ONE transaction per second, the `StartDashboardRefresh` one under
/// `L-8191F390`, likewise, the `UpdateEventDataStore` one under `L-82338BB4`, likewise, the
/// `StartQuery` one under `L-EBC99F5D` at THREE transactions per second and the
/// `SearchSampleQueries` one under `L-08F66A51` — each with the `Resource` usage dimension
/// naming that same API. The `DisableFederation`, `GetTrailStatus`, `GetResourcePolicy` and
/// `CancelQuery` throttles those bindings displaced are published under the codes they vacated
/// and are marked where they are built.
const API_THROTTLES: &[(&str, &str, f64)] = &[
    // UNSOURCED BINDING: no source names the API `L-08352D4A` throttles — the EVENT DATA
    // STORE plane it had carried is published under `L-FAC66D2D` — so it carries the throttle
    // that binding displaced, at the rate this class is published at, rather than resolving to
    // nothing.
    ("L-08352D4A", "RemoveTags", 10.0),
    // The SAMPLE-QUERY SEARCH throttle, which the recorded listing publishes under THIS code.
    // The `CancelQuery` throttle this code had carried is published under the code
    // `SearchSampleQueries` vacated.
    ("L-08F66A51", "SearchSampleQueries", 10.0),
    ("L-0DE8FCE1", "AddTags", 1.0),
    ("L-102075A9", "GetImport", 10.0),
    ("L-1433C85D", "CreateChannel", 10.0),
    // UNSOURCED BINDING: no source names the API `L-203ED99D` throttles — the
    // `CreateDashboard` throttle it had carried is published under `L-961309DE` — so it
    // carries the throttle that binding displaced rather than resolving to nothing.
    ("L-203ED99D", "PutAuditEvents", 10.0),
    // UNSOURCED BINDING: no source names the API `L-235E2A41` throttles — the
    // `CreateEventDataStore` throttle it had carried is published under `L-46286FE1` — so
    // the code carries the EVENT-SELECTOR plane that binding displaced rather than resolving
    // to nothing; it is built beside the catalog's other planes below.
    // The per-MINUTE throttle of the `GenerateQuery` API, which the recorded listing
    // publishes under `L-CA6CC904` over a one-MINUTE window, is built beside the catalog's
    // planes below rather than in this per-second class.
    ("L-2A4525B6", "PutEventSelectors", 1.0),
    ("L-2AAD1FD3", "DeleteChannel", 10.0),
    ("L-3044E773", "DeleteDashboard", 10.0),
    ("L-33958DE7", "DeleteEventDataStore", 10.0),
    ("L-33C67BE1", "GetEventDataStore", 10.0),
    ("L-3AD9B964", "DeleteResourcePolicy", 10.0),
    ("L-400AA82D", "DeleteTrail", 10.0),
    // UNSOURCED BINDING: no source names the API `L-422D51DD` throttles — the
    // `DeregisterOrganizationDelegatedAdmin` throttle it had carried is published under
    // `L-BEA14027`, and the recorded listing publishes the CHANNEL plane under this code — so
    // the throttle that binding displaced is built beside the catalog's planes below, under
    // the code the channel plane vacated.
    ("L-42572559", "DescribeQuery", 10.0),
    // The event-data-store CREATION throttle, which the recorded listing publishes under
    // this code at ONE transaction per second.
    ("L-46286FE1", "CreateEventDataStore", 1.0),
    // The event-data-store ingestion STOP throttle, which the recorded listing publishes
    // under this code at ONE transaction per second.
    ("L-4964C79E", "StopEventDataStoreIngestion", 1.0),
    // The DASHBOARD-UPDATE throttle, which the recorded listing publishes under THIS code at
    // ONE transaction per second, the rate this service publishes its plane writes at. The
    // `DisableFederation` throttle this code had carried is published under the code
    // `UpdateDashboard` vacated.
    ("L-531B4597", "UpdateDashboard", 1.0),
    ("L-54F77C56", "EnableFederation", 10.0),
    ("L-58D9CABD", "GenerateQuery", 10.0),
    // UNSOURCED BINDING: no source names the API `L-5E4FC5D2` throttles — the `GetChannel`
    // throttle it had carried is published under `L-7A3F9D4B` — so it carries the throttle
    // that binding displaced rather than resolving to nothing.
    ("L-5E4FC5D2", "GetTrail", 10.0),
    ("L-631CF1F1", "GetDashboard", 10.0),
    ("L-66AE0662", "GetEventConfiguration", 10.0),
    // The EVENT-LOOKUP throttle, which the recorded listing publishes under this code at TWO
    // transactions per second — the lowest rate of this class beside the trail and
    // event-data-store writes.
    ("L-6826A2E9", "LookupEvents", 2.0),
    ("L-694E6530", "GetEventSelectors", 10.0),
    // UNSOURCED BINDING: no source names the API `L-71DEA5C6` throttles — the
    // `GetInsightSelectors` throttle it had carried is published under `L-E2417ECC` — so it
    // carries the throttle that binding displaced rather than resolving to nothing.
    ("L-71DEA5C6", "StopImport", 10.0),
    ("L-72996F38", "GetQueryResults", 10.0),
    ("L-773FB33E", "StartLogging", 1.0),
    // The CHANNEL READ throttle, which the recorded listing publishes under this code.
    ("L-7A3F9D4B", "GetChannel", 10.0),
    // The DASHBOARD-REFRESH throttle, which the recorded listing publishes under THIS code at
    // ONE transaction per second. The `GetTrailStatus` throttle this code had carried is
    // published under the code `StartDashboardRefresh` vacated.
    ("L-8191F390", "StartDashboardRefresh", 1.0),
    ("L-81CCF560", "ListChannels", 10.0),
    // The event-data-store UPDATE throttle, which the recorded listing publishes under this
    // code — its `Resource` usage dimension names that same API — at ONE transaction per
    // second, the rate this service publishes its other plane WRITES at.
    ("L-82338BB4", "UpdateEventDataStore", 1.0),
    ("L-84EB1525", "ListEventDataStores", 10.0),
    // The trail-UPDATE throttle, which the recorded listing publishes under this code at ONE
    // transaction per second. The `RemoveTags` throttle this code had carried is published
    // under the code `UpdateTrail` vacated.
    ("L-865ADF4E", "UpdateTrail", 1.0),
    ("L-866533BF", "ListInsightsMetricData", 10.0),
    // The INSIGHT-SELECTOR WRITE throttle, which the recorded listing publishes under this
    // code at ONE transaction per second, like the service's other plane writes.
    ("L-8719FDD4", "PutInsightSelectors", 1.0),
    // UNSOURCED BINDING: no source names the API `L-88C956C4` throttles — the `StartQuery`
    // throttle it had carried is published under `L-EBC99F5D`, the code the recorded listing
    // binds it to — so it carries the throttle that binding displaced, the resource-policy
    // read, rather than resolving to nothing.
    ("L-88C956C4", "GetResourcePolicy", 10.0),
    // UNSOURCED BINDING: no source names the API `L-8F9F4270` throttles — the `ListTags`
    // throttle it had carried is published under `L-AD66B35A` — so it carries the throttle
    // that binding displaced rather than resolving to nothing.
    ("L-8F9F4270", "RegisterOrganizationDelegatedAdmin", 10.0),
    ("L-9260AF5B", "ListTrails", 10.0),
    // UNSOURCED BINDING: no source names the API `L-9387CED7` throttles — the dashboard
    // refresh it had carried is published under `L-8191F390`, the code the recorded listing
    // binds it to — so it carries the throttle that binding displaced, the trail-status read,
    // at the rate recorded for THIS code rather than resolving to nothing.
    ("L-9387CED7", "GetTrailStatus", 5.0),
    ("L-9552D44E", "StopLogging", 1.0),
    // The dashboard-CREATION throttle, which the recorded listing publishes under this code
    // at ONE transaction per second.
    ("L-961309DE", "CreateDashboard", 1.0),
    ("L-98AA9EBA", "PutEventConfiguration", 10.0),
    // The channel-UPDATE throttle, which the recorded listing publishes under this code at
    // ONE transaction per second. The `GetResourcePolicy` throttle this code had carried is
    // published under the code `UpdateChannel` vacated.
    ("L-9B1A1B4A", "UpdateChannel", 1.0),
    // UNSOURCED BINDING: no source names the API `L-9F37432B` throttles — the
    // `PutInsightSelectors` throttle it had carried is published under `L-8719FDD4` — so it
    // carries the throttle that binding displaced rather than resolving to nothing.
    ("L-9F37432B", "ListPublicKeys", 10.0),
    ("L-A4CD5068", "ListImportFailures", 10.0),
    ("L-A60E6D1D", "PutResourcePolicy", 10.0),
    // The TAG READ throttle, which the recorded listing publishes under this code.
    ("L-AD66B35A", "ListTags", 10.0),
    // The `ListImports` throttle, which the recorded listing publishes under this code.
    ("L-AFFDFD7B", "ListImports", 10.0),
    ("L-B4D176B9", "RestoreEventDataStore", 10.0),
    // UNSOURCED BINDING: no source names the API `L-B643CFE7` throttles — the
    // `SearchSampleQueries` throttle it had carried is published under `L-08F66A51`, the code
    // the recorded listing binds it to — so it carries the throttle that binding displaced,
    // the query cancellation, rather than resolving to nothing.
    ("L-B643CFE7", "CancelQuery", 10.0),
    // The ORGANIZATION DELEGATED-ADMIN deregistration throttle, which the recorded listing
    // publishes under this code.
    ("L-BEA14027", "DeregisterOrganizationDelegatedAdmin", 10.0),
    ("L-C46BC83A", "StartImport", 10.0),
    // The trail-CREATION throttle, which the recorded listing publishes under this code at
    // ONE transaction per second.
    ("L-C9DC023A", "CreateTrail", 1.0),
    // The QUERY-LISTING throttle, which the recorded listing publishes under this code — its
    // `Resource` usage dimension names that API too. The `StartQuery` throttle this code had
    // carried is published under the code `ListQueries` vacated.
    ("L-D0872747", "ListQueries", 10.0),
    // UNSOURCED BINDING: no source names the API `L-D08C1460` throttles — the
    // `StopEventDataStoreIngestion` throttle it had carried is published under `L-4964C79E`
    // — so it carries the throttle that binding displaced rather than resolving to nothing.
    ("L-D08C1460", "DescribeTrails", 10.0),
    // The `GetInsightSelectors` throttle, which the recorded listing publishes under this
    // code.
    ("L-E2417ECC", "GetInsightSelectors", 10.0),
    // The event-data-store ingestion START throttle, which the recorded listing publishes
    // under this code at ONE transaction per second.
    ("L-EA524270", "StartEventDataStoreIngestion", 1.0),
    // The QUERY-START throttle, which the recorded listing publishes under THIS code at THREE
    // transactions per second. The `GetResourcePolicy` throttle this code had carried is
    // published under the code `StartQuery` vacated.
    ("L-EBC99F5D", "StartQuery", 3.0),
    // UNSOURCED BINDING: no source names the API `L-EF071748` throttles — the
    // `UpdateDashboard` throttle it had carried is published under `L-531B4597`, the code the
    // recorded listing binds it to — so it carries the throttle that binding displaced, the
    // federation disable, rather than resolving to nothing.
    ("L-EF071748", "DisableFederation", 10.0),
    // UNSOURCED BINDING: no source names the API `L-F5FAD268` throttles — the
    // `UpdateEventDataStore` throttle it had carried is published under `L-82338BB4` — so it
    // carries the throttle that binding displaced rather than resolving to nothing.
    ("L-F5FAD268", "ListDashboards", 10.0),
];

/// AWS CloudTrail's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `cloudtrail` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code cloudtrail` reports, which
/// is the "Quotas in AWS CloudTrail" page of the AWS CloudTrail User Guide), and the
/// recorded default-quota listing of that code for which `QuotaCode` names which quota, for
/// the per-API wording of the throttle class and for each row's unit and adjustability.
///
/// The catalog is mostly the per-API throttle class [`API_THROTTLES`] holds; the rows below
/// are the planes and the measured limits CloudTrail publishes beside it. Rows are published
/// in `QuotaCode` order, which is the order the recorded listing of this service carries.
///
/// CloudTrail publishes its WHOLE default set as NOT adjustable — the recorded listing
/// reports it so for the account's trail, event-data-store, channel and dashboard planes
/// and for its measured limits as much as for its per-API throttles — so every row here is
/// fixed.
pub(in crate::state) fn cloudtrail_quotas() -> Vec<QuotaRow> {
    let mut rows = vec![
        // The EVENT DATA STORES of the Region, which the recorded listing publishes under
        // `L-FAC66D2D`: a counted plane of the account, so it is metered by that plane's own
        // `AWS/Usage` `ResourceCount` — under the RESOURCE TYPE the stores are counted as —
        // over the window those counts are published over, which is what sets its five-minute
        // window. Its sentence is that listing's too: it states which stores the count takes
        // in, the single-Region, multi-Region and organization ones alike, and how a caller
        // in a shadow Region reads the latest count.
        quota("Event data stores", 10.0)
            .code("L-FAC66D2D")
            .fixed()
            .metric(usage_metric(
                CLOUDTRAIL_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "EventDataStore"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "The maximum number of event data stores per region. This includes \
                 single-Region event data stores for the Region, multi-Region event data \
                 stores across all AWS Regions, and organization event data stores. In \
                 shadow regions, to get the latest resource count metric, call the \
                 ListEventDataStores API.",
            ),
        // The TRAILS of the Region, under the code the recorded listing binds a counted plane
        // of this service to at this limit: a plane of the account like the event data stores
        // above and the channels below, so it is metered by its own `AWS/Usage`
        // `ResourceCount` over the five-minute window those counts are published over. The
        // series that count is published under is the RESOURCE TYPE the trails are counted as,
        // in the singular, the form this service's SOURCED metered planes carry
        // (`EventDataStore`, `Channel`), and the name is the bare plural those rows are
        // published under; both are a form of this catalog rather than published facts,
        // replaced the moment the row's own can be sourced.
        quota("Trails", 5.0)
            .code("L-1568E18E")
            .fixed()
            .metric(usage_metric(
                CLOUDTRAIL_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "Trail"),
                    ("Type", "Resource"),
                ],
            ))
            .describe("The maximum number of trails in this account in the current Region."),
        // The CHANNELS of the account's Region, which the recorded listing publishes under
        // THIS code: a counted plane of the account, so it is metered by that plane's own
        // `AWS/Usage` `ResourceCount` over the window those counts are published over rather
        // than by the call count of an API, and its sentence states which channels the quota
        // takes in — the ones a CloudTrail Lake integration uses for event sources outside of
        // AWS — and which it does not.
        quota("Channels", 25.0)
            .code("L-422D51DD")
            .fixed()
            .metric(usage_metric(
                CLOUDTRAIL_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "Channel"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "This quota applies to channels used for CloudTrail Lake integrations with \
                 event sources outside of AWS, and does not apply to service-linked channels.",
            ),
        quota("Dashboards per Region", 10.0)
            .code("L-262F8D6F")
            .fixed()
            .describe(
                "The maximum number of dashboards in this account in the current Region.",
            ),
        // SOURCE: the recorded default-quota listing of `cloudtrail`, which states this
        // limit over one MONTH rather than over a single query.
        quota("Summarized query results size", 3.0)
            .code("L-3BB16389")
            .unit("Megabytes")
            .fixed()
            .describe(
                "The maximum size (in MB) of query results that can be summarized in a \
                 month",
            ),
        // UNSOURCED BINDING: no source names the quota CloudTrail publishes under
        // `L-235E2A41` — the `CreateEventDataStore` throttle it had carried is published
        // under `L-46286FE1` — so the code carries the plane that binding displaced, the
        // event selectors of one trail, rather than resolving to nothing.
        quota("Event selectors per trail", 5.0)
            .code("L-235E2A41")
            .fixed()
            .describe("The maximum number of event selectors on one trail."),
        quota("Data resources per trail", 250.0)
            .code("L-62E172F7")
            .fixed()
            .describe("The maximum number of data resources on one trail's event selectors."),
        // UNSOURCED BINDING: no source names the quota CloudTrail publishes under
        // `L-BEC68768` — the `LookupEvents` throttle it had carried is published under
        // `L-6826A2E9` — so the code carries the plane that binding displaced, the queries
        // running at once, rather than resolving to nothing.
        quota("Concurrent queries", 10.0)
            .code("L-BEC68768")
            .fixed()
            .describe(
                "The maximum number of queries running at once in this account in the \
                 current Region.",
            ),
        quota("Advanced event selectors per trail", 500.0)
            .code("L-7AC9FF3E")
            .fixed()
            .describe("The maximum number of advanced event selectors on one trail."),
        quota("Imports in progress", 5.0)
            .code("L-888731F1")
            .fixed()
            .describe(
                "The maximum number of imports in progress at once in this account in the \
                 current Region.",
            ),
        // The file CloudTrail delivers to Amazon S3, whose published sentence states how
        // the events are packed into it and what is sent when a trail has delivery
        // notifications enabled; its size is measured in MEGABYTES.
        quota("CloudTrail file size sent to Amazon S3", 50.0)
            .code("L-A0136C1A")
            .unit("Megabytes")
            .fixed()
            .describe(
                "For both management and data events, CloudTrail sends events to S3 in \
                 maximum 50 MB (compressed) ZIP files. If enabled on the trail, log \
                 delivery notifications are sent by Amazon SNS after CloudTrail sends ZIP \
                 files to S3.",
            ),
        // The per-MINUTE throttle of the `GenerateQuery` API, which the recorded listing
        // publishes under THIS code over a one-MINUTE window at FOUR transactions — the one
        // row of this service published as transactions per minute rather than per second,
        // which is why it is built here rather than in [`API_THROTTLES`]. Its sentence is the
        // class's one stated over the window this row is published on. The query-results
        // retention period this code had carried names no code any source available here
        // states, so it is published under no row.
        quota(
            "Transactions per minute (TPM) for the GenerateQuery API",
            4.0,
        )
        .code("L-CA6CC904")
        .fixed()
        .period(1, "MINUTE")
        .metric(call_count_metric(CLOUDTRAIL_USAGE_SERVICE, "GenerateQuery"))
        .describe(
            "The maximum number of operation requests you can make per minute without being \
             throttled.",
        ),
    ];
    for (code, api_name, per_second) in API_THROTTLES {
        rows.push(api_throttle(code, api_name, *per_second));
    }
    rows.sort_by(|left, right| left.code.cmp(&right.code));
    rows
}
