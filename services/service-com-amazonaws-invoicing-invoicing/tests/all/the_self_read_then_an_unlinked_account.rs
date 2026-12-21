// SPDX-License-Identifier: CC0-1.0

//! The two-call sequence an invoicing client opens with: read the invoice profile of the
//! account it authenticates as, then ask about that account together with one the
//! organization does not contain. Driven end to end over this service's wire protocol
//! (`POST /` with `X-Amz-Target: Invoicing.BatchGetInvoiceProfile` and an awsJson1_0 body,
//! through the same `MultiServiceRouter` the production router uses).
//!
//! RULE: **the accounts a requester may be answered an invoice profile for are the account its
//! request is signed for, plus the accounts a
//! stored configuration links
//! into its organization. The documented sentence "The accounts must be linked accounts under
//! the requester management account organization" (`smithy_query(query="doc",
//! shape="BatchGetInvoiceProfile")`) scopes the read to the requester's own organization, which
//! the requester is inside — that account is read with no configuration naming it first; an id
//! outside
//! that union refuses the
//! request WHOLE with the modelled `AccessDeniedException` (HTTP 403), naming the requester and
//! the first such id in request order.**
//!
//! The rows span what the rule generalises over: the FORM of the id outside the organization
//! (the smallest and largest values of `AccountIdString`, a repeated digit, an ordinary
//! mixed-digit id), its POSITION in the batch, and whether the configuration that links the
//! caller's own account links other accounts beside it.
//!
//! The wire harness is the one `wire_envelope_and_error_detail.rs` builds; `tests/all/main.rs`
//! picks this file up, so it is reached through `crate::<suite>`.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::wire_envelope_and_error_detail::{call, emulator, Answer};

/// The account the caller authenticates as: what an SDK client resolves through
/// `sts:GetCallerIdentity` before its first invoicing call, read from the one source of truth
/// for the identity this emulator presents rather than spelled as a literal.
fn own_account() -> String {
    engine::emulator_account_id().to_string()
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

/// The accounts the profiles of an answered batch were reported for, in report order.
fn reported_accounts(case: &str, answer: &Answer) -> Vec<String> {
    answer
        .body
        .get("Profiles")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: expected a Profiles list, got {answer:?}"))
        .iter()
        .map(|profile| {
            profile
                .get("AccountId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: expected an AccountId in {profile}"))
                .to_string()
        })
        .collect()
}

/// Assert the self read answers the caller's own invoice profile.
async fn assert_self_read(router: &MultiServiceRouter, case: &str) {
    let own = own_account();
    let answer = batch_get(router, std::slice::from_ref(&own)).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200 for the caller's own account, got {answer:?}"
    );
    let actual = reported_accounts(case, &answer);
    assert_eq!(
        actual,
        vec![own.clone()],
        "case {case}: expected one profile for {own}, got {actual:?}"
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
    let expected = format!(
        "Account {} is not authorized to access resources for account {refused}",
        own_account()
    );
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

/// RULE: the self read is answered — the identity admits the caller's own account — and an
/// id outside the organization is refused by name on the same emulator, with the stored
/// configuration naming the own account alone and naming other accounts beside it.
#[tokio::test]
async fn the_self_read_answers_and_an_unlinked_id_refuses_the_batch_by_name() {
    // Ids spanning the modelled `AccountIdString` form (`@pattern ^\d{12}$`,
    // `smithy_query(query="shape", shape="AccountIdString")`): the smallest value that is not
    // the caller's own (which is all zeroes), the largest, a repeated digit and an ordinary
    // mixed-digit id. No configuration of this suite links any of them.
    let unlinked = [
        ("the smallest other id", "000000000001".to_string()),
        ("the largest id", "999999999999".to_string()),
        ("a repeated digit", "111111111111".to_string()),
        ("an ordinary id", "123456789012".to_string()),
    ];
    // The organization the sequence runs against: a configuration linking the caller's own
    // account — which the self read does not need, since the identity admits that account —
    // naming it alone in one row and naming
    // another account beside it in the other, so the refusals below are about the id asked
    // about and not about how much the store holds.
    let linked_elsewhere = "000000000777".to_string();

    for stored in [
        "a unit linking the caller's own account",
        "a unit linking the caller's own account and another",
    ] {
        let router = emulator();
        let own = own_account();
        let mut linked = vec![own.clone()];
        if stored == "a unit linking the caller's own account and another" {
            linked.push(linked_elsewhere.clone());
        }
        let created = call(
            &router,
            "CreateInvoiceUnit",
            &json!({
                "Name": "links-the-own-account",
                "InvoiceReceiver": "000000000888",
                "TaxInheritanceDisabled": false,
                "Rule": {"LinkedAccounts": linked},
                "ClientToken": "self-read-then-unlinked",
            }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {stored}: the setup create must succeed, got {created:?}"
        );

        // The FIRST call: the caller's own account alone.
        assert_self_read(&router, stored).await;

        for (form, id) in &unlinked {
            // The SECOND call: the same account with the unlinked id beside it, in each
            // position the batch admits. `AccountIdList` carries no `@uniqueItems`, so a
            // repeat is admitted.
            let rows: Vec<(&str, Vec<String>)> = vec![
                ("the unlinked id alone", vec![id.clone()]),
                ("the unlinked id after the own account", vec![own.clone(), id.clone()]),
                ("the unlinked id before the own account", vec![id.clone(), own.clone()]),
                (
                    "the unlinked id among repeats of the own account",
                    vec![own.clone(), own.clone(), id.clone(), own.clone()],
                ),
            ];
            for (shape, requested) in rows {
                assert_refused(&router, &format!("{stored}, {form}, {shape}"), &requested, id)
                    .await;
            }
        }

        // The refusals taught the service nothing: the self read answers exactly as it did.
        assert_self_read(&router, &format!("{stored}, after the refusals")).await;
    }
}
