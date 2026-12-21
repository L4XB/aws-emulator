// SPDX-License-Identifier: CC0-1.0

//! What AUTHORIZES a `BatchGetInvoiceProfile` read, stated as an INVARIANT over a whole
//! organization rather than one account at a time, and driven end to end over this service's
//! wire protocol (`POST /` with `X-Amz-Target: Invoicing.BatchGetInvoiceProfile` and an
//! awsJson1_0 body, through the same `MultiServiceRouter` the production router uses).
//!
//! RULE: **the accounts a requester may be answered an invoice profile for are exactly the
//! account its request is SIGNED FOR together with the accounts this service's STORED
//! configurations link into its organization — each live invoice unit's `InvoiceReceiver` and
//! every retained rule's `LinkedAccounts` — and no
//! others. The operation is documented "This gets the invoice profile associated with a set of
//! accounts. The accounts must be linked accounts under the requester management account
//! organization" (`smithy_query(query="doc", shape="BatchGetInvoiceProfile")`), which scopes the
//! read to the requester's own organization: the requester is inside it whatever is stored, and
//! for every other account id the linkage is a stored fact. A request naming
//! an id outside the set is refused WHOLE with the modelled `AccessDeniedException`
//! (HTTP 403), naming the requester and the first such id in request order, and reports no
//! `Profiles` member at all.**
//!
//! Each world below is built by WRITES and its readable set is computed from those writes
//! rather than from the emulator's answer, then every id of the world's universe is probed —
//! the ids each source links, the ids a delete took back out, an id named only as a
//! `BillSourceAccounts` entry, an id named nowhere, and the account the request is signed for
//! in both roles: linked by a configuration in one world and named only as a bill-source entry
//! in the other, where the identity alone keeps it readable.
//!
//! The wire harness is the one `wire_envelope_and_error_detail.rs` builds; `tests/all/main.rs`
//! picks this file up, so it is reached through `crate::<suite>`.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::wire_envelope_and_error_detail::{call, emulator, Answer};

/// The account the caller authenticates as, read from the one source of truth for the identity
/// this emulator presents rather than spelled as a literal.
fn own_account() -> String {
    engine::emulator_account_id().to_string()
}

/// An account id of the modelled `AccountIdString` form (`@pattern ^\d{12}$`,
/// `smithy_query(query="shape", shape="AccountIdString")`), derived from a row index. The
/// offset keeps every generated id distinct from the account the caller authenticates as,
/// which is all zeroes.
fn account(index: usize) -> String {
    format!("{:012}", 800 + index)
}

/// The refusal sentence: the requester, then the account it may not read.
fn not_authorized_message(refused: &str) -> String {
    format!(
        "Account {} is not authorized to access resources for account {refused}",
        own_account()
    )
}

/// `BatchGetInvoiceProfile` for `accounts`.
async fn batch_get(router: &MultiServiceRouter, accounts: &[String]) -> Answer {
    call(
        router,
        "BatchGetInvoiceProfile",
        &json!({"AccountIds": accounts}),
    )
    .await
}

/// A call that must succeed, answering its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let answer = call(router, operation, body).await;
    assert_eq!(
        answer.status, 200,
        "case {operation} {body}: expected HTTP 200, got {answer:?}"
    );
    answer.body
}

/// Create one invoice unit naming `receiver`, linking `linked` and naming `bill_source` as
/// bill-source accounts, answering its ARN.
async fn create_unit(
    router: &MultiServiceRouter,
    name: &str,
    receiver: &str,
    linked: &[String],
    bill_source: &[String],
) -> String {
    let mut rule = serde_json::Map::new();
    if !linked.is_empty() {
        rule.insert("LinkedAccounts".to_string(), json!(linked));
    }
    if !bill_source.is_empty() {
        rule.insert("BillSourceAccounts".to_string(), json!(bill_source));
    }
    let created = ok(
        router,
        "CreateInvoiceUnit",
        &json!({
            "Name": name,
            "InvoiceReceiver": receiver,
            "TaxInheritanceDisabled": false,
            "Rule": Value::Object(rule),
            "ClientToken": format!("stored-union-{name}"),
        }),
    )
    .await;
    created
        .get("InvoiceUnitArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected an InvoiceUnitArn in {created}"))
        .to_string()
}

