// SPDX-License-Identifier: CC0-1.0

//! The AWS Account settings slice — account name, alternate contacts and the
//! multi-party approval configuration — end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted store and serialization: the same
//! path a client takes. The rule under test is the one Account Management states
//! for these resources: a put stores a record against the resolved account (the
//! `AccountId` the request names, else the caller's own), a get reports exactly
//! what was stored, a contact type is keyed so a second put of that type
//! overwrites it, a delete removes it, and a type with nothing stored is a
//! `ResourceNotFoundException` rather than an empty success.
//!
//! The multi-party approval configuration is a setting of the CALLING account
//! with a rule of its own, which the last tests here cover:
//! `PutMpaConfiguration` and `DeleteMpaConfiguration` do not change it
//! themselves — each answers HTTP 202 with the approval sessions it started, and
//! the change takes effect only once those sessions are approved, which
//! `GetMpaConfiguration` reports: the request first as `PENDING` beside the
//! configuration still in effect, then as `APPROVED` with its `CompletedAt`
//! beside the configuration it asked for. "The account can have only one pending
//! configuration request at a time", a retried `ClientToken` replays the request
//! it made while the same token with different parameters is refused, a team
//! that is already associated is refused, and so is a removal with no team to
//! remove.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_account_account::state::{default_account_id, MAX_ACCOUNTS};
use service_com_amazonaws_account_account::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The values `AlternateContactType` admits, from
/// `smithy_query(query="shape", shape="AlternateContactType")` — `BILLING`,
/// `OPERATIONS`, `SECURITY`. Spelled out here, not imported, so a wrong set in
/// the implementation cannot make this test pass.
const ALTERNATE_CONTACT_TYPES: [&str; 3] = ["BILLING", "OPERATIONS", "SECURITY"];

/// The `AccountState` a live account reports, from
/// `smithy_query(query="shape", shape="AccountState")`
/// (`PENDING_ACTIVATION | ACTIVE | SUSPENDED | CLOSED`).
const ACTIVE: &str = "ACTIVE";

/// `AccountName`'s modelled `@length(min: 1, max: 50)`, from
/// `smithy_query(query="operation", operation="PutAccountName")`.
const ACCOUNT_NAME_MIN: usize = 1;
const ACCOUNT_NAME_MAX: usize = 50;

/// A SigV4 credential scope naming this service: it is what routes a request to
/// the `account` service (its sigv4 signing name).
const SIGNED_FOR_US_EAST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/account/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// `AccountId`'s `^\d{12}$`, checked here rather than through the crate's own
/// code so a wrong account id cannot pass unnoticed.
fn is_account_id(value: &str) -> bool {
    value.len() == 12 && value.bytes().all(|b| b.is_ascii_digit())
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// The `AlternateContact` structure `GetAlternateContact` returns.
    fn contact(&self) -> &Value {
        &self.body["AlternateContact"]
    }

    /// One member of this answer's body, as a string (empty when absent).
    fn member(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }

    /// The error `message`, or the empty string when there is none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, uri: &str, body: Value) -> Answer {
    let payload = body.to_string();
    let request = ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "account.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_US_EAST_1)
        .header("content-type", "application/json")
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "POST {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn put_account_name(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "/putAccountName", request).await
}

async fn get_account_information(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "/getAccountInformation", request).await
}

async fn put_alternate_contact(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "/putAlternateContact", request).await
}

async fn get_alternate_contact(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "/getAlternateContact", request).await
}

async fn delete_alternate_contact(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "/deleteAlternateContact", request).await
}

/// A contact request body for `contact_type`, with members derived from `tag` so
/// every case in a table carries its own distinguishable values.
fn contact_request(contact_type: &str, tag: &str) -> Value {
    json!({
        "AlternateContactType": contact_type,
        "Name": format!("{tag} Name"),
        "Title": format!("{tag} Title"),
        "EmailAddress": format!("{}@example.com", tag.to_ascii_lowercase().replace(' ', ".")),
        "PhoneNumber": "+1 206-555-0100",
    })
}

/// Assert `answer` is the contact `request` asked to store, member for member.
fn assert_contact_matches(case: &str, request: &Value, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetAlternateContact must answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    for member in ["Name", "Title", "EmailAddress", "PhoneNumber", "AlternateContactType"] {
        assert_eq!(
            answer.contact()[member],
            request[member],
            "case {case:?}: {member} must be read back as stored, got {:?}",
            answer.contact()[member]
        );
    }
}

/// Every alternate contact type is its own record: a put of one type is readable
/// back member for member, and leaves the other types exactly as they were.
#[tokio::test]
async fn each_contact_type_round_trips_independently() {
    let router = emulator();

    // Nothing is stored yet, so every type is a 404 rather than an empty success.
    for contact_type in ALTERNATE_CONTACT_TYPES {
        let answer =
            get_alternate_contact(&router, json!({"AlternateContactType": contact_type})).await;
        assert_eq!(
            answer.status, 404,
            "case {contact_type:?}: an unset contact must answer 404, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {contact_type:?}: expected ResourceNotFoundException, got {:?}",
            answer.body
        );
    }

    // Store one contact per type, each with its own values.
    let mut stored: Vec<(&str, Value)> = Vec::new();
    for contact_type in ALTERNATE_CONTACT_TYPES {
        let request = contact_request(contact_type, contact_type);
        let put = put_alternate_contact(&router, request.clone()).await;
        assert_eq!(
            put.status, 200,
            "case {contact_type:?}: PutAlternateContact must answer 200, got {} with {:?}",
            put.status, put.body
        );
        stored.push((contact_type, request));
    }

    // Each reads back as itself — no type's write landed on another's record.
    for (contact_type, request) in &stored {
        let answer =
            get_alternate_contact(&router, json!({"AlternateContactType": contact_type})).await;
        assert_contact_matches(contact_type, request, &answer);
    }
}

/// `PutAlternateContact` is `@idempotent`: a second put of the same type
/// overwrites the one stored record instead of adding a second one, and touches
/// no other type.
#[tokio::test]
async fn a_second_put_of_one_type_overwrites_that_record_only() {
    let router = emulator();

    for contact_type in ALTERNATE_CONTACT_TYPES {
        put_alternate_contact(&router, contact_request(contact_type, "First")).await;
    }

    // Rewrite each type in turn, with values that differ in every member.
    for (index, contact_type) in ALTERNATE_CONTACT_TYPES.into_iter().enumerate() {
        let rewrite = contact_request(contact_type, &format!("Rewrite {index}"));
        let put = put_alternate_contact(&router, rewrite.clone()).await;
        assert_eq!(
            put.status, 200,
            "case {contact_type:?}: a repeated put must answer 200, got {} with {:?}",
            put.status, put.body
        );

        let answer =
            get_alternate_contact(&router, json!({"AlternateContactType": contact_type})).await;
        assert_contact_matches(contact_type, &rewrite, &answer);

        // A delete of that type now empties it: proof the account holds ONE
        // record of this type, not the original plus the rewrite.
        let first_delete =
            delete_alternate_contact(&router, json!({"AlternateContactType": contact_type})).await;
        assert_eq!(
            first_delete.status, 200,
            "case {contact_type:?}: deleting the stored contact must answer 200, got {} with {:?}",
            first_delete.status, first_delete.body
        );
        let after = get_alternate_contact(&router, json!({"AlternateContactType": contact_type}))
            .await;
        assert_eq!(
            after.status, 404,
            "case {contact_type:?}: one delete must leave no record of the type, got {} with {:?}",
            after.status, after.body
        );

        // Every type after this one still carries its first write.
        for untouched in ALTERNATE_CONTACT_TYPES.into_iter().skip(index + 1) {
            let answer =
                get_alternate_contact(&router, json!({"AlternateContactType": untouched})).await;
            assert_contact_matches(untouched, &contact_request(untouched, "First"), &answer);
        }
    }
}

