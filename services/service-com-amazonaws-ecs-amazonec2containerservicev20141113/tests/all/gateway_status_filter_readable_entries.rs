// SPDX-License-Identifier: CC0-1.0

//! WHICH entries of a gateway listing's `status` filter the listing reads, and what an entry it
//! cannot read earns.
//!
//! The rule under test, for the listings of this surface whose `status` filter is a list of that
//! listing's own status enum (`smithy_query(query="operation",operation="ListGateways,\
//! ListGatewayRoutes,ListGatewayClusterAssociations")`):
//!
//! > **A `status` filter names the SET of statuses to report, so the member admits exactly as many
//! > entries as the resource has statuses to be in (`GatewayStatusList` `@length max 5` over five
//! > statuses, `GatewayRouteStatusList` 7 over seven, `GatewayClusterAssociationStatusList` 3 over
//! > three, each `@uniqueItems`). EVERY entry the member admits has to name a status the resource
//! > can be in: one that does not is refused with `ClientException` (HTTP 400) and `Invalid status
//! > filter value: <the first such entry>`, whatever travels beside it. The entries PAST that many
//! > are not read at all, so a filter whose admitted entries are all published is served — HTTP
//! > 200 with its page member present, empty where the statuses it read select nothing — however
//! > many further entries it carries and whatever they name.**
//!
//! The rows differ along what the rule generalises over: WHICH listing is filtered, how many
//! entries the filter carries (below the admitted count, at it and past it), WHERE an entry the
//! listing cannot read sits (inside the admitted entries or only past them) and WHAT FORM it takes.
//! The sibling suites span the other halves of the same rule: [`crate::list_status_filter_sets`]
//! that the filter names a SET (so repetition does not decide what it selects),
//! [`crate::gateway_status_filter_foreign_enum_tokens`] WHICH tokens each listing's own enum
//! publishes, [`crate::gateway_status_filter_entry_positions`] that the POSITION of an unreadable
//! entry among the admitted ones does not decide the answer, and
//! [`crate::gateway_status_filter_precedes_the_store`] WHEN the judgement happens.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so nothing reaches into the state struct.

use crate::ecs_wire::refusal;
use crate::list_status_filter_sets::{
    filter, gateway_environment, selected, ASSOCIATION_STATUSES, GATEWAY_ROUTE_STATUSES,
    GATEWAY_STATUSES,
};

/// The modelled error this surface answers a `status` filter carrying an entry it cannot read as
/// one of its statuses with
/// (`smithy_query(query="operation",operation="ListGatewayClusterAssociations")`:
/// `ClientException`, `errorKind` client, `httpError` 400).
const CLIENT_EXCEPTION: &str = "ClientException";

/// One listing of this surface: the operation, the member its page is reported under, the
/// statuses its own enum publishes, the status the one resource the environment holds for it is
/// in, and how many resources it holds in that status (no gateway route is created, so the route
/// listing reports none whatever the filter says — its rows pin that the filter is SERVED).
struct Listing {
    operation: &'static str,
    member: &'static str,
    published: &'static [&'static str],
    held: &'static str,
    held_count: usize,
}

const LISTINGS: [Listing; 3] = [
    Listing {
        operation: "ListGateways",
        member: "gateways",
        published: &GATEWAY_STATUSES,
        held: "ACTIVE",
        held_count: 1,
    },
    Listing {
        operation: "ListGatewayRoutes",
        member: "gatewayRoutes",
        published: &GATEWAY_ROUTE_STATUSES,
        held: "ACTIVE",
        held_count: 0,
    },
    Listing {
        operation: "ListGatewayClusterAssociations",
        member: "gatewayClusterAssociations",
        published: &ASSOCIATION_STATUSES,
        held: "ACTIVE",
        held_count: 1,
    },
];

/// Entries no gateway listing's enum publishes, each a different way of naming no status of the
/// resource: a value that is no status of this API at all, a published status spelled in the
/// wrong case, and a truncation of one.
const UNREADABLE: [&str; 3] = ["RETIRED", "active", "ACTIV"];

