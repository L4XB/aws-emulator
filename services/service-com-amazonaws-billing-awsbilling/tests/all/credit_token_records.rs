// SPDX-License-Identifier: CC0-1.0

//! The admission rule every `clientToken` record store of this service's credit
//! plane follows, driven end to end through an operation of each store.
//!
//! `SplitCredit` and `TransferCredit` each remember what one completed call did
//! under the `clientToken` that performed it, so that a retry performs nothing
//! further, and each of those records is kept under one ceiling. Both stores
//! admit a record by the SAME rule, which is why it is computed in one place:
//! a token the store already remembers takes the slot it is already using, a
//! request carrying no token is remembered under none, so neither needs room,
//! and a token the store does not remember is admitted only below the ceiling —
//! past it the call is refused BEFORE it changes anything, so no caller is
//! answered with a change this emulator could not answer a retry for.
//!
//! The rows span what that rule generalises over: which of the two operations
//! is called, whether its record store is already at its ceiling, and whether
//! the request carries a token at all (and, over the stores themselves, a token
//! the store already holds).
//!
//! The wire harness (`call`, `error_code`, `ACCOUNT_ID`) and the credit builder
//! are the ones `billing_views.rs` and `credits.rs` own.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{
    CreditAmount, CreditSplit, CreditSplitChild, CreditSplitPortion, CreditTransfer,
    MAX_CREDIT_SPLITS, MAX_CREDIT_TRANSFERS,
};
use service_com_amazonaws_billing_awsbilling::{
    ComAmazonawsBillingAwsbillingState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, error_code, ACCOUNT_ID};
use crate::credits::{credit, seed};

/// A linked account of the same consolidated billing family as the caller — the
/// destination a transfer moves a credit to.
const MEMBER_ACCOUNT: &str = "210987654321";

/// The `creditId` every row's credit is held under.
const CREDIT_ID: &str = "1";

/// The balance that credit carries, enough for two portions of the documented
/// minimum (`SplitPortion$amount`: "each portion must be at least 100.00 in the
/// currency of the credit").
const BALANCE: &str = "600.00";

/// The modeled error a call this emulator has no room to remember is refused
/// with — the server error naming the emulator's own bound, the request being
/// perfectly valid.
const RECORD_FULL_CODE: &str = "InternalServerException";

/// One router over ONE shared engine, holding one credit of [`ACCOUNT_ID`] with
/// [`BALANCE`] unreserved and a consolidated billing family of the caller plus
/// [`MEMBER_ACCOUNT`].
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    {
        let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
        let mut state = state.lock();
        state
            .consolidated_billing_family
            .insert(MEMBER_ACCOUNT.to_string(), "Linked Account".to_string());
    }
    let mut one = credit(CREDIT_ID, ACCOUNT_ID);
    one.initial_amount = CreditAmount {
        currency_code: "USD".to_string(),
        currency_amount: BALANCE.to_string(),
    };
    one.remaining_amount = one.initial_amount.clone();
    seed(&engine, vec![one]);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// A `SplitCredit` call dividing the credit into two equal portions, under
/// `client_token` when one is given.
async fn split(router: &MultiServiceRouter, client_token: Option<&str>) -> (u16, Value) {
    let mut body = json!({
        "creditId": CREDIT_ID,
        "portions": [{ "amount": "300.00" }, { "amount": "300.00" }],
    });
    if let Some(token) = client_token {
        body["clientToken"] = json!(token);
    }
    call(router, "SplitCredit", &body).await
}

/// A `TransferCredit` call moving the credit to [`MEMBER_ACCOUNT`], under
/// `client_token` when one is given.
async fn transfer(router: &MultiServiceRouter, client_token: Option<&str>) -> (u16, Value) {
    let mut body = json!({
        "creditId": CREDIT_ID,
        "destinationAccountId": MEMBER_ACCOUNT,
    });
    if let Some(token) = client_token {
        body["clientToken"] = json!(token);
    }
    call(router, "TransferCredit", &body).await
}

