// SPDX-License-Identifier: CC0-1.0

//! WHERE in a gateway listing's `status` filter an entry outside that listing's own enum sits,
//! and what it earns.
//!
//! The rule under test, for the listings of this surface whose `status` filter is held to
//! that listing's own enum (`smithy_query(query="operation",operation="ListGateways,\
//! ListGatewayRoutes,ListGatewayClusterAssociations")`):
//!
//! > **A `status` filter names the set of statuses to report, and the member admits exactly as
//! > many entries as the resource has statuses to be in.** Every entry it admits has to name a
//! > status the resource can be in: one that does not is refused with `ClientException` (HTTP 400)
//! > and `Invalid status filter value: <the first such entry>` — wherever that entry sits in the
//! > filter and whatever travels beside it. Entries past that count are not read, so a filter
//! > whose admitted entries are all published is served.
//!
//! Every row below is driven against each of the three listings, so the rule is read back on the
//! gateway, the gateway-route and the gateway-cluster association filters alike
//! ([`crate::list_status_filter_sets`] spans what a filter whose entries are all published then
//! selects).
//!
//! The rows differ along what the rule generalises over: WHICH listing is filtered, WHERE the
//! entry outside the enum sits (alone, ahead of the other entries, after them, between two of
//! them, and twice over), WHAT FORM it takes (a status of a SIBLING listing's enum, a published
//! status in the wrong case, a truncation, and a value that is no status of this API), and
//! whether a status the resource can be in travels beside it — which does not rescue it.
//! [`crate::list_status_filter_sets`] spans the other half of the same rule — that the filter
//! names a SET, so repetition does not decide what it selects — and this suite is about the
//! POSITION the judged entry holds, which that one holds fixed.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so nothing reaches into the state struct.

use crate::ecs_wire::refusal;
use crate::list_status_filter_sets::{
    filter, gateway_environment, selected, ASSOCIATION_STATUSES, GATEWAY_ROUTE_STATUSES,
    GATEWAY_STATUSES,
};

/// The modelled error this surface answers a `status` filter it will not filter by with
/// (`smithy_query(query="operation",operation="ListGatewayClusterAssociations")`: `ClientException`,
/// `errorKind` client, `httpError` 400).
const CLIENT_EXCEPTION: &str = "ClientException";

/// One listing of the surface: the operation, the member its page is reported under, the
/// statuses its own enum publishes, the status the one resource this account holds is in (and
/// how many it holds in it), and a status a SIBLING listing's enum publishes that its own does
/// not — the form of an entry that is a status of this API but of another resource.
struct Listing {
    operation: &'static str,
    member: &'static str,
    published: &'static [&'static str],
    held: &'static str,
    held_count: usize,
    siblings_own: &'static str,
}

/// The three listings, each with its own enum and the one resource the environment holds for it:
/// one `ACTIVE` gateway, one `ACTIVE` gateway-cluster association, and no gateway route at all
/// (nothing in this emulator creates one, so that listing reports none whatever the filter says
/// — which is exactly why its rows are about being SERVED rather than about what they select).
const LISTINGS: [Listing; 3] = [
    Listing {
        operation: "ListGateways",
        member: "gateways",
        published: &GATEWAY_STATUSES,
        held: "ACTIVE",
        held_count: 1,
        // `INACTIVE` is a status of the gateway-cluster association enum, not of the gateway one.
        siblings_own: "INACTIVE",
    },
    Listing {
        operation: "ListGatewayRoutes",
        member: "gatewayRoutes",
        published: &GATEWAY_ROUTE_STATUSES,
        held: "ACTIVE",
        held_count: 0,
        siblings_own: "INACTIVE",
    },
    Listing {
        operation: "ListGatewayClusterAssociations",
        member: "gatewayClusterAssociations",
        published: &ASSOCIATION_STATUSES,
        held: "ACTIVE",
        held_count: 1,
        // `UPDATE_COMPLETE` is a status of the gateway enum, which no association is in.
        siblings_own: "UPDATE_COMPLETE",
    },
];

/// A value that is no status of this API in any listing's enum, used where a row needs a second
/// entry outside the enum.
const NO_STATUS_OF_THIS_API: &str = "RETIRED";