/// `DeleteAlternateContact` removes the record the type names; deleting a type
/// that is not set is a `ResourceNotFoundException`, both for a type never
/// written and for a second delete of one already removed.
#[tokio::test]
async fn deleting_an_unset_contact_type_is_not_found() {
    let router = emulator();

    // Only BILLING is stored, so the other two types are unset.
    let billing = contact_request("BILLING", "Ada");
    put_alternate_contact(&router, billing.clone()).await;

    for contact_type in ALTERNATE_CONTACT_TYPES.into_iter().filter(|t| *t != "BILLING") {
        let answer =
            delete_alternate_contact(&router, json!({"AlternateContactType": contact_type})).await;
        assert_eq!(
            answer.status, 404,
            "case {contact_type:?}: deleting an unset type must answer 404, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {contact_type:?}: expected ResourceNotFoundException, got {:?}",
            answer.body
        );
    }

    // A refused delete of another type left BILLING alone.
    assert_contact_matches(
        "BILLING",
        &billing,
        &get_alternate_contact(&router, json!({"AlternateContactType": "BILLING"})).await,
    );

    // Deleting BILLING twice: the first removes the record, the second finds
    // nothing to remove.
    for (attempt, expected_status) in [(1, 200), (2, 404)] {
        let answer =
            delete_alternate_contact(&router, json!({"AlternateContactType": "BILLING"})).await;
        assert_eq!(
            answer.status, expected_status,
            "case delete attempt {attempt}: expected HTTP {expected_status}, got {} with {:?}",
            answer.status, answer.body
        );
        if expected_status == 404 {
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case delete attempt {attempt}: expected ResourceNotFoundException, got {:?}",
                answer.body
            );
        }
    }
}

/// The one sentence Account Management states for an alternate contact that is
/// not set. Spelled out here rather than imported from the crate so a
/// per-request message cannot make this test pass.
const ALTERNATE_CONTACT_NOT_FOUND: &str = "No contact of the inputted alternate contact type found.";

/// A member account id (`^\d{12}$`) that is not the caller's own account: a
/// not-found message must be the same literal whichever account resolves.
const MEMBER_ACCOUNT: &str = "123456789012";

/// The not-found message is ONE CONSTANT: invariant of the
/// `AlternateContactType` asked for, of the account the call resolved to, and of
/// whether `GetAlternateContact` or `DeleteAlternateContact` asked — and whether
/// the type was never set or was just deleted. It names neither the contact type
/// nor any account id.
#[tokio::test]
async fn an_unset_alternate_contact_states_one_constant_message() {
    let router = emulator();

    // The class: every contact type, both operations, both ways of being unset,
    // and both ways of resolving the account.
    for account in [None, Some(MEMBER_ACCOUNT)] {
        let request = |contact_type: &str| match account {
            Some(id) => json!({"AlternateContactType": contact_type, "AccountId": id}),
            None => json!({"AlternateContactType": contact_type}),
        };
        // The not-found message is about an account the caller MAY read with the
        // contact type unset, so the member account needs a record first: an
        // account the store holds no record of is refused before any contact is
        // looked at (`an_account_with_no_record_is_an_authorization_refusal`).
        if let Some(id) = account {
            let created =
                put_account_name(&router, json!({"AccountName": "Member", "AccountId": id})).await;
            assert_eq!(
                created.status, 200,
                "case {id:?}: the member account's record must be created, got {} with {:?}",
                created.status, created.body
            );
        }
        for contact_type in ALTERNATE_CONTACT_TYPES {
            // (how the type is unset, which operation asks)
            let mut answers: Vec<(String, Answer)> = Vec::new();
            answers.push((
                format!("{contact_type} never set, read by Get, account {account:?}"),
                get_alternate_contact(&router, request(contact_type)).await,
            ));
            answers.push((
                format!("{contact_type} never set, removed by Delete, account {account:?}"),
                delete_alternate_contact(&router, request(contact_type)).await,
            ));

            // Now set it and delete it, so the SAME type is unset by a delete.
            let mut stored = contact_request(contact_type, "Ada");
            if let Some(id) = account {
                stored["AccountId"] = json!(id);
            }
            let put = put_alternate_contact(&router, stored).await;
            assert_eq!(
                put.status, 200,
                "case {contact_type:?}: the put must answer 200, got {} with {:?}",
                put.status, put.body
            );
            let deleted = delete_alternate_contact(&router, request(contact_type)).await;
            assert_eq!(
                deleted.status, 200,
                "case {contact_type:?}: the delete must answer 200, got {} with {:?}",
                deleted.status, deleted.body
            );
            answers.push((
                format!("{contact_type} after a delete, read by Get, account {account:?}"),
                get_alternate_contact(&router, request(contact_type)).await,
            ));
            answers.push((
                format!("{contact_type} after a delete, removed again, account {account:?}"),
                delete_alternate_contact(&router, request(contact_type)).await,
            ));

            for (case, answer) in answers {
                assert_eq!(
                    answer.status, 404,
                    "case {case:?}: expected HTTP 404, got {} with {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error_code(),
                    "ResourceNotFoundException",
                    "case {case:?}: expected ResourceNotFoundException, got {:?}",
                    answer.body
                );
                assert_eq!(
                    answer.message(),
                    ALTERNATE_CONTACT_NOT_FOUND,
                    "case {case:?}: expected the constant not-found message, got {:?}",
                    answer.message()
                );
                assert!(
                    !answer.message().contains(contact_type),
                    "case {case:?}: the message must not name the contact type, got {:?}",
                    answer.message()
                );
                for id in [default_account_id(), MEMBER_ACCOUNT] {
                    assert!(
                        !answer.message().contains(id),
                        "case {case:?}: the message must not name an account id, got {:?}",
                        answer.message()
                    );
                }
            }
        }
    }
}

