// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `GetProfileHistoryRecord`.
//!
//! The rule under test: a domain keeps one history record per ACTION taken on one of its
//! profiles, and `GetProfileHistoryRecord` serves ONE of those records out of that store by
//! the `Id` it was recorded under — reporting the same action, object type, object key,
//! instant and performer the listing reports for it, plus the `Content` of what the action
//! was about ("a string containing the customer profile, profile object, or profile key
//! content", `smithy_query(query="doc", shape="GetProfileHistoryRecordResponse",
//! member="Content")`): the profile for an action on the profile itself, the key for an
//! action on one of its keys, and the object as it was ingested for an action on one object.
//!
//! The content is snapshotted when the action happens, so a later action on the same
//! profile writes its own record and leaves every earlier record reporting exactly what
//! that earlier action saw. Reading a record changes nothing.
//!
//! A request naming a domain, a profile or a record id the store does not hold is
//! `ResourceNotFoundException` (404).
//!
//! Each test asserts that over a SET of inputs — every action class, several member sets,
//! and every provenance of an id the store cannot serve — rather than for one recorded
//! request. Every case goes through the real router, so what is asserted is the wire
//! behaviour a client sees. The HTTP plumbing and the create helpers are this crate's one
//! test harness, in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::profile_objects::{contact, ingest, put_contact_type};
use crate::update_profile::update;

/// The object types every ingest in this suite goes through. Both inside the modelled
/// `typeName` pattern `^[a-zA-Z_][a-zA-Z_0-9-]*$`.
const CONTACT_TYPE: &str = "Contact_Record";
const TICKET_TYPE: &str = "Ticket_Record";

/// The largest page `MaxResults` admits (`@range(1..100)`), so one listing hands back the
/// whole history the cases below build.
const MAX_PAGE: i64 = 100;

/// `GetProfileHistoryRecord` over the wire:
/// `GET /domains/{DomainName}/profiles/{ProfileId}/history-records/{Id}`.
async fn get_record(emulator: &Emulator, domain: &str, profile_id: &str, id: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profiles/{profile_id}/history-records/{id}"),
            None,
        )
        .await
}

/// The whole history of one profile, as `ListProfileHistoryRecords` reports it.
async fn list_records(emulator: &Emulator, case: &str, domain: &str, profile_id: &str) -> Vec<Value> {
    let (status, body) = emulator
        .post(
            &format!("/domains/{domain}/profiles/history-records?max-results={MAX_PAGE}"),
            json!({ "ProfileId": profile_id }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListProfileHistoryRecords 200, got {status} {body:?}"
    );
    body.get("ProfileHistoryRecords")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no ProfileHistoryRecords in {body:?}"))
}

/// One string member of a response, or the empty string when it carries none.
fn member(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `Content` of one `GetProfileHistoryRecord` response, parsed: the member is a
/// stringified JSON document, so a case reads what it carries rather than its text.
fn content_of(case: &str, record: &Value) -> Value {
    let content = record
        .get("Content")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no Content in {record:?}"));
    serde_json::from_str(content)
        .unwrap_or_else(|_| panic!("case {case:?}: Content is not JSON: {content:?}"))
}

/// `AddProfileKey` over the wire: `POST /domains/{DomainName}/profiles/keys`.
async fn add_key(
    emulator: &Emulator,
    domain: &str,
    profile_id: &str,
    key_name: &str,
    value: &str,
) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/profiles/keys"),
            json!({ "ProfileId": profile_id, "KeyName": key_name, "Values": [value] }),
        )
        .await
}

/// `DeleteProfileKey` over the wire: `POST /domains/{DomainName}/profiles/keys/delete`.
async fn delete_key(
    emulator: &Emulator,
    domain: &str,
    profile_id: &str,
    key_name: &str,
    value: &str,
) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/profiles/keys/delete"),
            json!({ "ProfileId": profile_id, "KeyName": key_name, "Values": [value] }),
        )
        .await
}

