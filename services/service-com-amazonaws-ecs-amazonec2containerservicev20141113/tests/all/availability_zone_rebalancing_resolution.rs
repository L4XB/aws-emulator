// SPDX-License-Identifier: CC0-1.0

//! What `availabilityZoneRebalancing` an UPDATE that names none leaves a service with.
//!
//! RULE: `Service$availabilityZoneRebalancing`'s own documentation states the create and the
//! update cases apart (`smithy_query(query="doc", shape="Service",
//! member="availabilityZoneRebalancing")`):
//!
//! > "For create service requests, when no value is specified for
//! > AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED. For update service
//! > requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults
//! > to the existing service's AvailabilityZoneRebalancing value. If the service never had an
//! > AvailabilityZoneRebalancing value set, Amazon ECS treats this as DISABLED."
//!
//! A create that names no value ANSWERS with the member's own create default — `ENABLED` — but
//! the service has no value SET from it: the doc's two sentences are about different things, the
//! first about what the create answers and the second about what an update resolves against. So
//! an update that names none defaults to the value a REQUEST set on the service, and to
//! `DISABLED` for a service no request ever set one on, whatever the create answered; from then
//! on that resolved value IS the existing service's value, so the updates after it keep it. An
//! update that names a value sets it, whatever the service carried, and a further update that
//! names none changes nothing from then on.
//!
//! The rows span what the rule generalises over: which call names the member (neither, the
//! create only, the update only, both), each value of the enum
//! (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")` = [ENABLED, DISABLED])
//! on each of those calls, and the member the update carries instead when it names no
//! rebalancing (an unrelated scaling member, and an update that carries nothing but the
//! service it addresses) — because an update that names none leaves the service's value
//! alone whatever else the update asks for. A second test drives the same rule over a RUN of
//! updates, so a value that is re-defaulted on some later update cannot pass either.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so a value not computed from the stored record cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, ok, register_definition, service, string};

/// The two values `AvailabilityZoneRebalancing` declares
/// (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")`).
const ENABLED: &str = "ENABLED";
/// See [`ENABLED`].
const DISABLED: &str = "DISABLED";

/// The cluster every row's services are created on.
const CLUSTER: &str = "rebalanceresolution";

/// The task definition family every row's service is created from.
const FAMILY: &str = "rebalanceresolutionfamily";

/// One row: what the create names, what the update names, and what each call has to report.
struct Row {
    case: &'static str,
    /// The `availabilityZoneRebalancing` the CREATE names, or `None` when it names none.
    created_with: Option<&'static str>,
    /// The `availabilityZoneRebalancing` the UPDATE names, or `None` when it names none.
    updated_with: Option<&'static str>,
    /// What the update carries BESIDE the member under test, so no row is about an empty
    /// patch alone.
    update_also: Option<&'static str>,
    /// What the create, and a read taken before the update, must report.
    expect_created: &'static str,
    /// What the update, and every read after it, must report.
    expect_updated: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "neither call names the member: the update reaches the never-set clause",
        created_with: None,
        updated_with: None,
        update_also: None,
        expect_created: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "neither call names the member, the update carrying a desired count",
        created_with: None,
        updated_with: None,
        update_also: Some("desiredCount"),
        expect_created: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "the create STATES the create default, so the update keeps it",
        created_with: Some(ENABLED),
        updated_with: None,
        update_also: Some("desiredCount"),
        expect_created: ENABLED,
        expect_updated: ENABLED,
    },
    Row {
        case: "the create sets the off position, which the update keeps",
        created_with: Some(DISABLED),
        updated_with: None,
        update_also: None,
        expect_created: DISABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "the UPDATE sets it on, over a service the create only defaulted",
        created_with: None,
        updated_with: Some(ENABLED),
        update_also: None,
        expect_created: ENABLED,
        expect_updated: ENABLED,
    },
    Row {
        case: "the update sets it off over a service the create only defaulted",
        created_with: None,
        updated_with: Some(DISABLED),
        update_also: Some("desiredCount"),
        expect_created: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "the update sets it off over a service the create set on",
        created_with: Some(ENABLED),
        updated_with: Some(DISABLED),
        update_also: Some("desiredCount"),
        expect_created: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "the update sets it on over a service the create set off",
        created_with: Some(DISABLED),
        updated_with: Some(ENABLED),
        update_also: None,
        expect_created: DISABLED,
        expect_updated: ENABLED,
    },
    Row {
        case: "the update re-states the value the create set off",
        created_with: Some(DISABLED),
        updated_with: Some(DISABLED),
        update_also: Some("desiredCount"),
        expect_created: DISABLED,
        expect_updated: DISABLED,
    },
];

