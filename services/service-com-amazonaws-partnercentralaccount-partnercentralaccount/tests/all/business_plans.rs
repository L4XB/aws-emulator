// SPDX-License-Identifier: CC0-1.0

//! The business plan surface, end to end over the wire: `CreateBusinessPlan`,
//! `GetBusinessPlan`, `UpdateBusinessPlan`, `CancelBusinessPlan`, `ListBusinessPlans`,
//! the item operations and `GetBusinessPlanItemSchema`, the association operations, the
//! submission-task operations, `ListBusinessPlanHistory` and the two settings
//! operations.
//!
//! Every call goes through the real [`MultiServiceRouter`] the production emulator
//! mounts, through the harness the lifecycle suite owns ([`Emulator`]), and only the HTTP
//! status and the JSON body are inspected — so a response that is not computed from
//! persisted state cannot pass.
//!
//! The tests are tables: each row is one input along the axis the rule under test
//! generalises over (catalog, location, plan year, item type, `Detail` document, page
//! size, filter), never a single case.
//!
//! The two transitions the CLOCK owes are checked on the store directly, in this crate's
//! `src/state/business_plan_tests.rs`, so their result does not depend on how fast the
//! host runs; what this suite checks of them is that a submitted plan is `IN_REVIEW`
//! straight away and reaches `ACTIVE` once the review falls due.
//!
//! [`MultiServiceRouter`]: smithy_server_runtime::MultiServiceRouter

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};

use service_com_amazonaws_partnercentralaccount_partnercentralaccount::state::{
    utc_year, ComAmazonawsPartnercentralaccountPartnercentralaccountState as PartnerCentralState,
    ANALYSIS_DOCUMENT_TEMPLATE, DEFAULT_BUSINESS_PLAN_PAGE_SIZE as DEFAULT_PAGE_SIZE,
    HISTORY_ACTOR_AWS, PLAN_ACTIVE, PLAN_IN_REVIEW, TASK_IN_PROGRESS, TASK_SUCCEEDED,
};

use crate::connection_lifecycle::{assert_error, string, Emulator, REGION};

/// How long a test waits for a transition the clock owes before giving up. Generous on
/// purpose: the test polls for the CONDITION and this only bounds a hang.
const TRANSITION_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll loop pauses between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A timestamp member as epoch seconds, accepting either wire form a `DateTime` takes.
fn epoch_secs(body: &Value, member: &str, case: &str) -> i64 {
    let value = body
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: {member} is absent: {body}"));
    if let Some(number) = value.as_f64() {
        return number as i64;
    }
    let text = value
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {member} is not a timestamp: {body}"));
    DateTime::from_str(text, Format::DateTime)
        .unwrap_or_else(|error| panic!("case {case:?}: {member} is not ISO 8601 ({error}): {text}"))
        .secs()
}

/// The UTC calendar year of an instant, read the same way the service reads it.
fn year_of(at: SystemTime) -> i32 {
    utc_year(at).expect("an instant inside the representable range has a year")
}

/// An ISO 8601 instant as the epoch seconds `awsJson1_0` carries a timestamp as.
fn secs_of(text: &str) -> i64 {
    DateTime::from_str(text, Format::DateTime)
        .unwrap_or_else(|error| panic!("{text} is not an ISO 8601 instant ({error})"))
        .secs()
}

/// Mid-June of `year` as epoch seconds. Mid-month and mid-year so no row of a table sits
/// on a calendar boundary.
fn mid_year_secs(year: i32) -> i64 {
    secs_of(&format!("{year}-06-15T12:00:00Z"))
}