/// `GetAccountInformation` reports the name `PutAccountName` last stored, for
/// every name the model admits; the created date is set once and never moves,
/// and the account is ACTIVE with a 12-digit id.
#[tokio::test]
async fn account_name_round_trips_and_the_created_date_is_stable() {
    // Names spanning what `AccountName`'s length bound and pattern admit: both
    // published bounds, and values differing in length and in the punctuation the
    // pattern `^[ -;=?-~]+$` allows.
    let names = [
        ("the shortest name the bound admits", "A".repeat(ACCOUNT_NAME_MIN)),
        ("the longest name the bound admits", "N".repeat(ACCOUNT_NAME_MAX)),
        ("a name with spaces", "Demo Account".to_string()),
        ("a name with admitted punctuation", "Acct #1 (prod) ?+-:;@~".to_string()),
        ("a name of digits", "1234567890".to_string()),
    ];

    let router = emulator();

    let first = get_account_information(&router, json!({})).await;
    assert_eq!(
        first.status, 200,
        "the caller's own account must be reportable before any write, got {} with {:?}",
        first.status, first.body
    );
    let own_id = first.member("AccountId").to_string();
    assert!(
        is_account_id(&own_id),
        "AccountId must satisfy ^\\d{{12}}$, got {own_id:?}"
    );
    assert_eq!(
        own_id,
        default_account_id(),
        "an absent AccountId must resolve to the caller's own account"
    );
    assert_eq!(
        first.member("AccountState"),
        ACTIVE,
        "a known account must report {ACTIVE}, got {:?}",
        first.body["AccountState"]
    );
    let created = first.body["AccountCreatedDate"].clone();
    assert!(
        !created.is_null(),
        "AccountCreatedDate must be reported, got {:?}",
        first.body
    );

    for (case, name) in &names {
        let put = put_account_name(&router, json!({"AccountName": name})).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: PutAccountName must answer 200 for {name:?}, got {} with {:?}",
            put.status, put.body
        );

        let answer = get_account_information(&router, json!({})).await;
        assert_eq!(
            answer.member("AccountName"),
            name.as_str(),
            "case {case:?}: AccountName must be read back as stored, got {:?}",
            answer.body["AccountName"]
        );
        assert_eq!(
            answer.member("AccountId"),
            own_id,
            "case {case:?}: the account id must not change, got {:?}",
            answer.body["AccountId"]
        );
        assert_eq!(
            answer.member("AccountState"),
            ACTIVE,
            "case {case:?}: AccountState must stay {ACTIVE}, got {:?}",
            answer.body["AccountState"]
        );
        assert_eq!(
            answer.body["AccountCreatedDate"], created,
            "case {case:?}: AccountCreatedDate is set once per account, so it must not be \
             regenerated per call, got {:?}",
            answer.body["AccountCreatedDate"]
        );
    }

    // Reading twice in a row reports the same record: a report changes nothing.
    let again = get_account_information(&router, json!({})).await;
    let last_name = names.last().expect("the table is not empty").1.clone();
    assert_eq!(
        again.member("AccountName"),
        last_name,
        "the last write must be what a later read reports, got {:?}",
        again.body
    );
    assert_eq!(
        again.body["AccountCreatedDate"], created,
        "a second read must report the same created date, got {:?}",
        again.body["AccountCreatedDate"]
    );
}

/// The resolved account id is what keys every record: a request that names no
/// `AccountId` lands on the caller's own record, another account id is a record
/// of its own, and naming the caller's OWN id is refused instead of resolved —
/// the member names a member account of the organization.
#[tokio::test]
async fn the_resolved_account_id_keys_the_record() {
    let own = default_account_id().to_string();
    let other = "210987654321";
    assert!(
        is_account_id(other) && other != own,
        "the test's second account id must be a different well-formed id"
    );

    let router = emulator();

    // An account this emulator holds no record of is outside the caller's
    // organization: the modelled refusal is AccessDeniedException.
    let unknown = get_account_information(&router, json!({"AccountId": other})).await;
    assert_eq!(
        unknown.status, 403,
        "an account with no record must be refused, got {} with {:?}",
        unknown.status, unknown.body
    );
    assert_eq!(
        unknown.error_code(),
        "AccessDeniedException",
        "expected AccessDeniedException, got {:?}",
        unknown.body
    );

    // Naming the caller's own id is refused on either operation: the caller's
    // own record is reached by the standalone call, with no `AccountId` at all.
    for (case, uri, request) in [
        (
            "PutAccountName naming the caller's own id",
            "/putAccountName",
            json!({"AccountName": "Named By Id", "AccountId": own}),
        ),
        (
            "GetAccountInformation naming the caller's own id",
            "/getAccountInformation",
            json!({"AccountId": own}),
        ),
    ] {
        let answer = call(&router, uri, request).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected the 403 refusal, got {} with {:?}",
            answer.status,
            answer.body
        );
    }

    // The standalone call writes and reads that same record.
    put_account_name(&router, json!({"AccountName": "Named By Id"})).await;
    let answer = get_account_information(&router, json!({})).await;
    assert_eq!(
        answer.member("AccountName"),
        "Named By Id",
        "case \"AccountId absent\": the standalone call must land on the caller's own \
         record, got {:?}",
        answer.body
    );

    // A second account is its own record: its name and contacts are separate.
    put_account_name(&router, json!({"AccountName": "Member Account", "AccountId": other})).await;
    let mut contact = contact_request("BILLING", "Member");
    contact["AccountId"] = json!(other);
    put_alternate_contact(&router, contact.clone()).await;

    for (case, account, expected_name) in [
        ("the caller's own account", json!({}), "Named By Id"),
        (
            "the member account",
            json!({"AccountId": other}),
            "Member Account",
        ),
    ] {
        let answer = get_account_information(&router, account).await;
        assert_eq!(
            answer.member("AccountName"),
            expected_name,
            "case {case:?}: each account id keys its own name, got {:?}",
            answer.body
        );
    }

    let on_other =
        get_alternate_contact(&router, json!({"AccountId": other, "AlternateContactType": "BILLING"}))
            .await;
    assert_contact_matches("the member account's BILLING contact", &contact, &on_other);

    let on_own = get_alternate_contact(&router, json!({"AlternateContactType": "BILLING"})).await;
    assert_eq!(
        on_own.status, 404,
        "a contact stored on another account must not appear on the caller's own, got {} with {:?}",
        on_own.status, on_own.body
    );
}

