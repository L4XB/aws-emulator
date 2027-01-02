// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows ten service codes publish under the codes a recorded listing of
//! each states a quota, a member or a sentence for.
//!
//! THE RULE: a default-quota row published under a `QuotaCode` carries the `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric`, `QuotaContext`
//! and `Description` of the quota the catalog publishes UNDER THAT CODE, never a
//! neighbouring row's — and the sentence reaches the client with every clause it is
//! published with, because the code is the only stable identity a client resolves a limit
//! by.
//!
//! The table below pins, field for field, the rows whose binding, limit, window, series,
//! resource context or sentence a source available here states. It spans what the rule
//! generalises over rather than repeating one response: ten service codes; counted planes
//! beside per-API rates, a burst multiplier, a size and a measured volume; `Unit` `None`
//! beside gibibytes stated in the sentence; adjustable rows beside fixed ones; limits from
//! 1 to 50,000,000; rows published over no window, over one second, over five minutes and
//! over an hour; no usage series beside an `AWS/Usage` `CallCount` and a `ResourceCount`;
//! and sentences in each voice these services publish — none at all, the counted-plane
//! phrase with and without a closing stop, a sentence that states a rule past its first
//! full stop, and a phrase of the quota's own.
//!
//! The tests after the table assert the rule past those rows: the whole `QuotaContext` of
//! the per-resource rows, that no two rows of one service share a name or a sentence, and
//! that a rebound row reads the same through the single default read and the applied plane.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for that service code,
//! and the recorded `ListAWSDefaultServiceQuotas` response of the code for which
//! `QuotaCode` publishes which quota and for the text, window, series, limit, resource
//! context and adjustability it states. A member no source available here states is pinned
//! nowhere.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `published_row`,
//! `served_facts`) is the one `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, default_quotas, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, Client, PublishedRow,
};

/// The service codes this suite walks.
const SERVICE_CODES: &[&str] = &[
    "apigateway",
    "appconfig",
    "athena",
    "codecatalyst",
    "cognito-idp",
    "comprehend",
    "databrew",
    "directconnect",
    "dms",
    "glue",
];

/// The `AWS/Usage` display name Amazon Athena publishes its call counts under.
const ATHENA_USAGE_SERVICE: &str = "Athena";

/// The `AWS/Usage` display name Amazon Cognito User Pools publishes its call counts under.
const COGNITO_USAGE_SERVICE: &str = "Cognito User Pool";

/// The `AWS/Usage` display name AWS Direct Connect publishes its resource counts under.
const DIRECT_CONNECT_USAGE_SERVICE: &str = "Direct Connect";

