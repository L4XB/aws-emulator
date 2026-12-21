// SPDX-License-Identifier: CC0-1.0

//! The FIRST call of an invoicing client — `BatchGetInvoiceProfile` for the account it
//! authenticates as — and WHAT that call needs from stored configuration, driven end to end
//! over this service's wire protocol (`POST /` with
//! `X-Amz-Target: Invoicing.BatchGetInvoiceProfile` and an awsJson1_0 body, through the same
//! `MultiServiceRouter` the production router uses).
//!
//! RULE: **an account is one the requester may be answered about exactly where a stored
//! configuration of this service LINKS it into the requester's organization — the account the
//! request is SIGNED FOR included. The documented sentence "The accounts must be linked
//! accounts under the requester management account organization"
//! (`smithy_query(query="doc", shape="BatchGetInvoiceProfile")`) scopes the read to the LINKED
//! accounts of that organization, and the account a request is signed for is its management
//! account rather than a linked one, so a self read against a service holding no configuration
//! naming it is refused exactly as any other unlinked id is. Naming an account the
//! organization does not link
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

/// The state this service is in when the self read runs. The rows differ along what state
/// holds around the caller's own id, which is what decides every OTHER account id's answer and
/// what the self read is answered regardless of.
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

/// Put this service into `stored`, returning the accounts it leaves LINKED into the
/// organization — the caller's own id among them where the arrangement links it. A deleted
/// unit takes its accounts with it, and a
/// `BillSourceAccounts` entry is not a link: the model documents those as accounts that "can be
/// payer accounts from other organizations".
async fn arrange(router: &MultiServiceRouter, stored: Stored) -> Vec<String> {
    let own = own_account();
    match stored {
        Stored::NothingAtAll => Vec::new(),
        Stored::UnitsNamingOtherAccounts => {
            create_unit(router, "others-only", &account(1), &[account(2)], &[]).await;
            vec![account(1), account(2)]
        }
        Stored::AUnitLinkingTheOwnAccount => {
            create_unit(
                router,
                "links-the-own-id",
                &account(1),
                std::slice::from_ref(&own),
                &[],
            )
            .await;
            vec![account(1), own]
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
/// profile exactly where a stored configuration links it — the same precondition every other
/// account id has — and refused with the modelled 403 wherever none does, in every batch shape
/// the model admits.
#[tokio::test]
async fn the_callers_own_account_is_answered_exactly_where_a_configuration_links_it() {
    let own = own_account();

    for stored in STORED {
        let router = emulator();
        let linked = arrange(&router, stored).await;
        let own_is_linked = linked.contains(&own);
        // The accounts of this arrangement other than the caller's own, which the batch shapes
        // below put the own id among.
        let others: Vec<String> = linked.iter().filter(|id| **id != own).cloned().collect();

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
        if let Some(member) = others.first() {
            shapes.push((
                "before a linked account".to_string(),
                vec![own.clone(), member.clone()],
            ));
            shapes.push((
                "after a linked account".to_string(),
                vec![member.clone(), own.clone()],
            ));
            let mut among = others.clone();
            among.insert(others.len() / 2, own.clone());
            shapes.push(("among the linked accounts".to_string(), among));
        }

        for (shape, requested) in shapes {
            // Every other id of these shapes is one the arrangement really linked, so the
            // answer turns on the caller's own id alone: reported where this row links it,
            // refused naming it where none does.
            let case = format!("{stored:?}, {shape}");
            if own_is_linked {
                assert_reported(&router, &case, &requested).await;
            } else {
                assert_refused(&router, &case, &requested, &own).await;
            }
        }

        // The accounts this arrangement links are answered whatever the self read answers, so
        // the organization's own membership does not ride on the caller's id.
        if !others.is_empty() {
            assert_reported(
                &router,
                &format!("{stored:?}, the accounts state links"),
                &others,
            )
            .await;
        }
    }
}

/// RULE, the contrast half: a batch is refused for the FIRST id in request order the requester
/// may not read — adding an id the organization does not contain to a batch of ids it does
/// refuses it whole with the modelled 403 naming the requester and that id, wherever it sits in
/// request order and whatever well-formed value it takes.
#[tokio::test]
async fn an_account_outside_the_organization_refuses_the_batch_whatever_else_it_names() {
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
        // The readable set at this moment: exactly the accounts the arrangement links, the
        // caller's own id included only where a configuration names it.
        let readable = linked.clone();
        let own_is_linked = readable.contains(&own);

        // The self read, answered in every row that links the caller's own id and refused in
        // every row that does not.
        let own_case = format!("{stored:?}, the caller's own account alone");
        if own_is_linked {
            assert_reported(&router, &own_case, std::slice::from_ref(&own)).await;
        } else {
            assert_refused(&router, &own_case, std::slice::from_ref(&own), &own).await;
        }

        for (outsider_label, outsider) in &outsiders {
            assert!(
                *outsider != own && !readable.contains(outsider),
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
            if let Some(member) = readable.iter().find(|id| **id != own) {
                rows.push((
                    "the outside id after the own account and a linked account".to_string(),
                    vec![own.clone(), member.clone(), outsider.clone()],
                ));
            }

            for (shape, requested) in rows {
                // The refusal names the first id of the batch the requester may not read,
                // which is the outside id wherever every other id of the row is linked, and
                // the caller's own id wherever it is not.
                let refused = requested
                    .iter()
                    .find(|id| !readable.contains(id))
                    .unwrap_or_else(|| panic!("case {stored:?}, {shape}: a row must name an id \
                                               the requester may not read"))
                    .clone();
                assert_refused(
                    &router,
                    &format!("{stored:?}, {outsider_label}, {shape}"),
                    &requested,
                    &refused,
                )
                .await;
            }
        }

        // Neither answer wrote: the invoice units are what they were, and the self read
        // answers exactly as it did before the refusals.
        let units = ok(&router, "ListInvoiceUnits", &json!({})).await;
        let own_again = format!("{stored:?}, the caller's own account after the refusals");
        if own_is_linked {
            assert_reported(&router, &own_again, std::slice::from_ref(&own)).await;
        } else {
            assert_refused(&router, &own_again, std::slice::from_ref(&own), &own).await;
        }
        assert_eq!(
            units,
            ok(&router, "ListInvoiceUnits", &json!({})).await,
            "case {stored:?}: reading a profile must leave the invoice units alone, got {units}"
        );
    }
}
