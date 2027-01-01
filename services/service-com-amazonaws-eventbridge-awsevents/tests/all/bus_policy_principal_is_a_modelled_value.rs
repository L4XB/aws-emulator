// SPDX-License-Identifier: CC0-1.0

//! The FORM of every principal a bus policy this service assembled reports — end to end over
//! the wire (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the
//! real `MultiServiceRouter`.
//!
//! The RULE asserted here: a statement `PutPermission` assembles from a grant's own members
//! states the account that grant NAMED, and nothing else. `PutPermission$Principal` is
//! modelled `@length(min: 1, max: 12)` with `@pattern ^(\d{12}|\*)$`
//! (`smithy_query(query="shape", shape="Principal")`), so the value is a bare 12-digit
//! account id or the wildcard — and the statement reports exactly that value: a named account
//! as the bare account id under the `AWS` principal type, the wildcard as the bare
//! string the policy language writes "every
//! principal" as. The consequence this suite pins is the one a client depends on: every
//! `Principal.AWS` such a document reports is a principal of the account its grant named and
//! of no other, so a reconciler that reads the policy back, diffs it against the accounts it
//! granted and re-submits what it read never sees a principal it cannot resolve to an
//! account.
//!
//! The rows span what the rule generalises over: which account id the grant names (another
//! account, this emulator's own, leading zeros, the smallest and the largest id the pattern
//! admits) and the wildcard, bare and carrying the organization condition the documentation
//! presents. The account a stated principal names is read back out of it HERE, rather than by
//! comparing with what the
//! implementation stored.
//!
//! What each reader reports for one grant is
//! `tests/all/bus_permission_principal_is_what_the_grant_named.rs`' rule; this suite is
//! about the FORM every principal of the whole document takes, including after a re-grant
//! and after the document a client read is submitted back as one `Policy`.

use serde_json::{json, Value};

use crate::api_destination_update::{emulator, events};

/// The one action an event bus's resource policy grants.
const PUT_EVENTS_ACTION: &str = "events:PutEvents";

/// The only value of `Principal` that is not a 12-digit account id, per its modelled pattern.
const WILDCARD: &str = "*";

/// The value a stated `AWS` principal carries, when it is one of the two a grant of
/// `PutPermission$Principal` (`@length(min: 1, max: 12)`, `@pattern ^(\d{12}|\*)$`) can ever
/// produce: the wildcard as itself, or a bare 12-digit account id. Anything else names no
/// value the member admits and is answered with `None`.
fn the_account_named(value: &str) -> Option<String> {
    if value == WILDCARD {
        return Some(WILDCARD.to_string());
    }
    let digits = value.len() == 12 && value.chars().all(|character| character.is_ascii_digit());
    digits.then(|| value.to_string())
}

/// Install one grant, which must be accepted.
async fn grant(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bus: &str,
    sid: &str,
    principal: &str,
    condition: Option<Value>,
) {
    let mut request = json!({
        "EventBusName": bus,
        "StatementId": sid,
        "Action": PUT_EVENTS_ACTION,
        "Principal": principal,
    });
    if let Some(condition) = condition {
        request["Condition"] = condition;
    }
    let (status, body) = events(router, "PutPermission", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutPermission answered {status} {body}"
    );
}

/// The policy document `DescribeEventBus` reports for `bus`, as it reports it.
async fn policy_document(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bus: &str,
) -> String {
    let (status, body) = events(router, "DescribeEventBus", &json!({ "Name": bus })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeEventBus answered {status} {body}"
    );
    body["Policy"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the granted bus reports no Policy: {body}"))
        .to_string()
}

/// The `Principal` element of every statement of the policy reported for `bus`.
async fn reported_principals(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bus: &str,
) -> Vec<Value> {
    let text = policy_document(router, case, bus).await;
    let parsed: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("case {case:?}: the Policy is not JSON ({error}): {text}"));
    parsed["Statement"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the Policy carries no Statement: {text}"))
        .iter()
        .map(|statement| statement["Principal"].clone())
        .collect()
}

/// Assert `principal` is a principal element a grant of `expected` produces: the wildcard as
/// the bare string, or that account's bare 12-digit id under `AWS` — and in either case a
/// value the modelled member admits, naming the account the grant named and no other.
fn assert_principal_form(case: &str, principal: &Value, expected: &str) {
    let stated = if expected == WILDCARD {
        assert_eq!(
            principal,
            &json!(WILDCARD),
            "case {case:?}: the policy language writes every principal as the bare string, got \
             {principal}"
        );
        WILDCARD.to_string()
    } else {
        let named = principal["AWS"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: expected an account under AWS, got {principal}")
        });
        assert_eq!(
            named, expected,
            "case {case:?}: expected the id of the account the grant named, got {named:?}"
        );
        named.to_string()
    };
    let names = the_account_named(&stated);
    assert_eq!(
        names.as_deref(),
        Some(expected),
        "case {case:?}: every principal a bus policy reports must be a value the modelled \
         member admits, naming the account its grant named, got {stated:?}"
    );
}

