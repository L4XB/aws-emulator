// SPDX-License-Identifier: CC0-1.0

//! What this service ACCEPTS for an input member, and what one refusal reports,
//! driven end-to-end over the wire (`awsJson1_0`) through the same
//! multi-service router the emulator boots.
//!
//! Two rules, both about the set of requests that get served rather than about
//! the wording of one refusal:
//!
//! 1. **A member is judged against the set of values the SERVICE accepts for it,
//!    which can be wider than the published enum, and the refusal of a value
//!    outside that set advertises the set actually applied.**
//!    `Filter.resourceTypes` targets the model's `ResourceType`
//!    (`smithy_query(query="shape", shape="ResourceType,ResourceTypeList")`
//!    gives twenty-five values and `@length` 1..100), while the service takes
//!    thirty-two on the wire
//!    (`cost_optimization_hub::state::RESOURCE_TYPE_WIRE_VALUES`) — so a client
//!    narrowing by one of the seven beyond the published enum is served, and one
//!    reading the advertised set is offered every value the service takes. The
//!    member's own length bound still holds: widening the value set is not
//!    dropping the rest of the member's rules.
//!
//! 2. **One refusal reports EVERY member a request is invalid in**, whether the
//!    rule that rejects it is one the generated schema carries or one kept off
//!    it — a member's own `@range` overriding the range of the shape it targets,
//!    or the wider value set above. A client that corrects every member the
//!    refusal names gets its next request served, rather than refused again for
//!    a member it was never told about.
//!
//! Each rule is asserted over a table spanning the class it generalises over:
//! rule 1 over every value of the accepted set through both operations that take
//! a filter, several spellings outside it, and each published bound of the
//! member's length plus one past it; rule 2 over both bounds of the page size,
//! paired with a violation of each constraint class the schema does carry, and
//! over requests invalid in two and three members at once.

use serde_json::{json, Value};
use service_com_amazonaws_costoptimizationhub_costoptimizationhubservice as cost_optimization_hub;

use crate::cost_optimization_hub::{
    call, compute_optimizer_opted_in_router, enrolled_router, error_code, fields, monthly_period,
    ok, router, FIELD_VALIDATION_FAILED,
};

/// The `ResourceType` values the service accepts on the wire — read from the
/// service rather than copied here, so the table cannot drift from the set a
/// request is judged against.
use cost_optimization_hub::state::RESOURCE_TYPE_WIRE_VALUES;

/// The `ResourceType` values the PUBLISHED model declares, as the generated
/// catalogue holds them: the wire set has to hold every one of them, because a
/// wider accepted set is a superset and not a replacement.
use cost_optimization_hub::ops::types::shared_types::RESOURCE_TYPE_VALUES;

/// The member a refusal of a resource-type filter is attributed to: the member
/// holding the values, which is what a caller has to change.
const RESOURCE_TYPES: &str = "resourceTypes";

/// The values a `fields` entry's clause lists, for a clause stating an enum
/// value set at an ELEMENT of the named member — the form the entry takes when
/// it is an element of the list that failed, so the requirement is bracketed as
/// what the holding member must satisfy.
///
/// The SET is what this suite asserts; the ORDER the values are listed in is a
/// property of the enumerated type and is pinned, against this service's
/// recorded listing, by the unit tests of `crate::service::value_sets`.
fn advertised_element_value_set(message: &str) -> Option<Vec<String>> {
    let listed = message
        .strip_prefix("Member must satisfy constraint: [Member must satisfy enum value set: [")?
        .strip_suffix("]]")?;
    let mut values: Vec<String> = listed.split(", ").map(str::to_string).collect();
    values.sort();
    Some(values)
}

/// The accepted set as such a clause must advertise it.
fn accepted_value_set() -> Vec<String> {
    let mut values: Vec<String> = RESOURCE_TYPE_WIRE_VALUES
        .iter()
        .map(|value| (*value).to_string())
        .collect();
    values.sort();
    values
}