#[tokio::test]
async fn an_unreadable_entry_among_the_admitted_ones_is_refused_whatever_travels_beside_it() {
    let case = "filters carrying entries the listing cannot read";
    let router = gateway_environment(case).await;

    for listing in &LISTINGS {
        let held = listing.held;
        // A published status the resource is NOT in: a readable entry that selects nothing, used
        // where a row needs a second readable entry beside the one it is in.
        let unheld = listing
            .published
            .iter()
            .copied()
            .find(|status| *status != held)
            .expect("every one of these enums publishes more than one status");

        // (the shape, the filter, the entry the refusal names)
        let refused: [(&str, Vec<&str>, &str); 6] = [
            ("one entry it cannot read, alone", vec![UNREADABLE[0]], UNREADABLE[0]),
            (
                "one readable entry with one it cannot read behind it",
                vec![held, UNREADABLE[0]],
                UNREADABLE[0],
            ),
            (
                "one entry it cannot read ahead of a readable one",
                vec![UNREADABLE[1], held],
                UNREADABLE[1],
            ),
            (
                "two readable entries around one it cannot read",
                vec![held, UNREADABLE[2], unheld],
                UNREADABLE[2],
            ),
            (
                "three entries it cannot read, the first of them named",
                vec![UNREADABLE[1], UNREADABLE[0], UNREADABLE[2]],
                UNREADABLE[1],
            ),
            (
                "a readable entry behind two it cannot read",
                vec![UNREADABLE[0], UNREADABLE[2], held],
                UNREADABLE[0],
            ),
        ];

        for (shape, statuses, named) in refused {
            let row = format!("{}: {shape}", listing.operation);
            // Every row stays within the entries the member admits, so the unreadable entry is one
            // the listing reads.
            assert!(
                statuses.len() <= listing.published.len(),
                "case {row:?}: expected the filter to stay within the {} entries the member \
                 admits, got {statuses:?}",
                listing.published.len()
            );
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
async fn a_filter_whose_admitted_entries_are_published_is_served_whatever_follows_them() {
    let case = "filters whose admitted entries are all published";
    let router = gateway_environment(case).await;

    for listing in &LISTINGS {
        let held = listing.held;
        let unheld = listing
            .published
            .iter()
            .copied()
            .find(|status| *status != held)
            .expect("every one of these enums publishes more than one status");
        // Every published status with one entry the listing cannot read behind them: that entry
        // sits one past the count the member admits, so it is not read.
        let past_the_ceiling: Vec<&str> = listing
            .published
            .iter()
            .copied()
            .chain([UNREADABLE[0]])
            .collect();
        // And the same with every unreadable form behind the published set.
        let well_past_the_ceiling: Vec<&str> = listing
            .published
            .iter()
            .copied()
            .chain(UNREADABLE)
            .collect();
        // The status the resource is in, repeated up to the admitted count, with an unreadable
        // entry behind it — the repetition is what fills the admitted entries here.
        let repeated_then_unreadable: Vec<&str> = std::iter::repeat_n(held, listing.published.len())
            .chain([UNREADABLE[1]])
            .collect();

        // (the shape, the filter, how many resources it selects)
        let served: [(&str, Vec<&str>, usize); 5] = [
            (
                "the status the resource is in, alone",
                vec![held],
                listing.held_count,
            ),
            (
                "a published status the resource is not in",
                vec![unheld],
                0,
            ),
            (
                "every published status with one it cannot read, past the admitted count",
                past_the_ceiling,
                listing.held_count,
            ),
            (
                "every published status with three it cannot read behind them",
                well_past_the_ceiling,
                listing.held_count,
            ),
            (
                "the held status filling the admitted entries, with one it cannot read behind",
                repeated_then_unreadable,
                listing.held_count,
            ),
        ];

        for (shape, statuses, expected) in served {
            let row = format!("{}: {shape}", listing.operation);
            assert_eq!(
                selected(
                    &router,
                    listing.operation,
                    listing.member,
                    filter(&statuses),
                    &row,
                )
                .await,
                expected,
                "case {row:?}: expected the filter {statuses:?} to be served and to select \
                 {expected} resource(s)"
            );
        }
    }
}
