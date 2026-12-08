// SPDX-License-Identifier: CC0-1.0

//! The FIRST call of an invoicing client — `BatchGetInvoiceProfile` for the account it
//! authenticates as — driven end to end over this service's wire protocol (`POST /` with
//! `X-Amz-Target: Invoicing.BatchGetInvoiceProfile` and an awsJson1_0 body, through the same
//! `MultiServiceRouter` the production router uses).
//!
//! RULE: **the accounts this operation may be asked about are the account the request is
//! SIGNED FOR, plus every account a stored configuration links into the requester's
//! organization. The documented sentence "The accounts must be linked accounts under the
//! requester management account organization" (`smithy_query(query="doc",
//! shape="BatchGetInvoiceProfile")`) states which OTHER accounts a requester may ask about;
//! access to its own account's resources comes with being the authenticated principal, so the
//! caller's own id is answered HTTP 200 with a profile whose `AccountId` is that id even
//! against a service holding no configuration at all. Naming an account outside that union
//! refuses the request WHOLE with the modelled 403 `AccessDeniedException`, naming the
//! requester and the first such id in request order.**
//!
//! The rows span what the rule generalises over: the STATE the service is in when the self
//! read runs (nothing stored at all, units naming other accounts, a unit that links the
//! caller's own id, a unit that linked it and was deleted again, the caller's own id named
//! only as a `BillSourceAccounts` entry), the SHAPE of the batch the own id travels in (alone,
//! repeated, at the modelled list maximum, before and after a linked account) and — for the
//! contrast half — the FORM of the outside id beside it (the smallest and largest values of
//! `AccountIdString`, a repeated digit, an ordinary mixed-digit id) and its POSITION in the
//! batch.
//!
//! The wire harness is the one `wire_envelope_and_error_detail.rs` builds; `tests/all/main.rs`
//! picks this file up, so it is reached through `crate::<suite>`.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::wire_envelope_and_error_detail::{call, emulator, Answer};

/// The modelled maximum of `AccountIdList` (`@length(1..1000)`,
/// `smithy_query(query="operation", operation="BatchGetInvoiceProfile")`), so the self read is
/// driven at the largest batch a request may carry as well as at a single id.
const MAX_ACCOUNT_IDS: usize = 1000;

/// The account the caller authenticates as, read from the one source of truth for the identity
/// this emulator presents rather than spelled as a literal: what an SDK client resolves through
/// `sts:GetCallerIdentity` before its first invoicing call.
fn own_account() -> String {
    engine::emulator_account_id().to_string()
}

/// An account id of the modelled `AccountIdString` form (`@pattern ^\d{12}$`), derived from a
/// row index. The offset keeps every generated id distinct from the caller's own account, which
/// is all zeroes.
fn account(index: usize) -> String {
    format!("{:012}", 600 + index)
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

/// The same call, asserting it succeeded.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let answer = call(router, operation, body).await;
    assert_eq!(
        answer.status, 200,
        "case {operation} {body}: expected HTTP 200, got {answer:?}"
    );
    answer.body
}

/// Create one invoice unit naming `receiver`, linking `linked` and naming `bill_source` as
/// bill-source accounts, returning its ARN.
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
            "ClientToken": format!("self-read-{name}"),
        }),
    )
    .await;
    created
        .get("InvoiceUnitArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected an InvoiceUnitArn in {created}"))
        .to_string()
}

/// The state this service is in when the self read runs. None of them is a precondition of the
/// self read: the rows are what the rule is asserted to be independent of.
#[derive(Debug, Clone, Copy)]
enum Stored {
    /// Nothing at all — a freshly booted emulator, which is the state a client's first call
    /// meets.
    NothingAtAll,
    /// Invoice units that name other accounts only.
    UnitsNamingOtherAccounts,
    /// An invoice unit whose rule links the caller's own id as well.
    AUnitLinkingTheOwnAccount,
    /// An invoice unit that linked the caller's own id and was deleted again, which takes its
    /// accounts with it.
    AUnitThatLinkedItAndWasDeleted,
    /// The caller's own id named only as a `BillSourceAccounts` entry, which the model
    /// documents as possibly a payer account of another organization.
    OwnAccountAsBillSourceOnly,
}

/// Every row, so the class is stated in one place.
const STORED: [Stored; 5] = [
    Stored::NothingAtAll,
    Stored::UnitsNamingOtherAccounts,
    Stored::AUnitLinkingTheOwnAccount,
    Stored::AUnitThatLinkedItAndWasDeleted,
    Stored::OwnAccountAsBillSourceOnly,
];

/// Put this service into `stored`, returning the accounts OTHER than the caller's own that it
/// leaves linked into the organization.
async fn arrange(router: &MultiServiceRouter, stored: Stored) -> Vec<String> {
    let own = own_account();
    match stored {
        Stored::NothingAtAll => Vec::new(),
        Stored::UnitsNamingOtherAccounts => {
            create_unit(router, "others-only", &account(1), &[account(2)], &[]).await;
            vec![account(1), account(2)]
        }
        Stored::AUnitLinkingTheOwnAccount => {
            create_unit(router, "links-the-own-id", &account(1), &[own], &[]).await;
            vec![account(1)]
        }
        Stored::AUnitThatLinkedItAndWasDeleted => {
            let arn = create_unit(router, "retired-unit", &account(1), &[own], &[]).await;
            create_unit(router, "surviving-unit", &account(2), &[account(3)], &[]).await;
            ok(
                router,
                "DeleteInvoiceUnit",
                &json!({"InvoiceUnitArn": arn, "ClientToken": "self-read-retire"}),
            )
            .await;
            vec![account(2), account(3)]
        }
        Stored::OwnAccountAsBillSourceOnly => {
            create_unit(
                router,
                "own-as-bill-source",
                &account(1),
                &[account(2)],
                &[own],
            )
            .await;
            vec![account(1), account(2)]
        }
    }
}

