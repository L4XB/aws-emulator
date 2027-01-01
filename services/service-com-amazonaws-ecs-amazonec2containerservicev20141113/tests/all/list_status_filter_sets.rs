// SPDX-License-Identifier: CC0-1.0

//! What a listing's `status` FILTER names, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`].
//!
//! The rule under test, for every listing of this service whose `status` filter is a LIST
//! (`smithy_query(query="operation",operation="ListGateways,ListGatewayRoutes,\
//! ListGatewayClusterAssociations")`): the filter names a SET of statuses to report, so the set
//! two entries name is the set one of them names — a status named twice, and a filter carrying
//! more entries than the member's modelled list admits (`GatewayStatusList` `@length max 5`,
//! `GatewayRouteStatusList` 7, `GatewayClusterAssociationStatusList` 3, each `@uniqueItems`),
//! select exactly what the distinct statuses in them select, and the listing is served.
//!
//! Each VALUE of a gateway listing's filter is read against that listing's own enum, over the
//! entries the member ADMITS — exactly as many as the resource has statuses to be in, since the
//! filter names a set of them. An admitted entry outside that enum names no status the resource is
//! ever in — a status of a SIBLING resource of the surface included — so the request is refused as
//! the client action it is (`ClientException` with `Invalid status filter value: <the first such
//! entry>`), whatever travels beside it. Entries PAST the admitted count are not read at all, so a
//! filter whose admitted entries are all published is served, with its own member present and
//! empty where the statuses it names select nothing.
//!
//! And for the listing whose filter is a single value (`ListTaskDefinitionFamilies$status`,
//! `TaskDefinitionFamilyStatus`: ACTIVE, INACTIVE, ALL): the value is read WITHOUT REGARD TO
//! CASE, so every spelling of a published status selects exactly what the published spelling
//! selects, while a value that is no member of the set in any case is refused with the sentence
//! that listing states its set in.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct and a listing that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, list, ok, refusal, register_definition, service};
use crate::express_gateway_services::infrastructure_role;

/// The modelled error the gateway surface answers a client action it will not carry out with,
/// and the one a request whose parameters this service will not read earns.
const CLIENT_EXCEPTION: &str = "ClientException";
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The statuses each gateway listing publishes for its own filter, in the model's declaration
/// order (`smithy_query(query="shape",shape="GatewayStatus,GatewayRouteStatus,\
/// GatewayClusterAssociationStatus")`).
pub(crate) const GATEWAY_STATUSES: [&str; 5] = [
    "ACTIVE",
    "UPDATE_IN_PROGRESS",
    "UPDATE_COMPLETE",
    "UPDATE_FAILED",
    "DELETED",
];
pub(crate) const GATEWAY_ROUTE_STATUSES: [&str; 7] = [
    "ACTIVE",
    "CREATE_IN_PROGRESS",
    "CREATE_FAILED",
    "UPDATE_IN_PROGRESS",
    "UPDATE_FAILED",
    "DELETE_IN_PROGRESS",
    "DELETE_FAILED",
];
pub(crate) const ASSOCIATION_STATUSES: [&str; 3] = ["ACTIVE", "DISASSOCIATING", "INACTIVE"];

/// The statuses `ListTaskDefinitionFamilies` publishes, in the order that listing states them
/// in (`smithy_query(query="shape",shape="TaskDefinitionFamilyStatus")`).
const FAMILY_STATUSES: [&str; 3] = ["ACTIVE", "INACTIVE", "ALL"];

/// The sentence the family listing states its set with, which is the whole of its refusal.
fn family_set_sentence() -> String {
    format!("Status should be one of [{}]", FAMILY_STATUSES.join(","))
}

/// The gateway and the cluster the association under test is between.
const GATEWAY: &str = "edge";
const CLUSTER: &str = "payments";

/// One gateway of the account, associated with one cluster, so each listing has a resource of
/// its own to select or leave out: one ACTIVE gateway and one ACTIVE association (no route is
/// created, so the route listing reports none whatever the filter says).
pub(crate) async fn gateway_environment(case: &str) -> MultiServiceRouter {
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    ok(
        &router,
        "CreateGateway",
        json!({
            "name": GATEWAY,
            "infrastructureRoleArn": infrastructure_role(),
            "deletionProtection": false,
            "configuration": { "hostSharedAlb": {} },
        }),
        case,
    )
    .await;
    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": GATEWAY, "cluster": CLUSTER }),
        case,
    )
    .await;
    router
}

/// A filter carrying `statuses`, as the listing takes one.
pub(crate) fn filter(statuses: &[&str]) -> Value {
    json!({ "status": statuses })
}