/// One organization to assert the invariant over: what its writes left LINKED, the accounts a
/// requester may be READ about (those links plus the account its request is signed for), and the
/// whole universe of ids the rows probe (the readable ones and the ones outside the set).
struct World {
    linked: BTreeSet<String>,
    readable: BTreeSet<String>,
    universe: Vec<String>,
}

/// Build the organization, with the account the request is signed for linked or not as
/// `link_the_signing_account` says — the one thing that differs between the two worlds.
///
/// Every account is linked into at most ONE invoice unit, which is the rule a write of a unit
/// is held to, so each id below belongs to a single unit.
async fn build(router: &MultiServiceRouter, link_the_signing_account: bool) -> World {
    let own = own_account();
    let mut linked = BTreeSet::new();

    // An invoice unit's `InvoiceReceiver` and the entries of its rule's `LinkedAccounts`.
    create_unit(router, "union-one", &account(1), &[account(2), account(3)], &[]).await;
    linked.extend([account(1), account(2), account(3)]);

    // A rule a later update supersedes: the account it dropped left that unit's rule, not the
    // organization, so the retained configuration still links it.
    let superseded = create_unit(router, "union-two", &account(4), &[account(5)], &[]).await;
    ok(
        router,
        "UpdateInvoiceUnit",
        &json!({
            "InvoiceUnitArn": superseded,
            "Rule": {"LinkedAccounts": [account(6)]},
            "ClientToken": "stored-union-update",
        }),
    )
    .await;
    linked.extend([account(4), account(5), account(6)]);

    // A unit deleted again takes its accounts with it: neither its receiver nor its linked
    // account is in the organization afterwards.
    let retired = create_unit(router, "union-three", &account(7), &[account(8)], &[]).await;
    ok(
        router,
        "DeleteInvoiceUnit",
        &json!({"InvoiceUnitArn": retired, "ClientToken": "stored-union-delete"}),
    )
    .await;

    // One more unit, whose `BillSourceAccounts` entry is NOT a link: the model documents those
    // as accounts that "can be payer accounts from other organizations". The account the
    // request is signed for travels here, as a linked account in one world and as a bill-source
    // entry in the other.
    if link_the_signing_account {
        create_unit(
            router,
            "union-four",
            &account(9),
            &[own.clone(), account(10)],
            &[account(12)],
        )
        .await;
        linked.insert(own.clone());
    } else {
        create_unit(
            router,
            "union-four",
            &account(9),
            &[account(10)],
            std::slice::from_ref(&own),
        )
        .await;
    }
    linked.extend([account(9), account(10)]);

    // The universe every row probes: the linked accounts, the ids the delete took back out,
    // the bill-source-only id, an id named nowhere, and the signing account.
    let mut universe: Vec<String> = Vec::new();
    for id in linked
        .iter()
        .cloned()
        .chain([account(7), account(8), account(11), account(12), own.clone()])
    {
        if !universe.contains(&id) {
            universe.push(id);
        }
    }

    // What the requester may be answered about: the stored links, plus the account its request
    // is authenticated for, which is readable in both worlds — by a configuration in the one
    // that links it, and by the identity alone in the other.
    let mut readable = linked.clone();
    readable.insert(own.clone());

    World {
        linked,
        readable,
        universe,
    }
}

/// Assert `requested` is answered with one profile per account asked about, in the order the
/// request first names it, each reporting that account alone.
async fn assert_reported(router: &MultiServiceRouter, case: &str, requested: &[String]) {
    let answer = batch_get(router, requested).await;
    assert_eq!(
        answer.status,
        200,
        "case {case}: expected HTTP 200 for {} account ids, got {answer:?}",
        requested.len()
    );
    let mut expected: Vec<String> = Vec::new();
    for id in requested {
        if !expected.contains(id) {
            expected.push(id.clone());
        }
    }
    let profiles = answer
        .body
        .get("Profiles")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: expected a Profiles list, got {answer:?}"));
    let actual: Vec<String> = profiles
        .iter()
        .map(|profile| {
            assert_eq!(
                profile.as_object().map(|members| members.len()),
                Some(1),
                "case {case}: a profile reports the account it is about alone, got {profile}"
            );
            profile
                .get("AccountId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: expected an AccountId in {profile}"))
                .to_string()
        })
        .collect();
    assert_eq!(
        actual, expected,
        "case {case}: expected profiles for {expected:?}, got {actual:?}"
    );
}

