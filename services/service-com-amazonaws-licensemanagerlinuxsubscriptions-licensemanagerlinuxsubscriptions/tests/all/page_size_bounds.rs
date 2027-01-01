// SPDX-License-Identifier: CC0-1.0

//! The page size each paged list admits is the bound ITS OWN rule states, driven over the
//! real wire path: every call goes through the router's `dispatch`, so a request is
//! deserialized, constraint-checked, handled and serialized exactly as a client's would be —
//! which is the only way a suite can observe both the refusal the framework states for a
//! modelled numeric bound, before any handler runs, and the one the operation states for
//! itself.
//!
//! The rule under test: a page size is held to the bound of the LIST it is asked of, and a
//! size outside it is refused with that list's own sentence — the framework's constraint
//! envelope where the model declares the bound as a `@range` on that member, and the
//! operation's own wording where the model declares none and the service bounds the page
//! itself. Every size inside a list's bound is served.
//!
//! Of this service's three paged lists only `ListRegisteredSubscriptionProviders` declares
//! its page size in the model: `ListRegisteredSubscriptionProvidersRequest$MaxResults`
//! carries `@range(min: 1, max: 100)`
//! (`smithy_query(query="shape",shape="ListRegisteredSubscriptionProvidersRequest")`), while
//! the `MaxResults` of `ListLinuxSubscriptionInstancesRequest` and of
//! `ListLinuxSubscriptionsRequest` carries none — which is why those two state their bound
//! and its wording themselves, and why the two of them do not state the same one.
//!
//! The rows span what the rule generalises over: which list is asked, each published bound of
//! each list, one value past each of those bounds, and a negative value.

use serde_json::{json, Value};

use crate::harness::{
    call, enable_discovery, harness, seed_discovered_instance, seed_provider, Harness, Reply,
    DISCOVERY_LARGEST_PAGE, INSTANCES_SMALLEST_PAGE, SUBSCRIPTIONS_SMALLEST_PAGE,
};
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::state::{
    provider_id, DiscoveredInstanceRecord,
};

/// The Region the fixture records were found in, and the Region the account's settings
/// discover, so the seeded records are the inventory the two discovery lists project.
const REGION: &str = "us-west-2";

/// The discovered instances the lists below report: three instances carrying three
/// subscription names, so each of the three lists holds the same small number of elements
/// and no row depends on a particular one of them.
const DISCOVERED: &[(&str, &str)] = &[
    ("i-0a1", "RHEL"),
    ("i-0b2", "SUSE Linux Enterprise Server"),
    ("i-0c3", "Ubuntu Pro"),
];

/// How many elements each list holds in the seeded emulator.
const ELEMENTS: usize = DISCOVERED.len();

/// One paged list of this service, as a case drives it.
struct Listing {
    /// What a case prints for this list.
    label: &'static str,
    path: &'static str,
    /// The output member its page is reported in.
    items: &'static str,
    /// The page sizes this list admits, as `(minimum, maximum)`.
    page_size_range: (i32, i32),
    /// How this list words the refusal of a size below its minimum, and of one above its
    /// maximum: the same sentence for a list that bounds the page itself, the framework's
    /// per-bound constraint clause for the one whose model declares the bound.
    below_minimum: fn(i32) -> String,
    above_maximum: fn(i32) -> String,
}

/// The refusal the shared front door states for a page size BELOW a modelled `@range`
/// minimum: this service's constraint envelope over one clause naming the member path, the
/// value the request carried and the bound it crossed.
fn modelled_below_minimum(value: i32) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'maxResults' failed to satisfy \
         constraint: Member must have value greater than or equal to 1"
    )
}

/// The same for a page size ABOVE a modelled `@range` maximum.
fn modelled_above_maximum(value: i32) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'maxResults' failed to satisfy \
         constraint: Member must have value less than or equal to 100"
    )
}

/// How `ListLinuxSubscriptionInstances` words the refusal of a page size it does not admit:
/// recorded behaviour, held here as the literal a suite compares against.
fn instances_page_refusal(value: i32) -> String {
    format!("Invalid value for maximum results: {value}")
}

/// How `ListLinuxSubscriptions` words the same refusal — not the sibling list's sentence:
/// recorded behaviour, naming the range it admits.
fn subscriptions_page_refusal(value: i32) -> String {
    format!("Invalid value for MaxResults: {value}, valid values are between 25 and 100")
}