/// `BusinessPlanId`'s modelled `@pattern` `^bp-[A-Za-z0-9]{13}$`,
/// `BusinessPlanItemId`'s `^bpitem-[A-Za-z0-9]{13}$` and
/// `BusinessPlanSubmissionTaskId`'s `^bptask-[A-Za-z0-9]{13}$` (source:
/// `smithy_query(query="operation",operation="CreateBusinessPlan")`), checked by hand
/// because this crate has no regex dependency.
fn has_id_shape(value: &str, prefix: &str) -> bool {
    value
        .strip_prefix(prefix)
        .is_some_and(|body| body.len() == 13 && body.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// `BusinessPlanArn`'s modelled form
/// `arn:<partition>:partnercentral:<region>:<account>:catalog/<Catalog>/business-plan/<Id>`.
fn plan_arn(catalog: &str, id: &str) -> String {
    format!(
        "arn:aws:partnercentral:{REGION}:{}:catalog/{catalog}/business-plan/{id}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// An `AssociationResourceIdentifier` of the form its modelled pattern admits.
fn association_arn(catalog: &str, resource: &str) -> String {
    format!(
        "arn:aws:partnercentral:{REGION}:{}:catalog/{catalog}/{resource}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The status the store holds for a plan, which is where a change no response carries is
/// observed.
fn stored_plan_status(emulator: &Emulator, catalog: &str, id: &str) -> String {
    emulator
        .engine
        .state::<PartnerCentralState>()
        .lock()
        .business_plans
        .get(&(catalog.to_string(), id.to_string()))
        .expect("the plan is stored")
        .status
        .clone()
}

/// A `CreateBusinessPlan` request body.
fn create_plan(catalog: &str, name: &str, location: &str, year: i32) -> Value {
    json!({
        "Catalog": catalog,
        "Name": name,
        "Location": location,
        "EndedAt": mid_year_secs(year),
    })
}

/// A `Detail` document that follows the item schema for `item_type`.
fn detail_for(item_type: &str, display_name: &str) -> Value {
    if item_type == "INITIATIVE" || item_type == "ACTIVITY" {
        json!({ "Name": display_name, "Priority": "HIGH" })
    } else {
        json!({ "MetricName": display_name, "Target": 1_000 })
    }
}

/// Create a plan and return `(id, arn)`.
async fn plan_in(emulator: &Emulator, catalog: &str, name: &str, year: i32) -> (String, String) {
    let created = emulator
        .ok(
            "CreateBusinessPlan",
            &create_plan(catalog, name, "GLOBAL", year),
        )
        .await;
    (string(&created, "Id", name), string(&created, "Arn", name))
}

/// Create an item of `plan_id` and return its id.
async fn item_in(
    emulator: &Emulator,
    catalog: &str,
    plan_id: &str,
    item_type: &str,
    name: &str,
) -> String {
    let created = emulator
        .ok(
            "CreateBusinessPlanItem",
            &json!({
                "Catalog": catalog,
                "PlanIdentifier": plan_id,
                "Type": item_type,
                "Name": name,
                "Detail": detail_for(item_type, name),
            }),
        )
        .await;
    string(&created, "PlanItemId", name)
}

/// A create round-trips through `GetBusinessPlan` and `ListBusinessPlans` over a table of
/// inputs that differ along what the rule generalises over: the catalog, the location,
/// the plan year and whether the caller supplied a narrative.
#[tokio::test]
async fn a_created_plan_round_trips_through_its_reads() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let cases: &[(&str, &str, &str, i32, Option<&str>)] = &[
        // (case, catalog, location, plan year, AnalysisDocument)
        ("production global", "AWS", "GLOBAL", this_year, None),
        (
            "sandbox country",
            "Sandbox",
            "CA",
            this_year,
            Some("# Canada\n\nNarrative supplied by the caller.\n"),
        ),
        (
            "hyphenated catalog, region, next year",
            "My-Catalog",
            "NORTH_AMERICA",
            this_year + 1,
            None,
        ),
        (
            "another catalog, sub-region, empty narrative",
            "Test-Catalog",
            "CANADA_SUB_REGION",
            this_year + 1,
            Some(""),
        ),
    ];

    for (index, (case, catalog, location, year, document)) in cases.iter().enumerate() {
        let name = format!("plan {index}");
        let mut request = create_plan(catalog, &name, location, *year);
        if let Some(document) = document {
            request["AnalysisDocument"] = json!(document);
        }
        let created = emulator.ok("CreateBusinessPlan", &request).await;

        let id = string(&created, "Id", case);
        assert!(
            has_id_shape(&id, "bp-"),
            "case {case:?}: expected an id matching ^bp-[A-Za-z0-9]{{13}}$, got {id:?}"
        );
        assert_eq!(
            string(&created, "Arn", case),
            plan_arn(catalog, &id),
            "case {case:?}: expected the modelled plan ARN, got {created}"
        );
        assert_eq!(
            string(&created, "Status", case),
            "DRAFT",
            "case {case:?}: a created plan is in DRAFT, got {created}"
        );
        assert_eq!(
            string(&created, "Location", case),
            *location,
            "case {case:?}: expected the location sent, got {created}"
        );
        assert_eq!(
            epoch_secs(&created, "EndedAt", case),
            mid_year_secs(*year),
            "case {case:?}: expected the end date sent, got {created}"
        );
        let expected_document = document.unwrap_or(ANALYSIS_DOCUMENT_TEMPLATE);
        assert_eq!(
            string(&created, "AnalysisDocument", case),
            expected_document,
            "case {case:?}: expected the narrative sent, or the template when none was, got {created}"
        );
        assert_eq!(
            epoch_secs(&created, "CreatedAt", case),
            epoch_secs(&created, "UpdatedAt", case),
            "case {case:?}: a plan nobody has changed was last updated when it was created: {created}"
        );

        // The read reports the record, not the request: it is addressed by the ARN here,
        // which only resolves through the stored plan.
        let read = emulator
            .ok(
                "GetBusinessPlan",
                &json!({ "Catalog": catalog, "Identifier": string(&created, "Arn", case) }),
            )
            .await;
        assert_eq!(
            read, created,
            "case {case:?}: GetBusinessPlan must report what CreateBusinessPlan returned"
        );

        let listed = emulator
            .ok(
                "ListBusinessPlans",
                &json!({ "Catalog": catalog, "Name": name }),
            )
            .await;
        let summaries = listed["BusinessPlanSummaryList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no summary list: {listed}"));
        assert_eq!(
            summaries.len(),
            1,
            "case {case:?}: exactly the named plan is listed, got {listed}"
        );
        assert_eq!(
            string(&summaries[0], "Id", case),
            id,
            "case {case:?}: the summary names the created plan, got {listed}"
        );
        assert_eq!(
            string(&summaries[0], "Status", case),
            "DRAFT",
            "case {case:?}: the summary carries the stored status, got {listed}"
        );
    }
}

/// The plan year — the UTC calendar year of `EndedAt` — has to be the current year or the
/// next one, and a plan with no end date has no plan year at all. The table spans each
/// bound and one past it on either side.
#[tokio::test]
async fn the_plan_year_must_be_this_year_or_the_next() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let cases: &[(&str, i32, bool)] = &[
        ("the year before this one", this_year - 1, false),
        ("this year", this_year, true),
        ("next year", this_year + 1, true),
        ("the year after next", this_year + 2, false),
        ("ten years out", this_year + 10, false),
    ];

    for (case, year, accepted) in cases {
        let name = format!("plan for {year}");
        let got = emulator
            .call(
                "CreateBusinessPlan",
                &create_plan("AWS", &name, "GLOBAL", *year),
            )
            .await;
        if *accepted {
            assert_eq!(
                got.0, 200,
                "case {case:?}: expected the plan year to be accepted, got {} {}",
                got.0, got.1
            );
        } else {
            assert_error(case, got, 400, "ValidationException");
        }
    }

    // `EndedAt` is modelled optional and documented as a value the caller must provide.
    let got = emulator
        .call(
            "CreateBusinessPlan",
            &json!({ "Catalog": "AWS", "Name": "no end date", "Location": "GLOBAL" }),
        )
        .await;
    assert_error("no end date at all", got, 400, "ValidationException");
}

/// A plan name is unique among the catalog's plans — a cancelled plan still holds its
/// name — while the same name in another catalog is free.
#[tokio::test]
async fn a_plan_name_is_unique_within_its_catalog() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let (id, _) = plan_in(&emulator, "AWS", "shared name", this_year).await;

    let got = emulator
        .call(
            "CreateBusinessPlan",
            &create_plan("AWS", "shared name", "CA", this_year + 1),
        )
        .await;
    assert_error("the name is taken", got, 409, "ConflictException");

    // Another catalog is a different namespace.
    let elsewhere = emulator
        .call(
            "CreateBusinessPlan",
            &create_plan("Sandbox", "shared name", "GLOBAL", this_year),
        )
        .await;
    assert_eq!(
        elsewhere.0, 200,
        "the same name in another catalog is free, got {} {}",
        elsewhere.0, elsewhere.1
    );

    // Cancelling the plan does not release its name.
    emulator
        .ok(
            "CancelBusinessPlan",
            &json!({ "Catalog": "AWS", "Identifier": id }),
        )
        .await;
    let got = emulator
        .call(
            "CreateBusinessPlan",
            &create_plan("AWS", "shared name", "GLOBAL", this_year),
        )
        .await;
    assert_error(
        "a cancelled plan still holds its name",
        got,
        409,
        "ConflictException",
    );
}

/// An update changes only the members it carries, keeps the plan year, and a plan that is
/// not `DRAFT` or `ACTIVE` takes no update at all.
#[tokio::test]
async fn an_update_changes_only_what_it_carries() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let (id, _) = plan_in(&emulator, "AWS", "updatable", this_year).await;

    let cases: &[(&str, &str, Value)] = &[
        ("the name alone", "Name", json!("renamed")),
        ("the location alone", "Location", json!("BR")),
        (
            "the narrative alone",
            "AnalysisDocument",
            json!("# Renamed\n"),
        ),
        (
            "the end date, inside the plan year",
            "EndedAt",
            json!(secs_of(&format!("{this_year}-11-30T00:00:00Z"))),
        ),
    ];

    let mut expected = emulator
        .ok(
            "GetBusinessPlan",
            &json!({ "Catalog": "AWS", "Identifier": &id }),
        )
        .await;
    for (case, member, value) in cases {
        let updated = emulator
            .ok(
                "UpdateBusinessPlan",
                &json!({ "Catalog": "AWS", "Identifier": &id, *member: value }),
            )
            .await;
        for (name, before) in expected.as_object().expect("an object response").clone() {
            if name == *member || name == "UpdatedAt" {
                continue;
            }
            assert_eq!(
                updated[&name], before,
                "case {case:?}: {name} must not change, got {updated}"
            );
        }
        assert!(
            epoch_secs(&updated, "UpdatedAt", case) >= epoch_secs(&updated, "CreatedAt", case),
            "case {case:?}: an update does not move UpdatedAt before CreatedAt: {updated}"
        );
        expected = updated;
    }

    // The plan year is fixed once the plan exists.
    let got = emulator
        .call(
            "UpdateBusinessPlan",
            &json!({
                "Catalog": "AWS",
                "Identifier": &id,
                "EndedAt": mid_year_secs(this_year + 1),
            }),
        )
        .await;
    assert_error(
        "an end date in another plan year",
        got,
        400,
        "ValidationException",
    );

    emulator
        .ok(
            "CancelBusinessPlan",
            &json!({ "Catalog": "AWS", "Identifier": &id }),
        )
        .await;
    let got = emulator
        .call(
            "UpdateBusinessPlan",
            &json!({ "Catalog": "AWS", "Identifier": &id, "Name": "after cancel" }),
        )
        .await;
    assert_error(
        "a cancelled plan takes no update",
        got,
        409,
        "ConflictException",
    );

    // A plan the store does not hold, and a plan named by another catalog's ARN. This
    // service's frontend answers a `ResourceNotFoundException` with HTTP 400.
    let got = emulator
        .call(
            "GetBusinessPlan",
            &json!({ "Catalog": "AWS", "Identifier": "bp-ZZZZZZZZZZZZZ" }),
        )
        .await;
    assert_error("an unheld id", got, 400, "ResourceNotFoundException");
    let got = emulator
        .call(
            "GetBusinessPlan",
            &json!({ "Catalog": "AWS", "Identifier": plan_arn("Sandbox", &id) }),
        )
        .await;
    assert_error(
        "an ARN that names another catalog",
        got,
        400,
        "ResourceNotFoundException",
    );
}

/// An item's `Detail` has to follow the plan's item schema, and the schema the service
/// answers with is the one the refusal is measured against: the field it requires depends
/// on the item type, and the summary's `DisplayName` is read back out of that same field.
#[tokio::test]
async fn an_item_detail_follows_the_schema_the_service_publishes() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let (plan_id, plan_arn_value) = plan_in(&emulator, "AWS", "schema plan", this_year).await;

    let schema = emulator
        .ok(
            "GetBusinessPlanItemSchema",
            &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id }),
        )
        .await;
    assert_eq!(
        schema["PlanArn"],
        json!(plan_arn_value),
        "the schema is answered for the plan it was asked about: {schema}"
    );
    assert_eq!(
        schema["Schema"]["$schema"],
        json!("http://json-schema.org/draft-07/schema#"),
        "the schema declares the draft the operation documents: {schema}"
    );
    let properties = schema["Schema"]["properties"]
        .as_object()
        .unwrap_or_else(|| panic!("the schema declares properties: {schema}"));
    assert!(
        properties.contains_key("MetricName") && properties.contains_key("Name"),
        "the schema declares the fields an item is named by: {schema}"
    );

    // Every modelled item type, each with the field the schema requires for it. The two
    // the model documents as migrated by AWS are the rows that must be refused.
    let cases: &[(&str, &str, bool)] = &[
        ("a goal", "GOAL", true),
        ("a key performance indicator", "KPI", true),
        ("an initiative", "INITIATIVE", true),
        ("an activity", "ACTIVITY", true),
        ("a migrated partnership goal", "PARTNERSHIP_GOAL", false),
        ("a migrated strategic goal", "STRATEGIC_GOAL", false),
    ];
    for (case, item_type, creatable) in cases {
        let display_name = format!("{item_type} display");
        let got = emulator
            .call(
                "CreateBusinessPlanItem",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "Type": item_type,
                    "Name": format!("{item_type} item"),
                    "Detail": detail_for(item_type, &display_name),
                }),
            )
            .await;
        if !*creatable {
            assert_error(case, got, 400, "ValidationException");
            continue;
        }
        let (status, created) = got;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the item to be created, got {status}: {created}"
        );
        let item_id = string(&created, "PlanItemId", case);
        assert!(
            has_id_shape(&item_id, "bpitem-"),
            "case {case:?}: expected an id matching ^bpitem-[A-Za-z0-9]{{13}}$, got {item_id:?}"
        );
        assert_eq!(
            string(&created, "Status", case),
            "NOT_STARTED",
            "case {case:?}: an item whose caller named no status has not been started: {created}"
        );
        assert!(
            created.get("CompletionStatus").is_none_or(Value::is_null),
            "case {case:?}: an item that is neither complete nor missed has no completion status: {created}"
        );

        let read = emulator
            .ok(
                "GetBusinessPlanItem",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "PlanItemId": &item_id,
                }),
            )
            .await;
        assert_eq!(
            read, created,
            "case {case:?}: GetBusinessPlanItem must report what the create returned"
        );

        let listed = emulator
            .ok(
                "ListBusinessPlanItems",
                &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id, "Type": item_type }),
            )
            .await;
        let summaries = listed["BusinessPlanItemSummaryList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no summary list: {listed}"));
        assert_eq!(
            summaries.len(),
            1,
            "case {case:?}: exactly the item of that type is listed: {listed}"
        );
        assert_eq!(
            string(&summaries[0], "DisplayName", case),
            display_name,
            "case {case:?}: the display name is read out of the item's Detail: {listed}"
        );
    }

    // Documents that do NOT follow the schema, over the forms the schema rules out.
    let violations: &[(&str, &str, Value)] = &[
        ("a goal without MetricName", "GOAL", json!({"Target": 1})),
        (
            "a goal whose MetricName is not a string",
            "GOAL",
            json!({"MetricName": 7}),
        ),
        (
            "a goal whose MetricName is empty",
            "GOAL",
            json!({"MetricName": ""}),
        ),
        (
            "an initiative carrying a goal's field",
            "INITIATIVE",
            json!({"MetricName": "Revenue"}),
        ),
        ("a Detail that is not an object", "KPI", json!("Revenue")),
        ("a Detail that is a list", "ACTIVITY", json!([1, 2])),
    ];
    for (case, item_type, detail) in violations {
        let got = emulator
            .call(
                "CreateBusinessPlanItem",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "Type": item_type,
                    "Name": format!("rejected {case}"),
                    "Detail": detail,
                }),
            )
            .await;
        assert_error(case, got, 400, "ValidationException");
    }
}