/// The two operations that narrow by a `Filter`, each with the rest of a
/// well-formed request for it: the member is one shape both read, so a rule
/// about it holds through either.
fn filtering_operations() -> [(&'static str, Value); 2] {
    [
        ("ListRecommendations", json!({})),
        (
            "ListRecommendationSummaries",
            json!({"groupBy": "ResourceType"}),
        ),
    ]
}

/// One request for `operation`, narrowed by the given resource types.
fn narrowed_by(base: &Value, resource_types: &Value) -> Value {
    let mut request = base.clone();
    request["filter"] = json!({"resourceTypes": resource_types});
    request
}

/// Rule 1 — every value of the accepted set is served, including the seven the
/// published enum does not list, and the rows an answer carries are the ones the
/// narrowing selected.
#[tokio::test]
async fn every_resource_type_the_service_accepts_narrows_a_read() {
    // An account holding a catalog, so a narrowing has rows to select from.
    let router = enrolled_router().await;

    // The wire set is the published set plus the values the service takes ahead
    // of the model: a published value is still accepted.
    for published in RESOURCE_TYPE_VALUES {
        assert!(
            RESOURCE_TYPE_WIRE_VALUES.contains(published),
            "case {published:?}: expected the wire set to hold every published value, \
             got {RESOURCE_TYPE_WIRE_VALUES:?}"
        );
    }

    for (operation, base) in filtering_operations() {
        for resource_type in RESOURCE_TYPE_WIRE_VALUES {
            let case = format!("{operation} narrowed by {resource_type:?}");
            let request = narrowed_by(&base, &json!([resource_type]));
            let (status, payload) = call(&router, operation, &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {payload}"
            );
            assert!(
                payload["fields"].is_null(),
                "case {case:?}: an accepted value carries no field list, got {payload}"
            );
            // Every row the read answers is one the narrowing selected, so the
            // widened set narrows rather than merely being tolerated. A
            // recommendation names its type; a summary names the group it was
            // grouped into, which for this grouping is that same type.
            let rows = payload["items"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected a list of rows in {payload}"));
            for row in rows {
                let held = row["currentResourceType"]
                    .as_str()
                    .or_else(|| row["group"].as_str());
                assert_eq!(
                    held,
                    Some(*resource_type),
                    "case {case:?}: expected only rows of the narrowed type, got {row}"
                );
            }
        }

        // Several values at once, drawn from both halves of the set.
        let case = format!("{operation} narrowed by a published and a wire-only type");
        let request = narrowed_by(&base, &json!(["Ec2Instance", "EMRCluster", "NetworkELB"]));
        let (status, payload) = call(&router, operation, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {payload}"
        );
    }
}

/// Rule 1 — a value outside the accepted set is refused with one `fields` entry
/// naming the member that holds it and advertising the whole accepted set.
#[tokio::test]
async fn a_resource_type_outside_the_accepted_set_is_refused_advertising_it() {
    let router = router();

    // Another spelling of an accepted value, a value of a DIFFERENT enum of this
    // service, the empty string, one with trailing space, one that merely
    // contains an accepted value, and a published value's plural.
    let outside: [&str; 7] = [
        "EMRcluster",
        "emrcluster",
        "Active",
        "",
        "Ec2Instance ",
        "EMRCluster,MSKCluster",
        "Ec2Instances",
    ];

    for (operation, base) in filtering_operations() {
        for value in outside {
            let case = format!("{operation} narrowed by {value:?}");
            // The offending value is the SECOND of two, so the refusal is about
            // the value and not about the position it was sent in.
            let request = narrowed_by(&base, &json!(["Ec2Instance", value]));
            let (status, payload) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {payload}"
            );
            let code = error_code(&payload);
            assert_eq!(
                code, "ValidationException",
                "case {case:?}: expected a ValidationException, got {code:?} in {payload}"
            );
            assert_eq!(
                payload["reason"].as_str(),
                Some(FIELD_VALIDATION_FAILED),
                "case {case:?}: expected reason {FIELD_VALIDATION_FAILED:?}, got {payload}"
            );
            let entries = fields(&payload);
            let [(field_name, message)] = entries.as_slice() else {
                panic!("case {case:?}: expected exactly one field entry, got {entries:?}");
            };
            assert_eq!(
                field_name, RESOURCE_TYPES,
                "case {case:?}: expected the entry to name {RESOURCE_TYPES:?}, got {entries:?}"
            );
            assert_eq!(
                advertised_element_value_set(message),
                Some(accepted_value_set()),
                "case {case:?}: expected the accepted set advertised, got {message:?}"
            );
        }
    }
}

/// Rule 1 — keeping the member off the schema's constraint walk does not drop
/// the rest of its rules: each published bound of its length is served and one
/// past each is refused, stating that bound.
#[tokio::test]
async fn the_resource_type_filter_keeps_the_length_its_member_declares() {
    let served = enrolled_router().await;
    let refused = router();

    // The published bounds of the member's `@length` (min 1, max 100), built
    // from accepted values so the length is the only rule under test.
    let at_minimum: Vec<&str> = RESOURCE_TYPE_WIRE_VALUES[..1].to_vec();
    let at_maximum: Vec<&str> = (0..100)
        .map(|n| RESOURCE_TYPE_WIRE_VALUES[n % RESOURCE_TYPE_WIRE_VALUES.len()])
        .collect();
    let past_maximum: Vec<&str> = (0..101)
        .map(|n| RESOURCE_TYPE_WIRE_VALUES[n % RESOURCE_TYPE_WIRE_VALUES.len()])
        .collect();

    for (operation, base) in filtering_operations() {
        for (case, values) in [
            ("at its minimum length", &at_minimum),
            ("at its maximum length", &at_maximum),
        ] {
            let case = format!("{operation} {case}");
            let request = narrowed_by(&base, &json!(values));
            let (status, payload) = call(&served, operation, &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {payload}"
            );
        }

        // (case, the values sent, the clause the entry must state)
        let bounds: [(&str, Vec<&str>, &str); 2] = [
            (
                "no values at all",
                Vec::new(),
                "Member must have length greater than or equal to 1",
            ),
            (
                "one value past its maximum length",
                past_maximum.clone(),
                "Member must have length less than or equal to 100",
            ),
        ];
        for (case, values, clause) in bounds {
            let case = format!("{operation} with {case}");
            let request = narrowed_by(&base, &json!(values));
            let (status, payload) = call(&refused, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {payload}"
            );
            assert_eq!(
                fields(&payload),
                vec![(RESOURCE_TYPES.to_string(), clause.to_string())],
                "case {case:?}: expected one entry stating {clause:?}, got {payload}"
            );
        }

        // Both rules broken at once: the member states each requirement it
        // failed, the element's ahead of the list's own, exactly as a member
        // the walk judges does.
        let case = format!("{operation} too long and holding a value outside the set");
        let mut both = past_maximum.clone();
        both[17] = "NotAResourceType";
        let (status, payload) = call(&refused, operation, &narrowed_by(&base, &json!(both))).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        let entries = fields(&payload);
        let [(field_name, message)] = entries.as_slice() else {
            panic!("case {case:?}: expected exactly one field entry, got {entries:?}");
        };
        assert_eq!(
            field_name, RESOURCE_TYPES,
            "case {case:?}: expected the entry to name {RESOURCE_TYPES:?}, got {entries:?}"
        );
        assert!(
            message.starts_with("Member must satisfy constraint: [Member must satisfy enum value set: [")
                && message.ends_with("], Member must have length less than or equal to 100]"),
            "case {case:?}: expected the value set ahead of the length bound, got {message:?}"
        );
    }
}

/// One row of the multi-member table: the case, the operation, the request, and
/// the members the answer must name, in the order it must name them.
type RefusalCase<'a> = (&'a str, &'a str, Value, Vec<&'a str>);