/// How many resources `operation` reports for `request` — the listing's own member, which must
/// be PRESENT whatever the filter selected.
pub(crate) async fn selected(
    router: &MultiServiceRouter,
    operation: &str,
    member: &str,
    request: Value,
    case: &str,
) -> usize {
    let body = ok(router, operation, request, case).await;
    assert!(
        body["nextToken"].is_null(),
        "case {case:?}: expected a single page for a store this small, got {body}"
    );
    list(&body, member, case).len()
}

#[tokio::test]
async fn a_gateway_listings_status_filter_names_a_set_however_many_entries_carry_it() {
    let case = "status filters as sets";
    let router = gateway_environment(case).await;

    // Each listing, with the status its one resource is in and the statuses it is not, crossed
    // with the SHAPES a filter naming them can take: the status alone, named twice, the whole
    // published set (which is one entry past the modelled maximum once it is repeated), and a
    // filter of the maximum plus one more entry. Every row names the same statuses, so every
    // row selects the same resources and is served.
    let rows: [(&str, &str, &str, usize); 3] = [
        ("ListGateways", "gateways", "ACTIVE", 1),
        (
            "ListGatewayClusterAssociations",
            "gatewayClusterAssociations",
            "ACTIVE",
            1,
        ),
        // No route was created, so the route listing selects none of them either way: what the
        // row pins is that the filter is SERVED.
        ("ListGatewayRoutes", "gatewayRoutes", "ACTIVE", 0),
    ];

    for (operation, member, held, expected) in rows {
        let published: &[&str] = match operation {
            "ListGateways" => &GATEWAY_STATUSES,
            "ListGatewayRoutes" => &GATEWAY_ROUTE_STATUSES,
            _ => &ASSOCIATION_STATUSES,
        };
        // The whole published set with every entry repeated: twice the maximum the member's own
        // modelled list admits, and every status in it named twice.
        let doubled: Vec<&str> = published.iter().chain(published.iter()).copied().collect();
        // The status the resource is in, repeated one past that maximum.
        let repeated: Vec<&str> = std::iter::repeat_n(held, published.len() + 1).collect();

        for (shape, statuses) in [
            ("the status alone", vec![held]),
            ("the status named twice", vec![held, held]),
            ("the whole published set", published.to_vec()),
            ("the published set, doubled", doubled.clone()),
            ("one status past the modelled maximum", repeated.clone()),
        ] {
            let row = format!("{operation}: {shape}");
            assert_eq!(
                selected(&router, operation, member, filter(&statuses), &row).await,
                expected,
                "case {row:?}: expected the filter {statuses:?} to select {expected} resource(s)"
            );
        }

        // A filter naming only statuses the resource is NOT in selects nothing, and is answered
        // as the (empty) listing it is rather than refused — that is how a caller learns no
        // resource is in them.
        let others: Vec<&str> = published
            .iter()
            .copied()
            .filter(|status| *status != held)
            .collect();
        if !others.is_empty() {
            let row = format!("{operation}: the statuses the resource is not in");
            assert_eq!(
                selected(&router, operation, member, filter(&others), &row).await,
                0,
                "case {row:?}: expected {others:?} to select nothing and still be served"
            );
        }
    }
}

#[tokio::test]
async fn a_gateway_listings_status_filter_refuses_every_entry_outside_its_own_enum() {
    let case = "status filters outside the set";
    let router = gateway_environment(case).await;

    // The rows cross the three listings that read their filter against their own enum with the
    // forms a value outside it takes: a published status in the wrong case, a truncation, a value
    // that is no status of this API at all, a value that spells nothing, and a status of a
    // SIBLING listing's enum. The refusal names the value the request carried and nothing else.
    let rows: [(&str, &str, &str, usize); 3] = [
        ("ListGateways", "gateways", "INACTIVE", 1),
        ("ListGatewayRoutes", "gatewayRoutes", "INACTIVE", 0),
        (
            "ListGatewayClusterAssociations",
            "gatewayClusterAssociations",
            "UPDATE_COMPLETE",
            1,
        ),
    ];

    for (operation, member, siblings_own, held_count) in rows {
        for (shape, value) in [
            ("a published status in the wrong case", "active"),
            ("a truncation of a published status", "ACTIV"),
            ("a value that is no status of this API", "RETIRED"),
            ("a value that spells nothing", ""),
            ("a status of a sibling listing", siblings_own),
        ] {
            let row = format!("{operation}: {shape}");
            let (code, message) =
                refusal(&router, operation, filter(&[value]), &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    CLIENT_EXCEPTION,
                    format!("Invalid status filter value: {value}").as_str()
                ),
                "case {row:?}: expected the refusal of {value:?}, got {code} with {message:?}"
            );
        }

        // Beside the published statuses, in a filter longer than the member's modelled maximum:
        // the entries the member admits are all published, so what follows them is not read and
        // the page is served, filtered by the statuses the listing read.
        let published: &[&str] = match operation {
            "ListGateways" => &GATEWAY_STATUSES,
            "ListGatewayRoutes" => &GATEWAY_ROUTE_STATUSES,
            _ => &ASSOCIATION_STATUSES,
        };
        let mut over_the_maximum: Vec<&str> = published.to_vec();
        over_the_maximum.push(siblings_own);
        over_the_maximum.push("RETIRED");
        let row = format!("{operation}: past the maximum, with statuses it never reports");
        assert_eq!(
            selected(&router, operation, member, filter(&over_the_maximum), &row).await,
            held_count,
            "case {row:?}: expected the filter {over_the_maximum:?} to be served and to select \
             what its published statuses select"
        );
    }
}