/// An item update changes only what it carries, replaces the lists it carries, derives
/// `CompletionStatus` from the status of a measured item, and records every changed
/// attribute — each changed `Detail` field under its own name — in the plan's history.
#[tokio::test]
async fn an_item_update_replaces_lists_and_is_recorded_in_the_history() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let (plan_id, _) = plan_in(&emulator, "AWS", "history plan", this_year).await;
    let goal = item_in(&emulator, "AWS", &plan_id, "GOAL", "revenue goal").await;
    let kpi = item_in(&emulator, "AWS", &plan_id, "KPI", "pipeline kpi").await;
    let initiative = item_in(&emulator, "AWS", &plan_id, "INITIATIVE", "launch").await;

    // A list the request carries REPLACES the stored one.
    let list_cases: &[(&str, Vec<&str>)] = &[
        ("one target", vec![goal.as_str()]),
        ("both targets", vec![goal.as_str(), kpi.as_str()]),
        ("the other target alone", vec![kpi.as_str()]),
        ("no target at all", vec![]),
    ];
    for (case, targets) in list_cases {
        let updated = emulator
            .ok(
                "UpdateBusinessPlanItem",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "PlanItemId": &initiative,
                    "Name": "launch",
                    "ContributesToItemIds": targets,
                }),
            )
            .await;
        assert_eq!(
            updated["ContributesToItemIds"],
            json!(targets),
            "case {case:?}: the list the request carried replaces the stored one: {updated}"
        );
    }

    // `ContributionToItemId` lists the items that contribute to the named one.
    emulator
        .ok(
            "UpdateBusinessPlanItem",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "PlanItemId": &initiative,
                "Name": "launch",
                "ContributesToItemIds": [&goal],
            }),
        )
        .await;
    let contributors = emulator
        .ok(
            "ListBusinessPlanItems",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "ContributionToItemId": &goal,
            }),
        )
        .await;
    let ids: Vec<String> = contributors["BusinessPlanItemSummaryList"]
        .as_array()
        .expect("a summary list")
        .iter()
        .map(|summary| string(summary, "PlanItemId", "contributors"))
        .collect();
    assert_eq!(
        ids,
        vec![initiative.clone()],
        "only the initiative contributes to the goal: {contributors}"
    );

    // `ContributionByItemId` asks the opposite question: the items the named one
    // contributes to.
    let targets = emulator
        .ok(
            "ListBusinessPlanItems",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "ContributionByItemId": &initiative,
            }),
        )
        .await;
    let ids: Vec<String> = targets["BusinessPlanItemSummaryList"]
        .as_array()
        .expect("a summary list")
        .iter()
        .map(|summary| string(summary, "PlanItemId", "targets"))
        .collect();
    assert_eq!(
        ids,
        vec![goal.clone()],
        "the initiative contributes to the goal alone: {targets}"
    );

    // Either contribution filter needs a `PlanIdentifier` and excludes the other, as both
    // members document.
    let refused: &[(&str, Value)] = &[
        (
            "ContributionToItemId with no plan",
            json!({ "Catalog": "AWS", "ContributionToItemId": &goal }),
        ),
        (
            "ContributionByItemId with no plan",
            json!({ "Catalog": "AWS", "ContributionByItemId": &initiative }),
        ),
        (
            "both contribution filters at once",
            json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "ContributionToItemId": &goal,
                "ContributionByItemId": &initiative,
            }),
        ),
    ];
    for (case, request) in refused {
        let got = emulator.call("ListBusinessPlanItems", request).await;
        assert_error(case, got, 400, "ValidationException");
    }

    // A contribution target has to be a measured item of the same plan.
    let bad_links: &[(&str, Value)] = &[
        ("an unheld item", json!(["bpitem-ZZZZZZZZZZZZZ"])),
        ("an unmeasured item", json!([initiative.clone()])),
        ("the item itself", json!([kpi.clone()])),
    ];
    for (case, targets) in bad_links {
        let got = emulator
            .call(
                "UpdateBusinessPlanItem",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "PlanItemId": &kpi,
                    "Name": "pipeline kpi",
                    "ContributesToItemIds": targets,
                }),
            )
            .await;
        assert_error(case, got, 400, "ValidationException");
    }

    // `CompletionStatus` is derived from the status a measured item's owner set.
    let completion_cases: &[(&str, &str, Option<&str>)] = &[
        ("on track", "ON_TRACK", None),
        ("at risk", "AT_RISK", None),
        ("completed", "COMPLETED", Some("COMPLETED")),
        ("missed", "MISSED", Some("DID_NOT_MEET")),
        ("dropped", "DROPPED", None),
    ];
    for (case, status, completion) in completion_cases {
        let updated = emulator
            .ok(
                "UpdateBusinessPlanItem",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "PlanItemId": &goal,
                    "Name": "revenue goal",
                    "Status": status,
                }),
            )
            .await;
        let actual = updated
            .get("CompletionStatus")
            .and_then(Value::as_str)
            .map(str::to_string);
        assert_eq!(
            actual.as_deref(),
            *completion,
            "case {case:?}: expected completion status {completion:?}, got {updated}"
        );
    }

    // An unmeasured item never carries one, whatever its status.
    let updated = emulator
        .ok(
            "UpdateBusinessPlanItem",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "PlanItemId": &initiative,
                "Name": "launch",
                "Status": "COMPLETED",
            }),
        )
        .await;
    assert!(
        updated.get("CompletionStatus").is_none_or(Value::is_null),
        "an initiative is not measured against a target, so it carries no completion status: {updated}"
    );

    // A changed `Detail` field is recorded under its own `Detail.<field>` name.
    emulator
        .ok(
            "UpdateBusinessPlanItem",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "PlanItemId": &goal,
                "Name": "revenue goal",
                "Detail": {"MetricName": "revenue goal", "Target": 2_000},
            }),
        )
        .await;
    let history = emulator
        .ok(
            "ListBusinessPlanHistory",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "Scope": "ITEM",
                "PlanItemId": &goal,
                "MaxResults": 100,
            }),
        )
        .await;
    let entries = history["Entries"].as_array().expect("history entries");
    assert!(
        entries
            .iter()
            .all(|entry| entry["PlanItemId"] == json!(goal) && entry["Scope"] == json!("ITEM")),
        "the filters narrow the history to the named item: {history}"
    );
    let recorded: BTreeSet<String> = entries
        .iter()
        .flat_map(|entry| {
            entry["Changes"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|change| string(&change, "AttributeName", "history"))
        })
        .collect();
    assert!(
        recorded.contains("Detail.Target"),
        "the changed Detail field is recorded under its own name, got {recorded:?}"
    );
    assert!(
        recorded.contains("Status"),
        "every attribute a call changed is recorded, got {recorded:?}"
    );
    assert!(
        !recorded.contains("Detail.MetricName"),
        "an UPDATE records only the attributes whose values changed, got {recorded:?}"
    );
}