/// The store holds at most `MAX_ACCOUNTS` records: a write that would ADD one
/// past the bound is refused, while every account already stored stays writable.
#[tokio::test]
async fn a_write_that_would_add_an_account_past_the_bound_is_refused() {
    let router = emulator();

    // The caller's own account is already stored, so this fills the rest.
    for index in 1..MAX_ACCOUNTS {
        let account_id = format!("{index:012}");
        assert!(
            is_account_id(&account_id),
            "case {index}: the generated account id must satisfy ^\\d{{12}}$, got {account_id:?}"
        );
        let answer =
            put_account_name(&router, json!({"AccountName": "Member", "AccountId": account_id}))
                .await;
        assert_eq!(
            answer.status, 200,
            "case {index}: a write within the bound must answer 200, got {} with {:?}",
            answer.status, answer.body
        );
    }

    // One more NEW id is past the bound, on either mutating operation.
    let past_bound = format!("{MAX_ACCOUNTS:012}");
    for (case, uri, request) in [
        (
            "PutAccountName for an account past the bound",
            "/putAccountName",
            json!({"AccountName": "One Too Many", "AccountId": past_bound}),
        ),
        (
            "PutAlternateContact for an account past the bound",
            "/putAlternateContact",
            json!({
                "AccountId": past_bound,
                "AlternateContactType": "BILLING",
                "Name": "Ada",
                "Title": "CFO",
                "EmailAddress": "ada@example.com",
                "PhoneNumber": "+1 206-555-0100",
            }),
        ),
    ] {
        let answer = call(&router, uri, request).await;
        assert_eq!(
            answer.status, 403,
            "case {case:?}: expected HTTP 403, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "AccessDeniedException",
            "case {case:?}: expected AccessDeniedException, got {:?}",
            answer.body
        );
    }

    // The refused writes stored nothing: that id is still unknown.
    let unknown = get_account_information(&router, json!({"AccountId": past_bound})).await;
    assert_eq!(
        unknown.status, 403,
        "a refused write must leave the account unknown, got {} with {:?}",
        unknown.status, unknown.body
    );

    // Accounts already in the store are unaffected by the bound. The caller's own
    // account is reached by the standalone call (`AccountId` absent), a member
    // account by naming it.
    for (case, account_id) in [
        ("the caller's own account", None),
        ("an account stored earlier", Some(format!("{:012}", 1))),
    ] {
        let mut request = json!({"AccountName": "Renamed"});
        let mut read = json!({});
        if let Some(account_id) = &account_id {
            request["AccountId"] = json!(account_id);
            read["AccountId"] = json!(account_id);
        }
        let put = put_account_name(&router, request).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: a stored account must stay writable, got {} with {:?}",
            put.status, put.body
        );
        let answer = get_account_information(&router, read).await;
        assert_eq!(
            answer.member("AccountName"),
            "Renamed",
            "case {case:?}: the update must be what a later read reports, got {:?}",
            answer.body
        );
    }
}

/// An input outside a modelled constraint is refused with HTTP 400
/// `ValidationException` — except where the member names what the call acts on,
/// which is refused 403 `AccessDeniedException` where the call's authorization is
/// decided — and a refused call stores nothing.
#[tokio::test]
async fn inputs_outside_the_modelled_constraints_are_refused() {
    // One long local part, so the email cases can sit exactly on the modelled
    // `@length(min: 1, max: 254)` bound and one past it.
    let at_email_bound = format!("{}@example.com", "a".repeat(254 - "@example.com".len()));
    let past_email_bound = format!("{}@example.com", "a".repeat(255 - "@example.com".len()));

    let cases: Vec<(&str, &str, Value)> = vec![
        // AccountId: ^\d{12}$
        (
            "an account id of too few digits",
            "/getAccountInformation",
            json!({"AccountId": "12345"}),
        ),
        (
            "an account id of too many digits",
            "/getAccountInformation",
            json!({"AccountId": "0000000000000"}),
        ),
        (
            "an account id that is not digits",
            "/getAccountInformation",
            json!({"AccountId": "abcdefghijkl"}),
        ),
        (
            "an account id on a write",
            "/putAccountName",
            json!({"AccountName": "Demo", "AccountId": "12345"}),
        ),
        // AccountName: @length(1..50), pattern ^[ -;=?-~]+$
        (
            "an account name below the length bound",
            "/putAccountName",
            json!({"AccountName": ""}),
        ),
        (
            "an account name past the length bound",
            "/putAccountName",
            json!({"AccountName": "N".repeat(ACCOUNT_NAME_MAX + 1)}),
        ),
        (
            "an account name outside the pattern",
            "/putAccountName",
            json!({"AccountName": "Demo<Account>"}),
        ),
        (
            "an account name with a tab",
            "/putAccountName",
            json!({"AccountName": "Demo\tAccount"}),
        ),
        (
            "no account name at all",
            "/putAccountName",
            json!({}),
        ),
        // AlternateContactType: BILLING | OPERATIONS | SECURITY. A value the enum
        // does not admit names no contact for the call to act on, which is the
        // authorization refusal asserted after this table rather than a refusal of
        // the request's form; an ABSENT member is still a malformed request.
        (
            "no contact type on a delete",
            "/deleteAlternateContact",
            json!({}),
        ),
        // The contact members and their lengths and patterns.
        (
            "a missing required contact member",
            "/putAlternateContact",
            json!({
                "AlternateContactType": "BILLING",
                "Title": "CFO",
                "EmailAddress": "ada@example.com",
                "PhoneNumber": "+1 206-555-0100",
            }),
        ),
        (
            "an email address with no at sign",
            "/putAlternateContact",
            json!({
                "AlternateContactType": "BILLING",
                "Name": "Ada",
                "Title": "CFO",
                "EmailAddress": "ada.example.com",
                "PhoneNumber": "+1 206-555-0100",
            }),
        ),
        (
            "an email address past its length bound",
            "/putAlternateContact",
            json!({
                "AlternateContactType": "BILLING",
                "Name": "Ada",
                "Title": "CFO",
                "EmailAddress": past_email_bound,
                "PhoneNumber": "+1 206-555-0100",
            }),
        ),
        (
            "a phone number with letters",
            "/putAlternateContact",
            json!({
                "AlternateContactType": "BILLING",
                "Name": "Ada",
                "Title": "CFO",
                "EmailAddress": "ada@example.com",
                "PhoneNumber": "call me",
            }),
        ),
        (
            "a phone number past its length bound",
            "/putAlternateContact",
            json!({
                "AlternateContactType": "BILLING",
                "Name": "Ada",
                "Title": "CFO",
                "EmailAddress": "ada@example.com",
                "PhoneNumber": "+".repeat(26),
            }),
        ),
        (
            "a name past its length bound",
            "/putAlternateContact",
            json!({
                "AlternateContactType": "BILLING",
                "Name": "A".repeat(65),
                "Title": "CFO",
                "EmailAddress": "ada@example.com",
                "PhoneNumber": "+1 206-555-0100",
            }),
        ),
        (
            "a title past its length bound",
            "/putAlternateContact",
            json!({
                "AlternateContactType": "BILLING",
                "Name": "Ada",
                "Title": "T".repeat(51),
                "EmailAddress": "ada@example.com",
                "PhoneNumber": "+1 206-555-0100",
            }),
        ),
    ];

    let router = emulator();
    let before = get_account_information(&router, json!({})).await;

    for (case, uri, request) in cases {
        let answer = call(&router, uri, request).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: {uri} must answer 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
    }

    // The contact type names WHAT the call acts on, so a value naming no contact
    // type is refused where the call's authorization is decided instead: the
    // modelled 403, which is still a refusal that stores nothing.
    for (case, uri, request) in [
        (
            "a contact type the enum does not admit",
            "/putAlternateContact",
            contact_request("MARKETING", "Ada"),
        ),
        (
            "a contact type in the wrong case",
            "/getAlternateContact",
            json!({"AlternateContactType": "billing"}),
        ),
    ] {
        let answer = call(&router, uri, request).await;
        assert_eq!(
            answer.status, 403,
            "case {case:?}: {uri} must answer 403, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "AccessDeniedException",
            "case {case:?}: expected AccessDeniedException, got {:?}",
            answer.body
        );
    }

    // Not one refused call stored anything.
    let after = get_account_information(&router, json!({})).await;
    assert_eq!(
        after.body, before.body,
        "a refused request must leave the account record untouched"
    );
    for contact_type in ALTERNATE_CONTACT_TYPES {
        let answer =
            get_alternate_contact(&router, json!({"AlternateContactType": contact_type})).await;
        assert_eq!(
            answer.status, 404,
            "case {contact_type:?}: a refused put must store no contact, got {} with {:?}",
            answer.status, answer.body
        );
    }

    // The same members ON the bounds are accepted, so the refusals above are the
    // bound and not a blanket rejection.
    let accepted = json!({
        "AlternateContactType": "BILLING",
        "Name": "A".repeat(64),
        "Title": "T".repeat(50),
        "EmailAddress": at_email_bound,
        "PhoneNumber": "+".repeat(25),
    });
    let put = put_alternate_contact(&router, accepted.clone()).await;
    assert_eq!(
        put.status, 200,
        "case \"every contact member exactly on its bound\": expected 200, got {} with {:?}",
        put.status, put.body
    );
    assert_contact_matches(
        "every contact member exactly on its bound",
        &accepted,
        &get_alternate_contact(&router, json!({"AlternateContactType": "BILLING"})).await,
    );
}