/// The three paged lists, each with the page-size bound its own rule states.
/// SOURCE: `smithy_query(query="shape",shape="ListRegisteredSubscriptionProvidersRequest")`
/// gives its `MaxResults` `"range": {"min": 1, "max": 100}`; the same query on
/// `ListLinuxSubscriptionInstancesRequest` and `ListLinuxSubscriptionsRequest` gives their
/// `MaxResults` no `range` at all, and each of those two operations bounds its own page.
const LISTINGS: &[Listing] = &[
    Listing {
        label: "ListLinuxSubscriptionInstances",
        path: "/subscription/ListLinuxSubscriptionInstances",
        items: "Instances",
        page_size_range: (
            INSTANCES_SMALLEST_PAGE as i32,
            DISCOVERY_LARGEST_PAGE as i32,
        ),
        below_minimum: instances_page_refusal,
        above_maximum: instances_page_refusal,
    },
    Listing {
        label: "ListLinuxSubscriptions",
        path: "/subscription/ListLinuxSubscriptions",
        items: "Subscriptions",
        page_size_range: (
            SUBSCRIPTIONS_SMALLEST_PAGE as i32,
            DISCOVERY_LARGEST_PAGE as i32,
        ),
        below_minimum: subscriptions_page_refusal,
        above_maximum: subscriptions_page_refusal,
    },
    Listing {
        label: "ListRegisteredSubscriptionProviders",
        path: "/subscription/ListRegisteredSubscriptionProviders",
        items: "RegisteredSubscriptionProviders",
        page_size_range: (1, 100),
        below_minimum: modelled_below_minimum,
        above_maximum: modelled_above_maximum,
    },
];

/// An emulator holding what all three lists page over: three discovered instances carrying
/// three subscription names, and three registrations.
async fn seeded() -> Harness {
    let h = harness();
    enable_discovery(&h, &[REGION]).await;
    for (index, (instance_id, subscription_name)) in DISCOVERED.iter().enumerate() {
        seed_discovered_instance(
            &h,
            DiscoveredInstanceRecord {
                instance_id: (*instance_id).to_string(),
                account_id: "000000000000".to_string(),
                ami_id: format!("ami-000{index}"),
                instance_type: "t3.micro".to_string(),
                status: "running".to_string(),
                region: REGION.to_string(),
                usage_operation: "RunInstances:0010".to_string(),
                product_codes: vec!["pc-linux".to_string()],
                subscription_name: (*subscription_name).to_string(),
                subscription_type: "Subscription-included (Amazon EC2)".to_string(),
                ..DiscoveredInstanceRecord::default()
            },
        );
        seed_provider(
            &h,
            &provider_id(0x6000 + index as u64),
            &format!("arn:aws:secretsmanager:{REGION}:000000000000:secret:rhel-{index}"),
            &[],
        );
    }
    h
}

/// Ask `listing` for one page of `max_results` elements.
async fn page(h: &Harness, listing: &Listing, max_results: i32) -> Reply {
    call(h, listing.path, &json!({ "MaxResults": max_results })).await
}

/// How many elements a 200 page of `listing` reports.
fn reported(reply: &Reply, listing: &Listing, case: &str) -> usize {
    let body = reply.ok(case);
    body.get(listing.items)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no {} in {body:?}", listing.items))
        .len()
}

/// Every page size INSIDE a list's own admissible set is served: both published bounds and a
/// size between them.
#[tokio::test]
async fn a_page_size_a_list_admits_is_served() {
    let h = seeded().await;

    for listing in LISTINGS {
        let (min, max) = listing.page_size_range;
        for size in [min, (min + max) / 2, max] {
            let case = format!("{}: MaxResults {size}", listing.label);
            let reply = page(&h, listing, size).await;
            let held = reported(&reply, listing, &case);
            // A page holds the smaller of the page size and what the list holds; every size
            // this test admits is at least one.
            let expected = ELEMENTS.min(size as usize);
            assert_eq!(
                held, expected,
                "case {case:?}: expected {expected} of the {ELEMENTS} elements, got {held} in \
                 {:?}",
                reply.body
            );
        }
    }
}

/// A page size outside the bound a list states is refused with that list's own sentence — on
/// each published bound's far side and on a negative value.
#[tokio::test]
async fn a_page_size_outside_the_bound_is_refused_with_the_lists_own_sentence() {
    let h = seeded().await;

    for listing in LISTINGS {
        let (min, max) = listing.page_size_range;
        // Rows: one below the published minimum, a negative value far below it, zero, and
        // one above the published maximum.
        let rows = [
            (min - 1, (listing.below_minimum)(min - 1)),
            (-1, (listing.below_minimum)(-1)),
            (0, (listing.below_minimum)(0)),
            (max + 1, (listing.above_maximum)(max + 1)),
        ];
        for (size, message) in rows {
            let case = format!("{}: MaxResults {size}", listing.label);
            page(&h, listing, size)
                .await
                .refused(&case, (400, "ValidationException", message.as_str()));
        }
    }
}
