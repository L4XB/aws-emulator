// SPDX-License-Identifier: CC0-1.0

//! RULE: every write path of a scope's `targets` is held to the SAME rules, so no
//! call can store a target list another call would refuse to leave behind. The two
//! rules a `targets` list is held to are the ceiling one scope holds
//! (`state::MAX_SCOPE_TARGETS`) and the Region rule — a target names the Region the
//! request is made in — and `CreateScope` decides both on the list it would store,
//! exactly as `UpdateScope` decides them on the list it would leave behind.
//!
//! The ceiling is measured on the number of targets the REQUEST names, as
//! `UpdateScope` measures the lists its own request names: the repeats among them
//! fold away into what the record stores, not into what the ceiling is decided on.
//!
//! The suite drives the rules over TABLES that differ along what they generalise
//! over: the number of targets a create names (on both sides of the ceiling, at it,
//! and at the maximum the model's own `@length(1, 1000)` lets reach a handler, plus
//! lists whose repeats fold away, one within the ceiling and one past it), and the Region a target names against
//! the Region the request is signed for (one foreign target, a foreign one among
//! valid ones in either position, and every target foreign — under three credential
//! scopes, so the rule is about the Region the REQUEST is made in and not about a
//! constant). Every refusal is checked to have stored NOTHING: the Region's scope
//! slot is still free afterwards.
//!
//! The last test is the consequence the two rules have together: a scope created at
//! the ceiling is still editable, because `UpdateScope` decides the ceiling on the
//! merged list and the create can no longer leave a record past it.
//!
//! Every call goes over the service's own `restJson1` wire protocol through the one
//! harness this crate shares.

use serde_json::{json, Value};

use crate::harness::{extra_region, targets, Answer, Emulator, REGION};

/// The ceiling one scope's `targets` is held to, read from the crate so this suite
/// cannot drift from the constant the handlers decide with.
const CEILING: usize =
    service_com_amazonaws_networkflowmonitor_networkflowmonitor::state::MAX_SCOPE_TARGETS;

/// `TargetResourceList`'s own `@length` maximum
/// (`smithy_query(query="operation",operation="CreateScope")`: `@length(1, 1000)`),
/// the longest list the boundary validator lets reach the handler at all.
const MODEL_MAXIMUM: usize = 1000;

/// An account id matching `AccountId`'s own pattern `^[0-9]{12}$`, derived from
/// `seed` so every target of a list names a distinct account.
fn account(seed: usize) -> String {
    format!("{:012}", 100_000_000_000u64 + seed as u64)
}

/// `count` targets, each naming its own account in `region`.
fn distinct_targets(count: usize, region: &str) -> Value {
    let accounts: Vec<String> = (0..count).map(account).collect();
    let pairs: Vec<(&str, &str)> = accounts
        .iter()
        .map(|account| (account.as_str(), region))
        .collect();
    targets(&pairs)
}

/// How many targets a `targets` member carries.
fn count_of(value: &Value) -> usize {
    value.as_array().map_or(0, Vec::len)
}

/// Assert `answer` is the modelled 400 for a member this service will not accept,
/// carrying `sentence` and nothing after it.
fn assert_validation(case: &str, answer: &Answer, sentence: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected 400, got {} with body {}",
        answer.status, answer.body
    );
    assert!(
        answer.is_error("ValidationException"),
        "case {case:?}: expected ValidationException, got {:?} / body {}",
        answer.error_type,
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        sentence,
        "case {case:?}: expected the refusal sentence {sentence:?}, got {:?}",
        answer.sentence()
    );
}

/// Assert the Region `region` still has its scope slot free in `emulator`: a create
/// of one target there is accepted, which it could not be if the refused create had
/// stored a record. Answers the `scopeId` so a caller can read the record back.
async fn assert_slot_still_free(case: &str, emulator: &Emulator, region: &str) -> String {
    let created = emulator
        .create_scope_in(region, json!({ "targets": distinct_targets(1, region) }))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: a refused create must store nothing, so {region}'s slot must still \
         take a scope, got {} with body {}",
        created.status, created.body
    );
    created.text("scopeId")
}

/// `distinct` accounts in [`REGION`], each named TWICE: the list carries twice
/// `distinct` targets on the wire and folds away to `distinct` identities, which is
/// how a row tells the length the request names from the set it would store.
fn doubled_targets(distinct: usize) -> Value {
    let mut repeated: Vec<Value> = Vec::new();
    for target in distinct_targets(distinct, REGION).as_array().expect("a list") {
        repeated.push(target.clone());
        repeated.push(target.clone());
    }
    Value::Array(repeated)
}