/// `DeleteProfileObject` over the wire:
/// `POST /domains/{DomainName}/profiles/objects/delete`.
async fn delete_object(
    emulator: &Emulator,
    domain: &str,
    object_type: &str,
    profile_id: &str,
    unique_key: &str,
) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/profiles/objects/delete"),
            json!({
                "ProfileId": profile_id,
                "ObjectTypeName": object_type,
                "ProfileObjectUniqueKey": unique_key,
            }),
        )
        .await
}

/// The member the content of a record of each action class carries, by the class of
/// subject that action was about: a profile action reports the profile (which always
/// carries its own `ProfileId`), a key action reports the key (`KeyName`), and an object
/// action reports the object as it was ingested (whose own `contactId` member the object
/// types here carry). The classes are the `ActionType` enum's values
/// (`smithy_query(query="shape", shape="ActionType")`).
fn expected_content_member(action_type: &str) -> &'static str {
    match action_type {
        "ADDED_PROFILE_KEY" | "DELETED_PROFILE_KEY" => "KeyName",
        "INGESTED" | "DELETED_BY_CUSTOMER" | "EXPIRED" => "contactId",
        _ => "ProfileId",
    }
}

/// Every action class recorded on one profile reads back by its own id, carrying the same
/// projection the listing reports and the content of what that action was about.
///
/// The table is the sequence of action classes: each step performs one action, and then
/// EVERY record of the profile is read back through `GetProfileHistoryRecord`, so a record
/// the read cannot serve, serves as another record, or serves without its content fails on
/// the step that wrote it.
#[tokio::test]
async fn every_recorded_action_reads_back_by_its_own_id() {
    let emulator = Emulator::new();
    let domain = "gethistdom";
    emulator.create_domain(domain, 90).await;
    put_contact_type(&emulator, domain, CONTACT_TYPE, false).await;
    put_contact_type(&emulator, domain, TICKET_TYPE, false).await;

    let profile = emulator
        .create_profile(
            domain,
            json!({
                "PhoneNumber": "+15550100",
                "EmailAddress": "ada@example.com",
                "Attributes": { "tier": "gold" },
                "Address": { "City": "Cambridge", "PostalCode": "CB2" },
            }),
        )
        .await;

    // Each row performs one action, then the whole history is read back.
    let (status, body) = update(&emulator, domain, &profile, json!({ "LastName": "Lovelace" })).await;
    assert_eq!(status, 200, "UpdateProfile: expected 200, got {status} {body:?}");
    assert_every_record_reads_back(&emulator, "after UpdateProfile", domain, &profile).await;

    let (status, body) = add_key(&emulator, domain, &profile, "_contactId", "c-99").await;
    assert_eq!(status, 200, "AddProfileKey: expected 200, got {status} {body:?}");
    assert_every_record_reads_back(&emulator, "after AddProfileKey", domain, &profile).await;

    let (status, body) = delete_key(&emulator, domain, &profile, "_contactId", "c-99").await;
    assert_eq!(status, 200, "DeleteProfileKey: expected 200, got {status} {body:?}");
    assert_every_record_reads_back(&emulator, "after DeleteProfileKey", domain, &profile).await;

    let contact_key = ingest(
        &emulator,
        domain,
        CONTACT_TYPE,
        &contact("c-1", json!({ "phone": "+15550100" }), json!({})),
    )
    .await;
    assert_every_record_reads_back(&emulator, "after PutProfileObject", domain, &profile).await;

    let ticket_key = ingest(
        &emulator,
        domain,
        TICKET_TYPE,
        &contact("t-1", json!({ "phone": "+15550100" }), json!({})),
    )
    .await;
    let (status, body) = delete_object(&emulator, domain, TICKET_TYPE, &profile, &ticket_key).await;
    assert_eq!(status, 200, "DeleteProfileObject: expected 200, got {status} {body:?}");
    assert_every_record_reads_back(&emulator, "after DeleteProfileObject", domain, &profile).await;

    // A merge writes a record for the profile it ends and one for the profile that
    // absorbed it, and the ended profile's own history moves onto the survivor — so both
    // are read back through the surviving profile.
    let absorbed = emulator
        .create_profile(domain, json!({ "PhoneNumber": "+15550199" }))
        .await;
    let (status, body) = emulator
        .post(
            &format!("/domains/{domain}/profiles/objects/merge"),
            json!({ "MainProfileId": profile, "ProfileIdsToBeMerged": [absorbed.clone()] }),
        )
        .await;
    assert_eq!(status, 200, "MergeProfiles: expected 200, got {status} {body:?}");
    let read = assert_every_record_reads_back(&emulator, "after MergeProfiles", domain, &profile).await;

    // Every class the sequence above produced is covered, and the object records name the
    // object they were about.
    let classes: Vec<String> = read
        .iter()
        .map(|record| member(record, "ActionType"))
        .collect();
    for expected in [
        "CREATED",
        "UPDATED",
        "ADDED_PROFILE_KEY",
        "DELETED_PROFILE_KEY",
        "INGESTED",
        "DELETED_BY_CUSTOMER",
        "DELETED_BY_MERGE",
        "MERGED",
    ] {
        assert!(
            classes.iter().any(|action| action == expected),
            "case {expected:?}: expected the history to hold a record of that action, got {classes:?}"
        );
    }
    let ingested: Vec<String> = read
        .iter()
        .filter(|record| member(record, "ActionType") == "INGESTED")
        .map(|record| member(record, "ProfileObjectUniqueKey"))
        .collect();
    assert!(
        ingested.contains(&contact_key) && ingested.contains(&ticket_key),
        "case \"ingest records\": expected the records to name both ingested objects \
         ({contact_key}, {ticket_key}), got {ingested:?}"
    );
    // The DELETED_BY_MERGE record reports the profile the merge ended, which is the
    // profile its content was taken from.
    let ended = read
        .iter()
        .find(|record| member(record, "ActionType") == "DELETED_BY_MERGE")
        .expect("the merge recorded the profile it ended");
    assert_eq!(
        member(&content_of("the ended profile", ended), "ProfileId"),
        absorbed,
        "case \"the ended profile\": expected the content of the profile the merge ended, \
         got {ended:?}"
    );
}