/// `DescribeServices` for one service, answering the service record it reports.
async fn describe(router: &MultiServiceRouter, service_name: &str, case: &str) -> Value {
    let read = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [service_name] }),
        case,
    )
    .await;
    read["services"][0].clone()
}

/// The `availabilityZoneRebalancing` one answer reports.
fn reported(document: &Value, case: &str) -> String {
    string(document, "availabilityZoneRebalancing", case)
}

/// RULE: an update that names no `availabilityZoneRebalancing` defaults the member to the value
/// a REQUEST set on the service — and to `DISABLED` for a service no request ever set one on —
/// and that value is what every later read reports.
#[tokio::test]
async fn an_update_that_names_no_rebalancing_resolves_against_what_a_request_set() {
    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;
    register_definition(&router, FAMILY, "setup").await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let service_name = format!("rebalanceresolve{index}");
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": service_name,
            "taskDefinition": FAMILY,
            // These rows are about the stored record, so no row asks for a task.
            "desiredCount": 0,
            "launchType": "EC2",
        });
        if let Some(requested) = row.created_with {
            request["availabilityZoneRebalancing"] = json!(requested);
        }
        let created = ok(&router, "CreateService", request, case).await;
        let on_create = reported(&created["service"], case);
        assert_eq!(
            on_create, row.expect_created,
            "case {case:?}: expected the create to report availabilityZoneRebalancing {:?}, \
             got {on_create:?} in {created}",
            row.expect_created
        );
        let before = reported(&describe(&router, &service_name, case).await, case);
        assert_eq!(
            before, row.expect_created,
            "case {case:?}: expected the read before the update to report {:?}, got \
             {before:?}",
            row.expect_created
        );

        let mut patch = json!({ "cluster": CLUSTER, "service": service_name });
        if let Some(requested) = row.updated_with {
            patch["availabilityZoneRebalancing"] = json!(requested);
        }
        if let Some(member) = row.update_also {
            patch[member] = json!(0);
        }
        let updated = ok(&router, "UpdateService", patch, case).await;
        let on_update = reported(&updated["service"], case);
        assert_eq!(
            on_update, row.expect_updated,
            "case {case:?}: expected the update to report availabilityZoneRebalancing {:?}, \
             got {on_update:?} in {updated}",
            row.expect_updated
        );

        // What the update left is what the record holds: the read after it reports that
        // value, and a second update that names none changes nothing further.
        let after = reported(&describe(&router, &service_name, case).await, case);
        assert_eq!(
            after, row.expect_updated,
            "case {case:?}: expected the read after the update to report {:?}, got {after:?}",
            row.expect_updated
        );
        let again = ok(
            &router,
            "UpdateService",
            json!({ "cluster": CLUSTER, "service": service_name, "desiredCount": 0 }),
            case,
        )
        .await;
        let repeated = reported(&again["service"], case);
        assert_eq!(
            repeated, row.expect_updated,
            "case {case:?}: expected a repeated update to keep {:?}, got {repeated:?} in \
             {again}",
            row.expect_updated
        );
    }
}