// --- the multi-party approval configuration ----------------------------------

/// How long a test waits for a decision the clock owes before giving up. Far
/// above the emulator's own transition span, so a slow machine is not a failure.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(5);

/// Approval team ARNs spanning what `MpaApprovalTeamArn`'s `@pattern`
/// (`^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+$`,
/// from `smithy_query(query="operation", operation="PutMpaConfiguration")`)
/// admits: Regions of different length, different 12-digit accounts and team
/// names using each admitted punctuation class, down to one character.
const APPROVAL_TEAMS: [&str; 4] = [
    "arn:aws:mpa:us-east-1:000000000000:approval-team/root-access",
    "arn:aws:mpa:eu-west-2:123456789012:approval-team/Team.One_2",
    "arn:aws:mpa:ap-southeast-4:999999999999:approval-team/a",
    "arn:aws:mpa:us-gov-west-1:000000000001:approval-team/gov.team-01",
];

/// The only `ProtectedActionsVersion` the model admits, from
/// `smithy_query(query="shape", shape="ProtectedActionsVersion")`.
const PROTECTED_ACTIONS_VERSION: &str = "V1";

/// A `PutMpaConfiguration` body asking for `team_arn`.
fn configuration_request(team_arn: &str) -> Value {
    json!({
        "MpaApprovalTeamArn": team_arn,
        "ProtectedActionsVersion": PROTECTED_ACTIONS_VERSION,
    })
}

async fn put_mpa_configuration(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "/putMpaConfiguration", request).await
}

async fn get_mpa_configuration(router: &MultiServiceRouter) -> Answer {
    call(router, "/getMpaConfiguration", json!({})).await
}

async fn delete_mpa_configuration(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "/deleteMpaConfiguration", request).await
}

