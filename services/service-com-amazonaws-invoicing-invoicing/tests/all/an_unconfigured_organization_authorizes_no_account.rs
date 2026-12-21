// SPDX-License-Identifier: CC0-1.0

//! What `BatchGetInvoiceProfile` answers while this service holds NO stored configuration, and
//! what the first configuration changes, driven end to end over this service's wire protocol
//! (`POST /` with `X-Amz-Target: Invoicing.BatchGetInvoiceProfile` and an awsJson1_0 body,
//! through the same `MultiServiceRouter` the production router uses).
//!
//! RULE: **the account a request is SIGNED FOR is answered whatever this service holds, and
//! any OTHER account's invoice profile is answered only while a stored configuration of this
//! service LINKS that account into the requester's organization — an invoice unit's
//! `InvoiceReceiver` or a retained rule's `LinkedAccounts` (`smithy_query(query="shape",
//! shape="InvoiceUnitRule")`, `smithy_query(query="operation", operation="CreateInvoiceUnit")`)
//! — because the operation is documented "This gets the invoice profile associated with a set
//! of accounts. The accounts must be linked accounts under the requester management account
//! organization" (`smithy_query(query="doc", shape="BatchGetInvoiceProfile")`), which scopes
//! the read to the requester's own organization, and the requester is inside it. So an
//! organization holding no configuration authorizes exactly ONE account — the one the request
//! is signed for — and a batch naming any other id is refused WHOLE with the modelled
//! `AccessDeniedException` (HTTP 403,
//! `smithy_query(query="operation", operation="BatchGetInvoiceProfile")`), naming the requester
//! and the FIRST id in request order it may not read and reporting no `Profiles` member at
//! all.**
//!
//! The rows span what the rule generalises over: the FORM of the account id asked about (the
//! account the request is signed for, the smallest and largest values of `AccountIdString`
//! (`@pattern ^\d{12}$`), a repeated digit, an ordinary mixed-digit id), the SHAPE of the batch
//! it travels in (alone, repeated, several ids together, at the modelled `AccountIdList`
//! maximum) and, for the second half, WHICH member of a configuration links it and whether that
//! configuration is still live.
//!
//! The wire harness is the one `wire_envelope_and_error_detail.rs` builds; `tests/all/main.rs`
//! picks this file up, so it is reached through `crate::<suite>`.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::wire_envelope_and_error_detail::{call, emulator, Answer};

/// The modelled maximum of `AccountIdList` (`@length(1..1000)`,
/// `smithy_query(query="operation", operation="BatchGetInvoiceProfile")`), so the rule is driven
/// at the largest batch a request may carry as well as at a single id.
const MAX_ACCOUNT_IDS: usize = 1000;

/// The account the caller authenticates as, read from the one source of truth for the identity
/// this emulator presents rather than spelled as a literal.
fn own_account() -> String {
    engine::emulator_account_id().to_string()
}

/// A bystander account id this suite's configurations may name, derived from an index. The
/// offset keeps it distinct from the caller's own account (all zeroes) and from every id
/// [`subject_ids`] carries.
fn account(index: usize) -> String {
    format!("{:012}", 300 + index)
}