/// An item is deleted only from a draft plan, and only once nothing links to it.
#[tokio::test]
async fn an_item_is_deleted_only_once_nothing_links_to_it() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let (plan_id, _) = plan_in(&emulator, "AWS", "delete plan", this_year).await;
    let goal = item_in(&emulator, "AWS", &plan_id, "GOAL", "goal").await;
    let initiative = item_in(&emulator, "AWS", &plan_id, "INITIATIVE", "initiative").await;
    let activity = emulator
        .ok(
            "CreateBusinessPlanItem",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "Type": "ACTIVITY",
                "Name": "activity",
                "ParentItemId": &initiative,
                "ContributesToItemIds": [&goal],
                "Detail": detail_for("ACTIVITY", "activity"),
            }),
        )
        .await;
    let activity = string(&activity, "PlanItemId", "activity");

    // Only an activity has a parent, and only an initiative can be one.
    let parent_cases: &[(&str, &str, &str)] = &[
        ("a goal cannot have a parent", "GOAL", initiative.as_str()),
        (
            "an activity's parent is an initiative",
            "ACTIVITY",
            goal.as_str(),
        ),
        (
            "an activity's parent must exist",
            "ACTIVITY",
            "bpitem-ZZZZZZZZZZZZZ",
        ),
    ];
    for (case, item_type, parent) in parent_cases {
        let got = emulator
            .call(
                "CreateBusinessPlanItem",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "Type": item_type,
                    "Name": format!("rejected {case}"),
                    "ParentItemId": parent,
                    "Detail": detail_for(item_type, "rejected"),
                }),
            )
            .await;
        assert_error(case, got, 400, "ValidationException");
    }

    // The initiative parents the activity, and the goal is contributed to by it.
    for (case, blocked) in [
        ("the parent of an activity", &initiative),
        ("the target of a contribution", &goal),
    ] {
        let got = emulator
            .call(
                "DeleteBusinessPlanItem",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "PlanItemId": blocked,
                }),
            )
            .await;
        assert_error(case, got, 409, "ConflictException");
    }

    // The activity itself has nothing pointing at it, so it goes.
    emulator
        .ok(
            "DeleteBusinessPlanItem",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "PlanItemId": &activity,
            }),
        )
        .await;
    let got = emulator
        .call(
            "GetBusinessPlanItem",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "PlanItemId": &activity,
            }),
        )
        .await;
    assert_error("a deleted item", got, 400, "ResourceNotFoundException");

    // Now nothing links to either of the others.
    for remaining in [&initiative, &goal] {
        emulator
            .ok(
                "DeleteBusinessPlanItem",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "PlanItemId": remaining,
                }),
            )
            .await;
    }
    let listed = emulator
        .ok(
            "ListBusinessPlanItems",
            &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id }),
        )
        .await;
    assert_eq!(
        listed["BusinessPlanItemSummaryList"],
        json!([]),
        "the plan holds no items once each was deleted: {listed}"
    );
}

