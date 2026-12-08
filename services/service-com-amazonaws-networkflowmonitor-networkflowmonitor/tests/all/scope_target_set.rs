// SPDX-License-Identifier: CC0-1.0

//! RULE: a scope's `targets` is a SET keyed by the three members that say WHICH
//! Region-account pair a target is (`region`, `targetIdentifier.targetType` and the
//! account its `targetId` names), so a request naming one pair more than once
//! leaves the record holding it ONCE, in the position it was first named — whether
//! the pair was named by `CreateScope` or added later by `UpdateScope`.
//!
//! The suite drives the rule over a TABLE of `targets` lists that differ along what
//! the rule generalises over (multiplicity, where the repeats sit, how many pairs
//! the list names, and which of the identity's three members differ), reads every
//! record back through `GetScope`, and then pins the consequences of the record
//! being a set: a create and an equivalent create-then-update land on the same
//! `targets`, a pair the create named twice is deletable in one call, and an
//! `@idempotent` replay of a request carrying a repeat still matches its scope.
//!
//! Every call goes over the service's own `restJson1` wire protocol through the one
//! harness this crate shares.

use serde_json::{json, Value};

use crate::harness::{client_token, targets, Emulator, REGION};

/// One `TargetResource` for the (account, Region) pair `account` / `region`, as the
/// wire carries it.
fn target(account: &str, region: &str) -> Value {
    targets(&[(account, region)])[0].clone()
}

/// An account id matching `AccountId`'s own pattern `^[0-9]{12}$`, derived from
/// `seed` so each pair in a case is a distinct account.
fn account(seed: u32) -> String {
    format!("{:012}", 100_000_000_000u64 + u64::from(seed))
}

/// One row of the create-and-read-back table: the `targets` a `CreateScope`
/// carries, and the `targets` the record is expected to hold.
struct Row {
    case: &'static str,
    requested: Vec<Value>,
    stored: Vec<Value>,
}

fn rows() -> Vec<Row> {
    let a = target(&account(1), REGION);
    let b = target(&account(2), REGION);
    let c = target(&account(3), REGION);
    // The same account in another Region, and the same Region with another
    // account: each differs in ONE member of a target's identity, so neither is a
    // repeat of `a`.
    let a_elsewhere = target(&account(1), "eu-west-1");

    // A long list in which every pair is named twice, built as
    // [p0, p0, p1, p1, ...]: the count dimension of the rule.
    let mut pairs_twice = Vec::new();
    let mut pairs_once = Vec::new();
    for seed in 10..30 {
        let pair = target(&account(seed), REGION);
        pairs_twice.push(pair.clone());
        pairs_twice.push(pair.clone());
        pairs_once.push(pair);
    }

    vec![
        Row {
            case: "one pair, named once",
            requested: vec![a.clone()],
            stored: vec![a.clone()],
        },
        Row {
            case: "distinct pairs are all kept, in the order they were named",
            requested: vec![b.clone(), a.clone(), c.clone()],
            stored: vec![b.clone(), a.clone(), c.clone()],
        },
        Row {
            case: "one pair named twice, adjacent",
            requested: vec![a.clone(), a.clone()],
            stored: vec![a.clone()],
        },
        Row {
            case: "one pair named three times",
            requested: vec![a.clone(), a.clone(), a.clone()],
            stored: vec![a.clone()],
        },
        Row {
            case: "a repeat separated by another pair keeps the first position",
            requested: vec![a.clone(), b.clone(), a.clone()],
            stored: vec![a.clone(), b.clone()],
        },
        Row {
            case: "several pairs repeated out of order",
            requested: vec![
                a.clone(),
                b.clone(),
                c.clone(),
                b.clone(),
                a.clone(),
                c.clone(),
            ],
            stored: vec![a.clone(), b.clone(), c.clone()],
        },
        Row {
            case: "the same account in two Regions is two targets",
            requested: vec![a.clone(), a_elsewhere.clone(), a.clone()],
            stored: vec![a.clone(), a_elsewhere.clone()],
        },
        Row {
            case: "the same Region with two accounts is two targets",
            requested: vec![a.clone(), b.clone(), b.clone()],
            stored: vec![a.clone(), b.clone()],
        },
        Row {
            case: "twenty pairs, each named twice",
            requested: pairs_twice,
            stored: pairs_once,
        },
    ]
}

