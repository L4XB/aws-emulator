// SPDX-License-Identifier: CC0-1.0

//! What each `Filters`-driven list admits in a REQUEST, before it reads the store, driven
//! over the real wire path through both of them (`ListLinuxSubscriptionInstances` and
//! `ListLinuxSubscriptions`).
//!
//! The rules under test, each asserted over a table rather than one request:
//!
//! * a filter is held to the MEMBER its `Name` addresses — a name the list addresses no
//!   member for is refused (`Invalid Filter name <name>`), an `Operator` the addressed
//!   member's domain gives no meaning to is refused (`Invalid Filter operator <operator>`),
//!   and a value outside that member's domain is refused (`Invalid Filter value for this
//!   field`); a truth-valued member takes only the equalities and only its two spellings,
//!   while a text-valued one takes every modelled operator and any value;
//! * a page size is held to the bound of the LIST it is asked of, with that list's own
//!   sentence: the two lists do not admit the same sizes and do not word the refusal alike.
//!
//! Every refusal is HTTP 400 `ValidationException`
//! (`smithy_query(query="operation",operation="ListLinuxSubscriptionInstances")` models
//! `ValidationException` at 400), and every message below is held here as the literal
//! recorded for that refusal rather than read back out of the handler.
//!
//! The rows span what the rules generalise over: which list is called, the member a name
//! addresses (text, truth), each operator the model declares and an absent one, a value
//! inside and outside the member's domain, the POSITION of the offending filter among
//! several, and each list's page-size bound from inside and outside.

use serde_json::{json, Value};

use crate::harness::{
    call, enable_discovery, harness, seed_discovered_instance, Harness, Reply,
    DISCOVERY_LARGEST_PAGE, INSTANCES_SMALLEST_PAGE, REGION, SUBSCRIPTIONS_SMALLEST_PAGE,
};
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::state::DiscoveredInstanceRecord;

/// The two `Filters`-driven lists (`OPERATIONS.md`).
const INSTANCES: &str = "/subscription/ListLinuxSubscriptionInstances";
const SUBSCRIPTIONS: &str = "/subscription/ListLinuxSubscriptions";

/// The `Operator` values the model declares
/// (`smithy_query(query="shape",shape="Operator")`: Equal, NotEqual, Contains), plus the
/// absent one, which stands for the equality.
const MODELLED_OPERATORS: &[Option<&str>] =
    &[None, Some("Equal"), Some("NotEqual"), Some("Contains")];

/// The operators a TRUTH-valued member admits: a truth value is one of two spellings, so the
/// equalities partition it and a substring comparison over it means nothing.
const EQUALITIES: &[Option<&str>] = &[None, Some("Equal"), Some("NotEqual")];

/// The two values a truth-valued member is filtered by.
const TRUTH_VALUES: &[&str] = &["true", "false"];

/// One discovered instance, so both lists report something and the rows below are refused
/// for the filter they carry rather than for an empty store.
async fn seeded() -> Harness {
    let h = harness();
    enable_discovery(&h, &[REGION]).await;
    seed_discovered_instance(
        &h,
        DiscoveredInstanceRecord {
            instance_id: "i-0a1".to_string(),
            account_id: "000000000000".to_string(),
            ami_id: "ami-0001".to_string(),
            instance_type: "t3.micro".to_string(),
            status: "running".to_string(),
            region: REGION.to_string(),
            usage_operation: "RunInstances:0010".to_string(),
            product_codes: vec!["pc-rhel".to_string()],
            dual_subscription: Some("true".to_string()),
            subscription_name: "RHEL".to_string(),
            subscription_type: "Subscription-included (Amazon EC2)".to_string(),
            ..DiscoveredInstanceRecord::default()
        },
    );
    h
}

/// One filter, with its `Operator` left out when `operator` is `None`.
fn filter(name: &str, operator: Option<&str>, values: &[&str]) -> Value {
    let mut filter = json!({ "Name": name, "Values": values });
    if let Some(operator) = operator {
        filter["Operator"] = json!(operator);
    }
    filter
}

