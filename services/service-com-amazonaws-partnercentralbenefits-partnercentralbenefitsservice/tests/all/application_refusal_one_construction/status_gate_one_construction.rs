// SPDX-License-Identifier: CC0-1.0

//! The single construction of the status-gate refusal, driven end to end over the wire
//! through one call per former hand-rolled copy.
//!
//! The rule under test: an operation that accepts a change to a stored benefit application
//! only from its own set of `BenefitApplicationStatus` values answers a request made from
//! any other status with the ONE refusal `crate::state::status_change_refusal` builds —
//! the modelled `ConflictException` (HTTP 409) worded by `status_conflict_message` from the
//! application's id and the status it is CURRENTLY in — so the wire answer of every such
//! operation moves with that helper and none of them can word its own.
//!
//! The table spans the class rather than one call: all three operations gated on a status
//! set — `UpdateBenefitApplication` (`UPDATABLE_STATUSES`), `SubmitBenefitApplication`
//! (`SUBMITTABLE_STATUSES`) and `RecallBenefitApplication` (`RECALLABLE_STATUSES`) —
//! crossed with every modelled status (`BENEFIT_APPLICATION_STATUS_VALUES`, so the row set
//! cannot drift from the model) and rotated over the catalogs the service serves, with the
//! statuses each gate ADMITS on the other side of the rule.
//!
//! Each expected message is taken from the construction itself, read out of the live store,
//! so a change to what it builds changes what every row must answer.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::ops::types::BENEFIT_APPLICATION_STATUS_VALUES;
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::state::{
    service_state, status_change_refusal, status_conflict_message, RECALLABLE_STATUSES,
    SEEDED_CATALOGS, SUBMITTABLE_STATUSES, UPDATABLE_STATUSES,
};

use crate::application_status_gates::{reach, seed};
use crate::benefit_application_lifecycle::{error_code, text, Harness};
use crate::service_error_rules::message_of;

/// One status-gated operation: the model's name for it (also the `X-Amz-Target` suffix),
/// the status set it accepts its change from, and the past participle its refusal words
/// that change with.
struct Gate {
    operation: &'static str,
    allowed: &'static [&'static str],
    action: &'static str,
}

/// The three operations whose change is admitted only by their own status set — the three
/// gates that each used to build this refusal inline.
const GATES: [Gate; 3] = [
    Gate {
        operation: "UpdateBenefitApplication",
        allowed: UPDATABLE_STATUSES,
        action: "updated",
    },
    Gate {
        operation: "SubmitBenefitApplication",
        allowed: SUBMITTABLE_STATUSES,
        action: "submitted",
    },
    Gate {
        operation: "RecallBenefitApplication",
        allowed: RECALLABLE_STATUSES,
        action: "recalled",
    },
];

/// One well-formed request for `operation`, naming the application through the members that
/// operation binds.
///
/// Every request carries the application's CURRENT `Revision` where the operation binds
/// one, so no row can be refused by the optimistic-concurrency gate instead of the status
/// gate under test, and every `ClientToken` is distinct across rows (a repeated token would
/// make the next row a retry of the previous request).
fn request(operation: &str, catalog: &str, id: &str, revision: &str, token: &str) -> Value {
    match operation {
        "UpdateBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": id,
            "Revision": revision,
            "Name": "a status-gate probe",
        }),
        "SubmitBenefitApplication" => json!({ "Catalog": catalog, "Identifier": id }),
        "RecallBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": id,
            "Reason": "the partner took the application back",
        }),
        other => panic!("the table holds no request for {other}"),
    }
}

/// The refusal the shared construction builds for this gate against the stored application,
/// read out of the harness's own store, and `None` when the stored status admits the change.
fn construction_refusal(harness: &Harness, catalog: &str, id: &str, gate: &Gate) -> Option<String> {
    let state = service_state(&**harness.engine())
        .expect("the in-memory engine carries this service's state");
    let store = state.lock();
    let application = store
        .application(catalog, id)
        .unwrap_or_else(|| panic!("{id:?} names no stored application in {catalog:?}"));
    status_change_refusal(application, gate.allowed, gate.action).map(|refusal| refusal.message)
}