/// An association is stored once per pair, keeps the instant of the first link, needs the
/// resource to live in the plan's own catalog, and holds the item until it is removed.
#[tokio::test]
async fn an_association_is_stored_once_per_pair() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let (plan_id, _) = plan_in(&emulator, "Sandbox", "association plan", this_year).await;
    let item = item_in(&emulator, "Sandbox", &plan_id, "GOAL", "goal").await;

    // The resource forms `AssociationResourceIdentifier` admits: an opportunity and a
    // campaign (source:
    // `smithy_query(query="operation",operation="AssociateBusinessPlan")`).
    let resources: &[(&str, String)] = &[
        (
            "an opportunity",
            association_arn("Sandbox", "opportunity/O1234567890"),
        ),
        (
            "a campaign",
            association_arn("Sandbox", "campaign/spring-launch"),
        ),
    ];
    for (case, resource) in resources {
        emulator
            .ok(
                "AssociateBusinessPlan",
                &json!({
                    "Catalog": "Sandbox",
                    "PlanIdentifier": &plan_id,
                    "PlanItemId": &item,
                    "AssociationResourceIdentifier": resource,
                }),
            )
            .await;
        let listed = emulator
            .ok(
                "ListBusinessPlanAssociations",
                &json!({
                    "Catalog": "Sandbox",
                    "AssociationResourceIdentifier": resource,
                }),
            )
            .await;
        let associations = listed["Associations"].as_array().expect("associations");
        assert_eq!(
            associations.len(),
            1,
            "case {case:?}: exactly the stored link is listed: {listed}"
        );
        let first_instant = epoch_secs(&associations[0], "AssociatedAt", case);

        // Linking the same pair again succeeds and changes nothing.
        emulator
            .ok(
                "AssociateBusinessPlan",
                &json!({
                    "Catalog": "Sandbox",
                    "PlanIdentifier": &plan_id,
                    "PlanItemId": &item,
                    "AssociationResourceIdentifier": resource,
                }),
            )
            .await;
        let relisted = emulator
            .ok(
                "ListBusinessPlanAssociations",
                &json!({
                    "Catalog": "Sandbox",
                    "AssociationResourceIdentifier": resource,
                }),
            )
            .await;
        let associations = relisted["Associations"].as_array().expect("associations");
        assert_eq!(
            associations.len(),
            1,
            "case {case:?}: a second link of the same pair stores nothing new: {relisted}"
        );
        assert_eq!(
            epoch_secs(&associations[0], "AssociatedAt", case),
            first_instant,
            "case {case:?}: the association keeps the instant of the first link: {relisted}"
        );
    }

    // The item cannot be deleted while it is associated.
    let got = emulator
        .call(
            "DeleteBusinessPlanItem",
            &json!({
                "Catalog": "Sandbox",
                "PlanIdentifier": &plan_id,
                "PlanItemId": &item,
            }),
        )
        .await;
    assert_error("an associated item", got, 409, "ConflictException");

    // A resource of another catalog cannot be linked to this plan.
    let got = emulator
        .call(
            "AssociateBusinessPlan",
            &json!({
                "Catalog": "Sandbox",
                "PlanIdentifier": &plan_id,
                "PlanItemId": &item,
                "AssociationResourceIdentifier": association_arn("AWS", "opportunity/O9"),
            }),
        )
        .await;
    assert_error(
        "a resource of another catalog",
        got,
        400,
        "ValidationException",
    );

    // Removing each link empties the listing; removing a link twice still succeeds.
    for (_, resource) in resources {
        for _ in 0..2 {
            emulator
                .ok(
                    "DisassociateBusinessPlan",
                    &json!({
                        "Catalog": "Sandbox",
                        "PlanIdentifier": &plan_id,
                        "PlanItemId": &item,
                        "AssociationResourceIdentifier": resource,
                    }),
                )
                .await;
        }
    }
    let listed = emulator
        .ok(
            "ListBusinessPlanAssociations",
            &json!({ "Catalog": "Sandbox", "PlanIdentifier": &plan_id }),
        )
        .await;
    assert_eq!(
        listed["Associations"],
        json!([]),
        "every link was removed: {listed}"
    );
}