/// One row of the ceiling table: how many targets the create names, how many
/// DISTINCT ones that is, and whether the create is accepted.
struct CeilingRow {
    case: &'static str,
    /// The `targets` list the create carries.
    requested: Value,
    /// How many targets that list NAMES — what the ceiling is measured on and what
    /// the refusal counts.
    named: usize,
    /// The number of distinct targets it names — what the stored record holds when
    /// the create is accepted.
    distinct: usize,
    accepted: bool,
}

fn ceiling_rows() -> Vec<CeilingRow> {
    vec![
        CeilingRow {
            case: "one target",
            requested: distinct_targets(1, REGION),
            named: 1,
            distinct: 1,
            accepted: true,
        },
        CeilingRow {
            case: "one target below the ceiling",
            requested: distinct_targets(CEILING - 1, REGION),
            named: CEILING - 1,
            distinct: CEILING - 1,
            accepted: true,
        },
        CeilingRow {
            case: "exactly the ceiling",
            requested: distinct_targets(CEILING, REGION),
            named: CEILING,
            distinct: CEILING,
            accepted: true,
        },
        CeilingRow {
            case: "the ceiling on the wire, every pair named twice: the repeats fold away into \
                   what is stored",
            requested: doubled_targets(CEILING / 2),
            named: CEILING,
            distinct: CEILING / 2,
            accepted: true,
        },
        CeilingRow {
            case: "one target past the ceiling",
            requested: distinct_targets(CEILING + 1, REGION),
            named: CEILING + 1,
            distinct: CEILING + 1,
            accepted: false,
        },
        CeilingRow {
            case: "twice the ceiling on the wire, every pair named twice: the ceiling is \
                   measured on the length the request names",
            requested: doubled_targets(CEILING),
            named: CEILING * 2,
            distinct: CEILING,
            accepted: false,
        },
        CeilingRow {
            case: "twice the ceiling, every target distinct",
            requested: distinct_targets(CEILING * 2, REGION),
            named: CEILING * 2,
            distinct: CEILING * 2,
            accepted: false,
        },
        CeilingRow {
            case: "the model's own list maximum",
            requested: distinct_targets(MODEL_MAXIMUM, REGION),
            named: MODEL_MAXIMUM,
            distinct: MODEL_MAXIMUM,
            accepted: false,
        },
    ]
}

#[tokio::test]
async fn create_scope_refuses_more_targets_than_one_scope_holds() {
    for row in ceiling_rows() {
        // A store per row: a scope is a per-account/Region singleton, so each row's
        // create asks for the slot of its own emulator.
        let emulator = Emulator::new();
        let created = emulator
            .create_scope(json!({ "targets": row.requested.clone() }))
            .await;

        if row.accepted {
            assert_eq!(
                created.status, 200,
                "case {:?}: a list this service holds must be accepted, got {} with body {}",
                row.case, created.status, created.body
            );
            // The record really holds what was asked for, read back through the
            // reader that serves one scope by id.
            let read = emulator.get_scope(&created.text("scopeId")).await;
            assert_eq!(
                count_of(read.member("targets")),
                row.distinct,
                "case {:?}: expected {} stored targets, got {}",
                row.case,
                row.distinct,
                count_of(read.member("targets"))
            );
            continue;
        }

        // The refusal names the member and counts the targets the request named.
        assert_validation(
            row.case,
            &created,
            &format!(
                "targets: {} targets, more than the {CEILING} one scope holds in this emulator",
                row.named
            ),
        );
        // Nothing was stored: the Region's slot is free, and the store holds exactly
        // the one scope that then claims it.
        let scope_id = assert_slot_still_free(row.case, &emulator, REGION).await;
        let read = emulator.get_scope(&scope_id).await;
        assert_eq!(
            count_of(read.member("targets")),
            1,
            "case {:?}: the scope that took the free slot is the one-target one, got {}",
            row.case,
            count_of(read.member("targets"))
        );
    }
}

/// One row of the Region table: the `targets` a create carries, given the Region the
/// request is signed for and a Region it is not.
struct RegionRow {
    case: &'static str,
    requested: Value,
}