/// Read every record one listing reports back through `GetProfileHistoryRecord`, asserting
/// each one serves the record of that id — the same projection the listing reported — with
/// the content class its action was about. Answers the records as the read reported them.
async fn assert_every_record_reads_back(
    emulator: &Emulator,
    case: &str,
    domain: &str,
    profile_id: &str,
) -> Vec<Value> {
    let listed = list_records(emulator, case, domain, profile_id).await;
    assert!(
        !listed.is_empty(),
        "case {case:?}: expected the profile to have a history to read"
    );
    let mut read = Vec::with_capacity(listed.len());
    for entry in &listed {
        let id = member(entry, "Id");
        let (status, body) = get_record(emulator, domain, profile_id, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}, record {id}: expected GetProfileHistoryRecord 200, got {status} {body:?}"
        );
        for shared in [
            "Id",
            "ActionType",
            "ObjectTypeName",
            "CreatedAt",
            "PerformedBy",
            "ProfileObjectUniqueKey",
        ] {
            assert_eq!(
                body.get(shared),
                entry.get(shared),
                "case {case:?}, record {id}: expected {shared} as the listing reports it, \
                 got {body:?}"
            );
        }
        assert!(
            body.get("LastUpdatedAt").is_none(),
            "case {case:?}, record {id}: expected no LastUpdatedAt on a record nothing \
             updates, got {body:?}"
        );
        let action = member(entry, "ActionType");
        let wanted = expected_content_member(&action);
        let content = content_of(case, &body);
        assert!(
            content.get(wanted).is_some(),
            "case {case:?}, record {id}: expected the {action} content to carry {wanted}, \
             got {content:?}"
        );
        read.push(body);
    }
    read
}

/// One row of the content table: the case, the profile the create carries, the update that
/// follows it, the path into the rendered content both are read at, the value the create
/// stored there (`None` when it stored nothing), and the value the update stores there.
type ContentRow = (
    &'static str,
    Value,
    Value,
    Vec<&'static str>,
    Option<&'static str>,
    &'static str,
);