/// The rows this suite pins, one block per service code.
const ROWS: &[PublishedRow] = &[
    // apigateway — five codes the recorded listing binds to a plane of their own, and the
    // two codes those bindings vacated, each carrying the plane its own binding displaced
    // and no sentence, because a class sentence under a borrowed binding would describe a
    // quota this catalog does not claim the code publishes.
    published_row("apigateway", "L-85120D8E", "PortalProducts per Portal", 200.0)
        .fixed()
        .describe("The maximum number of PortalProducts per Portal"),
    published_row(
        "apigateway",
        "L-68B79FF0",
        "RoutingRules Per Domain Name",
        50.0,
    )
    .describe(
        "The maximum number of RoutingRules per DomainName that you can create in this \
         account in the current region",
    ),
    published_row("apigateway", "L-CDF5615A", "Throttle burst rate", 5000.0)
        .fixed()
        .describe(
            "The maximum number of additional requests per second (RPS) that you can send in \
             one burst in this account in the current region",
        ),
    published_row("apigateway", "L-608BDCD4", "VPC links(V2)", 10.0).describe(
        "The maximum number of V2 VPC links that you can create in this account in the \
         current Region",
    ),
    published_row(
        "apigateway",
        "L-8E6A5A87",
        "Maximum Iterations In Mapping Template",
        1000.0,
    )
    .fixed()
    .describe("Maximum number of iterations in a #foreach ... #end loop in mapping templates"),
    published_row(
        "apigateway",
        "L-8C2F9A1D",
        "Documentation versions per API",
        200.0,
    ),
    published_row(
        "apigateway",
        "L-E8693075",
        "WebSocket APIs per account per Region",
        600.0,
    )
    .describe(
        "The maximum number of WebSocket APIs that you can create in this account in the \
         current region",
    ),
    // appconfig — the account's APPLICATION plane, whose sentence runs past its first full
    // stop: the clause that names what an application is, and then the threshold an increase
    // is approved up to, which is the only place that figure is published.
    published_row(
        "appconfig",
        "L-EEB0151E",
        "Maximum number of applications",
        100.0,
    )
    .period(1, "HOUR")
    .metered(resource_count("AWS AppConfig", "Application"))
    .describe(
        "An application in AWS AppConfig is a logical unit of code (a namespace) that \
         provides capabilities for your customers. Limit increase requests will be \
         automatically approved for values less than or equal to 300.",
    ),
    // athena — the `ListNamedQueries` burst multiplier and the `BatchGetNamedQuery`
    // replenishment rate under the codes the recorded listing binds them to, the
    // `GetQueryExecution` multiplier at the figure it states for its code, and the NAMED
    // QUERIES of one workgroup under the code the default-quota listing's
    // `BatchGetQueryExecution` rate binding (`L-52EFA794`) displaced that rate from. A
    // multiplier is published over no window and under no series; a rate over the class's
    // one-second window and under its own API's call count; a counted plane over neither.
    published_row(
        "athena",
        "L-A6257554",
        "Burst multiplier quota for ListNamedQueries API",
        2.0,
    )
    .fixed()
    .describe(
        "Multiplier factor to scale burst capacity for ListNamedQueries API based on the \
         rate quota (Burst = Rate * BurstMultiplierQuota). ListNamedQueries Burst is the \
         maximum number of ListNamedQueries API tokens you can accumulate in the account \
         in the region",
    ),
    published_row(
        "athena",
        "L-076245C0",
        "Replenishment rate of BatchGetNamedQuery API calls",
        5.0,
    )
    .period(1, "SECOND")
    .metered(call_count(ATHENA_USAGE_SERVICE, "BatchGetNamedQuery"))
    .describe(
        "Maximum call rate per second for BatchGetNamedQuery API in this account in the \
         current Region. For this API, the service adds tokens to your account at a fixed \
         rate. One token allows you to make one API call. You accumulate tokens for an API \
         up to a maximum of (Replenishment rate quota of the API * Burst multiplier quota \
         of the API)",
    ),
    published_row(
        "athena",
        "L-C60BEAE0",
        "Burst multiplier quota for GetQueryExecution API",
        1.0,
    )
    .fixed()
    .describe(
        "Multiplier factor to scale burst capacity for GetQueryExecution API based on the \
         rate quota (Burst = Rate * BurstMultiplierQuota). GetQueryExecution Burst is the \
         maximum number of GetQueryExecution API tokens you can accumulate in the account \
         in the region",
    ),
    published_row("athena", "L-D8C0E3AF", "Named queries per workgroup", 2.0).fixed(),
    // codecatalyst — the two codes that answered no row at all, and the eight the recorded
    // listing states a sentence for: one of them a FILE SIZE whose sentence names the unit
    // it is measured in rather than counting a plane, so the row's `Unit` stays `None`.
    published_row("codecatalyst", "L-3BD88BCE", "Assignees per issue", 10.0)
        .describe("The maximum number of assignees per issue."),
    published_row("codecatalyst", "L-13707A17", "Project members", 10_000.0)
        .describe("The maximum number of members that can belong to a project."),
    published_row(
        "codecatalyst",
        "L-B22DB613",
        "Number of users in a team",
        1000.0,
    )
    .fixed()
    .describe("The maximum number of users in a team"),
    published_row(
        "codecatalyst",
        "L-AF962739",
        "Upstream package repositories searched",
        25.0,
    )
    .fixed()
    .describe("The maximum number of upstream repositories searched when resolving a package"),
    published_row(
        "codecatalyst",
        "L-1EE0DDBE",
        "Number of SSO groups in a team",
        5.0,
    )
    .fixed()
    .describe("The maximum number of SSO groups that can be added to a team"),
    published_row("codecatalyst", "L-5047C089", "Number of teams", 100.0)
        .fixed()
        .describe("The maximum number of teams in a space"),
    published_row(
        "codecatalyst",
        "L-FBB0CB2B",
        "Number of package repositories",
        1000.0,
    )
    .fixed()
    .describe("The maximum number of package repositories for a space"),
    published_row("codecatalyst", "L-6FC3E6A1", "Package asset file size", 5.0)
        .fixed()
        .describe("The maximum file size (in GiB) for an asset in a package version"),
    published_row(
        "codecatalyst",
        "L-4C7E2CDD",
        "Number of project blueprints",
        100.0,
    )
    .fixed()
    .describe("The maximum number of blueprints that can be applied to a project"),
    published_row(
        "codecatalyst",
        "L-9C14627A",
        "Workflows input artifacts per action",
        10.0,
    )
    .fixed()
    .describe("The maximum number of input artifacts per action in a workflow."),
    // cognito-idp — two category rates the recorded listing binds to codes of their own,
    // published the two ways round (one provisionable within the quota, one fixed and
    // sharing its quota across the category), beside a per-user-pool COUNT, which carries
    // neither the class's window nor a call count.
    published_row(
        "cognito-idp",
        "L-BB3E7CCF",
        "Rate of UserFederation requests",
        25.0,
    )
    .period(1, "SECOND")
    .metered(call_count(COGNITO_USAGE_SERVICE, "UserFederation"))
    .describe(
        "The maximum combined call rate (requests per second) you can request for all API \
         operations in the UserFederation category. Provision your rate limit within this \
         quota from the Amazon Cognito console or APIs. For the list of included \
         operations, see \
         https://docs.aws.amazon.com/cognito/latest/developerguide/limits.html#category_operations.",
    ),
    published_row(
        "cognito-idp",
        "L-CFFBE34A",
        "Rate of UserPoolRead requests",
        15.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(COGNITO_USAGE_SERVICE, "UserPoolRead"))
    .describe(
        "The maximum combined call rate (requests per second) for all API operations in the \
         UserPoolRead category. All operations within a category share the same quota. For \
         the list of included operations, see \
         https://docs.aws.amazon.com/cognito/latest/developerguide/limits.html#category_operations.",
    ),
    published_row(
        "cognito-idp",
        "L-1B44D826",
        "Identity providers per user pool",
        300.0,
    )
    .describe("The maximum number of identity providers per user pool."),
    // comprehend — the dataset plane whose sentence counts datasets in the CREATING state
    // rather than datasets created, three per-operation throttles the recorded listing binds
    // to codes of their own (two of them fixed, one adjustable) and the per-flywheel
    // training-dataset plane, whose own sentence that listing states none for.
    published_row(
        "comprehend",
        "L-0C094DCD",
        "Datasets max concurrent creates",
        10.0,
    )
    .describe(
        "The maximum number of datasets in creating state per account, in the current Region",
    ),
    published_row(
        "comprehend",
        "L-A1F7E693",
        "ListDocumentClassificationJobs throttle limit in transactions per second",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of ListDocumentClassificationJobs requests allowed per account \
         per second, in the current Region",
    ),
    published_row(
        "comprehend",
        "L-D4C039C8",
        "ListTagsForResource throttle limit in transactions per second",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of ListTagsForResource requests allowed per account per second, \
         in the current Region",
    ),
    published_row(
        "comprehend",
        "L-FD8F4873",
        "BatchDetectTargetedSentiment throttle limit in transactions per second",
        25.0,
    )
    .describe(
        "The maximum number of BatchDetectTargetedSentiment requests allowed per account \
         per second, in the current Region",
    ),
    published_row("comprehend", "L-7CC66BB8", "MaxTrainDatasets per flywheel", 50.0)
        .describe("The maximum number of training datasets per flywheel"),
    // databrew — the three planes whose sentence states a STANDING CEILING (what the account
    // may have in a ruleset, may run at one time, may have open at once) rather than a
    // creation count, and the two codes that answered no row at all.
    published_row("databrew", "L-640ABD4F", "Rules per ruleset", 100.0)
        .describe("The maximum number of rules that you can have in a ruleset."),
    published_row(
        "databrew",
        "L-935D4120",
        "Concurrent jobs per AWS account",
        10.0,
    )
    .describe("The maximum number of jobs that you can run at the same time in this AWS account."),
    published_row(
        "databrew",
        "L-5748848E",
        "Open projects per AWS account",
        10.0,
    )
    .describe(
        "The maximum number of projects that you can open concurrently in this AWS account.",
    ),
    published_row("databrew", "L-A386FCB8", "Versions per recipe", 100.0)
        .describe("The maximum number of versions that you can create for a recipe."),
    published_row(
        "databrew",
        "L-B06AE58E",
        "Node capacity per AWS account",
        300.0,
    )
    .describe("The maximum number of nodes available to jobs running in this AWS account."),
    // directconnect — the two sentences the recorded listing states (the gateways ASSOCIATED
    // TO a transit gateway, the ACTIVE dedicated connections of a location), the
    // `AWS/Usage` resource count and five-minute window of the location plane, and the two
    // per-resource ROUTE and interface planes that answered no row at all.
    published_row(
        "directconnect",
        "L-65FD60CB",
        "Direct Connect gateways per transit gateway",
        20.0,
    )
    .fixed()
    .period(5, "MINUTE")
    .metered(resource_count(
        DIRECT_CONNECT_USAGE_SERVICE,
        "DirectConnectGatewaysPerTransitGateway",
    ))
    .describe("The maximum number of Direct Connect gateways associated to a transit gateway."),
    published_row(
        "directconnect",
        "L-A2659207",
        "Dedicated connections per location",
        10.0,
    )
    .fixed()
    .period(5, "MINUTE")
    .metered(resource_count(
        DIRECT_CONNECT_USAGE_SERVICE,
        "DedicatedConnectionsPerLocation",
    ))
    .describe(
        "The maximum number of active AWS Direct Connect dedicated connections per location.",
    ),
    published_row(
        "directconnect",
        "L-7F59CBF8",
        "Routes per BGP session on public virtual interfaces",
        1000.0,
    )
    .fixed()
    .describe(
        "The maximum routes per Border Gateway Protocol (BGP) on a public virtual interface",
    ),
    published_row(
        "directconnect",
        "L-53A26B6D",
        "Total number of virtual interfaces per dedicated connection",
        54.0,
    )
    .fixed()
    .describe(
        "The maximum number of private, or public and transit virtual interfaces per AWS \
         Direct Connect dedicated connection.",
    ),
    // dms — the three FLEET ADVISOR sentences the recorded listing states, one of which
    // states past its first full stop what counts as a database object, beside the two codes
    // that answered no row at all: a per-HOUR file rate and a volume measured in gigabytes.
    published_row(
        "dms",
        "L-8D962DAE",
        "Number of DMS Fleet Advisor collector instances",
        10.0,
    )
    .fixed()
    .describe("Maximum number of created instances of DMS Fleet Advisor collector"),
    published_row(
        "dms",
        "L-70AA6054",
        "Number of database objects DMS Fleet Advisor can process",
        50_000_000.0,
    )
    .fixed()
    .describe(
        "The total number of database objects that AWS DMS Fleet Advisor can process. A \
         database object is any data structure used to store or reference data, including \
         tables, views, stored procedures,  functions, and triggers",
    ),
    published_row(
        "dms",
        "L-49123F1B",
        "Number of monitored objects in DMS Fleet Advisor collector",
        2000.0,
    )
    .fixed()
    .describe(
        "Maximum number of monitored objects that a customer can add in a single DMS Fleet \
         Advisor collector",
    ),
    published_row(
        "dms",
        "L-233F27C4",
        "Number of data files DMS Fleet Advisor can send per hour",
        500.0,
    )
    .fixed()
    .period(1, "HOUR")
    .describe("Maximum number of files that DMS Fleet Advisor collector can send per hour"),
    published_row(
        "dms",
        "L-6FA8C1C1",
        "The amount of collected data in DMS Fleet Advisor",
        10.0,
    )
    .unit("Gigabytes")
    .fixed()
    .describe("The amount of data that can be collected by all DMS Fleet Advisor collectors"),
    // glue — the schema-version metadata plane, whose sentence names the counted object in
    // full rather than dropping the qualifier on it.
    published_row(
        "glue",
        "L-CB69DFA0",
        "Number of metadata key value pairs per Schema Version.",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of Schema Version metadata key value pairs per Schema Version.",
    ),
];