/// Assert `requested` is refused WHOLE with the modelled 403 naming `refused`.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    requested: &[String],
    refused: &str,
) {
    let answer = batch_get(router, requested).await;
    assert_eq!(
        answer.status,
        403,
        "case {case}: expected HTTP 403 for {} account ids, got {answer:?}",
        requested.len()
    );
    assert_eq!(
        answer.error_code(),
        "AccessDeniedException",
        "case {case}: expected the modelled AccessDeniedException, got {answer:?}"
    );
    let expected = not_authorized_message(refused);
    let actual = answer
        .body
        .get("message")
        .or_else(|| answer.body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        actual, expected,
        "case {case}: expected the message {expected:?}, got {actual:?}"
    );
    assert!(
        answer.body.get("Profiles").is_none(),
        "case {case}: a refused request reports no profiles at all, got {answer:?}"
    );
}

/// RULE: the readable set is exactly the union of the account the request is signed for and the
/// accounts stored configurations link, so
/// every id of a world's universe is answered when that set holds it and refused by name when
/// it does not — the account the request is signed for being readable in both worlds, whether or
/// not a configuration names it.
#[tokio::test]
async fn the_readable_accounts_are_exactly_the_union_of_the_stored_links() {
    let own = own_account();

    for link_the_signing_account in [false, true] {
        let router = emulator();
        let world = build(&router, link_the_signing_account).await;
        let world_label = if link_the_signing_account {
            "a configuration links the signing account"
        } else {
            "no configuration links the signing account"
        };
        assert_eq!(
            world.linked.contains(&own),
            link_the_signing_account,
            "case {world_label}: the world must be the one it claims to be, linked {:?}",
            world.linked
        );

        // Each id of the universe, alone and repeated — `AccountIdList` carries no
        // `@uniqueItems`, so a repeat is admitted and answers one profile per account.
        for id in &world.universe {
            let member = world.readable.contains(id);
            for (shape, requested) in [
                ("alone", vec![id.clone()]),
                ("repeated", vec![id.clone(); 3]),
            ] {
                let case = format!("{world_label}, {id} {shape}");
                if member {
                    assert_reported(&router, &case, &requested).await;
                } else {
                    assert_refused(&router, &case, &requested, id).await;
                }
            }
        }

        // The whole union in one batch, and reversed: every id of it is readable together.
        let union: Vec<String> = world.readable.iter().cloned().collect();
        assert_reported(&router, &format!("{world_label}, the whole union"), &union).await;
        let mut reversed = union.clone();
        reversed.reverse();
        assert_reported(
            &router,
            &format!("{world_label}, the union reversed"),
            &reversed,
        )
        .await;

        // Every id the union does NOT hold refuses the batch it travels in, wherever it sits:
        // the refusal names the first id in request order the requester may not read.
        for outsider in world
            .universe
            .iter()
            .filter(|id| !world.readable.contains(*id))
        {
            let mut after = union.clone();
            after.push(outsider.clone());
            assert_refused(
                &router,
                &format!("{world_label}, {outsider} after the whole union"),
                &after,
                outsider,
            )
            .await;
            let mut before = vec![outsider.clone()];
            before.extend(union.iter().cloned());
            assert_refused(
                &router,
                &format!("{world_label}, {outsider} before the whole union"),
                &before,
                outsider,
            )
            .await;
            let mut among = union.clone();
            among.insert(union.len() / 2, outsider.clone());
            assert_refused(
                &router,
                &format!("{world_label}, {outsider} among the union"),
                &among,
                outsider,
            )
            .await;
        }

        // The reads changed nothing a later caller sees: the invoice units are what the writes
        // left, and the whole union answers as it did.
        let units = ok(&router, "ListInvoiceUnits", &json!({})).await;
        assert_reported(
            &router,
            &format!("{world_label}, the whole union after the refusals"),
            &union,
        )
        .await;
        assert_eq!(
            units,
            ok(&router, "ListInvoiceUnits", &json!({})).await,
            "case {world_label}: reading a profile must leave the invoice units alone, got \
             {units}"
        );
    }
}