/// A request carrying `filters`.
fn selection(filters: Vec<Value>) -> Value {
    json!({ "Filters": filters })
}

/// A filter every list of the row admits, placed beside an offending one so a row can put
/// the offender second: the refusal must not depend on the position.
fn a_valid_filter(path: &str) -> Value {
    match path {
        SUBSCRIPTIONS => filter("SubscriptionName", Some("Equal"), &["RHEL"]),
        _ => filter("Region", Some("Equal"), &[REGION]),
    }
}

/// Assert `reply` is HTTP 400 `ValidationException` carrying exactly `message`.
fn refused(reply: &Reply, case: &str, message: &str) {
    reply.refused(case, (400, "ValidationException", message));
}

/// Names neither list addresses a member for, spanning the forms an unaddressed name takes:
/// a word that is no member at all, another spelling of a member one list does address
/// (`AmiID` against `AmiId`), a member of the reported shape no list admits a filter on
/// (`Status`, which the model's prose for
/// `ListLinuxSubscriptionInstancesRequest$Filters` nevertheless lists), a recased addressed
/// name, and the name the model's prose claims for the subscription list (`Subscription`).
const UNADDRESSED_NAMES: &[&str] = &[
    "NoSuchMember",
    "AmiID",
    "Status",
    "InstanceStatus",
    "region",
    "accountid",
    "Subscription",
    "subscriptionname",
];

#[tokio::test]
async fn a_filter_name_no_member_is_addressed_for_is_refused_naming_it() {
    let h = seeded().await;

    for path in [INSTANCES, SUBSCRIPTIONS] {
        for name in UNADDRESSED_NAMES {
            // The same refusal wherever the offending filter sits: alone, and after a
            // filter the list does admit.
            for (position, filters) in [
                ("alone", vec![filter(name, Some("Equal"), &["any value"])]),
                (
                    "after a filter the list admits",
                    vec![
                        a_valid_filter(path),
                        filter(name, Some("Equal"), &["any value"]),
                    ],
                ),
            ] {
                let case = &format!("{path}: the name {name:?} {position}");
                refused(
                    &call(&h, path, &selection(filters)).await,
                    case,
                    &format!("Invalid Filter name {name}"),
                );
            }
        }
    }
}

/// One addressable name, and what the member it addresses admits.
struct Addressed {
    path: &'static str,
    name: &'static str,
    /// The operators a filter on this name may ask for.
    operators: &'static [Option<&'static str>],
    /// Values inside the addressed member's domain.
    inside: &'static [&'static str],
    /// Values outside it, if the domain excludes any.
    outside: &'static [&'static str],
}