/// Every status-gated operation answers a status that does not admit its change with
/// exactly the refusal the one construction builds, persisting nothing — and serves the
/// statuses that do admit it.
#[tokio::test]
async fn every_status_gate_answers_the_refusal_the_one_construction_builds() {
    let harness = Harness::new();
    // What each operation's WIRE answer accepted, collected so the two draft gates can be
    // compared with each other and with the status sets they declare.
    let mut served: Vec<(&str, BTreeSet<&str>)> = Vec::new();
    let mut row = 0usize;

    for gate in &GATES {
        let mut accepted: BTreeSet<&str> = BTreeSet::new();
        for status in BENEFIT_APPLICATION_STATUS_VALUES {
            let catalog = SEEDED_CATALOGS[row % SEEDED_CATALOGS.len()];
            let case = format!(
                "{} on a {status} application in {catalog}",
                gate.operation
            );
            let id = seed(&harness, &case, catalog, &format!("tok-gate-seed-{row}")).await;
            row += 1;
            reach(&harness, &case, catalog, &id, status).await;

            let before = harness.get_in(&case, catalog, &id).await;
            let revision = text(&case, &before, "Revision");
            let expected = construction_refusal(&harness, catalog, &id, gate);
            let body = request(
                gate.operation,
                catalog,
                &id,
                &revision,
                &format!("tok-gate-call-{row}"),
            );
            let (http, out) = harness.call(gate.operation, &body).await;

            let Some(expected) = expected else {
                assert_eq!(
                    http, 200,
                    "case {case:?}: the construction builds no refusal for this status, so \
                     expected 200, got {http} with {out:?}"
                );
                accepted.insert(status);
                continue;
            };

            assert_eq!(
                http, 409,
                "case {case:?}: expected 409, got {http} with {out:?}"
            );
            assert_eq!(
                error_code(&out),
                "ConflictException",
                "case {case:?}: expected ConflictException, got {out:?}"
            );
            let message = message_of(&out)
                .unwrap_or_else(|| panic!("case {case:?}: the answer carries no message: {out:?}"));
            assert_eq!(
                message, expected,
                "case {case:?}: expected the construction's refusal {expected:?}, got {message:?}"
            );
            // The words are the message helper's, read from the application's id and the
            // status the record is CURRENTLY in, with this gate's own action word.
            assert_eq!(
                message,
                status_conflict_message(&id, status, gate.action),
                "case {case:?}: the refusal must be worded by the one message helper, got \
                 {message:?}"
            );
            let after = harness.get_in(&case, catalog, &id).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused {} must leave the record alone, got {after:?}",
                gate.operation
            );
        }

        let declared: BTreeSet<&str> = gate.allowed.iter().copied().collect();
        assert_eq!(
            accepted, declared,
            "case {:?}: the statuses served on the wire must be exactly the gate's status \
             set {declared:?}, got {accepted:?}",
            gate.operation
        );
        served.push((gate.operation, accepted));
    }

    // The two gates that ask "is this record still an unsubmitted draft?" read ONE status
    // set, so they cannot come to disagree about which statuses a draft has.
    let draft_gates: Vec<&(&str, BTreeSet<&str>)> = served
        .iter()
        .filter(|(operation, _)| {
            *operation == "UpdateBenefitApplication" || *operation == "SubmitBenefitApplication"
        })
        .collect();
    assert_eq!(
        draft_gates.len(),
        2,
        "both draft gates must have been driven, got {served:?}"
    );
    assert_eq!(
        draft_gates[0].1, draft_gates[1].1,
        "case {:?} vs {:?}: both gates must serve the same draft statuses, got {:?} and {:?}",
        draft_gates[0].0, draft_gates[1].0, draft_gates[0].1, draft_gates[1].1
    );
}