/// The bound the page size of these reads states, from the `@range` their own
/// `maxResults` members declare
/// (`smithy_query(query="operation", operation="ListEfficiencyMetrics")`: min 0,
/// max 1000) — the rule the generated schema does not carry, because the shape
/// those members target is bounded more narrowly.
const PAGE_SIZE_MAXIMUM: &str = "Member must have value less than or equal to 1000";
const PAGE_SIZE_MINIMUM: &str = "Member must have value greater than or equal to 0";

/// Rule 2 — a request invalid in a member the schema carries the rule for AND in
/// one it does not is refused once, naming both.
#[tokio::test]
async fn one_refusal_names_every_invalid_member_of_the_request() {
    let router = router();
    // The period is not what these cases are about; the time-series read needs
    // one it can report over before it would reach anything else.
    let (start, end) = monthly_period(1, 1);
    let time_period = json!({"start": start, "end": end});

    // The order the entries come out in is the shared member table's
    // (`crate::refusal_list_order` owns that rule), which is neither "the
    // schema's findings first" nor the model's declaration order: `regions`
    // sits ahead of `maxResults` in that table and `implementationEfforts`
    // behind it, so these rows pin that the member kept off the schema takes its
    // place among the others rather than being appended.
    let cases: Vec<RefusalCase> = vec![
        (
            "a page size past its bound and a granularity outside its enum",
            "ListEfficiencyMetrics",
            json!({
                "granularity": "Hourly",
                "timePeriod": time_period.clone(),
                "maxResults": 1001,
            }),
            vec!["maxResults", "granularity"],
        ),
        (
            "a page size below its bound and a granularity outside its enum",
            "ListEfficiencyMetrics",
            json!({
                "granularity": "Yearly",
                "timePeriod": time_period.clone(),
                "maxResults": -1,
            }),
            vec!["maxResults", "granularity"],
        ),
        (
            "a page size past its bound and an element outside its enum",
            "ListRecommendations",
            json!({
                "filter": {"implementationEfforts": ["Gigantic"]},
                "maxResults": 1001,
            }),
            vec!["maxResults", "implementationEfforts"],
        ),
        (
            "a page size past its bound and a nested list below its length",
            "ListRecommendations",
            json!({"filter": {"regions": []}, "maxResults": 1001}),
            vec!["regions", "maxResults"],
        ),
        (
            "a page size past its bound and a resource type outside the accepted set",
            "ListRecommendationSummaries",
            json!({
                "groupBy": "ResourceType",
                "filter": {"resourceTypes": ["NotAResourceType"]},
                "maxResults": 1001,
            }),
            vec!["resourceTypes", "maxResults"],
        ),
    ];

    for (case, operation, request, expected) in &cases {
        let (status, payload) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        let code = error_code(&payload);
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected a ValidationException, got {code:?} in {payload}"
        );
        let entries = fields(&payload);
        let named: Vec<String> = entries
            .iter()
            .map(|(field_name, _)| field_name.clone())
            .collect();
        let wanted: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            named, wanted,
            "case {case:?}: expected the field list {wanted:?}, got {named:?} in {payload}"
        );
        // And the entry for the member the schema carries no rule for states the
        // bound that member declares.
        let page_size = entries
            .iter()
            .find(|(field_name, _)| field_name == "maxResults")
            .map(|(_, message)| message.clone());
        let expected_clause = if request["maxResults"].as_i64() == Some(-1) {
            PAGE_SIZE_MINIMUM
        } else {
            PAGE_SIZE_MAXIMUM
        };
        assert_eq!(
            page_size.as_deref(),
            Some(expected_clause),
            "case {case:?}: expected the page-size entry to state {expected_clause:?}, \
             got {payload}"
        );
    }
}