/// Every `Filter$Name` the two lists address, with the domain of the member each addresses:
/// the instance list's eight names (AccountID, AmiId, DualSubscription, InstanceID,
/// InstanceType, ProductCode, Region, UsageOperation) and the subscription list's one
/// (SubscriptionName). Only `DualSubscription` addresses a truth-valued member, which is
/// what makes its row the one with a restricted operator set and a restricted value domain.
const ADDRESSED: &[Addressed] = &[
    Addressed {
        path: INSTANCES,
        name: "AccountID",
        operators: MODELLED_OPERATORS,
        inside: &["000000000000", "anything at all", "true"],
        outside: &[],
    },
    Addressed {
        path: INSTANCES,
        name: "AmiId",
        operators: MODELLED_OPERATORS,
        inside: &["ami-0001", "ami-"],
        outside: &[],
    },
    Addressed {
        path: INSTANCES,
        name: "DualSubscription",
        operators: EQUALITIES,
        inside: TRUTH_VALUES,
        // Spellings of a truth value the member does not take, a value of another kind, and
        // the spellings the reported member once carried.
        outside: &["True", "FALSE", "sometimes", "1", "Yes", "No", ""],
    },
    Addressed {
        path: INSTANCES,
        name: "InstanceID",
        operators: MODELLED_OPERATORS,
        inside: &["i-0a1"],
        outside: &[],
    },
    Addressed {
        path: INSTANCES,
        name: "InstanceType",
        operators: MODELLED_OPERATORS,
        inside: &["t3.micro"],
        outside: &[],
    },
    Addressed {
        path: INSTANCES,
        name: "ProductCode",
        operators: MODELLED_OPERATORS,
        inside: &["pc-rhel"],
        outside: &[],
    },
    Addressed {
        path: INSTANCES,
        name: "Region",
        operators: MODELLED_OPERATORS,
        inside: &[REGION, "us-"],
        outside: &[],
    },
    Addressed {
        path: INSTANCES,
        name: "UsageOperation",
        operators: MODELLED_OPERATORS,
        inside: &["RunInstances:0010"],
        outside: &[],
    },
    Addressed {
        path: SUBSCRIPTIONS,
        name: "SubscriptionName",
        operators: MODELLED_OPERATORS,
        inside: &["RHEL", "RH", "anything at all"],
        outside: &[],
    },
];

#[tokio::test]
async fn an_addressed_name_admits_the_operators_and_values_its_member_has() {
    let h = seeded().await;

    for row in ADDRESSED {
        // Every operator the addressed member admits, over every value inside its domain:
        // served, because nothing about the request is refusable.
        for operator in row.operators {
            for value in row.inside {
                let case = &format!(
                    "{}: {} {operator:?} {value:?} inside the member's domain",
                    row.path, row.name
                );
                call(
                    &h,
                    row.path,
                    &selection(vec![filter(row.name, *operator, &[value])]),
                )
                .await
                .ok(case);
            }
        }

        // And every operator the model declares that this member does NOT admit is refused,
        // naming the operator exactly as the request spelled it.
        for operator in MODELLED_OPERATORS {
            if row.operators.contains(operator) {
                continue;
            }
            let spelled = operator.expect("an absent Operator is admitted by every member");
            for (position, filters) in [
                (
                    "alone",
                    vec![filter(row.name, *operator, &[row.inside[0]])],
                ),
                (
                    "after a filter the list admits",
                    vec![
                        a_valid_filter(row.path),
                        filter(row.name, *operator, &[row.inside[0]]),
                    ],
                ),
            ] {
                let case = &format!(
                    "{}: {} with the operator {spelled} {position}",
                    row.path, row.name
                );
                refused(
                    &call(&h, row.path, &selection(filters)).await,
                    case,
                    &format!("Invalid Filter operator {spelled}"),
                );
            }
        }
    }
}

#[tokio::test]
async fn a_filter_value_outside_the_addressed_members_domain_is_refused() {
    let h = seeded().await;

    for row in ADDRESSED {
        for value in row.outside {
            // Whatever the operator, wherever the offending filter sits, and whether the
            // offending value is the only one the filter names or one of several: the
            // refusal is the one fixed sentence, which carries nothing from the request.
            for operator in row.operators {
                for (position, filters) in [
                    ("alone", vec![filter(row.name, *operator, &[value])]),
                    (
                        "beside a value the member admits",
                        vec![filter(row.name, *operator, &[row.inside[0], value])],
                    ),
                    (
                        "after a filter the list admits",
                        vec![
                            a_valid_filter(row.path),
                            filter(row.name, *operator, &[value]),
                        ],
                    ),
                ] {
                    let case = &format!(
                        "{}: {} {operator:?} {value:?} {position}",
                        row.path, row.name
                    );
                    refused(
                        &call(&h, row.path, &selection(filters)).await,
                        case,
                        "Invalid Filter value for this field",
                    );
                }
            }
        }
    }
}