/// Wait until the configuration reports `team_arn` (or no team at all), the
/// decision the clock owes the pending request.
async fn await_team(router: &MultiServiceRouter, case: &str, team_arn: Option<&str>) {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        let reported = get_mpa_configuration(router).await;
        assert_eq!(
            reported.status, 200,
            "case {case:?}: GetMpaConfiguration must answer 200, got {} with {:?}",
            reported.status, reported.body
        );
        let in_effect = reported.body["MpaApprovalTeamArn"].as_str();
        if in_effect == team_arn {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the configuration must reach {team_arn:?} on its own within \
             {SETTLE_TIMEOUT:?}, and it still reports {in_effect:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Associate `team_arn` and wait for the approval the clock owes it.
async fn with_approval_team(router: &MultiServiceRouter, case: &str, team_arn: &str) {
    let started = put_mpa_configuration(router, configuration_request(team_arn)).await;
    assert_eq!(
        started.status, 202,
        "case {case:?}: PutMpaConfiguration must answer 202, got {} with {:?}",
        started.status, started.body
    );
    await_team(router, case, Some(team_arn)).await;
}

/// Assert `arn` is an approval session ARN of the team `team_arn` names, as
/// `MpaSessionArn`'s `@pattern`
/// (`^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:session/[a-zA-Z0-9._-]+/[a-zA-Z0-9_-]+$`)
/// lays it out: the team's own Region and name, and a session id of its own.
fn assert_session_arn(case: &str, arn: &str, team_arn: &str) {
    let segments: Vec<&str> = arn.splitn(6, ':').collect();
    let team_segments: Vec<&str> = team_arn.splitn(6, ':').collect();
    assert_eq!(
        segments.len(),
        6,
        "case {case:?}: expected a six-segment ARN, got {arn:?}"
    );
    assert_eq!(
        (segments[0], segments[2], segments[3]),
        ("arn", "mpa", team_segments[3]),
        "case {case:?}: expected an mpa resource of the team's Region, got {arn:?}"
    );
    assert!(
        is_account_id(segments[4]),
        "case {case:?}: expected a 12-digit account segment, got {arn:?}"
    );
    let team_name = team_segments[5]
        .strip_prefix("approval-team/")
        .unwrap_or_else(|| panic!("case {case:?}: the team ARN names no team: {team_arn:?}"));
    let session = segments[5]
        .strip_prefix("session/")
        .unwrap_or_else(|| panic!("case {case:?}: expected a session resource, got {arn:?}"));
    let (named_team, session_id) = session
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected session/<team>/<id>, got {arn:?}"));
    assert_eq!(
        named_team, team_name,
        "case {case:?}: expected the session of team {team_name:?}, got {arn:?}"
    );
    assert!(
        !session_id.is_empty()
            && session_id.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '_' || character == '-'
            }),
        "case {case:?}: expected a session id the pattern admits, got {arn:?}"
    );
}

/// Enabling multi-party approval starts one approval session, changes nothing
/// until that session is approved, and then puts the team in effect — for every
/// shape of team ARN the modelled pattern admits.
#[tokio::test]
async fn enabling_multi_party_approval_takes_effect_only_once_approved() {
    for team_arn in APPROVAL_TEAMS {
        let case = format!("enabling {team_arn}");
        // One emulator per row, so no row can see what another recorded.
        let router = emulator();

        let before = get_mpa_configuration(&router).await;
        assert_eq!(
            before.status, 200,
            "case {case:?}: GetMpaConfiguration must answer 200, got {} with {:?}",
            before.status, before.body
        );
        assert!(
            before.body["MpaApprovalTeamArn"].is_null()
                && before.body["ProtectedActionsVersion"].is_null()
                && before.body["ConfigurationRequest"].is_null(),
            "case {case:?}: an account that never made a request reports neither a team nor a \
             request, got {:?}",
            before.body
        );

        let started = put_mpa_configuration(
            &router,
            json!({
                "MpaApprovalTeamArn": team_arn,
                "ProtectedActionsVersion": PROTECTED_ACTIONS_VERSION,
                "RequesterComment": "enabling multi-party approval",
            }),
        )
        .await;
        assert_eq!(
            started.status, 202,
            "case {case:?}: PutMpaConfiguration must answer 202, got {} with {:?}",
            started.status, started.body
        );
        let new_team_session = started.member("NewTeamSessionArn").to_string();
        assert_session_arn(&case, &new_team_session, team_arn);
        assert!(
            started.body["CurrentTeamSessionArn"].is_null(),
            "case {case:?}: enabling multi-party approval has no current team to ask, got {:?}",
            started.body
        );

        // Pending: the team is not in effect yet, and the request reports what it
        // asked for.
        let pending = get_mpa_configuration(&router).await;
        assert!(
            pending.body["MpaApprovalTeamArn"].is_null()
                && pending.body["ProtectedActionsVersion"].is_null(),
            "case {case:?}: the change must not take effect before its session is approved, \
             got {:?}",
            pending.body
        );
        let request = &pending.body["ConfigurationRequest"];
        assert_eq!(
            (
                request["Operation"].as_str(),
                request["Status"].as_str(),
                request["RequestedTeamArn"].as_str(),
                request["RequestedProtectedActionsVersion"].as_str(),
                request["NewTeamSessionArn"].as_str(),
            ),
            (
                Some("PutMpaConfiguration"),
                Some("PENDING"),
                Some(team_arn),
                Some(PROTECTED_ACTIONS_VERSION),
                Some(new_team_session.as_str()),
            ),
            "case {case:?}: the pending request must report what it asked for, got {request:?}"
        );
        assert!(
            request["StartedAt"].as_f64().is_some_and(|at| at > 0.0)
                && request["CompletedAt"].is_null(),
            "case {case:?}: a pending request is started and not completed, got {request:?}"
        );

        // The decision is owed by the CLOCK: nothing but reading is asked of the
        // emulator.
        await_team(&router, &case, Some(team_arn)).await;

        let approved = get_mpa_configuration(&router).await;
        assert_eq!(
            (
                approved.member("MpaApprovalTeamArn"),
                approved.member("ProtectedActionsVersion"),
            ),
            (team_arn, PROTECTED_ACTIONS_VERSION),
            "case {case:?}: the approved team must be the one in effect, got {:?}",
            approved.body
        );
        let settled = &approved.body["ConfigurationRequest"];
        assert_eq!(
            settled["Status"].as_str(),
            Some("APPROVED"),
            "case {case:?}: the request must report its approval, got {settled:?}"
        );
        assert!(
            settled["CompletedAt"].as_f64().is_some_and(|at| at > 0.0),
            "case {case:?}: an approved request carries a CompletedAt, got {settled:?}"
        );

        // A read never changes what the next caller sees.
        let again = get_mpa_configuration(&router).await;
        assert_eq!(
            (again.status, &again.body),
            (approved.status, &approved.body),
            "case {case:?}: a second read must report the same configuration, got {:?}",
            again.body
        );
    }
}

/// Changing the team asks BOTH teams — the one associated and the one requested
/// — and the requested team takes effect only once those sessions are approved.
#[tokio::test]
async fn changing_the_approval_team_asks_both_teams() {
    let router = emulator();
    let first = APPROVAL_TEAMS[0];
    let second = APPROVAL_TEAMS[1];
    with_approval_team(&router, "the first team", first).await;

    let changed = put_mpa_configuration(&router, configuration_request(second)).await;
    assert_eq!(
        changed.status, 202,
        "case \"changing the team\": PutMpaConfiguration must answer 202, got {} with {:?}",
        changed.status, changed.body
    );
    assert_session_arn(
        "changing the team, the requested team's session",
        changed.member("NewTeamSessionArn"),
        second,
    );
    assert_session_arn(
        "changing the team, the current team's session",
        changed.member("CurrentTeamSessionArn"),
        first,
    );

    let pending = get_mpa_configuration(&router).await;
    assert_eq!(
        pending.member("MpaApprovalTeamArn"),
        first,
        "case \"changing the team\": the team in effect must not change before approval, got {:?}",
        pending.body
    );

    await_team(&router, "changing the team", Some(second)).await;
}

/// Removing multi-party approval asks the associated team, keeps it in effect
/// until that session is approved, and then leaves the account with no team.
#[tokio::test]
async fn removing_multi_party_approval_takes_effect_only_once_approved() {
    let router = emulator();
    let team_arn = APPROVAL_TEAMS[2];
    with_approval_team(&router, "the team to remove", team_arn).await;

    let removed = delete_mpa_configuration(
        &router,
        json!({"RequesterComment": "removing multi-party approval"}),
    )
    .await;
    assert_eq!(
        removed.status, 202,
        "case \"removing the configuration\": DeleteMpaConfiguration must answer 202, got {} \
         with {:?}",
        removed.status, removed.body
    );
    let session = removed.member("MpaSessionArn").to_string();
    assert_session_arn("removing the configuration", &session, team_arn);

    let pending = get_mpa_configuration(&router).await;
    assert_eq!(
        pending.member("MpaApprovalTeamArn"),
        team_arn,
        "case \"removing the configuration\": multi-party approval stays in effect until the \
         team approves, got {:?}",
        pending.body
    );
    let request = &pending.body["ConfigurationRequest"];
    assert_eq!(
        (
            request["Operation"].as_str(),
            request["Status"].as_str(),
            request["CurrentTeamSessionArn"].as_str(),
        ),
        (
            Some("DeleteMpaConfiguration"),
            Some("PENDING"),
            Some(session.as_str()),
        ),
        "case \"removing the configuration\": the request must report the session it started, \
         got {request:?}"
    );
    assert!(
        request["RequestedTeamArn"].is_null() && request["NewTeamSessionArn"].is_null(),
        "case \"removing the configuration\": a removal asks for no team, got {request:?}"
    );

    await_team(&router, "removing the configuration", None).await;
    let gone = get_mpa_configuration(&router).await;
    assert!(
        gone.body["ProtectedActionsVersion"].is_null(),
        "case \"removing the configuration\": no team means no protected actions version, \
         got {:?}",
        gone.body
    );
}

/// Every configuration change the account's own state refuses: a second request
/// while one is pending, a removal with nothing to remove, and the team that is
/// already associated.
#[tokio::test]
async fn a_configuration_change_the_accounts_state_refuses() {
    // (case, the emulator the row acts on, the request, its URI, the expected
    // status and error code) — built per row, because the state each row needs is
    // what it is about.
    let pending = emulator();
    let started = put_mpa_configuration(&pending, configuration_request(APPROVAL_TEAMS[0])).await;
    assert_eq!(
        started.status, 202,
        "case \"the first request\": expected 202, got {} with {:?}",
        started.status, started.body
    );
    let blocked_put =
        put_mpa_configuration(&pending, configuration_request(APPROVAL_TEAMS[1])).await;
    let blocked_removal = delete_mpa_configuration(&pending, json!({})).await;

    let empty = emulator();
    let nothing_to_remove = delete_mpa_configuration(&empty, json!({})).await;

    let associated = emulator();
    with_approval_team(&associated, "the team in effect", APPROVAL_TEAMS[3]).await;
    let already_associated =
        put_mpa_configuration(&associated, configuration_request(APPROVAL_TEAMS[3])).await;

    for (case, answer, status, code) in [
        (
            "a second put while a request is pending",
            &blocked_put,
            409,
            "ConflictException",
        ),
        (
            "a removal while a request is pending",
            &blocked_removal,
            409,
            "ConflictException",
        ),
        (
            "a removal with no team associated",
            &nothing_to_remove,
            409,
            "ConflictException",
        ),
        (
            "the team already associated",
            &already_associated,
            400,
            "ValidationException",
        ),
    ] {
        assert_eq!(
            (answer.status, answer.error_code()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code}, got {} with {:?}",
            answer.status,
            answer.body
        );
        assert!(
            !answer.message().contains("not implemented"),
            "case {case:?}: the refusal must be the modelled one, got {:?}",
            answer.message()
        );
    }
    assert_eq!(
        already_associated.body["fieldList"][0]["name"].as_str(),
        Some("MpaApprovalTeamArn"),
        "case \"the team already associated\": the refusal must name the member, got {:?}",
        already_associated.body
    );

    // The refused calls left the pending account's one request exactly as it was.
    let unchanged = get_mpa_configuration(&pending).await;
    assert_eq!(
        unchanged.body["ConfigurationRequest"]["NewTeamSessionArn"].as_str(),
        Some(started.member("NewTeamSessionArn")),
        "a refused change must not replace the pending request, got {:?}",
        unchanged.body
    );
}

/// A retried `ClientToken` replays the request it made and starts no further
/// sessions; the same token carrying different parameters is refused.
#[tokio::test]
async fn a_client_token_replays_its_own_configuration_request() {
    let router = emulator();
    let token = "11111111-2222-3333-4444-555555555555";
    let request = json!({
        "MpaApprovalTeamArn": APPROVAL_TEAMS[0],
        "ProtectedActionsVersion": PROTECTED_ACTIONS_VERSION,
        "ClientToken": token,
    });

    let first = put_mpa_configuration(&router, request.clone()).await;
    assert_eq!(
        first.status, 202,
        "case \"the first request\": expected 202, got {} with {:?}",
        first.status, first.body
    );
    let retried = put_mpa_configuration(&router, request).await;
    assert_eq!(
        (retried.status, &retried.body),
        (first.status, &first.body),
        "case \"the retried request\": a retry must replay the original answer, got {:?}",
        retried.body
    );

    let reused = put_mpa_configuration(
        &router,
        json!({
            "MpaApprovalTeamArn": APPROVAL_TEAMS[1],
            "ProtectedActionsVersion": PROTECTED_ACTIONS_VERSION,
            "ClientToken": token,
        }),
    )
    .await;
    assert_eq!(
        (reused.status, reused.error_code()),
        (409, "ConflictException"),
        "case \"the same token with different parameters\": expected HTTP 409 \
         ConflictException, got {} with {:?}",
        reused.status,
        reused.body
    );

    // The retry started no second session: the account still carries the one
    // request, with the session the first call answered.
    let reported = get_mpa_configuration(&router).await;
    assert_eq!(
        reported.body["ConfigurationRequest"]["NewTeamSessionArn"].as_str(),
        Some(first.member("NewTeamSessionArn")),
        "case \"the retried request\": the account must still carry the first session, got {:?}",
        reported.body
    );
}

/// `request` with `ClientToken` set, carrying `RequesterComment` only when the
/// call supplies one — an omitted optional member is not an empty one.
fn with_token_and_comment(mut request: Value, token: &str, comment: Option<&str>) -> Value {
    request["ClientToken"] = json!(token);
    if let Some(comment) = comment {
        request["RequesterComment"] = json!(comment);
    }
    request
}

/// Retries of one configuration request, each differing from it in its
/// `RequesterComment` only: the comment the first call carried, and comments
/// that differ by wording, by case, by emptiness, by the longest length the
/// member admits, and by being absent altogether. The length bound is
/// `RequesterComment`'s own `@length(max: 200)`, from
/// `smithy_query(query="operation", operation="PutMpaConfiguration")`.
fn comment_retries(comment: &str, longest: &str) -> Vec<(&'static str, Option<String>, u16)> {
    vec![
        ("the same comment", Some(comment.to_string()), 202),
        (
            "another reason",
            Some("a completely different reason".to_string()),
            409,
        ),
        (
            "the same words in another case",
            Some(comment.to_uppercase()),
            409,
        ),
        ("an empty comment", Some(String::new()), 409),
        (
            "the longest comment the member admits",
            Some(longest.to_string()),
            409,
        ),
        ("no comment at all", None, 409),
    ]
}

/// `RequesterComment` is one of a configuration request's parameters, so a
/// retried `ClientToken` replays only while that comment is the same one too:
/// the token reused with a different comment is the `ConflictException` both
/// operations document, and the pending request is left exactly as it was.
#[tokio::test]
async fn a_client_token_reused_with_another_requester_comment_conflicts() {
    let token = "11111111-2222-3333-4444-555555555555";
    let comment = "enabling mpa";
    let longest = "c".repeat(200);

    for (variant, retried_comment, expected) in comment_retries(comment, &longest) {
        let case = format!("a put retried with {variant}");
        let router = emulator();
        let first = put_mpa_configuration(
            &router,
            with_token_and_comment(
                configuration_request(APPROVAL_TEAMS[0]),
                token,
                Some(comment),
            ),
        )
        .await;
        assert_eq!(
            first.status, 202,
            "case {case:?}: the first request must answer 202, got {} with {:?}",
            first.status, first.body
        );

        let retried = put_mpa_configuration(
            &router,
            with_token_and_comment(
                configuration_request(APPROVAL_TEAMS[0]),
                token,
                retried_comment.as_deref(),
            ),
        )
        .await;
        assert_eq!(
            retried.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} with {:?}",
            retried.status, retried.body
        );
        if expected == 202 {
            assert_eq!(
                &retried.body, &first.body,
                "case {case:?}: a retry must replay the original answer, got {:?}",
                retried.body
            );
        } else {
            assert_eq!(
                retried.error_code(),
                "ConflictException",
                "case {case:?}: expected ConflictException, got {:?}",
                retried.body
            );
            assert!(
                retried.message().contains("ClientToken"),
                "case {case:?}: the refusal must be the reused-token one, got {:?}",
                retried.message()
            );
        }

        // Replayed or refused, neither answer started a second session: the
        // account still carries the request the first call recorded.
        let reported = get_mpa_configuration(&router).await;
        assert_eq!(
            reported.body["ConfigurationRequest"]["NewTeamSessionArn"].as_str(),
            Some(first.member("NewTeamSessionArn")),
            "case {case:?}: the account must still carry the first session, got {:?}",
            reported.body
        );
    }

    // The same rule on `DeleteMpaConfiguration`, where the comment is the only
    // parameter the request carries beside the token.
    for (variant, retried_comment, expected) in comment_retries(comment, &longest) {
        let case = format!("a removal retried with {variant}");
        let router = emulator();
        with_approval_team(&router, &case, APPROVAL_TEAMS[1]).await;

        let first = delete_mpa_configuration(
            &router,
            with_token_and_comment(json!({}), token, Some(comment)),
        )
        .await;
        assert_eq!(
            first.status, 202,
            "case {case:?}: the first removal must answer 202, got {} with {:?}",
            first.status, first.body
        );

        let retried = delete_mpa_configuration(
            &router,
            with_token_and_comment(json!({}), token, retried_comment.as_deref()),
        )
        .await;
        assert_eq!(
            retried.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} with {:?}",
            retried.status, retried.body
        );
        if expected == 202 {
            assert_eq!(
                &retried.body, &first.body,
                "case {case:?}: a retry must replay the original answer, got {:?}",
                retried.body
            );
        } else {
            assert_eq!(
                retried.error_code(),
                "ConflictException",
                "case {case:?}: expected ConflictException, got {:?}",
                retried.body
            );
            assert!(
                retried.message().contains("ClientToken"),
                "case {case:?}: the refusal must be the reused-token one, got {:?}",
                retried.message()
            );
        }

        let reported = get_mpa_configuration(&router).await;
        assert_eq!(
            reported.body["ConfigurationRequest"]["CurrentTeamSessionArn"].as_str(),
            Some(first.member("MpaSessionArn")),
            "case {case:?}: the account must still carry the first session, got {:?}",
            reported.body
        );
    }
}

