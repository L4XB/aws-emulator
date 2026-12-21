// SPDX-License-Identifier: CC0-1.0

//! What AUTHORIZES a `BatchGetInvoiceProfile` read, driven end to end over this service's wire
//! protocol (`POST /` with `X-Amz-Target: Invoicing.BatchGetInvoiceProfile` and an awsJson1_0
//! body, through the same `MultiServiceRouter` the production router uses).
//!
//! RULE: **an invoice profile is reported for the account the request is SIGNED FOR, and
//! beyond it for exactly those accounts this service's state records as a
//! LINKED account of the requester's organization — the operation is documented "This gets the
//! invoice profile associated with a set of accounts. The accounts must be linked accounts under
//! the requester management account organization" (`smithy_query(query="doc",
//! shape="BatchGetInvoiceProfile")`), which scopes the read to the requester's own
//! organization: the requester is inside it whatever is stored, so for every OTHER account id a
//! stored link is what admits it. A
//! requester whose organization links nothing is answered for its own account alone,
//! and every other id it names refuses the request WHOLE
//! with the modelled `AccessDeniedException` (HTTP 403) naming the requester and the first id in
//! request order it may not read.**
//!
//! The rows span what the rule generalises over: WHICH id is asked about — the account the
//! request is signed for, and ids spanning the modelled `AccountIdString` form (`@pattern
//! ^\d{12}$`): its smallest and largest values, a repeated digit and an ordinary mixed-digit id
//! — and WHETHER a configuration links it, each id driven through both answers on the same
//! emulator so the only thing that moved between them is the write.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

// The wire harness this crate's suites share rather than keeping a second copy of the router
// assembly and the awsJson1_0 dispatch.
use crate::wire_envelope_and_error_detail::{Answer, call, emulator};

/// The modelled maximum of `AccountIdList` (`@length(1..1000)`,
/// `smithy_query(query="operation", operation="BatchGetInvoiceProfile")`), so the rule is
/// driven at the largest batch a request may carry as well as at a single id.
const MAX_ACCOUNT_IDS: usize = 1000;

/// The same call, asserting it succeeded.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let answer = call(router, operation, body).await;
    assert_eq!(
        answer.status, 200,
        "case {operation} {body}: expected HTTP 200, got {answer:?}"
    );
    answer.body
}