/// A record reports the content its action saw, and keeps it: a later write to the same
/// profile appends its own record and leaves the earlier one exactly as it was, however
/// many times it is read.
///
/// The rows differ in WHICH kind of member the write changes — a top-level string, a
/// nested address member, an entry of the `Attributes` map, and a member the create did
/// not carry at all.
#[tokio::test]
async fn an_earlier_record_keeps_the_content_its_action_saw() {
    let emulator = Emulator::new();
    let domain = "contentdom";
    emulator.create_domain(domain, 90).await;

    // (case, created profile, the update, the path into the content, the created value,
    // the updated value)
    let rows: Vec<ContentRow> = vec![
        (
            "a top-level string member",
            json!({ "FirstName": "Ada" }),
            json!({ "FirstName": "Grace" }),
            vec!["FirstName"],
            Some("Ada"),
            "Grace",
        ),
        (
            "a nested address member",
            json!({ "Address": { "City": "Cambridge" } }),
            json!({ "Address": { "City": "Baltimore" } }),
            vec!["Address", "City"],
            Some("Cambridge"),
            "Baltimore",
        ),
        (
            "an entry of the attributes map",
            json!({ "Attributes": { "tier": "silver" } }),
            json!({ "Attributes": { "tier": "gold" } }),
            vec!["Attributes", "tier"],
            Some("silver"),
            "gold",
        ),
        (
            "a member the create did not carry",
            json!({ "FirstName": "Alan" }),
            json!({ "LastName": "Turing" }),
            vec!["LastName"],
            None,
            "Turing",
        ),
    ];

    for (case, created, patch, path, created_value, updated_value) in rows {
        let profile = emulator.create_profile(domain, created.clone()).await;
        let before = list_records(&emulator, case, domain, &profile).await;
        let created_id = member(
            before.first().expect("the creation recorded one action"),
            "Id",
        );

        let (status, body) = update(&emulator, domain, &profile, patch.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateProfile 200, got {status} {body:?}"
        );
        let after = list_records(&emulator, case, domain, &profile).await;
        let updated_id = member(after.last().expect("the write recorded one action"), "Id");
        assert_ne!(
            created_id, updated_id,
            "case {case:?}: expected the write to append its own record, got {after:?}"
        );

        // The record the CREATE wrote still reports what the create stored, read twice:
        // a read changes nothing, so the second read answers exactly as the first.
        for attempt in 1..=2 {
            let (status, body) = get_record(&emulator, domain, &profile, &created_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}, read {attempt}: expected GetProfileHistoryRecord 200, \
                 got {status} {body:?}"
            );
            let content = content_of(case, &body);
            let held = path
                .iter()
                .try_fold(&content, |value, step| value.get(step))
                .and_then(Value::as_str);
            assert_eq!(
                held,
                created_value,
                "case {case:?}, read {attempt}: expected the CREATED content to hold what \
                 the create stored at {path:?}, got {content:?}"
            );
            assert_eq!(
                member(&body, "ActionType"),
                "CREATED",
                "case {case:?}, read {attempt}: expected the record of the creation, got {body:?}"
            );
        }

        // The record the WRITE wrote reports what the write left behind.
        let (status, body) = get_record(&emulator, domain, &profile, &updated_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetProfileHistoryRecord 200 for the update's record, \
             got {status} {body:?}"
        );
        let content = content_of(case, &body);
        let held = path
            .iter()
            .try_fold(&content, |value, step| value.get(step))
            .and_then(Value::as_str);
        assert_eq!(
            held,
            Some(updated_value),
            "case {case:?}: expected the UPDATED content to hold what the write stored at \
             {path:?}, got {content:?}"
        );

        // Reading records appended none and dropped none.
        let listed = list_records(&emulator, case, domain, &profile).await;
        assert_eq!(
            listed.len(),
            after.len(),
            "case {case:?}: expected reading records to leave the history as it was, \
             got {listed:?}"
        );
    }
}