/// Rule 2 at three members at once, two of them judged by rules the schema does
/// not carry: the refusal names every one of them.
#[tokio::test]
async fn one_refusal_names_three_invalid_members_at_once() {
    let router = router();
    let (status, payload) = call(
        &router,
        "ListRecommendationSummaries",
        &json!({
            "groupBy": "ResourceType",
            "filter": {"regions": [], "resourceTypes": ["NotAResourceType"]},
            "maxResults": 1001,
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case three invalid members: expected HTTP 400, got {status} with {payload}"
    );
    let mut named: Vec<String> = fields(&payload)
        .into_iter()
        .map(|(field_name, _)| field_name)
        .collect();
    named.sort();
    assert_eq!(
        named,
        vec![
            "maxResults".to_string(),
            "regions".to_string(),
            "resourceTypes".to_string(),
        ],
        "case three invalid members: expected every invalid member named, got {payload}"
    );
}

/// The counterpart of both rules: a request inside every constraint it declares
/// is served, so the layer that collects the rules the schema does not carry
/// cannot turn a valid request into a 400.
#[tokio::test]
async fn a_request_inside_every_rule_is_still_served() {
    let router = compute_optimizer_opted_in_router().await;
    let (start, end) = monthly_period(1, 1);

    // (case, operation, a request at the edge of a rule kept off the schema)
    let cases: [(&str, &str, Value); 4] = [
        (
            "the largest page a time-series read takes",
            "ListEfficiencyMetrics",
            json!({
                "granularity": "Monthly",
                "timePeriod": {"start": start, "end": end},
                "maxResults": 1000,
            }),
        ),
        (
            "the smallest page a recommendations read takes",
            "ListRecommendations",
            json!({"maxResults": 0}),
        ),
        (
            "a summary narrowed by a wire-only resource type",
            "ListRecommendationSummaries",
            json!({
                "groupBy": "ResourceType",
                "filter": {"resourceTypes": ["OpenSearchDomain"]},
                "maxResults": 1000,
            }),
        ),
        (
            "a recommendations read narrowed by a wire-only resource type",
            "ListRecommendations",
            json!({"filter": {"resourceTypes": ["DatabaseSavingsPlans"]}}),
        ),
    ];

    for (case, operation, request) in &cases {
        let answered = ok(&router, operation, request).await;
        assert!(
            answered["fields"].is_null(),
            "case {case:?}: a request inside its rules carries no field list, got {answered}"
        );
    }
}