/// The explanatory text of a failure body, under either case of the message key.
fn error_text(answer: &Answer) -> String {
    answer
        .body
        .get("Message")
        .or_else(|| answer.body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The account the caller authenticates as, read from the one source of truth for the identity
/// this emulator presents rather than spelled as a literal.
fn own_account() -> String {
    engine::emulator_account_id().to_string()
}

/// The refusal sentence: the requester, then the account it may not read.
fn not_authorized_message(refused: &str) -> String {
    format!(
        "Account {} is not authorized to access resources for account {refused}",
        own_account()
    )
}

/// An account id of the modelled `AccountIdString` form, derived from a row index, used where a
/// row needs a bystander account. The offset keeps every generated id distinct from the ids
/// [`subjects`] carries and from the caller's own account, which is all zeroes.
fn account(index: usize) -> String {
    format!("{:012}", 500 + index)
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

/// The ids the LINK half of the rule is driven over: ids spanning the
/// modelled `AccountIdString` form (`@pattern ^\d{12}$`, `smithy_query(query="shape",
/// shape="AccountIdString")`) — the smallest value that is not the caller's own, the largest, a
/// repeated digit and an ordinary mixed-digit id. None of them is the account the request is
/// signed for, which [`an_organization_that_links_nothing_authorizes_only_the_requester`] drives
/// beside them.
fn subjects() -> Vec<(&'static str, String)> {
    vec![
        ("the smallest other id", "000000000001".to_string()),
        ("the largest id", "999999999999".to_string()),
        ("a repeated digit", "111111111111".to_string()),
        ("an ordinary id", "123456789012".to_string()),
    ]
}

/// The batch shapes one id is asked about in. `AccountIdList` carries no `@uniqueItems`, so a
/// repeat is admitted and answers one profile per account asked about.
fn shapes(subject: &str) -> Vec<(&'static str, Vec<String>)> {
    vec![
        ("alone", vec![subject.to_string()]),
        ("repeated", vec![subject.to_string(); 3]),
        (
            "at the modelled list maximum",
            vec![subject.to_string(); MAX_ACCOUNT_IDS],
        ),
    ]
}

/// Create one invoice unit naming `receiver` and linking `linked`.
async fn create_unit(router: &MultiServiceRouter, name: &str, receiver: &str, linked: &[String]) {
    ok(
        router,
        "CreateInvoiceUnit",
        &json!({
            "Name": name,
            "InvoiceReceiver": receiver,
            "TaxInheritanceDisabled": false,
            "Rule": {"LinkedAccounts": linked},
            "ClientToken": format!("needs-a-link-{name}"),
        }),
    )
    .await;
}

/// Assert `requested` is refused WHOLE with the modelled 403 naming `refused`.
async fn assert_refused(
    router: &MultiServiceRouter,
    label: &str,
    requested: &[String],
    refused: &str,
) {
    let answer = batch_get(router, requested).await;
    assert_eq!(
        answer.status,
        403,
        "case {label}: expected HTTP 403 for {} account ids, got {answer:?}",
        requested.len()
    );
    assert_eq!(
        answer.error_code(),
        "AccessDeniedException",
        "case {label}: expected the modelled AccessDeniedException, got {answer:?}"
    );
    let expected = not_authorized_message(refused);
    let actual = error_text(&answer);
    assert_eq!(
        actual, expected,
        "case {label}: expected the message {expected:?}, got {actual:?}"
    );
    assert!(
        answer.body.get("Profiles").is_none(),
        "case {label}: a refused request reports no profiles at all, got {answer:?}"
    );
}

/// Assert `requested` is answered with one profile per account asked about, in the order the
/// request first names it, each reporting that account alone.
async fn assert_reported(router: &MultiServiceRouter, label: &str, requested: &[String]) {
    let answer = batch_get(router, requested).await;
    assert_eq!(
        answer.status,
        200,
        "case {label}: expected HTTP 200 for {} account ids, got {answer:?}",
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
        .unwrap_or_else(|| panic!("case {label}: expected a Profiles list in {answer:?}"));
    let actual: Vec<String> = profiles
        .iter()
        .map(|profile| {
            assert_eq!(
                profile.as_object().map(|members| members.len()),
                Some(1),
                "case {label}: a profile reports the account it is about alone, got {profile}"
            );
            profile
                .get("AccountId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {label}: expected an AccountId in {profile}"))
                .to_string()
        })
        .collect();
    assert_eq!(
        actual, expected,
        "case {label}: expected profiles for {expected:?}, got {actual:?}"
    );
}

/// RULE: against an organization that links nothing, the id the request is signed for is
/// answered and every OTHER well-formed account id is refused with the modelled 403 — because
/// beyond the requester's own account a stored link is what admits an account.
#[tokio::test]
async fn an_organization_that_links_nothing_authorizes_only_the_requester() {
    let router = emulator();
    let own = own_account();

    // The caller's own id, in every batch shape: answered against a store holding no
    // configuration at all, because the identity the request is signed for admits it.
    for (shape, requested) in shapes(&own) {
        assert_reported(
            &router,
            &format!("a bare organization, the account the request is signed for, {shape}"),
            &requested,
        )
        .await;
    }

    for (label, subject) in subjects() {
        assert_ne!(
            subject, own,
            "case {label}: this row is about an id other than the one the request is signed for"
        );
        for (shape, requested) in shapes(&subject) {
            assert_refused(
                &router,
                &format!("a bare organization, {label} ({subject}), {shape}"),
                &requested,
                &subject,
            )
            .await;
        }
    }

    // A batch mixing several of them is refused for the FIRST id in request order it may not
    // read, which the signed-for id travelling ahead of them does not change.
    let mixed: Vec<String> = subjects().into_iter().map(|(_, id)| id).collect();
    assert_refused(
        &router,
        "a bare organization, every subject in one batch",
        &mixed,
        &mixed[0],
    )
    .await;
    let mut after_own = vec![own.clone()];
    after_own.extend(mixed.iter().cloned());
    assert_refused(
        &router,
        "a bare organization, the signed-for id before every subject",
        &after_own,
        &mixed[0],
    )
    .await;

    // The refusals taught the service nothing: no invoice unit exists, and the same requests
    // answer the same way.
    let units = ok(&router, "ListInvoiceUnits", &json!({})).await;
    let listed = units
        .get("InvoiceUnits")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        listed, 0,
        "case state after the refusals: no invoice unit may exist, got {units}"
    );
    assert_reported(
        &router,
        "a bare organization, the signed-for id again",
        std::slice::from_ref(&own),
    )
    .await;
}

/// RULE, the other direction: a stored configuration linking an id is what authorizes it — the
/// same id, on the same emulator, moves from the modelled 403 to its invoice profile when a
/// create links it, and the ids the create leaves out stay refused. The account the request is
/// signed for is driven through it too, as the one id a create and a delete cannot move: it is
/// answered throughout.
#[tokio::test]
async fn a_stored_link_is_what_authorizes_an_account() {
    let mut rows = subjects();
    rows.push(("the account the request is signed for", own_account()));
    for (label, subject) in rows {
        let router = emulator();
        let bystander = account(1);
        let outsider = account(2);
        let subject_is_the_requester = subject == own_account();

        // Before: nothing links the subject, so only the signed-for id is answered.
        for (shape, requested) in shapes(&subject) {
            let case = format!("before the create, {label} ({subject}), {shape}");
            if subject_is_the_requester {
                assert_reported(&router, &case, &requested).await;
            } else {
                assert_refused(&router, &case, &requested, &subject).await;
            }
        }

        // The write: one invoice unit whose rule names the subject, with a bystander as the
        // unit's receiver.
        create_unit(
            &router,
            "links-the-subject",
            &bystander,
            std::slice::from_ref(&subject),
        )
        .await;

        // After: the very same requests are answered, and so is the bystander the unit's
        // `InvoiceReceiver` names.
        for (shape, requested) in shapes(&subject) {
            assert_reported(
                &router,
                &format!("after the create, {label} ({subject}), {shape}"),
                &requested,
            )
            .await;
        }
        assert_reported(
            &router,
            &format!("after the create, {label}, the receiver beside the subject"),
            &[subject.clone(), bystander.clone()],
        )
        .await;

        // An id the create leaves out is still refused, and refuses the whole batch wherever
        // it sits in request order.
        for (shape, requested) in [
            ("an outsider alone", vec![outsider.clone()]),
            (
                "an outsider after the subject",
                vec![subject.clone(), outsider.clone()],
            ),
            (
                "an outsider before the subject",
                vec![outsider.clone(), subject.clone()],
            ),
        ] {
            assert_refused(
                &router,
                &format!("after the create, {label} ({subject}), {shape}"),
                &requested,
                &outsider,
            )
            .await;
        }

        // A delete takes the unit's accounts with it, so the subject is refused again: the
        // link is what authorized it, not having been asked about. The signed-for id is the
        // exception — the identity authorized it, so no delete takes it away.
        let units = ok(&router, "ListInvoiceUnits", &json!({})).await;
        let arn = units
            .get("InvoiceUnits")
            .and_then(Value::as_array)
            .and_then(|list| list.first())
            .and_then(|unit| unit.get("InvoiceUnitArn"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {label}: expected one invoice unit in {units}"))
            .to_string();
        ok(
            &router,
            "DeleteInvoiceUnit",
            &json!({"InvoiceUnitArn": arn, "ClientToken": "needs-a-link-delete"}),
        )
        .await;
        let case = format!("after the delete, {label} ({subject})");
        if subject_is_the_requester {
            assert_reported(&router, &case, std::slice::from_ref(&subject)).await;
        } else {
            assert_refused(&router, &case, std::slice::from_ref(&subject), &subject).await;
        }
    }
}
