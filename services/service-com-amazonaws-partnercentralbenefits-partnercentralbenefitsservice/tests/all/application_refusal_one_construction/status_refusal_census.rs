// SPDX-License-Identifier: CC0-1.0

//! The whole class of status refusals this service makes, driven end to end over the wire:
//! every operation that refuses a change to a stored benefit application because of that
//! application's STATUS answers with the ONE construction
//! `crate::state::status_conflict_message` builds.
//!
//! The rule under test: a refusal of this kind is worded by that one construction from the
//! application's id, the status the record is CURRENTLY in and the past participle of the
//! change the call asked for — whichever of the two status gates built it
//! (`terminal_change_refusal` for a record AWS has finished with,
//! `status_change_refusal` for a change admitted only from an operation's own status set)
//! and whichever part of the record the change named, so no operation can word a status
//! refusal of its own.
//!
//! The table spans the class rather than one call: EVERY call site of that construction —
//! the three operations gated on their own status set (`UpdateBenefitApplication`,
//! `SubmitBenefitApplication`, `RecallBenefitApplication`) and the six that refuse any
//! change to a record AWS has finished with, whatever part of it they name: its content
//! (`AmendBenefitApplication`), its status (`CancelBenefitApplication`), the resources it
//! is linked to (`AssociateBenefitApplicationResource`,
//! `DisassociateBenefitApplicationResource`) and the tag set it carries (`TagResource`,
//! `UntagResource`) — crossed with every modelled `BenefitApplicationStatus`
//! (`BENEFIT_APPLICATION_STATUS_VALUES`, so the row set cannot drift from the model) and
//! rotated over the catalogs this service serves, with the statuses each gate ADMITS on the
//! other side of the rule.
//!
//! Each expected message is taken from the gate itself, read out of the live store, so a
//! change to what the one construction builds changes what every row must answer. What the
//! closing assertion pins is this table against the WIRE: every row of it is reached by some
//! modelled status and answers with its own action word, so no row states a refusal the
//! service does not make — the other direction, a tenth call site added to either gate, is
//! held by the gates themselves, which are the only two constructions that word such a
//! refusal.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::ops::types::BENEFIT_APPLICATION_STATUS_VALUES;
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::state::{
    service_state, status_change_refusal, status_conflict_message, terminal_change_refusal,
    RECALLABLE_STATUSES, SEEDED_CATALOGS, SUBMITTABLE_STATUSES, UPDATABLE_STATUSES,
};

// The AWS resource ARN the two association rows name: the parent suite's own, so the two
// suites cannot come to name different forms of the modelled `ResourceArn`.
use super::RESOURCE_ARN;
use crate::application_status_gates::{reach, seed};
use crate::benefit_application_lifecycle::{error_code, text, Harness};
use crate::resource_tagging::tag_payload;
use crate::service_error_rules::message_of;

/// The tag key the two tagging rows name, in the merge and in the removal alike.
const TAG_KEY: &str = "status-refusal-census";

/// Which of this crate's two status gates builds an operation's refusal.
///
/// Both word it with the same construction; they differ only in what they read the status
/// against — a record AWS has finished with, or the operation's own set of statuses.
enum GateKind {
    /// `crate::state::terminal_change_refusal`: a terminal record admits no change at all.
    Terminal,
    /// `crate::state::status_change_refusal`: the change is admitted only from these
    /// statuses.
    Statuses(&'static [&'static str]),
}

/// One status refusal of this service: the model's name for the operation that makes it
/// (also the `X-Amz-Target` suffix), the past participle its refusal words the refused
/// change with, and the gate that builds it.
struct Refused {
    operation: &'static str,
    action: &'static str,
    gate: GateKind,
}

/// Every status refusal this service makes — the complete census of the one construction's
/// call sites.
const REFUSALS: [Refused; 9] = [
    Refused {
        operation: "UpdateBenefitApplication",
        action: "updated",
        gate: GateKind::Statuses(UPDATABLE_STATUSES),
    },
    Refused {
        operation: "SubmitBenefitApplication",
        action: "submitted",
        gate: GateKind::Statuses(SUBMITTABLE_STATUSES),
    },
    Refused {
        operation: "RecallBenefitApplication",
        action: "recalled",
        gate: GateKind::Statuses(RECALLABLE_STATUSES),
    },
    Refused {
        operation: "AmendBenefitApplication",
        action: "amended",
        gate: GateKind::Terminal,
    },
    Refused {
        operation: "CancelBenefitApplication",
        action: "canceled",
        gate: GateKind::Terminal,
    },
    Refused {
        operation: "AssociateBenefitApplicationResource",
        action: "associated with an AWS resource",
        gate: GateKind::Terminal,
    },
    Refused {
        operation: "DisassociateBenefitApplicationResource",
        action: "disassociated from an AWS resource",
        gate: GateKind::Terminal,
    },
    Refused {
        operation: "TagResource",
        action: "tagged",
        gate: GateKind::Terminal,
    },
    Refused {
        operation: "UntagResource",
        action: "untagged",
        gate: GateKind::Terminal,
    },
];