#[tokio::test]
async fn creating_a_scope_stores_its_targets_as_a_set() {
    for (index, row) in rows().into_iter().enumerate() {
        // One store per row: a scope is a per-account/Region singleton, so each
        // row's create claims the slot of its own emulator.
        let emulator = Emulator::new();
        let created = emulator
            .create_scope(json!({
                "targets": Value::Array(row.requested.clone()),
                "clientToken": client_token(900 + index as u32),
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200, got {} with body {}",
            row.case, created.status, created.body
        );

        let scope_id = created.text("scopeId");
        let read = emulator.get_scope(&scope_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected the scope to read back with 200, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_eq!(
            read.member("targets"),
            &Value::Array(row.stored.clone()),
            "case {:?}: expected the request's targets as a set, got {:?}",
            row.case,
            read.member("targets")
        );
    }
}

#[tokio::test]
async fn a_created_scope_holds_what_an_updated_one_grows_to() {
    let first = target(&account(1), REGION);
    let second = target(&account(2), REGION);

    // Created naming the second pair twice...
    let grown_at_create = Emulator::new();
    let created = grown_at_create
        .create_scope(json!({
            "targets": json!([first.clone(), second.clone(), second.clone()]),
            "clientToken": client_token(930),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "the create naming a pair twice must be accepted: got {} with body {}",
        created.status, created.body
    );
    let at_create = grown_at_create.get_scope(&created.text("scopeId")).await;

    // ...and created with one pair, then grown to the second by an update: the two
    // records hold the same targets.
    let grown_by_update = Emulator::new();
    let seed = grown_by_update
        .create_scope(json!({
            "targets": json!([first.clone()]),
            "clientToken": client_token(931),
        }))
        .await;
    assert_eq!(
        seed.status, 200,
        "the seed scope must be created: got {} with body {}",
        seed.status, seed.body
    );
    let updated = grown_by_update
        .update_scope(
            &seed.text("scopeId"),
            json!({ "resourcesToAdd": [second.clone()] }),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "the update adding the second pair must be accepted: got {} with body {}",
        updated.status, updated.body
    );
    let by_update = grown_by_update.get_scope(&seed.text("scopeId")).await;

    assert_eq!(
        at_create.member("targets"),
        by_update.member("targets"),
        "case {:?}: a create naming a pair twice must hold what an update grows to, got {:?} \
         and {:?}",
        "created with a repeat vs grown by an update",
        at_create.member("targets"),
        by_update.member("targets")
    );
}

#[tokio::test]
async fn a_pair_named_twice_at_create_is_held_once_by_every_later_call() {
    let kept = target(&account(1), REGION);
    let repeated = target(&account(2), REGION);

    let emulator = Emulator::new();
    let created = emulator
        .create_scope(json!({
            "targets": json!([kept.clone(), repeated.clone(), repeated.clone()]),
            "clientToken": client_token(940),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "the create naming a pair twice must be accepted: got {} with body {}",
        created.status, created.body
    );
    let scope_id = created.text("scopeId");

    // The pair is held, so adding it again asks for something already true.
    let re_added = emulator
        .update_scope(&scope_id, json!({ "resourcesToAdd": [repeated.clone()] }))
        .await;
    assert_eq!(
        re_added.status, 400,
        "case {:?}: expected 400, got {} with body {}",
        "re-adding a pair the create named twice",
        re_added.status,
        re_added.body
    );

    // ...and it is held ONCE, so one deletion removes it and leaves the rest.
    let deleted = emulator
        .update_scope(&scope_id, json!({ "resourcesToDelete": [repeated.clone()] }))
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {:?}: expected 200, got {} with body {}",
        "deleting the repeated pair",
        deleted.status,
        deleted.body
    );
    let read = emulator.get_scope(&scope_id).await;
    assert_eq!(
        read.member("targets"),
        &json!([kept.clone()]),
        "case {:?}: expected only the other pair to remain, got {:?}",
        "deleting the repeated pair",
        read.member("targets")
    );

    // With the pair gone from the record, it is addable again — which it would not
    // be if a second copy had stayed behind.
    let added_back = emulator
        .update_scope(&scope_id, json!({ "resourcesToAdd": [repeated.clone()] }))
        .await;
    assert_eq!(
        added_back.status, 200,
        "case {:?}: expected 200, got {} with body {}",
        "adding the deleted pair back",
        added_back.status,
        added_back.body
    );
    let read = emulator.get_scope(&scope_id).await;
    assert_eq!(
        read.member("targets"),
        &json!([kept.clone(), repeated.clone()]),
        "case {:?}: expected both pairs once, got {:?}",
        "adding the deleted pair back",
        read.member("targets")
    );
}

#[tokio::test]
async fn an_idempotent_replay_is_compared_against_the_targets_a_create_stores() {
    let first = target(&account(1), REGION);
    let second = target(&account(2), REGION);
    let token = client_token(950);

    let emulator = Emulator::new();
    let created = emulator
        .create_scope(json!({
            "targets": json!([first.clone(), second.clone(), first.clone()]),
            "clientToken": token.clone(),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "the create naming a pair twice must be accepted: got {} with body {}",
        created.status, created.body
    );
    let scope_id = created.text("scopeId");

    // The request compared in the form a create STORES it, so each of these is the
    // same ask as the one that minted the scope.
    for (case, replayed) in [
        (
            "the very same list, repeat included",
            json!([first.clone(), second.clone(), first.clone()]),
        ),
        (
            "the same pairs with the repeat dropped",
            json!([first.clone(), second.clone()]),
        ),
        (
            "the same pairs with the repeat moved",
            json!([first.clone(), first.clone(), second.clone()]),
        ),
    ] {
        let replay = emulator
            .create_scope(json!({ "targets": replayed, "clientToken": token.clone() }))
            .await;
        assert_eq!(
            replay.status, 200,
            "case {case:?}: expected the replay to answer 200, got {} with body {}",
            replay.status, replay.body
        );
        assert_eq!(
            replay.text("scopeId"),
            scope_id,
            "case {case:?}: expected the scope the token already minted, got {:?}",
            replay.text("scopeId")
        );
    }

    // A list naming DIFFERENT pairs is a different ask, so the token conflicts
    // rather than quietly answering with the first call's scope.
    let conflicting = emulator
        .create_scope(json!({
            "targets": json!([first.clone()]),
            "clientToken": token.clone(),
        }))
        .await;
    assert_eq!(
        conflicting.status, 409,
        "case {:?}: expected 409, got {} with body {}",
        "the token reused for a different target set",
        conflicting.status,
        conflicting.body
    );
    assert!(
        conflicting.is_error("ConflictException"),
        "case {:?}: expected ConflictException, got {:?} / body {}",
        "the token reused for a different target set",
        conflicting.error_type,
        conflicting.body
    );
}