#[tokio::test]
async fn the_association_listing_selects_by_the_statuses_its_filter_names() {
    let case = "association status filters";
    let router = gateway_environment(case).await;
    let operation = "ListGatewayClusterAssociations";
    let member = "gatewayClusterAssociations";

    // The one association the account holds is ACTIVE, so a filter naming a published
    // association status selects it exactly when the statuses it names include that status. The
    // rows differ along WHICH statuses the filter names and along HOW MANY entries carry them:
    // one, the modelled three-item ceiling, and past it — where an entry this listing cannot read
    // sits past the three entries the member admits and is therefore not read.
    let rows: [(&str, Vec<&str>, usize); 7] = [
        ("the status the association is in", vec!["ACTIVE"], 1),
        (
            "a published status the association is not in",
            vec!["DISASSOCIATING"],
            0,
        ),
        (
            // Three entries is the ceiling `GatewayClusterAssociationStatusList` bounds the
            // filter at, and the only status the association is in is among them.
            "every published status, at the modelled ceiling",
            vec!["ACTIVE", "DISASSOCIATING", "INACTIVE"],
            1,
        ),
        (
            "the two published statuses the association is not in",
            vec!["DISASSOCIATING", "INACTIVE"],
            0,
        ),
        (
            "every published status with one repeated, past the ceiling",
            vec!["ACTIVE", "DISASSOCIATING", "INACTIVE", "ACTIVE"],
            1,
        ),
        (
            "the status the association is in, named twice",
            vec!["ACTIVE", "ACTIVE"],
            1,
        ),
        (
            // RECORDED shape: every published status with a status of a SIBLING resource of this
            // surface behind them, one entry past the modelled ceiling — so that entry is past
            // what the member admits and is not read.
            "every published status with a sibling resource's status behind them",
            vec!["ACTIVE", "DISASSOCIATING", "INACTIVE", "DELETED"],
            1,
        ),
    ];

    for (row, statuses, expected) in rows {
        let body = ok(&router, operation, filter(&statuses), row).await;
        assert!(
            body[member].is_array(),
            "case {row:?}: expected {member} to be present whatever the filter selected, got \
             {body}"
        );
        assert_eq!(
            list(&body, member, row).len(),
            expected,
            "case {row:?}: expected the filter {statuses:?} to select {expected} association(s), \
             got {body}"
        );
    }

    // A filter carrying an entry this listing cannot read among the three the member admits
    // leaves it a status it cannot filter by, and is refused naming the FIRST such entry — a status
    // of a SIBLING resource of this surface, the terminal status a removed association ends in
    // (which belongs to the gateway enum, not this one), a value that is no status of this API at
    // all, two of them together, and one carried beside a status the association IS in.
    for (row, statuses, named) in [
        ("a status of a sibling resource", vec!["UPDATE_COMPLETE"], "UPDATE_COMPLETE"),
        ("the gateway enum's terminal status", vec!["DELETED"], "DELETED"),
        ("a value that is no status of this API", vec!["NOT_A_STATUS"], "NOT_A_STATUS"),
        (
            "a filter naming no status an association is ever in",
            vec!["RETIRED", "NOSUCHSTATUS"],
            "RETIRED",
        ),
        (
            "a status it cannot read ahead of the one the association is in",
            vec!["DELETED", "ACTIVE"],
            "DELETED",
        ),
        (
            "statuses it cannot read around a published one the association is not in",
            vec!["NOT_A_STATUS", "DISASSOCIATING", "RETIRED"],
            "NOT_A_STATUS",
        ),
        (
            "such values at the ceiling, none of them readable",
            vec!["NOT_A_STATUS", "UPDATE_COMPLETE", "RETIRED"],
            "NOT_A_STATUS",
        ),
    ] {
        let (code, message) = refusal(&router, operation, filter(&statuses), row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (
                CLIENT_EXCEPTION,
                format!("Invalid status filter value: {named}").as_str()
            ),
            "case {row:?}: expected the filter {statuses:?} to be refused naming {named:?}, got \
             {code} with {message:?}"
        );
    }

    // The sibling listings read the same values the same way, so the rows above are the
    // surface's one reading of a filter and not this listing's own: the gateway listing names the
    // first entry it could not read as one of ITS statuses, whatever travels beside it, and reads
    // nothing past the five entries its own member admits.
    for (row, statuses, named) in [
        (
            "a value that is no status of this API, on the gateway listing",
            vec!["NOT_A_STATUS"],
            "NOT_A_STATUS",
        ),
        (
            "two statuses of sibling resources, on the gateway listing",
            vec!["DISASSOCIATING", "CREATE_FAILED"],
            "DISASSOCIATING",
        ),
        (
            "a sibling's status ahead of a published one, on the gateway listing",
            vec!["DISASSOCIATING", "ACTIVE"],
            "DISASSOCIATING",
        ),
    ] {
        let (code, message) = refusal(&router, "ListGateways", filter(&statuses), row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (
                CLIENT_EXCEPTION,
                format!("Invalid status filter value: {named}").as_str()
            ),
            "case {row:?}: expected the first value outside the set to be named, got {code} with \
             {message:?}"
        );
    }
    // And what it reads past that count is nothing: every published gateway status fills the
    // entries its member admits, so a sibling's status behind them is not read and the page is
    // served.
    let row = "the gateway listing, with a sibling's status behind every published one";
    let past_the_count: Vec<&str> = GATEWAY_STATUSES
        .iter()
        .copied()
        .chain(["DISASSOCIATING"])
        .collect();
    assert_eq!(
        selected(
            &router,
            "ListGateways",
            "gateways",
            filter(&past_the_count),
            row,
        )
        .await,
        1,
        "case {row:?}: expected the entry past the admitted count to be left unread and the \
         published statuses to select the gateway"
    );
}