/// RULE, over a RUN of updates: an update that names no `availabilityZoneRebalancing` defaults
/// the member to the value a REQUEST set on the service — and to `DISABLED` for a service no
/// request ever set one on — and that resolved value is the existing service's value from then
/// on, so however many updates naming none follow it the value does not move, until a request
/// names another value and that one from then on.
///
/// The rows span what the create left (nothing, so the create's own default, and each value of
/// the enum stated outright) and the number of updates that name none (one, and a run of them),
/// with an update that NAMES a value in the middle of the run: the value it sets is what the
/// updates after it keep, so neither a reader that re-defaults the member on every update nor
/// one that ignores the request's value passes a row.
#[tokio::test]
async fn a_run_of_updates_that_name_no_rebalancing_moves_the_value_not_at_all() {
    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;
    register_definition(&router, FAMILY, "setup").await;

    // (what the create names, what the create leaves the service reporting, what the updates that
    // name none leave it reporting, what the update in the middle of the run names and so what
    // the updates after it report).
    let rows: [(Option<&str>, &str, &str, &str); 6] = [
        (None, ENABLED, DISABLED, DISABLED),
        (None, ENABLED, DISABLED, ENABLED),
        (Some(ENABLED), ENABLED, ENABLED, DISABLED),
        (Some(ENABLED), ENABLED, ENABLED, ENABLED),
        (Some(DISABLED), DISABLED, DISABLED, ENABLED),
        (Some(DISABLED), DISABLED, DISABLED, DISABLED),
    ];

    for (index, (created_with, expect_created, expect_defaulted, then_named)) in
        rows.iter().enumerate()
    {
        let case = format!(
            "a create naming {created_with:?}, an update naming {then_named:?} inside the run"
        );
        let service_name = format!("rebalancerun{index}");
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": service_name,
            "taskDefinition": FAMILY,
            // These rows are about the stored record, so no row asks for a task.
            "desiredCount": 0,
            "launchType": "EC2",
        });
        if let Some(requested) = created_with {
            request["availabilityZoneRebalancing"] = json!(requested);
        }
        let created = ok(&router, "CreateService", request, &case).await;
        let on_create = reported(&created["service"], &case);
        assert_eq!(
            on_create, *expect_created,
            "case {case:?}: expected the create to report availabilityZoneRebalancing \
             {expect_created:?}, got {on_create:?} in {created}"
        );

        // A run of updates that name none: each defaults to the value the record carries, so
        // the value does not move.
        for pass in 0..3 {
            let updated = ok(
                &router,
                "UpdateService",
                json!({ "cluster": CLUSTER, "service": service_name, "desiredCount": 0 }),
                &case,
            )
            .await;
            let on_update = reported(&updated["service"], &case);
            assert_eq!(
                on_update, *expect_defaulted,
                "case {case:?}: update {pass} named no value, so it must leave \
                 {expect_defaulted:?}, got {on_update:?} in {updated}"
            );
            let read = reported(&describe(&router, &service_name, &case).await, &case);
            assert_eq!(
                read, *expect_defaulted,
                "case {case:?}: the read after update {pass} must report {expect_defaulted:?}, \
                 got {read:?}"
            );
        }

        // One update NAMES a value, which is what changes it...
        let named = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": service_name,
                "availabilityZoneRebalancing": then_named,
            }),
            &case,
        )
        .await;
        let on_named = reported(&named["service"], &case);
        assert_eq!(
            on_named, *then_named,
            "case {case:?}: an update naming {then_named:?} must report it, got {on_named:?} \
             in {named}"
        );

        // ... and the updates after it keep that value, however many name none.
        for pass in 0..3 {
            let updated = ok(
                &router,
                "UpdateService",
                json!({ "cluster": CLUSTER, "service": service_name, "desiredCount": 0 }),
                &case,
            )
            .await;
            let on_update = reported(&updated["service"], &case);
            assert_eq!(
                on_update, *then_named,
                "case {case:?}: update {pass} after the one that named a value must leave \
                 {then_named:?}, got {on_update:?} in {updated}"
            );
        }
        let settled = reported(&describe(&router, &service_name, &case).await, &case);
        assert_eq!(
            settled, *then_named,
            "case {case:?}: the record must hold {then_named:?} at the end of the run, got \
             {settled:?}"
        );
    }
}