#[tokio::test]
async fn a_filter_naming_no_status_of_its_own_enum_is_refused_for_its_first_such_entry() {
    let case = "filters naming no status of the resource";
    let router = gateway_environment(case).await;

    for listing in &LISTINGS {
        // The forms an entry outside the enum takes, each tried in the positions a filter can
        // carry it in, with no entry of the listing's own enum beside it. The refusal names the
        // FIRST entry the listing could not read as one of its statuses, whichever form that
        // entry took.
        let lower_cased = listing.held.to_lowercase();
        let truncated = &listing.held[..listing.held.len() - 1];
        let rows: [(&str, Vec<&str>, &str); 7] = [
            (
                "a status of a sibling listing, alone",
                vec![listing.siblings_own],
                listing.siblings_own,
            ),
            (
                "a value that is no status of this API, alone",
                vec![NO_STATUS_OF_THIS_API],
                NO_STATUS_OF_THIS_API,
            ),
            (
                "a published status in the wrong case, alone",
                vec![lower_cased.as_str()],
                lower_cased.as_str(),
            ),
            (
                "a truncation of a published status, alone",
                vec![truncated],
                truncated,
            ),
            (
                "a sibling's status ahead of two further entries outside the enum",
                vec![listing.siblings_own, NO_STATUS_OF_THIS_API, truncated],
                listing.siblings_own,
            ),
            (
                "an entry outside the enum between two others",
                vec![NO_STATUS_OF_THIS_API, truncated, lower_cased.as_str()],
                NO_STATUS_OF_THIS_API,
            ),
            (
                "the same entry twice over",
                vec![truncated, listing.siblings_own, truncated],
                truncated,
            ),
        ];

        for (shape, statuses, named) in rows {
            let row = format!("{}: {shape}", listing.operation);
            let (code, message) = refusal(&router, listing.operation, filter(&statuses), &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    CLIENT_EXCEPTION,
                    format!("Invalid status filter value: {named}").as_str()
                ),
                "case {row:?}: expected the filter {statuses:?} to be refused naming {named:?}, \
                 got {code} with {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_entry_outside_the_enum_is_refused_even_where_a_published_status_travels_beside_it() {
    let case = "entries outside the enum beside a published status";
    let router = gateway_environment(case).await;

    for listing in &LISTINGS {
        // The status the resource is in, and a published status it is not in: neither rescues an
        // entry the listing cannot read, so every row below whose unreadable entry sits among the
        // entries the member admits is REFUSED, naming the first of them — wherever in the filter
        // it sits. Only the last row's unreadable entries sit past the count the member admits
        // (one entry per status the resource can be in), so they are not read at all and the page
        // is served.
        let held = listing.held;
        let other = listing
            .published
            .iter()
            .copied()
            .find(|status| *status != held)
            .expect("every one of these enums publishes more than one status");
        let lower_cased = held.to_lowercase();
        // (the shape, the filter the row sends, the entry the refusal names)
        let refused: [(&str, Vec<&str>, &str); 5] = [
            (
                "an entry outside the enum behind the status the resource is in",
                vec![held, NO_STATUS_OF_THIS_API],
                NO_STATUS_OF_THIS_API,
            ),
            (
                "an entry outside the enum ahead of it",
                vec![NO_STATUS_OF_THIS_API, held],
                NO_STATUS_OF_THIS_API,
            ),
            (
                "a sibling listing's status beside it",
                vec![listing.siblings_own, held],
                listing.siblings_own,
            ),
            (
                "three entries outside the enum around it",
                vec![
                    listing.siblings_own,
                    held,
                    NO_STATUS_OF_THIS_API,
                    lower_cased.as_str(),
                ],
                listing.siblings_own,
            ),
            (
                "entries outside the enum beside a published status the resource is NOT in",
                vec![NO_STATUS_OF_THIS_API, other, listing.siblings_own],
                NO_STATUS_OF_THIS_API,
            ),
        ];

        for (shape, statuses, named) in refused {
            let row = format!("{}: {shape}", listing.operation);
            let (code, message) = refusal(&router, listing.operation, filter(&statuses), &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    CLIENT_EXCEPTION,
                    format!("Invalid status filter value: {named}").as_str()
                ),
                "case {row:?}: expected the filter {statuses:?} to be refused naming {named:?}, \
                 got {code} with {message:?}"
            );
        }

        // Every published status fills the entries the member admits, so what follows them is not
        // read and the page is served, filtered by the statuses the listing read.
        let only_past_the_count: Vec<&str> = listing
            .published
            .iter()
            .copied()
            .chain([listing.siblings_own, NO_STATUS_OF_THIS_API])
            .collect();
        let row = format!(
            "{}: every published status with entries outside the enum behind them, past the \
             admitted count",
            listing.operation
        );
        assert_eq!(
            selected(
                &router,
                listing.operation,
                listing.member,
                filter(&only_past_the_count),
                &row,
            )
            .await,
            listing.held_count,
            "case {row:?}: expected the filter {only_past_the_count:?} to be served and to select \
             {} resource(s)",
            listing.held_count
        );
    }
}

#[tokio::test]
async fn a_filter_whose_every_entry_is_published_is_served_by_each_listing() {
    let case = "filters inside the enum";
    let router = gateway_environment(case).await;

    for listing in &LISTINGS {
        // A resource is always in one of the statuses its own enum publishes, so the filter
        // naming every one of them selects exactly what no filter at all selects — the row that
        // shows the refusals above are about the ENTRIES and not about filtering itself.
        let whole_set = format!("{}: every published status", listing.operation);
        assert_eq!(
            selected(
                &router,
                listing.operation,
                listing.member,
                filter(listing.published),
                &whole_set,
            )
            .await,
            listing.held_count,
            "case {whole_set:?}: expected {:?} to select what no filter selects",
            listing.published
        );

        // And the status the resource is in selects it, while the published statuses it is not in
        // select none of them — both served, because every entry of each is one the enum
        // publishes.
        let held_only = format!("{}: the status the resource is in", listing.operation);
        assert_eq!(
            selected(
                &router,
                listing.operation,
                listing.member,
                filter(&[listing.held]),
                &held_only,
            )
            .await,
            listing.held_count,
            "case {held_only:?}: expected {:?} to select the resource",
            listing.held
        );
        let others: Vec<&str> = listing
            .published
            .iter()
            .copied()
            .filter(|status| *status != listing.held)
            .collect();
        let others_only = format!("{}: the statuses the resource is not in", listing.operation);
        assert_eq!(
            selected(
                &router,
                listing.operation,
                listing.member,
                filter(&others),
                &others_only,
            )
            .await,
            0,
            "case {others_only:?}: expected {others:?} to select nothing and still be served"
        );
    }
}