/// A read answers from the store, so a domain, a profile or a record id the store does not
/// hold is the absent resource: `ResourceNotFoundException` (404). The domain's absence is
/// worded with the sentence this service reports a domain's absence with wherever one is
/// addressed; a profile's with the sentence the history reads share, which names the domain
/// the id was looked for in; and a record's with the record's own sentence, which names the
/// id and the profile it was looked for on.
///
/// The ids span the modelled `uuid` pattern `^[a-f0-9]{32}$` at both ends and by
/// provenance — one nothing minted, one this domain minted and deleted, and one that is
/// really a record of ANOTHER profile's history.
#[tokio::test]
async fn an_absent_domain_profile_or_record_is_not_found() {
    let emulator = Emulator::new();
    let domain = "getrefusedom";
    emulator.create_domain(domain, 90).await;
    let profile = emulator
        .create_profile(domain, json!({ "FirstName": "Ada" }))
        .await;
    let other = emulator
        .create_profile(domain, json!({ "FirstName": "Alan" }))
        .await;
    let held = member(
        list_records(&emulator, "the held record", domain, &profile)
            .await
            .first()
            .expect("the creation recorded one action"),
        "Id",
    );
    let others = member(
        list_records(&emulator, "another profile's record", domain, &other)
            .await
            .first()
            .expect("the creation recorded one action"),
        "Id",
    );
    let deleted = emulator
        .create_profile(domain, json!({ "FirstName": "Grace" }))
        .await;
    let (status, body) = emulator.delete_profile(domain, &deleted).await;
    assert_eq!(
        status, 200,
        "setup: expected DeleteProfile 200 for {deleted}, got {status} {body:?}"
    );

    // (case, domain, profile id, record id, the sentence expected)
    let rows: Vec<(&str, String, String, String, String)> = vec![
        (
            "a domain nothing created",
            "nosuchdom".to_string(),
            profile.clone(),
            held.clone(),
            "Domain nosuchdom is not found".to_string(),
        ),
        (
            "a profile id nothing minted",
            domain.to_string(),
            "0".repeat(32),
            held.clone(),
            format!("Profile {} not found in domain {domain}", "0".repeat(32)),
        ),
        (
            "a profile this domain minted and deleted",
            domain.to_string(),
            deleted.clone(),
            held.clone(),
            format!("Profile {deleted} not found in domain {domain}"),
        ),
        (
            "the lowest record id the pattern allows",
            domain.to_string(),
            profile.clone(),
            "0".repeat(32),
            format!(
                "ProfileHistoryRecord with Id {} not found for profile {profile}",
                "0".repeat(32)
            ),
        ),
        (
            "the highest record id the pattern allows",
            domain.to_string(),
            profile.clone(),
            "f".repeat(32),
            format!(
                "ProfileHistoryRecord with Id {} not found for profile {profile}",
                "f".repeat(32)
            ),
        ),
        (
            "a record id mixing digits and hex letters",
            domain.to_string(),
            profile.clone(),
            "a1b2c3d4e5f60718293a4b5c6d7e8f90".to_string(),
            format!(
                "ProfileHistoryRecord with Id a1b2c3d4e5f60718293a4b5c6d7e8f90 not found for \
                 profile {profile}"
            ),
        ),
        (
            "a record of another profile's history",
            domain.to_string(),
            profile.clone(),
            others.clone(),
            format!("ProfileHistoryRecord with Id {others} not found for profile {profile}"),
        ),
    ];

    for (case, domain_name, profile_id, record_id, expected) in rows {
        let (status, body) = get_record(&emulator, &domain_name, &profile_id, &record_id).await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} {body:?}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the absence worded as {expected:?}, got {message:?}"
        );
    }

    // The record the rows could not read is still there to read: a refused read removed
    // nothing.
    let (status, body) = get_record(&emulator, domain, &profile, &held).await;
    assert_eq!(
        status, 200,
        "case \"the held record after the refusals\": expected 200, got {status} {body:?}"
    );
    assert_eq!(
        member(&body, "Id"),
        held,
        "case \"the held record after the refusals\": expected the record asked for, got {body:?}"
    );
}