#[tokio::test]
async fn the_family_listing_reads_its_status_filter_in_any_case() {
    let case = "family status spellings";
    let router = service();
    // One family whose revision is ACTIVE, and one whose only revision has been deregistered —
    // so each published status selects a family of its own and the listing read back is the one
    // the registrations and the deregistration wrote.
    let active_family = "statusfilteractive";
    let inactive_family = "statusfilterinactive";
    register_definition(&router, active_family, case).await;
    register_definition(&router, inactive_family, case).await;
    ok(
        &router,
        "DeregisterTaskDefinition",
        json!({ "taskDefinition": format!("{inactive_family}:1") }),
        case,
    )
    .await;

    // What each published status selects, read off the families above.
    let expected = |status: &str| -> Vec<String> {
        match status {
            "ACTIVE" => vec![active_family.to_string()],
            "INACTIVE" => vec![inactive_family.to_string()],
            _ => vec![active_family.to_string(), inactive_family.to_string()],
        }
    };

    // Every published status, in the spelling the model publishes and in the spellings a caller
    // can send it in: the same families, whichever case the request carried.
    for status in FAMILY_STATUSES {
        let spellings = [
            status.to_string(),
            status.to_lowercase(),
            // The first letter as the set spells it, the rest lower-cased.
            format!("{}{}", &status[..1], status[1..].to_lowercase()),
        ];
        for spelled in spellings {
            let row = format!("the family listing filtered by {spelled:?}");
            let body = ok(
                &router,
                "ListTaskDefinitionFamilies",
                json!({ "familyPrefix": "statusfilter", "status": spelled }),
                &row,
            )
            .await;
            let families: Vec<String> = list(&body, "families", &row)
                .iter()
                .map(|family| family.as_str().unwrap_or_default().to_string())
                .collect();
            assert_eq!(
                families,
                expected(status),
                "case {row:?}: expected the families {status} selects, got {body}"
            );
        }
    }

    // And a value that is no member of that set in ANY case is refused with the sentence this
    // listing states its set in: a truncation, a status of the REVISION listing's own set, a
    // value that is no status at all, and a value that spells nothing.
    for (shape, value) in [
        ("a truncation of a published status", "AL"),
        ("a status of the revision listing", "DELETE_IN_PROGRESS"),
        ("a value that is no status of this API", "RETIRED"),
        ("a value that spells nothing", ""),
    ] {
        let row = format!("the family listing filtered by {shape}");
        let (code, message) = refusal(
            &router,
            "ListTaskDefinitionFamilies",
            json!({ "status": value }),
            &row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, family_set_sentence().as_str()),
            "case {row:?}: expected the published set in the refusal of {value:?}, got {code} \
             with {message:?}"
        );
    }
}