/// One completed split, as a record store holds one.
fn a_split_record() -> CreditSplit {
    CreditSplit {
        parent_credit_id: CREDIT_ID.to_string(),
        portions: vec![CreditSplitPortion {
            amount: BALANCE.to_string(),
            description: None,
        }],
        children: vec![CreditSplitChild {
            credit_id: CREDIT_ID.to_string(),
            amount: BALANCE.to_string(),
        }],
    }
}

/// One completed transfer, as a record store holds one.
fn a_transfer_record() -> CreditTransfer {
    CreditTransfer {
        source_credit_id: CREDIT_ID.to_string(),
        destination_account_id: MEMBER_ACCOUNT.to_string(),
        amount: BALANCE.to_string(),
    }
}

/// Fill the split record store to its ceiling, under tokens of this fixture's
/// own, through the writer the operation itself records with.
fn fill_split_records(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    while state.credit_splits.len() < MAX_CREDIT_SPLITS {
        let token = format!("filler-split-{}", state.credit_splits.len());
        assert!(
            state.record_credit_split(token.clone(), a_split_record()),
            "case {token:?}: a store below its ceiling must keep the record"
        );
    }
}

/// Fill the transfer record store to its ceiling, the same way.
fn fill_transfer_records(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    while state.credit_transfers.len() < MAX_CREDIT_TRANSFERS {
        let token = format!("filler-transfer-{}", state.credit_transfers.len());
        assert!(
            state.record_credit_transfer(token.clone(), a_transfer_record()),
            "case {token:?}: a store below its ceiling must keep the record"
        );
    }
}

/// How many credits the ledger holds, and who owns the credit under
/// [`CREDIT_ID`] — what a refused call must leave exactly as it stood.
fn ledger(engine: &Arc<engine::InMemoryEngine>) -> (usize, Option<String>) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let state = state.lock();
    (
        state.credits.len(),
        state
            .credit_of_id(CREDIT_ID)
            .map(|held| held.account_id.clone()),
    )
}

/// Which operation a row drives, and the ceiling-filling of its own record
/// store.
#[derive(Debug, Clone, Copy)]
enum Writer {
    Split,
    Transfer,
}

impl Writer {
    /// Every operation whose completed calls are remembered under a
    /// `clientToken` by the credit plane.
    const ALL: [Writer; 2] = [Writer::Split, Writer::Transfer];

    /// Send the call this operation is driven by.
    async fn call(self, router: &MultiServiceRouter, client_token: Option<&str>) -> (u16, Value) {
        match self {
            Writer::Split => split(router, client_token).await,
            Writer::Transfer => transfer(router, client_token).await,
        }
    }

    /// Put this operation's record store at its ceiling.
    fn fill(self, engine: &Arc<engine::InMemoryEngine>) {
        match self {
            Writer::Split => fill_split_records(engine),
            Writer::Transfer => fill_transfer_records(engine),
        }
    }
}

/// A fresh token needs a slot, so the call is refused once the store that would
/// remember it is at its ceiling — and refused BEFORE anything changes.
///
/// Driven through an operation of EACH of the two record stores, which admit a
/// record by the one shared rule.
#[tokio::test]
async fn a_fresh_client_token_is_refused_by_a_record_store_at_its_ceiling() {
    for writer in Writer::ALL {
        let (router, _engine) = emulator();
        let (status, body) = writer.call(&router, Some("a-token-not-yet-remembered")).await;
        assert_eq!(
            status, 200,
            "case {writer:?} below the ceiling: the call must be performed, got {status} {body:?}"
        );

        let (router, engine) = emulator();
        writer.fill(&engine);
        let before = ledger(&engine);
        let (status, body) = writer.call(&router, Some("a-token-not-yet-remembered")).await;
        assert_eq!(
            status, 500,
            "case {writer:?} at the ceiling: a fresh token must be refused, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            RECORD_FULL_CODE,
            "case {writer:?} at the ceiling: the refusal must be the modeled server error, \
             got {body:?}"
        );
        assert_eq!(
            ledger(&engine),
            before,
            "case {writer:?} at the ceiling: a refused call must change nothing"
        );
    }
}