/// The two values of `Operation`, from
/// `smithy_query(query="shape", shape="Operation")` — the two operations that
/// record a configuration request, and so the two that decide whether one may be
/// recorded.
const CONFIGURATION_OPERATIONS: [&str; 2] = ["PutMpaConfiguration", "DeleteMpaConfiguration"];

/// A body for `operation`, asking for `team_arn` when it is the put — the member
/// a removal has no equivalent of.
fn configuration_body(operation: &str, team_arn: &str) -> Value {
    if operation == CONFIGURATION_OPERATIONS[0] {
        configuration_request(team_arn)
    } else {
        json!({})
    }
}

/// Drive `operation`, one of [`CONFIGURATION_OPERATIONS`], with `request`.
async fn call_configuration_operation(
    router: &MultiServiceRouter,
    operation: &str,
    request: Value,
) -> Answer {
    if operation == CONFIGURATION_OPERATIONS[0] {
        put_mpa_configuration(router, request).await
    } else {
        delete_mpa_configuration(router, request).await
    }
}

/// Whether a configuration request may be recorded is ONE decision, so both
/// operations answer every case of it the same way and in the same order,
/// whichever of them recorded the request already held: a retry carrying that
/// token replays the stored answer, the SAME token carrying different parameters
/// is the reused-token conflict even though a request is pending, and a call
/// carrying no token at all is the pending-request conflict, which names the
/// operation that started the pending request.
#[tokio::test]
async fn both_configuration_operations_decide_admission_through_one_rule() {
    let token = "11111111-2222-3333-4444-555555555555";
    let comment = "changing the approval configuration";

    for starter in CONFIGURATION_OPERATIONS {
        let case = format!("a request started by {starter}");
        let router = emulator();
        // A removal has something to remove only once a team is in effect; a put
        // starts from an account with none, which is what makes the team each
        // row asks for a different one from the team associated.
        let associated = (starter == CONFIGURATION_OPERATIONS[1]).then_some(APPROVAL_TEAMS[2]);
        if let Some(team) = associated {
            with_approval_team(&router, &case, team).await;
        }

        let started = call_configuration_operation(
            &router,
            starter,
            with_token_and_comment(
                configuration_body(starter, APPROVAL_TEAMS[0]),
                token,
                Some(comment),
            ),
        )
        .await;
        assert_eq!(
            started.status, 202,
            "case {case:?}: the first request must answer 202, got {} with {:?}",
            started.status, started.body
        );

        // The retry of that very request replays its answer, whole.
        let retried = call_configuration_operation(
            &router,
            starter,
            with_token_and_comment(
                configuration_body(starter, APPROVAL_TEAMS[0]),
                token,
                Some(comment),
            ),
        )
        .await;
        assert_eq!(
            (retried.status, &retried.body),
            (started.status, &started.body),
            "case {case:?}: a retry must replay the original answer, got {} with {:?}",
            retried.status,
            retried.body
        );

        for follower in CONFIGURATION_OPERATIONS {
            // The token carried with different parameters is refused as the
            // reused token it is — which is also what tells the order apart: a
            // request IS pending, and the token decides first.
            let reused = call_configuration_operation(
                &router,
                follower,
                with_token_and_comment(
                    configuration_body(follower, APPROVAL_TEAMS[1]),
                    token,
                    Some("a completely different reason"),
                ),
            )
            .await;
            assert_eq!(
                (reused.status, reused.error_code()),
                (409, "ConflictException"),
                "case {case:?} followed by {follower}: a reused token must be HTTP 409 \
                 ConflictException, got {} with {:?}",
                reused.status,
                reused.body
            );
            assert!(
                reused.message().contains("ClientToken") && !reused.message().contains("pending"),
                "case {case:?} followed by {follower}: the reused token must be refused before \
                 the pending request, got {:?}",
                reused.message()
            );

            // With no token there is nothing to recognise a retry by, so the
            // pending request is what refuses the call — naming the operation
            // that started it.
            let pending = call_configuration_operation(
                &router,
                follower,
                configuration_body(follower, APPROVAL_TEAMS[1]),
            )
            .await;
            assert_eq!(
                (pending.status, pending.error_code()),
                (409, "ConflictException"),
                "case {case:?} followed by {follower}: a second request must be HTTP 409 \
                 ConflictException, got {} with {:?}",
                pending.status,
                pending.body
            );
            assert!(
                pending.message().contains(starter),
                "case {case:?} followed by {follower}: the refusal must name the operation that \
                 started the pending request, got {:?}",
                pending.message()
            );
        }

        // Replayed or refused, none of those calls started a session or replaced
        // the one request the account holds, and the configuration in effect is
        // still the one the starting call found.
        let reported = get_mpa_configuration(&router).await;
        let request = &reported.body["ConfigurationRequest"];
        assert_eq!(
            (
                request["Operation"].as_str(),
                request["CurrentTeamSessionArn"].as_str(),
                request["NewTeamSessionArn"].as_str(),
            ),
            (
                Some(starter),
                started.body["CurrentTeamSessionArn"]
                    .as_str()
                    .or_else(|| started.body["MpaSessionArn"].as_str()),
                started.body["NewTeamSessionArn"].as_str(),
            ),
            "case {case:?}: the account must still carry exactly the request the first call \
             recorded, got {:?}",
            reported.body
        );
        assert_eq!(
            reported.body["MpaApprovalTeamArn"].as_str(),
            associated,
            "case {case:?}: a pending request changes no configuration, got {:?}",
            reported.body
        );
    }
}