/// The settings of a catalog default to AWS making no change, and a put is what changes
/// them — per catalog, and only when the request carries a setting.
#[tokio::test]
async fn settings_default_to_no_engagement_until_a_put_changes_them() {
    let emulator = Emulator::new();
    let cases: &[(&str, &str)] = &[
        ("production", "AWS"),
        ("sandbox", "Sandbox"),
        ("another catalog", "Other-Catalog"),
    ];
    for (case, catalog) in cases {
        let read = emulator
            .ok("GetBusinessPlanSettings", &json!({ "Catalog": catalog }))
            .await;
        assert_eq!(
            read["AllowAwsEngagement"],
            json!("DISABLED"),
            "case {case:?}: a catalog nobody configured allows no AWS change: {read}"
        );
        assert!(
            read.get("UpdatedAt").is_none_or(Value::is_null),
            "case {case:?}: no call has updated it, so it carries no UpdatedAt: {read}"
        );
    }

    for (case, setting) in [
        ("enabling", "ENABLED"),
        ("disabling again", "DISABLED"),
        ("enabling once more", "ENABLED"),
    ] {
        let put = emulator
            .ok(
                "PutBusinessPlanSettings",
                &json!({ "Catalog": "AWS", "AllowAwsEngagement": setting }),
            )
            .await;
        assert_eq!(
            put["AllowAwsEngagement"],
            json!(setting),
            "case {case:?}: the put answers with the setting it stored: {put}"
        );
        let read = emulator
            .ok("GetBusinessPlanSettings", &json!({ "Catalog": "AWS" }))
            .await;
        assert_eq!(
            read, put,
            "case {case:?}: the read reports what the put stored"
        );
        assert!(
            read.get("UpdatedAt").is_some_and(|value| !value.is_null()),
            "case {case:?}: a configured catalog carries the instant of the put: {read}"
        );
    }

    // One catalog's setting is not another's.
    let other = emulator
        .ok("GetBusinessPlanSettings", &json!({ "Catalog": "Sandbox" }))
        .await;
    assert_eq!(
        other["AllowAwsEngagement"],
        json!("DISABLED"),
        "a put in one catalog does not configure another: {other}"
    );

    // A put that repeats the stored setting changes nothing, so the catalog keeps the
    // instant of the earlier change.
    let before = emulator
        .ok("GetBusinessPlanSettings", &json!({ "Catalog": "AWS" }))
        .await;
    let repeated = emulator
        .ok(
            "PutBusinessPlanSettings",
            &json!({ "Catalog": "AWS", "AllowAwsEngagement": "ENABLED" }),
        )
        .await;
    assert_eq!(
        repeated, before,
        "a put of the setting already stored reports the earlier change, not a new one"
    );

    // A put that carries no setting asks for no change.
    let unchanged = emulator
        .ok("PutBusinessPlanSettings", &json!({ "Catalog": "Sandbox" }))
        .await;
    assert_eq!(
        unchanged, other,
        "a put with no AllowAwsEngagement leaves the settings as they were"
    );
}