/// A request carrying NO token is remembered under none, so it needs no slot:
/// it is performed whatever the record store already holds.
#[tokio::test]
async fn a_call_carrying_no_client_token_is_performed_by_a_record_store_at_its_ceiling() {
    for writer in Writer::ALL {
        let (router, engine) = emulator();
        writer.fill(&engine);
        let before = ledger(&engine);

        let (status, body) = writer.call(&router, None).await;
        assert_eq!(
            status, 200,
            "case {writer:?} with no token: the call must be performed, got {status} {body:?}"
        );
        assert_ne!(
            ledger(&engine),
            before,
            "case {writer:?} with no token: the performed call must change the ledger it \
             reported on, got {body:?}"
        );
    }
}

/// A token a store already remembers takes the slot it is already using, so it
/// needs no room: the predicate admits it and the write keeps it even at the
/// ceiling, while a token the store does not hold is refused by both — one rule,
/// asked of each of the two stores.
#[test]
fn a_token_a_record_store_already_remembers_needs_no_room_in_either_store() {
    let held = "a-token-already-remembered";
    let fresh = "a-token-not-yet-remembered";

    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();

    assert!(
        state.record_credit_split(held.to_string(), a_split_record()),
        "case \"split, empty store\": the first record must be kept"
    );
    assert!(
        state.record_credit_transfer(held.to_string(), a_transfer_record()),
        "case \"transfer, empty store\": the first record must be kept"
    );
    while state.credit_splits.len() < MAX_CREDIT_SPLITS {
        let token = format!("filler-split-{}", state.credit_splits.len());
        assert!(
            state.record_credit_split(token, a_split_record()),
            "case \"split, below the ceiling\": the record must be kept"
        );
    }
    while state.credit_transfers.len() < MAX_CREDIT_TRANSFERS {
        let token = format!("filler-transfer-{}", state.credit_transfers.len());
        assert!(
            state.record_credit_transfer(token, a_transfer_record()),
            "case \"transfer, below the ceiling\": the record must be kept"
        );
    }

    for (case, held_room, fresh_room, none_room) in [
        (
            "split",
            state.has_room_for_a_credit_split(Some(held)),
            state.has_room_for_a_credit_split(Some(fresh)),
            state.has_room_for_a_credit_split(None),
        ),
        (
            "transfer",
            state.has_room_for_a_credit_transfer(Some(held)),
            state.has_room_for_a_credit_transfer(Some(fresh)),
            state.has_room_for_a_credit_transfer(None),
        ),
    ] {
        assert!(
            held_room,
            "case {case:?}: a token the store already remembers must need no room, got false"
        );
        assert!(
            !fresh_room,
            "case {case:?}: a token the store does not remember must need a slot it lacks, \
             got true"
        );
        assert!(
            none_room,
            "case {case:?}: a request carrying no token must need no room, got false"
        );
    }

    assert!(
        state.record_credit_split(held.to_string(), a_split_record()),
        "case \"split, at the ceiling\": a token already remembered must be kept"
    );
    assert!(
        state.record_credit_transfer(held.to_string(), a_transfer_record()),
        "case \"transfer, at the ceiling\": a token already remembered must be kept"
    );
    assert!(
        !state.record_credit_split(fresh.to_string(), a_split_record()),
        "case \"split, at the ceiling\": a token not remembered must be refused, with no \
         record kept"
    );
    assert!(
        !state.record_credit_transfer(fresh.to_string(), a_transfer_record()),
        "case \"transfer, at the ceiling\": a token not remembered must be refused, with no \
         record kept"
    );
    assert_eq!(
        state.credit_splits.len(),
        MAX_CREDIT_SPLITS,
        "case \"split, at the ceiling\": a refused write must keep the store at its ceiling"
    );
    assert_eq!(
        state.credit_transfers.len(),
        MAX_CREDIT_TRANSFERS,
        "case \"transfer, at the ceiling\": a refused write must keep the store at its ceiling"
    );
}