/// The whole `QuotaContext` the per-resource rows this fix adds publish:
/// `(ServiceCode, QuotaCode, ContextScope, ContextScopeType, AdjustableAtLevel)`.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of `directconnect`, which
/// states the scope and the resource type each of these codes publishes.
const RESOURCE_CONTEXTS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "directconnect",
        "L-7F59CBF8",
        "RESOURCE",
        "AWS::DirectConnect::PublicVirtualInterfaces",
        "ALL",
    ),
    (
        "directconnect",
        "L-53A26B6D",
        "RESOURCE",
        "AWS::DirectConnect::Connections",
        "ALL",
    ),
];

/// The applied listing of `service_code`, walked to its end and keyed by `QuotaCode`.
async fn applied_by_code(caller: &Client, service_code: &str) -> BTreeMap<String, Value> {
    crate::quota_workflow::walk_pages(
        caller,
        "ListServiceQuotas",
        &json!({"ServiceCode": service_code}),
        "Quotas",
        None,
    )
    .await
    .into_iter()
    .map(|quota| {
        let code = quota["QuotaCode"].as_str().unwrap_or_default().to_string();
        (code, quota)
    })
    .collect()
}

/// Every pinned code publishes the quota its OWN code carries — name, limit, unit,
/// adjustability, window, series and sentence — through the listing, the single default read
/// and the applied plane alike.
#[tokio::test]
async fn a_row_carries_the_quota_published_under_its_own_code() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    // One walk of each service's catalog is shared by every row of that service.
    let mut catalogs: BTreeMap<&str, BTreeMap<String, Value>> = BTreeMap::new();
    let mut applied: BTreeMap<&str, BTreeMap<String, Value>> = BTreeMap::new();
    for row in ROWS {
        if !catalogs.contains_key(row.service_code) {
            catalogs.insert(
                row.service_code,
                default_quotas_by_code(&caller, row.service_code).await,
            );
            applied.insert(
                row.service_code,
                applied_by_code(&caller, row.service_code).await,
            );
        }
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| panic!("case {case}: expected the code to be published"));
        let read = caller.ok("GetAWSDefaultServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            &read, listed,
            "case {case}: the listing carries the record the single read returns, got {read} \
             and {listed}"
        );

        assert_eq!(
            served_facts(&read),
            row.expected_facts(),
            "case {case}: expected the members published under this code, got {read}"
        );
        assert_eq!(
            read["Description"],
            match pinned_sentence(row) {
                Some(sentence) => json!(sentence),
                None => Value::Null,
            },
            "case {case}: expected the sentence published under this code, got {read}"
        );

        // The applied plane resolves the same quota under the same code, and with nothing
        // applied over it reports the published default and the published sentence.
        let applied_read = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
        let applied_listed = applied[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| panic!("case {case}: the applied listing publishes the code"));
        assert_eq!(
            (
                applied_read["QuotaName"].clone(),
                applied_read["Value"].clone(),
                applied_read["Description"].clone(),
            ),
            (
                json!(row.quota_name),
                json!(row.value),
                read["Description"].clone(),
            ),
            "case {case}: the applied read resolves the same quota at its default, got \
             {applied_read}"
        );
        assert_eq!(
            applied_listed["Description"], read["Description"],
            "case {case}: the applied listing carries the published sentence, got \
             {applied_listed}"
        );
    }
}