/// Submitting a plan opens exactly one task and puts the plan under review; withdrawing
/// it returns the plan to `DRAFT`; and the review the clock owes approves the plan, which
/// the test waits for by looking again until it holds.
#[tokio::test]
async fn a_submission_opens_one_task_and_the_review_is_owed_by_the_clock() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    // The plan ends next year, so an approved plan stays ACTIVE rather than also falling
    // due for completion while this test runs.
    let (plan_id, _) = plan_in(&emulator, "AWS", "submitted plan", this_year + 1).await;

    // A plan with no items carries none of the content its item schema requires.
    let got = emulator
        .call(
            "StartBusinessPlanSubmissionTask",
            &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id }),
        )
        .await;
    assert_error("a plan with no items", got, 400, "ValidationException");

    item_in(&emulator, "AWS", &plan_id, "GOAL", "goal").await;
    let submitted = emulator
        .ok(
            "StartBusinessPlanSubmissionTask",
            &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id }),
        )
        .await;
    let task_id = string(&submitted, "TaskId", "submission");
    assert!(
        has_id_shape(&task_id, "bptask-"),
        "expected a task id matching ^bptask-[A-Za-z0-9]{{13}}$, got {task_id:?}"
    );
    assert_eq!(
        string(&submitted, "Status", "submission"),
        TASK_IN_PROGRESS,
        "a submission that has just been made is still in progress: {submitted}"
    );
    assert_eq!(
        stored_plan_status(&emulator, "AWS", &plan_id),
        PLAN_IN_REVIEW,
        "submitting a plan puts it under review"
    );

    // Withdrawing the submission returns the plan to DRAFT, and only a task that is
    // still in progress can be withdrawn.
    let cancelled = emulator
        .ok(
            "CancelBusinessPlanSubmissionTask",
            &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id, "TaskId": &task_id }),
        )
        .await;
    assert_eq!(
        string(&cancelled, "Status", "withdrawal"),
        "CANCELED",
        "withdrawing a submission cancels its task: {cancelled}"
    );
    assert_eq!(
        stored_plan_status(&emulator, "AWS", &plan_id),
        "DRAFT",
        "withdrawing a submission returns the plan to DRAFT"
    );
    let got = emulator
        .call(
            "CancelBusinessPlanSubmissionTask",
            &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id, "TaskId": &task_id }),
        )
        .await;
    assert_error(
        "a task that is already finished",
        got,
        409,
        "ConflictException",
    );

    // Submit again and wait for the review the clock owes, by looking again until the
    // task has left IN_PROGRESS.
    let resubmitted = emulator
        .ok(
            "StartBusinessPlanSubmissionTask",
            &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id }),
        )
        .await;
    let second_task = string(&resubmitted, "TaskId", "resubmission");
    assert_ne!(
        second_task, task_id,
        "each submission is its own task: {resubmitted}"
    );
    let got = emulator
        .call(
            "StartBusinessPlanSubmissionTask",
            &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id }),
        )
        .await;
    assert_error(
        "a plan that already has an open task",
        got,
        409,
        "ConflictException",
    );

    let deadline = SystemTime::now() + TRANSITION_DEADLINE;
    let reviewed = loop {
        let read = emulator
            .ok(
                "GetBusinessPlanSubmissionTask",
                &json!({
                    "Catalog": "AWS",
                    "PlanIdentifier": &plan_id,
                    "TaskId": &second_task,
                }),
            )
            .await;
        if string(&read, "Status", "review") != TASK_IN_PROGRESS {
            break read;
        }
        assert!(
            SystemTime::now() < deadline,
            "the review the clock owes never fell due: {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;    };
    assert_eq!(
        string(&reviewed, "Status", "review"),
        TASK_SUCCEEDED,
        "AWS approved the plan, so its submission task succeeded: {reviewed}"
    );
    assert!(
        reviewed.get("EndedAt").is_some_and(|value| !value.is_null()),
        "a task that finished reports when it did: {reviewed}"
    );
    let plan = emulator
        .ok(
            "GetBusinessPlan",
            &json!({ "Catalog": "AWS", "Identifier": &plan_id }),
        )
        .await;
    assert_eq!(
        string(&plan, "Status", "review"),
        PLAN_ACTIVE,
        "an approved plan is ACTIVE: {plan}"
    );

    // Both submissions are listed, newest first.
    let listed = emulator
        .ok(
            "ListBusinessPlanSubmissionTasks",
            &json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id }),
        )
        .await;
    let ids: Vec<String> = listed["Tasks"]
        .as_array()
        .expect("a task list")
        .iter()
        .map(|task| string(task, "TaskId", "listing"))
        .collect();
    assert_eq!(
        ids,
        vec![second_task.clone(), task_id.clone()],
        "every submission is listed, newest first: {listed}"
    );

    // The approval is recorded in the history as a change AWS made.
    let history = emulator
        .ok(
            "ListBusinessPlanHistory",
            &json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "Scope": "PLAN",
                "MaxResults": 100,
            }),
        )
        .await;
    let actors: BTreeSet<String> = history["Entries"]
        .as_array()
        .expect("history entries")
        .iter()
        .map(|entry| string(entry, "ChangedBy", "history"))
        .collect();
    assert!(
        actors.contains(HISTORY_ACTOR_AWS) && actors.contains("PARTNER"),
        "the history distinguishes the caller's changes from AWS's, got {actors:?}"
    );
}

/// A page is bounded by `MaxResults`, walking the pages visits every plan exactly once,
/// and a token this operation did not issue is refused.
#[tokio::test]
async fn pagination_walks_every_plan_exactly_once() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let mut expected = BTreeSet::new();
    for index in 0..7 {
        let (id, _) = plan_in(&emulator, "AWS", &format!("plan {index}"), this_year).await;
        expected.insert(id);
    }

    for page_size in [1, 2, 3, 7, 100] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({ "Catalog": "AWS", "MaxResults": page_size });
            if let Some(token) = &token {
                request["NextToken"] = json!(token);
            }
            let listed = emulator.ok("ListBusinessPlans", &request).await;
            let summaries = listed["BusinessPlanSummaryList"]
                .as_array()
                .expect("a summary list")
                .clone();
            assert!(
                summaries.len() <= page_size,
                "case {page_size}: a page carries at most MaxResults entries: {listed}"
            );
            for summary in &summaries {
                seen.push(string(summary, "Id", "pagination"));
            }
            token = listed
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        let distinct: BTreeSet<String> = seen.iter().cloned().collect();
        assert_eq!(
            distinct.len(),
            seen.len(),
            "case {page_size}: no plan is served twice, got {seen:?}"
        );
        assert_eq!(
            distinct, expected,
            "case {page_size}: walking the pages visits every plan"
        );
    }

    for (case, token) in [
        ("a token nothing issued", "not-a-token"),
        ("a token with this service's prefix but no key", "v1:zz"),
    ] {
        let got = emulator
            .call(
                "ListBusinessPlans",
                &json!({ "Catalog": "AWS", "NextToken": token }),
            )
            .await;
        assert_error(case, got, 400, "ValidationException");
    }
}

/// A page the caller sized nothing for holds at most the documented default, and the rest
/// follow behind a `NextToken`.
#[tokio::test]
async fn a_page_with_no_max_results_holds_the_documented_default() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    for index in 0..=DEFAULT_PAGE_SIZE {
        plan_in(&emulator, "AWS", &format!("plan {index}"), this_year).await;
    }

    let first = emulator
        .ok("ListBusinessPlans", &json!({ "Catalog": "AWS" }))
        .await;
    assert_eq!(
        first["BusinessPlanSummaryList"]
            .as_array()
            .expect("a summary list")
            .len(),
        DEFAULT_PAGE_SIZE,
        "a page with no MaxResults holds the documented default: {first}"
    );
    let token = first
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("more plans remain, so a NextToken follows: {first}"))
        .to_string();
    let second = emulator
        .ok(
            "ListBusinessPlans",
            &json!({ "Catalog": "AWS", "NextToken": token }),
        )
        .await;
    assert_eq!(
        second["BusinessPlanSummaryList"]
            .as_array()
            .expect("a summary list")
            .len(),
        1,
        "the remaining plan follows on the next page: {second}"
    );
    assert!(
        second.get("NextToken").is_none_or(Value::is_null),
        "no plan remains, so no NextToken follows: {second}"
    );
}