fn region_rows(signed: &str, foreign: &str, other_foreign: &str) -> Vec<RegionRow> {
    let here = distinct_targets(1, signed);
    let there = distinct_targets(1, foreign);
    vec![
        RegionRow {
            case: "a single target in another Region",
            requested: there.clone(),
        },
        RegionRow {
            case: "a single target in a third Region",
            requested: distinct_targets(1, other_foreign),
        },
        RegionRow {
            case: "a valid target first, a foreign one second",
            requested: json!([here[0].clone(), there[0].clone()]),
        },
        RegionRow {
            case: "a foreign target first, a valid one second",
            requested: json!([there[0].clone(), here[0].clone()]),
        },
        RegionRow {
            case: "every target of a three-target list foreign",
            requested: distinct_targets(3, foreign),
        },
    ]
}

/// The one sentence a target naming another Region is refused with, whichever call
/// carried it — `UpdateScope` answers the same one for an addition
/// (`control_plane_updates.rs`).
const CROSS_REGION: &str = "invalid input -> (invalid targets -> (The target region must match \
                            the service region -> (for the specified target resource)))";

#[tokio::test]
async fn create_scope_refuses_a_target_from_another_region() {
    // The rule is about the Region the REQUEST is made in, not about a constant: the
    // same target is refused under one credential scope and stored under another.
    for signed in [REGION, extra_region(4), extra_region(9)] {
        let foreign = if signed == extra_region(0) {
            extra_region(1)
        } else {
            extra_region(0)
        };
        let other_foreign = if signed == extra_region(2) {
            extra_region(3)
        } else {
            extra_region(2)
        };

        for row in region_rows(signed, foreign, other_foreign) {
            let case = format!("signed {signed}: {}", row.case);
            // A store per row, so each row's refusal is judged against an empty
            // store rather than against what an earlier row left.
            let emulator = Emulator::new_in(signed);
            let answer = emulator
                .create_scope(json!({ "targets": row.requested.clone() }))
                .await;
            assert_validation(&case, &answer, CROSS_REGION);
            // The refused create stored nothing: the signed Region's slot is free.
            assert_slot_still_free(&case, &emulator, signed).await;
        }

        // The same list, named for the Region the request IS made in, is stored —
        // so the refusals above are about the Region and nothing else.
        let emulator = Emulator::new_in(signed);
        let accepted = emulator
            .create_scope(json!({ "targets": distinct_targets(3, signed) }))
            .await;
        assert_eq!(
            accepted.status, 200,
            "signed {signed:?}: targets in the request's own Region must be stored, got {} \
             with body {}",
            accepted.status, accepted.body
        );
        let read = emulator.get_scope(&accepted.text("scopeId")).await;
        assert_eq!(
            count_of(read.member("targets")),
            3,
            "signed {signed:?}: expected the three targets stored, got {}",
            count_of(read.member("targets"))
        );
    }
}

#[tokio::test]
async fn a_scope_created_at_the_ceiling_is_still_editable() {
    // The two rules together: because the create cannot leave a record past the
    // ceiling, no stored scope is one `UpdateScope` must refuse to edit — not even a
    // request that carries no addition at all, which the update also decides the
    // ceiling on.
    let emulator = Emulator::new();
    let full = distinct_targets(CEILING, REGION);
    let created = emulator
        .create_scope(json!({ "targets": full.clone() }))
        .await;
    assert_eq!(
        created.status, 200,
        "a scope at the ceiling must be created, got {} with body {}",
        created.status, created.body
    );
    let scope_id = created.text("scopeId");

    // A delete-only request: it shrinks the list, so it is accepted and lands.
    let one = full[0].clone();
    let shrunk = emulator
        .update_scope(&scope_id, json!({ "resourcesToDelete": [one.clone()] }))
        .await;
    assert_eq!(
        shrunk.status, 200,
        "a delete-only update of a scope at the ceiling must be accepted, got {} with body {}",
        shrunk.status, shrunk.body
    );
    let read = emulator.get_scope(&scope_id).await;
    assert_eq!(
        count_of(read.member("targets")),
        CEILING - 1,
        "the removal must land, got {} targets",
        count_of(read.member("targets"))
    );

    // ...and the freed room takes the target back, so the record is editable in both
    // directions.
    let regrown = emulator
        .update_scope(&scope_id, json!({ "resourcesToAdd": [one] }))
        .await;
    assert_eq!(
        regrown.status, 200,
        "adding the target back must be accepted, got {} with body {}",
        regrown.status, regrown.body
    );
    let read = emulator.get_scope(&scope_id).await;
    assert_eq!(
        count_of(read.member("targets")),
        CEILING,
        "the re-added target must land, got {} targets",
        count_of(read.member("targets"))
    );
}