/// A row published as a quota OF A RESOURCE reports the whole `QuotaContext` of its own
/// plane: the scope a record naming no resource answers for, the resource type that plane
/// applies to, and the level an increase may be asked for at.
#[tokio::test]
async fn a_per_resource_row_reports_the_context_of_its_own_plane() {
    let engine = emulator();
    let caller = client(&engine, "us-east-2");

    for (service_code, quota_code, scope, scope_type, level) in RESOURCE_CONTEXTS {
        let case = format!("{service_code}/{quota_code}");
        let read = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": service_code, "QuotaCode": quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            read["QuotaContext"],
            json!({
                "ContextScope": scope,
                "ContextScopeType": scope_type,
                "AdjustableAtLevel": level,
            }),
            "case {case}: expected the resource context published for this quota, got {read}"
        );
    }
}

/// Over the WHOLE catalog of each of these service codes: a `QuotaName` and a `Description`
/// each name ONE quota, so no row borrows a neighbour's identity or its text.
#[tokio::test]
async fn a_name_and_a_sentence_name_one_quota_of_a_service() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    for service_code in SERVICE_CODES {
        let listed = default_quotas(&caller, service_code).await;
        assert!(
            !listed.is_empty(),
            "case {service_code}: expected the service's published catalog, got no rows"
        );

        let mut names: BTreeMap<&str, &str> = BTreeMap::new();
        let mut sentences: BTreeMap<&str, &str> = BTreeMap::new();
        let mut codes: BTreeSet<&str> = BTreeSet::new();
        for quota in &listed {
            let code = quota["QuotaCode"].as_str().unwrap_or_default();
            let case = format!("{service_code}/{code}");
            assert!(
                codes.insert(code),
                "case {case}: a code publishes exactly one row, got it twice"
            );
            let name = quota["QuotaName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a row publishes a name, got {quota}"));
            if let Some(first) = names.insert(name, code) {
                panic!(
                    "case {case}: a published name belongs to ONE quota, got {name:?} under \
                     {code} and under {first}"
                );
            }
            if let Some(sentence) = quota["Description"].as_str() {
                if let Some(first) = sentences.insert(sentence, code) {
                    panic!(
                        "case {case}: a published sentence describes ONE quota, got \
                         {sentence:?} under {code} and under {first}"
                    );
                }
            }
        }
    }
}