/// RULE: every principal a bus policy this service assembled reports names the account its
/// grant named, by the id that grant carried — over every
/// account id the pattern admits, over the wildcard, after a re-grant under a held statement
/// id, and after the document a client read is submitted back whole.
#[tokio::test]
async fn every_reported_bus_policy_principal_names_the_account_its_grant_named() {
    // (case, the statement id, the Principal granted, the Condition the grant carries)
    let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "an account other than this one",
            "Other",
            "111122223333".to_string(),
            None,
        ),
        (
            "this emulator's own account",
            "Own",
            engine::emulator_account_id().to_string(),
            None,
        ),
        (
            "an account id carrying leading zeros",
            "LeadingZeros",
            "000123456789".to_string(),
            None,
        ),
        (
            "the smallest account id the pattern admits",
            "SmallestId",
            "000000000000".to_string(),
            None,
        ),
        (
            "the largest account id the pattern admits",
            "LargestId",
            "999999999999".to_string(),
            None,
        ),
        (
            "every account there is, the wildcard",
            "Everyone",
            WILDCARD.to_string(),
            None,
        ),
        (
            "every account of one organization",
            "OneOrganization",
            WILDCARD.to_string(),
            Some(json!({
                "Type": "StringEquals",
                "Key": "aws:PrincipalOrgID",
                "Value": "o-1234567890",
            })),
        ),
    ];

    let router = emulator();
    let bus = "modelled-principal-form";
    let (status, created) = events(&router, "CreateEventBus", &json!({ "Name": bus })).await;
    assert_eq!(
        status, 200,
        "CreateEventBus answered {status} with {created}"
    );

    for (case, sid, principal, condition) in &rows {
        grant(&router, case, bus, sid, principal, condition.clone()).await;
        let principals = reported_principals(&router, case, bus).await;
        let last = principals
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: the policy reports no statement at all"));
        assert_principal_form(case, last, principal);
        // Every principal installed so far keeps its form too: a later grant rewrites no
        // earlier statement's principal.
        for stated in &principals {
            let named = stated["AWS"].as_str().unwrap_or(WILDCARD);
            assert!(
                the_account_named(named).is_some(),
                "case {case:?}: every principal of the reported policy must name a whole \
                 account, got {named:?} among {principals:?}"
            );
        }
    }

    // A RE-GRANT under a held statement id: the replaced statement reports the second
    // account, in the same form.
    let replaced = "444455556666";
    grant(&router, "a re-grant", bus, "Other", replaced, None).await;
    let principals = reported_principals(&router, "a re-grant", bus).await;
    assert_eq!(
        principals.len(),
        rows.len(),
        "a re-grant replaces one statement rather than adding one, got {principals:?}"
    );
    assert_principal_form("a re-grant", &principals[0], replaced);

    // The document a client READ, submitted back whole: what it installs is what it carried,
    // so the form survives a read-modify-write.
    let document = policy_document(&router, "the document put back", bus).await;
    let (status, body) = events(
        &router,
        "PutPermission",
        &json!({ "EventBusName": bus, "Policy": document.clone() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "re-putting the reported document answered {status} with {body}"
    );
    let again = policy_document(&router, "the document put back", bus).await;
    assert_eq!(
        again, document,
        "expected the re-put document to be stored as it was read, got {again}"
    );
}