/// One well-formed request for `operation`, naming the stored application through whichever
/// member that operation binds — its identifier for the application operations, its ARN for
/// the two tagging ones, whose shapes name their members in lowercase.
///
/// Every request carries the application's CURRENT `Revision` where the operation binds
/// one, so no row can be refused by the optimistic-concurrency gate instead of the status
/// gate under test, and every `ClientToken` is distinct across rows (a repeated token would
/// make the next row a retry of the previous request); each is admitted by the narrowest
/// modelled pattern on one (`^[a-zA-Z0-9-]{1,64}$`).
fn request(
    operation: &str,
    catalog: &str,
    id: &str,
    arn: &str,
    revision: &str,
    token: &str,
) -> Value {
    match operation {
        "UpdateBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": id,
            "Revision": revision,
            "Name": "a status-refusal probe",
        }),
        "SubmitBenefitApplication" => json!({ "Catalog": catalog, "Identifier": id }),
        "RecallBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": id,
            "Reason": "the partner took the application back",
        }),
        "AmendBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": id,
            "Revision": revision,
            "AmendmentReason": "the partner corrected the application",
            "Amendments": [{ "FieldPath": "Name", "NewValue": "amended" }],
        }),
        "CancelBenefitApplication" => json!({
            "Catalog": catalog,
            "ClientToken": token,
            "Identifier": id,
            "Reason": "withdrawn by the partner",
        }),
        "AssociateBenefitApplicationResource" => json!({
            "Catalog": catalog,
            "BenefitApplicationIdentifier": id,
            "ResourceArn": RESOURCE_ARN,
        }),
        "DisassociateBenefitApplicationResource" => json!({
            "Catalog": catalog,
            "BenefitApplicationIdentifier": id,
            "ResourceArn": RESOURCE_ARN,
        }),
        "TagResource" => json!({
            "resourceArn": arn,
            "tags": tag_payload(&[(TAG_KEY, "one construction")]),
        }),
        "UntagResource" => json!({ "resourceArn": arn, "tagKeys": [TAG_KEY] }),
        other => panic!("the table holds no request for {other}"),
    }
}

/// The refusal this operation's own gate builds against the stored application, read out of
/// the harness's live store, and `None` when the stored status admits the change.
fn gate_refusal(harness: &Harness, catalog: &str, id: &str, refused: &Refused) -> Option<String> {
    let state = service_state(&**harness.engine())
        .expect("the in-memory engine carries this service's state");
    let store = state.lock();
    let application = store
        .application(catalog, id)
        .unwrap_or_else(|| panic!("{id:?} names no stored application in {catalog:?}"));
    match refused.gate {
        GateKind::Terminal => terminal_change_refusal(application, refused.action),
        GateKind::Statuses(allowed) => status_change_refusal(application, allowed, refused.action),
    }
    .map(|exception| exception.message)
}

/// Every operation that refuses a change because of the application's status answers with
/// exactly the refusal the one construction builds — persisting nothing — and serves the
/// statuses that admit its change.
#[tokio::test]
async fn every_status_refusal_is_the_one_construction() {
    let harness = Harness::new();
    // The action words the WIRE actually carried, so the census below is read off the
    // emulator's answers rather than off the table that drove them.
    let mut words_on_the_wire: BTreeSet<&str> = BTreeSet::new();
    let mut row = 0usize;

    for refused in &REFUSALS {
        let mut served: BTreeSet<&str> = BTreeSet::new();
        for status in BENEFIT_APPLICATION_STATUS_VALUES {
            let catalog = SEEDED_CATALOGS[row % SEEDED_CATALOGS.len()];
            let case = format!(
                "{} on a {status} application in {catalog}",
                refused.operation
            );
            let id = seed(&harness, &case, catalog, &format!("census-seed-{row}")).await;
            row += 1;
            reach(&harness, &case, catalog, &id, status).await;

            let before = harness.get_in(&case, catalog, &id).await;
            let arn = text(&case, &before, "Arn");
            let revision = text(&case, &before, "Revision");
            let expected = gate_refusal(&harness, catalog, &id, refused);
            let body = request(
                refused.operation,
                catalog,
                &id,
                &arn,
                &revision,
                &format!("census-call-{row}"),
            );
            let (http, out) = harness.call(refused.operation, &body).await;

            let Some(expected) = expected else {
                assert_eq!(
                    http, 200,
                    "case {case:?}: this status admits the change, so expected 200, got {http} \
                     with {out:?}"
                );
                served.insert(status);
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
                "case {case:?}: expected the gate's refusal {expected:?}, got {message:?}"
            );
            // The words are the one construction's, read from the application's id, the
            // status the record is CURRENTLY in, and this call site's own action word.
            assert_eq!(
                message,
                status_conflict_message(&id, status, refused.action),
                "case {case:?}: the refusal must be worded by the one construction, got \
                 {message:?}"
            );
            words_on_the_wire.insert(refused.action);

            let after = harness.get_in(&case, catalog, &id).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused {} must leave the record alone, got {after:?}",
                refused.operation
            );
        }

        // Each call site is LIVE: some modelled status reaches its refusal on the wire, so
        // no row of this table states a refusal the service never makes.
        assert!(
            served.len() < BENEFIT_APPLICATION_STATUS_VALUES.len(),
            "case {:?}: some modelled status must reach this refusal, but every one was \
             served: {served:?}",
            refused.operation
        );
    }

    // Each row of the census answered on the wire, with its own action word and no other: the
    // table states nine distinct changes and the emulator carried all nine of them.
    let declared: BTreeSet<&str> = REFUSALS.iter().map(|refused| refused.action).collect();
    assert_eq!(
        declared.len(),
        REFUSALS.len(),
        "each call site names its own change, got {declared:?} for {} rows",
        REFUSALS.len()
    );
    assert_eq!(
        words_on_the_wire, declared,
        "the status refusals served on the wire must be exactly the table's {declared:?}, got \
         {words_on_the_wire:?}"
    );
}