/// One list's page-size bound, and the sentence IT words a refusal of a size outside it
/// with: the two lists word the same class of refusal differently, so neither sentence can
/// be shared.
struct PageSize {
    path: &'static str,
    min: i32,
    max: i32,
    refusal: fn(i32) -> String,
}

fn instances_refusal(requested: i32) -> String {
    format!("Invalid value for maximum results: {requested}")
}

fn subscriptions_refusal(requested: i32) -> String {
    format!("Invalid value for MaxResults: {requested}, valid values are between 25 and 100")
}

const PAGE_SIZES: &[PageSize] = &[
    PageSize {
        path: INSTANCES,
        min: INSTANCES_SMALLEST_PAGE as i32,
        max: DISCOVERY_LARGEST_PAGE as i32,
        refusal: instances_refusal,
    },
    PageSize {
        path: SUBSCRIPTIONS,
        min: SUBSCRIPTIONS_SMALLEST_PAGE as i32,
        max: DISCOVERY_LARGEST_PAGE as i32,
        refusal: subscriptions_refusal,
    },
];

#[tokio::test]
async fn a_page_size_is_held_to_the_bound_of_the_list_it_is_asked_of() {
    let h = seeded().await;

    for row in PAGE_SIZES {
        // Inside the bound: each published bound, and a size between them.
        for size in [row.min, (row.min + row.max) / 2, row.max] {
            let case = &format!("{}: MaxResults {size}", row.path);
            call(&h, row.path, &json!({ "MaxResults": size }))
                .await
                .ok(case);
        }

        // Outside it: one past each published bound, a negative size, and zero.
        for size in [row.min - 1, row.max + 1, -1, 0, i32::MAX, i32::MIN] {
            if (row.min..=row.max).contains(&size) {
                continue;
            }
            let case = &format!("{}: MaxResults {size}", row.path);
            refused(
                &call(&h, row.path, &json!({ "MaxResults": size })).await,
                case,
                &(row.refusal)(size),
            );
        }

        // An absent `MaxResults` asks for no particular size and is admitted.
        let case = &format!("{}: no MaxResults at all", row.path);
        call(&h, row.path, &json!({})).await.ok(case);
    }
}

#[tokio::test]
async fn a_filter_refusal_is_answered_ahead_of_the_page_size_one() {
    let h = seeded().await;

    // A request wrong in BOTH ways: the filter is what the caller is told about, because a
    // filter the list cannot apply is refused before the page it would be served in.
    for (path, offending, message) in [
        (
            INSTANCES,
            filter("Status", Some("Equal"), &["running"]),
            "Invalid Filter name Status".to_string(),
        ),
        (
            INSTANCES,
            filter("DualSubscription", Some("Contains"), &["true"]),
            "Invalid Filter operator Contains".to_string(),
        ),
        (
            INSTANCES,
            filter("DualSubscription", Some("Equal"), &["sometimes"]),
            "Invalid Filter value for this field".to_string(),
        ),
        (
            SUBSCRIPTIONS,
            filter("Subscription", Some("Equal"), &["RHEL"]),
            "Invalid Filter name Subscription".to_string(),
        ),
    ] {
        let over_large = DISCOVERY_LARGEST_PAGE as i32 + 1;
        let case = &format!("{path}: {offending} with MaxResults {over_large}");
        let mut body = selection(vec![offending.clone()]);
        body["MaxResults"] = json!(over_large);
        refused(&call(&h, path, &body).await, case, &message);

        // And with the offending filter gone, the same request IS refused for its page
        // size, so the row above is about which refusal comes first.
        let case = &format!("{path}: MaxResults {over_large} with a filter the list admits");
        let mut body = selection(vec![a_valid_filter(path)]);
        body["MaxResults"] = json!(over_large);
        let expected = PAGE_SIZES
            .iter()
            .find(|row| row.path == path)
            .map(|row| (row.refusal)(over_large))
            .expect("both lists state a page-size bound");
        refused(&call(&h, path, &body).await, case, &expected);
    }
}