/// Each `ListBusinessPlans` filter matches as its own member documents: `Name` matches any
/// plan whose name CONTAINS the text, case insensitively, while a status and a location
/// match exactly, `EndedAfter` is inclusive and `EndedBefore` is exclusive.
#[tokio::test]
async fn the_plan_filters_match_as_their_members_document() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());

    // Three names chosen so a substring can match one, two, or none of them, and so the
    // case of the stored name differs from the case of the query.
    let northern = emulator
        .ok(
            "CreateBusinessPlan",
            &create_plan("AWS", "Northern Expansion", "CA", this_year),
        )
        .await;
    let southern = emulator
        .ok(
            "CreateBusinessPlan",
            &create_plan("AWS", "Southern Expansion", "BR", this_year + 1),
        )
        .await;
    let retreat = emulator
        .ok(
            "CreateBusinessPlan",
            &create_plan("AWS", "northern retreat", "CA", this_year + 1),
        )
        .await;
    let northern = string(&northern, "Id", "northern");
    let southern = string(&southern, "Id", "southern");
    let retreat = string(&retreat, "Id", "retreat");

    let name_cases: &[(&str, &str, &[&str])] = &[
        ("the full name", "Northern Expansion", &[&northern]),
        (
            "a substring two plans share",
            "Expansion",
            &[&northern, &southern],
        ),
        (
            "a differently cased substring",
            "NORTHERN",
            &[&northern, &retreat],
        ),
        ("a lower-cased full name", "northern expansion", &[&northern]),
        ("a one-character substring", "x", &[&northern, &southern]),
        ("text no plan carries", "Eastern", &[]),
    ];
    for (case, text, expected) in name_cases {
        let listed = emulator
            .ok(
                "ListBusinessPlans",
                &json!({ "Catalog": "AWS", "Name": text }),
            )
            .await;
        let got: BTreeSet<String> = listed["BusinessPlanSummaryList"]
            .as_array()
            .expect("a summary list")
            .iter()
            .map(|summary| string(summary, "Id", case))
            .collect();
        let want: BTreeSet<String> = expected.iter().map(|id| (*id).to_string()).collect();
        assert_eq!(
            got, want,
            "case {case:?}: expected the plans whose name contains {text:?}, got {listed}"
        );
    }

    // A location matches exactly, so a region does not match a country inside it.
    let location_cases: &[(&str, &str, &[&str])] = &[
        ("the country two plans carry", "CA", &[&northern, &retreat]),
        ("the country one plan carries", "BR", &[&southern]),
        ("a region no plan carries", "NORTH_AMERICA", &[]),
    ];
    for (case, location, expected) in location_cases {
        let listed = emulator
            .ok(
                "ListBusinessPlans",
                &json!({ "Catalog": "AWS", "Location": location }),
            )
            .await;
        let got: BTreeSet<String> = listed["BusinessPlanSummaryList"]
            .as_array()
            .expect("a summary list")
            .iter()
            .map(|summary| string(summary, "Id", case))
            .collect();
        let want: BTreeSet<String> = expected.iter().map(|id| (*id).to_string()).collect();
        assert_eq!(
            got, want,
            "case {case:?}: expected the plans in location {location}, got {listed}"
        );
    }

    // `EndedAfter` is "on or after", `EndedBefore` is "before", so the plan's own end date
    // is included by one bound and excluded by the other.
    let this_years_end = mid_year_secs(this_year);
    let range_cases: &[(&str, &str, i64, &[&str])] = &[
        (
            "EndedAfter on the plan's own end date",
            "EndedAfter",
            this_years_end,
            &[&northern, &southern, &retreat],
        ),
        (
            "EndedAfter one second past it",
            "EndedAfter",
            this_years_end + 1,
            &[&southern, &retreat],
        ),
        (
            "EndedBefore on the plan's own end date",
            "EndedBefore",
            this_years_end,
            &[],
        ),
        (
            "EndedBefore one second past it",
            "EndedBefore",
            this_years_end + 1,
            &[&northern],
        ),
    ];
    for (case, member, instant, expected) in range_cases {
        let listed = emulator
            .ok(
                "ListBusinessPlans",
                &json!({ "Catalog": "AWS", *member: instant }),
            )
            .await;
        let got: BTreeSet<String> = listed["BusinessPlanSummaryList"]
            .as_array()
            .expect("a summary list")
            .iter()
            .map(|summary| string(summary, "Id", case))
            .collect();
        let want: BTreeSet<String> = expected.iter().map(|id| (*id).to_string()).collect();
        assert_eq!(
            got, want,
            "case {case:?}: expected the plans {member} {instant} selects, got {listed}"
        );
    }
}

/// `Scope: PLAN` narrows the history to the plan's own changes, so neither of the filters
/// that ask about an item can be combined with it, as that member documents.
#[tokio::test]
async fn the_history_scope_filter_excludes_the_item_filters() {
    let emulator = Emulator::new();
    let this_year = year_of(SystemTime::now());
    let (plan_id, _) = plan_in(&emulator, "AWS", "scope plan", this_year).await;
    let item = item_in(&emulator, "AWS", &plan_id, "GOAL", "goal").await;

    let refused: &[(&str, Value)] = &[
        (
            "Scope PLAN with PlanItemId",
            json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "Scope": "PLAN",
                "PlanItemId": &item,
            }),
        ),
        (
            "Scope PLAN with Type",
            json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "Scope": "PLAN",
                "Type": "GOAL",
            }),
        ),
    ];
    for (case, request) in refused {
        let got = emulator.call("ListBusinessPlanHistory", request).await;
        assert_error(case, got, 400, "ValidationException");
    }

    // The same filters are accepted with the scope that does ask about items, and with no
    // scope at all.
    let accepted: &[(&str, Value)] = &[
        (
            "Scope ITEM with PlanItemId",
            json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "Scope": "ITEM",
                "PlanItemId": &item,
            }),
        ),
        (
            "Scope ITEM with Type",
            json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "Scope": "ITEM",
                "Type": "GOAL",
            }),
        ),
        (
            "PlanItemId with no scope",
            json!({
                "Catalog": "AWS",
                "PlanIdentifier": &plan_id,
                "PlanItemId": &item,
            }),
        ),
        (
            "Scope PLAN alone",
            json!({ "Catalog": "AWS", "PlanIdentifier": &plan_id, "Scope": "PLAN" }),
        ),
    ];
    for (case, request) in accepted {
        let listed = emulator.ok("ListBusinessPlanHistory", request).await;
        let entries = listed["Entries"].as_array().expect("history entries");
        assert!(
            !entries.is_empty(),
            "case {case:?}: the plan's history carries a matching entry: {listed}"
        );
    }
}