/// Assert `requested` was answered with one profile per account asked about, in the order the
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

/// Assert `requested` was refused WHOLE with the modelled 403 naming the requester and
/// `refused`.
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
        "case {case}: a refused batch reports no profiles, got {answer:?}"
    );
}

/// RULE, the self-read half: the account the request is signed for is answered with its invoice
/// profile whatever this service holds — no stored configuration is a precondition of it — in
/// every batch shape the model admits.
#[tokio::test]
async fn the_callers_own_account_is_answered_without_any_stored_configuration() {
    let own = own_account();

    for stored in STORED {
        let router = emulator();
        let linked = arrange(&router, stored).await;
        for id in &linked {
            assert_ne!(
                *id, own,
                "case {stored:?}: the ids an arrangement links beside the caller's own must be \
                 other accounts"
            );
        }

        let mut shapes: Vec<(String, Vec<String>)> = vec![
            ("alone".to_string(), vec![own.clone()]),
            // `AccountIdList` carries no `@uniqueItems`, so a repeat is admitted and answers
            // one profile per account asked about.
            ("repeated".to_string(), vec![own.clone(); 3]),
            (
                "at the modelled list maximum".to_string(),
                vec![own.clone(); MAX_ACCOUNT_IDS],
            ),
        ];
        if let Some(member) = linked.first() {
            shapes.push((
                "before a linked account".to_string(),
                vec![own.clone(), member.clone()],
            ));
            shapes.push((
                "after a linked account".to_string(),
                vec![member.clone(), own.clone()],
            ));
            let mut among = linked.clone();
            among.insert(linked.len() / 2, own.clone());
            shapes.push(("among the linked accounts".to_string(), among));
        }

        for (shape, requested) in shapes {
            assert_reported(&router, &format!("{stored:?}, {shape}"), &requested).await;
        }

        // The accounts this arrangement links are answered beside it, so the self read is not
        // what the organization's own membership rides on.
        if !linked.is_empty() {
            assert_reported(
                &router,
                &format!("{stored:?}, the accounts state links"),
                &linked,
            )
            .await;
        }
    }
}

/// RULE, the contrast half: the self read and a genuine cross-account denial are DISTINCT
/// answers — adding an id the organization does not contain to the very same batch refuses it
/// whole with the modelled 403 naming the requester and that id, wherever it sits in request
/// order and whatever well-formed value it takes.
#[tokio::test]
async fn an_account_outside_the_organization_refuses_the_batch_the_self_read_answers() {
    let own = own_account();
    // Ids spanning the modelled `AccountIdString` form (`@pattern ^\d{12}$`): the smallest
    // value that is not the caller's own, the largest, a repeated digit and an ordinary
    // mixed-digit id. None of them is readable in any row.
    let outsiders = [
        ("the smallest other id", "000000000001".to_string()),
        ("the largest id", "999999999999".to_string()),
        ("a repeated digit", "111111111111".to_string()),
        ("an ordinary id", "123456789012".to_string()),
    ];

    for stored in STORED {
        let router = emulator();
        let linked = arrange(&router, stored).await;

        // The self read, which is answered.
        assert_reported(
            &router,
            &format!("{stored:?}, the caller's own account alone"),
            std::slice::from_ref(&own),
        )
        .await;

        for (outsider_label, outsider) in &outsiders {
            assert!(
                *outsider != own && !linked.contains(outsider),
                "case {stored:?}, {outsider_label}: an outsider must be an id the requester may \
                 not read, got {outsider}"
            );
            let mut rows: Vec<(String, Vec<String>)> = vec![
                (
                    "the outside id after the own account".to_string(),
                    vec![own.clone(), outsider.clone()],
                ),
                (
                    "the outside id before the own account".to_string(),
                    vec![outsider.clone(), own.clone()],
                ),
                (
                    "the outside id among repeats of the own account".to_string(),
                    vec![own.clone(), own.clone(), outsider.clone(), own.clone()],
                ),
                (
                    "the outside id last of a batch at the modelled list maximum".to_string(),
                    {
                        let mut batch = vec![own.clone(); MAX_ACCOUNT_IDS - 1];
                        batch.push(outsider.clone());
                        batch
                    },
                ),
            ];
            if let Some(member) = linked.first() {
                rows.push((
                    "the outside id after the own account and a linked account".to_string(),
                    vec![own.clone(), member.clone(), outsider.clone()],
                ));
            }

            for (shape, requested) in rows {
                assert_refused(
                    &router,
                    &format!("{stored:?}, {outsider_label}, {shape}"),
                    &requested,
                    outsider,
                )
                .await;
            }
        }

        // Neither answer wrote: the invoice units are what they were, and the self read
        // answers exactly as it did before the refusals.
        let units = ok(&router, "ListInvoiceUnits", &json!({})).await;
        assert_reported(
            &router,
            &format!("{stored:?}, the caller's own account after the refusals"),
            std::slice::from_ref(&own),
        )
        .await;
        assert_eq!(
            units,
            ok(&router, "ListInvoiceUnits", &json!({})).await,
            "case {stored:?}: reading a profile must leave the invoice units alone, got {units}"
        );
    }
}