/// The ids every row is driven over: the account the request is signed for, and ids spanning the
/// modelled `AccountIdString` form (`@pattern ^\d{12}$`, `smithy_query(query="shape",
/// shape="AccountIdString")`) — the smallest value that is not the caller's own, the largest, a
/// repeated digit and an ordinary mixed-digit id.
fn subject_ids() -> Vec<(&'static str, String)> {
    vec![
        ("the account the request is signed for", own_account()),
        ("the smallest other id", "000000000001".to_string()),
        ("the largest id", "999999999999".to_string()),
        ("a repeated digit", "111111111111".to_string()),
        ("an ordinary id", "123456789012".to_string()),
    ]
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

/// Assert `requested` was refused WHOLE with the modelled 403 naming `refused`.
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

/// The batch shapes one id is asked about in. `AccountIdList` carries no `@uniqueItems`, so a
/// repeat is admitted, and the list is bounded at [`MAX_ACCOUNT_IDS`].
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

/// RULE, the bare half: an organization holding no stored configuration authorizes exactly the
/// account the request is signed for, and every batch naming another id is refused whole,
/// naming the requester and the first such id it carries.
#[tokio::test]
async fn an_organization_with_no_stored_configuration_refuses_every_other_account_id() {
    let router = emulator();

    for (label, subject) in subject_ids() {
        for (shape, requested) in shapes(&subject) {
            let case = format!("no stored configuration, {label} ({subject}), {shape}");
            if subject == own_account() {
                assert_reported(&router, &case, &requested).await;
            } else {
                assert_refused(&router, &case, &requested, &subject).await;
            }
        }
    }

    // A batch naming several of them is refused for the first id in request order the requester
    // may not read, which the position of the signed-for id in the batch decides.
    let every: Vec<String> = subject_ids().into_iter().map(|(_, id)| id).collect();
    let first_outsider = |batch: &[String]| -> String {
        batch
            .iter()
            .find(|id| *id != &own_account())
            .expect("the batch names an id other than the requester's own")
            .clone()
    };
    assert_refused(
        &router,
        "no stored configuration, every subject in one batch",
        &every,
        &first_outsider(&every),
    )
    .await;
    let mut reversed = every.clone();
    reversed.reverse();
    assert_refused(
        &router,
        "no stored configuration, every subject reversed",
        &reversed,
        &first_outsider(&reversed),
    )
    .await;

    // The refusals are reads: they left the service holding exactly the configuration it had,
    // which is none, so they taught it about no account either.
    let units = ok(&router, "ListInvoiceUnits", &json!({})).await;
    assert_eq!(
        units.get("InvoiceUnits").and_then(Value::as_array).map(Vec::len),
        Some(0),
        "case state after the refusals: no invoice unit may exist, got {units}"
    );
    assert_reported(
        &router,
        "no stored configuration, the signed-for id again",
        &[own_account()],
    )
    .await;
}

/// Which member of a stored configuration links the subject into the organization. Both are
/// account ids of the invoice-unit resource: the receiver of the unit, and the accounts its rule
/// includes.
#[derive(Debug, Clone, Copy)]
enum LinkedBy {
    /// The unit's `InvoiceReceiver`: "the Amazon Web Services account ID chosen to be the
    /// receiver of an invoice unit".
    InvoiceReceiver,
    /// An entry of the rule's `LinkedAccounts`: "the list of `LINKED_ACCOUNT` IDs where charges
    /// are included within the invoice unit".
    LinkedAccount,
}

/// RULE, the write half: the first configuration linking an id is what turns the very same
/// refused request into an answer, and deleting it takes that membership away again — for every
/// id form but the one the request is signed for, which a configuration can only confirm.
#[tokio::test]
async fn a_stored_link_is_what_turns_the_same_request_into_an_answer() {
    for linked_by in [LinkedBy::InvoiceReceiver, LinkedBy::LinkedAccount] {
        for (label, subject) in subject_ids() {
            let router = emulator();
            let bystander = account(1);
            let case = format!("{linked_by:?}, {label} ({subject})");

            // Before the write: nothing links the subject, so only the signed-for account is
            // answered.
            if subject == own_account() {
                assert_reported(
                    &router,
                    &format!("{case}, before the create"),
                    std::slice::from_ref(&subject),
                )
                .await;
            } else {
                assert_refused(
                    &router,
                    &format!("{case}, before the create"),
                    std::slice::from_ref(&subject),
                    &subject,
                )
                .await;
            }

            // The write, naming the subject through the member this row is about.
            let (receiver, rule_accounts) = match linked_by {
                LinkedBy::InvoiceReceiver => (subject.clone(), vec![bystander.clone()]),
                LinkedBy::LinkedAccount => (bystander.clone(), vec![subject.clone()]),
            };
            let created = ok(
                &router,
                "CreateInvoiceUnit",
                &json!({
                    "Name": "links-the-subject",
                    "InvoiceReceiver": receiver,
                    "TaxInheritanceDisabled": false,
                    "Rule": {"LinkedAccounts": rule_accounts},
                    "ClientToken": "unconfigured-organization-create",
                }),
            )
            .await;
            let arn = created
                .get("InvoiceUnitArn")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: expected an InvoiceUnitArn in {created}"))
                .to_string();

            // After the write: the same requests are answered, and so is the bystander the same
            // configuration names.
            for (shape, requested) in shapes(&subject) {
                assert_reported(&router, &format!("{case}, after the create, {shape}"), &requested)
                    .await;
            }
            assert_reported(
                &router,
                &format!("{case}, after the create, beside the bystander"),
                &[subject.clone(), bystander.clone()],
            )
            .await;

            // An id the configuration does not name is refused still, and refuses the whole
            // batch wherever it sits in request order.
            let outsider = account(2);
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
                    &format!("{case}, after the create, {shape}"),
                    &requested,
                    &outsider,
                )
                .await;
            }

            // A delete takes the unit's accounts with it, so the subject is refused again: the
            // stored link is what authorized it, and nothing the reads did. The account the
            // request is signed for is the exception — it was readable before the create and
            // stays readable after the delete.
            ok(
                &router,
                "DeleteInvoiceUnit",
                &json!({
                    "InvoiceUnitArn": arn,
                    "ClientToken": "unconfigured-organization-delete",
                }),
            )
            .await;
            if subject == own_account() {
                assert_reported(
                    &router,
                    &format!("{case}, after the delete"),
                    std::slice::from_ref(&subject),
                )
                .await;
            } else {
                assert_refused(
                    &router,
                    &format!("{case}, after the delete"),
                    std::slice::from_ref(&subject),
                    &subject,
                )
                .await;
            }
        }
    }
}
