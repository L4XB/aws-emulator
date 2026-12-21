// SPDX-License-Identifier: CC0-1.0

//! `DeleteWave` end to end over HTTP: what deleting a wave REMOVES, and which requests it
//! refuses.
//!
//! THE RULE UNDER TEST: `DeleteWave` removes the one wave its `waveID` names in the account
//! from this service's state, so no later read of the store reports it — `ListWaves` no
//! longer carries it, every single-wave request on the id answers the modelled
//! `ResourceNotFoundException` (404), and no application is left naming a wave the store no
//! longer holds, so an application the removed wave held reports a null `waveID`. Every
//! other record of the account stays exactly as it was. A `waveID` that names no wave of the
//! account — nothing at all, a wave another account holds, or one a previous delete already
//! removed — is that same 404 with nothing removed, and an account this service holds no
//! initialization of is told about the ACCOUNT ahead of the wave
//! (`UninitializedAccountException`, 400).
//!
//! The rows differ along what the rule generalises over: what the wave carries (name only, a
//! description, tags, the modelled maximum lengths, a single-character name), whether it is
//! archived when the delete arrives, how many applications it holds, whether the request
//! names the served account explicitly, and how many other waves the account holds beside
//! it.
//!
//! The record goes WHOLE: the tags the removed wave carried go with it, so the ARN it was
//! created with names no resource of the account any more and every operation bound to the
//! tag route answers that same 404 on it.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the state is read back through
//! this service's own `ListWaves`, `ListApplications` and `ListTagsForResource`. The harness (`Mgn`) and the
//! creation helpers are the ones `application_lifecycle.rs` and
//! `wave_application_membership.rs` define.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::Wave;

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};
use crate::resource_tags::{
    list_tags, tag_resource, tags, tags_of, untag_resource, NOT_FOUND_MESSAGE,
};
use crate::wave_application_membership::{associate, create_application};

/// The status the model states for `DeleteWave`
/// (`smithy_query(query="operation",operation="DeleteWave")`: `http.code` 204), whose answer
/// carries no entity at all.
const DELETE_STATUS: u16 = 204;

/// `CreateWave`'s modelled success status.
const CREATE_STATUS: u16 = 201;

/// The modelled success status of `TagResource` and `UntagResource`
/// (`smithy_query(query="operation",operation="TagResource,UntagResource")`: `http.code`
/// 204).
const TAG_WRITE_STATUS: u16 = 204;

/// The modelled success status of `ListWaves`, `ListApplications`, `ArchiveWave` and
/// `UnarchiveWave`.
const READ_STATUS: u16 = 200;

/// The modelled refusal for an id the account holds no record of
/// (`ResourceNotFoundException`, `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The modelled refusal for an account this service is not initialized in
/// (`UninitializedAccountException`, `httpError` 400).
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;

/// The `resourceType` a wave refusal names: the modelled resource shape
/// `com.amazonaws.mgn#WaveResource` without the `Resource` suffix.
const WAVE_RESOURCE_TYPE: &str = "Wave";

/// A `waveID` in the modelled shape (`^wave-[0-9a-zA-Z]{17}$`) that no wave holds.
const ABSENT_WAVE_ID: &str = "wave-ZZZZZZZZZZZZZZZZZ";

/// One deletion case: the `CreateWave` body the record comes from, whether the wave is
/// archived before the delete, how many applications it holds, whether the delete names the
/// served account, and how many other waves the account holds beside it.
struct Case {
    case: &'static str,
    create: Value,
    archived_first: bool,
    applications: usize,
    names_the_account: bool,
    other_waves: usize,
}

/// The class a deletable wave spans.
fn deletion_cases() -> Vec<Case> {
    vec![
        Case {
            case: "name only",
            create: json!({"name": "planning"}),
            archived_first: false,
            applications: 0,
            names_the_account: false,
            other_waves: 0,
        },
        Case {
            case: "an archived wave with a description and tags",
            create: json!({
                "name": "retired",
                "description": "second planning wave",
                "tags": {"env": "dev", "team": "migration"},
            }),
            archived_first: true,
            applications: 0,
            names_the_account: false,
            other_waves: 1,
        },
        Case {
            case: "a wave holding one application",
            create: json!({"name": "cutover", "description": "line one"}),
            archived_first: false,
            applications: 1,
            names_the_account: false,
            other_waves: 0,
        },
        Case {
            case: "a wave holding several applications, beside two other waves",
            create: json!({"name": "bulk"}),
            archived_first: false,
            applications: 3,
            names_the_account: false,
            other_waves: 2,
        },
        Case {
            case: "the delete request names the served account",
            create: json!({"name": "explicit-account"}),
            archived_first: false,
            applications: 0,
            names_the_account: true,
            other_waves: 1,
        },
        Case {
            // The modelled maxima: `name` @length 1..256, `description` @length 0..600
            // (`smithy_query(query="shape",shape="WaveName,WaveDescription")`).
            case: "the modelled maximum name and description",
            create: json!({"name": "w".repeat(256), "description": "d".repeat(600)}),
            archived_first: false,
            applications: 0,
            names_the_account: false,
            other_waves: 0,
        },
        Case {
            case: "a single-character name and an empty description",
            create: json!({"name": "w", "description": ""}),
            archived_first: false,
            applications: 0,
            names_the_account: false,
            other_waves: 0,
        },
    ]
}

/// `CreateWave` with `request`, answering the `waveID` of the created record.
async fn create_wave_from(mgn: &Mgn, case: &str, request: &Value) -> String {
    let (status, created) = mgn.call("CreateWave", request).await;
    assert_eq!(
        status, CREATE_STATUS,
        "case {case:?}: CreateWave expected {CREATE_STATUS}, got {status} with {created:?}"
    );
    created["waveID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no waveID in {created:?}"))
        .to_string()
}

/// `DeleteWave` for `request`, answering the status, the `x-amzn-errortype` header and the
/// RAW body — the 204 answer's emptiness is part of the rule.
async fn delete_wave(mgn: &Mgn, request: &Value) -> (u16, Option<String>, Vec<u8>) {
    mgn.call_http_raw("POST", "/DeleteWave", Some(request)).await
}

/// The `waveID`s `ListWaves` reports for `filters`.
async fn listed_ids(mgn: &Mgn, case: &str, filters: &Value) -> Vec<String> {
    let (status, body) = mgn.call("ListWaves", filters).await;
    assert_eq!(
        status, READ_STATUS,
        "case {case:?}: ListWaves expected {READ_STATUS}, got {status} with {body:?}"
    );
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item["waveID"].as_str().map(ToString::to_string))
        .collect()
}

/// The one application `application_id` names, as `ListApplications` reports it.
async fn listed_application(mgn: &Mgn, case: &str, application_id: &str) -> Value {
    let (status, body) = mgn
        .call(
            "ListApplications",
            &json!({"filters": {"applicationIDs": [application_id]}}),
        )
        .await;
    assert_eq!(
        status, READ_STATUS,
        "case {case:?}: ListApplications expected {READ_STATUS}, got {status} with {body:?}"
    );
    let items = body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: ListApplications must report exactly {application_id:?}, got {body:?}"
    );
    items[0].clone()
}

/// Assert that `status` and `body` are the modelled missing-wave refusal for `requested`.
fn assert_wave_not_found(
    case: &str,
    reached: &str,
    status: u16,
    error_type: Option<&str>,
    body: &Value,
    requested: &str,
) {
    assert_eq!(
        (status, error_code(body)),
        (NOT_FOUND_STATUS, NOT_FOUND),
        "case {case:?}: {reached} expected {NOT_FOUND_STATUS} {NOT_FOUND}, got {status} with \
         {body:?}"
    );
    assert_eq!(
        error_type.map(|value| value
            .rsplit_once('#')
            .map_or(value, |(_namespace, name)| name)
            .to_string()),
        Some(NOT_FOUND.to_string()),
        "case {case:?}: {reached} must name {NOT_FOUND} in its error type header, got \
         {error_type:?}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(format!("Wave with Id: '{requested}' was not found").as_str()),
        "case {case:?}: {reached} names the kind and the requested id, got {:?}",
        body["message"]
    );
    assert_eq!(
        (body["resourceId"].as_str(), body["resourceType"].as_str()),
        (Some(requested), Some(WAVE_RESOURCE_TYPE)),
        "case {case:?}: {reached} names the requested id and its kind, got {body:?}"
    );
}

/// RULE: a deleted wave is gone from every later read — the listing no longer carries it,
/// every single-wave request on its id is the modelled missing-resource refusal, and every
/// other wave of the account stays exactly as it was.
#[tokio::test]
async fn deleting_a_wave_removes_it_from_every_later_read() {
    for Case {
        case,
        create: request,
        archived_first,
        applications,
        names_the_account,
        other_waves,
    } in deletion_cases()
    {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let id = create_wave_from(&mgn, case, &request).await;
        let mut survivors: Vec<String> = Vec::with_capacity(other_waves);
        for index in 0..other_waves {
            survivors.push(
                create_wave_from(&mgn, case, &json!({"name": format!("survivor-{index}")})).await,
            );
        }
        let mut members: Vec<String> = Vec::with_capacity(applications);
        for index in 0..applications {
            let application_id = create_application(&mgn, case, &format!("member-{index}")).await;
            associate(
                &mgn,
                case,
                &json!({"waveID": id, "applicationIDs": [application_id.clone()]}),
            )
            .await;
            members.push(application_id);
        }
        if archived_first {
            let (status, archived) = mgn.call("ArchiveWave", &json!({"waveID": id})).await;
            assert_eq!(
                (status, archived["isArchived"].as_bool()),
                (READ_STATUS, Some(true)),
                "case {case:?}: ArchiveWave expected {READ_STATUS} and an archived record, got \
                 {status} with {archived:?}"
            );
        }
        let before = listed_ids(&mgn, case, &json!({})).await;
        assert!(
            before.contains(&id),
            "case {case:?}: the wave must be listed before the delete, got {before:?}"
        );

        // The delete itself: the modelled 204, with no entity at all.
        let mut delete_request = json!({"waveID": id});
        if names_the_account {
            delete_request["accountID"] = json!(EMULATOR_ACCOUNT);
        }
        let (status, _, raw) = delete_wave(&mgn, &delete_request).await;
        assert_eq!(
            status,
            DELETE_STATUS,
            "case {case:?}: DeleteWave expected {DELETE_STATUS}, got {status} with {:?}",
            String::from_utf8_lossy(&raw)
        );
        assert!(
            raw.is_empty(),
            "case {case:?}: a {DELETE_STATUS} answer carries no body, got {:?}",
            String::from_utf8_lossy(&raw)
        );

        // Gone from the listing — unfiltered, and selected by its own id, which is an empty
        // page rather than a refusal.
        let remaining = listed_ids(&mgn, case, &json!({})).await;
        assert_eq!(
            remaining, survivors,
            "case {case:?}: only the waves the delete did not name may remain, got {remaining:?}"
        );
        let selected = listed_ids(&mgn, case, &json!({"filters": {"waveIDs": [id.clone()]}})).await;
        assert!(
            selected.is_empty(),
            "case {case:?}: selecting the removed id must report no wave, got {selected:?}"
        );

        // Every single-wave request on the id now names nothing, the repeat of the delete
        // included.
        for (reached, operation) in [
            ("a repeated DeleteWave", "DeleteWave"),
            ("ArchiveWave on the removed id", "ArchiveWave"),
            ("UnarchiveWave on the removed id", "UnarchiveWave"),
            ("UpdateWave on the removed id", "UpdateWave"),
        ] {
            let (status, error_type, body) = mgn
                .call_reporting_error_type(operation, &json!({"waveID": id}))
                .await;
            assert_wave_not_found(case, reached, status, error_type.as_deref(), &body, &id);
        }

        // No application is left naming a wave the store no longer holds, and the
        // applications themselves are untouched.
        for member in &members {
            let application = listed_application(&mgn, case, member).await;
            assert_eq!(
                application["waveID"],
                Value::Null,
                "case {case:?}: an application of the removed wave reports a null waveID, got {:?}",
                application["waveID"]
            );
        }

        // In the store: no record and no place in the creation order is left behind.
        {
            let store = mgn.store();
            let guard = store.lock();
            assert!(
                guard.wave_of(EMULATOR_ACCOUNT, &id).is_none(),
                "case {case:?}: the removed wave must leave the store"
            );
            let ordered: Vec<String> = guard
                .waves_of(EMULATOR_ACCOUNT)
                .iter()
                .map(|wave| wave.wave_id.clone())
                .collect();
            assert_eq!(
                ordered, survivors,
                "case {case:?}: the creation order must keep only the surviving waves, got \
                 {ordered:?}"
            );
        }
    }
}

/// RULE: the removal takes the wave's WHOLE record with it, the tags included — the ARN the
/// removed wave carried names no resource of the account any more, so each of the three
/// operations bound to `/tags/{resourceArn}` answers the modelled missing-resource refusal on
/// it, while the tags of the waves the delete did not name stay exactly as they were.
///
/// The rows differ along where the removed wave's tags came from and how many it carried: the
/// `tags` member of the create, a later `TagResource` write, both, and none at all. The tag
/// helpers are the ones `resource_tags.rs` defines, and the refusal wording is the one it
/// pins for every other taggable kind.
#[tokio::test]
async fn a_removed_waves_tags_go_with_its_record() {
    for (case, created, written) in [
        ("no tags at all", BTreeMap::new(), BTreeMap::new()),
        (
            "one pair from the create",
            tags(&[("env", "dev")]),
            BTreeMap::new(),
        ),
        (
            "pairs written after the create",
            BTreeMap::new(),
            tags(&[("stage", "test"), ("team", "migration")]),
        ),
        (
            "create tags and a later write",
            tags(&[("env", "dev")]),
            tags(&[("stage", "test")]),
        ),
    ] {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let mut request = json!({"name": "tagged"});
        if !created.is_empty() {
            request["tags"] = json!(created);
        }
        let (status, body) = mgn.call("CreateWave", &request).await;
        assert_eq!(
            status, CREATE_STATUS,
            "case {case:?}: CreateWave expected {CREATE_STATUS}, got {status} with {body:?}"
        );
        let id = body["waveID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no waveID in {body:?}"))
            .to_string();
        let arn = body["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no arn in {body:?}"))
            .to_string();

        // A second, tagged wave of the same account: the delete may touch only the record its
        // own id names.
        let kept_tags = tags(&[("env", "prod")]);
        let (status, kept) = mgn
            .call("CreateWave", &json!({"name": "kept", "tags": kept_tags}))
            .await;
        assert_eq!(
            status, CREATE_STATUS,
            "case {case:?}: CreateWave for the kept wave expected {CREATE_STATUS}, got {status} \
             with {kept:?}"
        );
        let kept_arn = kept["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no arn in {kept:?}"))
            .to_string();

        if !written.is_empty() {
            let (status, body) = tag_resource(&mgn, &arn, &written).await;
            assert_eq!(
                status, TAG_WRITE_STATUS,
                "case {case:?}: TagResource expected {TAG_WRITE_STATUS}, got {status} with \
                 {body:?}"
            );
        }

        // Before the delete the ARN names the wave, and reports the whole stored set.
        let mut expected = created.clone();
        expected.extend(written.clone());
        let (status, body) = list_tags(&mgn, &arn).await;
        assert_eq!(
            (status, tags_of(&body)),
            (READ_STATUS, expected.clone()),
            "case {case:?}: before the delete the ARN must report {expected:?}, got {status} with \
             {body:?}"
        );

        let (status, _, raw) = delete_wave(&mgn, &json!({"waveID": id})).await;
        assert_eq!(
            status,
            DELETE_STATUS,
            "case {case:?}: DeleteWave expected {DELETE_STATUS}, got {status} with {:?}",
            String::from_utf8_lossy(&raw)
        );

        // The ARN now names no resource of the account, for every operation the tag route
        // binds — the write ones included, so nothing can be stored against a removed record.
        for (operation, (status, body)) in [
            ("ListTagsForResource", list_tags(&mgn, &arn).await),
            (
                "TagResource",
                tag_resource(&mgn, &arn, &tags(&[("after", "delete")])).await,
            ),
            (
                "UntagResource",
                untag_resource(&mgn, &arn, &["env".to_string()]).await,
            ),
        ] {
            assert_eq!(
                (status, error_code(&body)),
                (NOT_FOUND_STATUS, NOT_FOUND),
                "case {case:?}: {operation} on the removed wave's ARN expected \
                 {NOT_FOUND_STATUS} {NOT_FOUND}, got {status} with {body:?}"
            );
            assert_eq!(
                body["message"].as_str(),
                Some(NOT_FOUND_MESSAGE),
                "case {case:?}: {operation} must word the refusal {NOT_FOUND_MESSAGE:?}, got \
                 {body:?}"
            );
            assert_eq!(
                body["resourceId"].as_str(),
                Some(arn.as_str()),
                "case {case:?}: {operation} must report the submitted ARN, got {body:?}"
            );
        }

        // The wave the delete did not name keeps its tags, through the tag reader and through
        // its own reader.
        let (status, body) = list_tags(&mgn, &kept_arn).await;
        assert_eq!(
            (status, tags_of(&body)),
            (READ_STATUS, kept_tags.clone()),
            "case {case:?}: the kept wave must still report {kept_tags:?}, got {status} with \
             {body:?}"
        );
        let (status, body) = mgn.call("ListWaves", &json!({})).await;
        assert_eq!(
            status, READ_STATUS,
            "case {case:?}: ListWaves expected {READ_STATUS}, got {status} with {body:?}"
        );
        let items = body["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: only the kept wave may remain, got {body:?}"
        );
        assert_eq!(
            tags_of(&items[0]),
            kept_tags,
            "case {case:?}: the kept wave's own reader must report {kept_tags:?}, got {:?}",
            items[0]
        );
    }
}

/// RULE: a `waveID` that names no wave of the account removes nothing and is the modelled
/// missing-resource refusal: an id nothing holds, a wave another account holds and a wave a
/// previous delete already removed are the same refusal.
#[tokio::test]
async fn a_wave_id_naming_no_wave_of_the_account_is_refused() {
    let case = "no wave of the account";
    let mgn = Mgn::new();
    mgn.initialize().await;

    // One wave of the served account that no row names, so a refused row cannot be read as
    // "the store held nothing at all".
    let kept_id = create_wave_from(&mgn, case, &json!({"name": "kept"})).await;

    // One wave this account deleted, so its id names nothing any more.
    let removed_id = create_wave_from(&mgn, case, &json!({"name": "removed"})).await;
    let (status, _, _) = delete_wave(&mgn, &json!({"waveID": removed_id})).await;
    assert_eq!(
        status, DELETE_STATUS,
        "case {case:?}: the first DeleteWave expected {DELETE_STATUS}, got {status}"
    );

    // A wave of ANOTHER account is not this account's to delete, exactly as an id nothing
    // holds is not. No sequence of calls can put it there, so it is seeded.
    let other_account_wave = "wave-00000000000000004";
    {
        let store = mgn.store();
        let mut state = store.lock();
        let stored = state.insert_wave(Wave {
            wave_id: other_account_wave.to_string(),
            arn: format!("arn:aws:mgn:{REGION}:{OTHER_ACCOUNT}:wave/{other_account_wave}"),
            name: "another account's wave".to_string(),
            account_id: OTHER_ACCOUNT.to_string(),
            ..Wave::default()
        });
        assert!(stored, "seeding the other account's wave must store it");
    }

    for (row, requested) in [
        ("a waveID nothing holds", ABSENT_WAVE_ID),
        ("a wave another account holds", other_account_wave),
        ("a wave a previous delete removed", removed_id.as_str()),
    ] {
        let (status, error_type, raw) = delete_wave(&mgn, &json!({"waveID": requested})).await;
        let body: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
        assert_wave_not_found(row, "DeleteWave", status, error_type.as_deref(), &body, requested);
    }

    // Refused whole: the account's own wave is still there and the other account's wave is
    // still in the store.
    let remaining = listed_ids(&mgn, case, &json!({})).await;
    assert_eq!(
        remaining,
        vec![kept_id.clone()],
        "case {case:?}: a refused delete must remove nothing, got {remaining:?}"
    );
    assert!(
        mgn.store()
            .lock()
            .wave_of(OTHER_ACCOUNT, other_account_wave)
            .is_some(),
        "case {case:?}: a refused delete must not remove another account's wave"
    );
}

/// RULE: the account gate is read ahead of the record — an account this service is not
/// initialized in is told so, whichever `waveID` the request names, and nothing is removed.
#[tokio::test]
async fn an_uninitialized_account_is_refused_before_the_wave_is_read() {
    let case = "account gate";
    let mgn = Mgn::new();
    mgn.initialize().await;
    let id = create_wave_from(&mgn, case, &json!({"name": "known"})).await;

    // An account this emulator does not serve has nothing initialized for it.
    let (status, _, raw) = delete_wave(&mgn, &json!({"waveID": id, "accountID": OTHER_ACCOUNT})).await;
    let body: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
    assert_eq!(
        (status, error_code(&body)),
        (UNINITIALIZED_STATUS, UNINITIALIZED),
        "case {case:?}: an account this emulator does not serve must be refused by the gate, got \
         {status} with {body:?}"
    );

    // Taking the served account's initialization back out closes the gate for it too, and the
    // gate answers ahead of the id: even a request naming nothing is refused for the account.
    mgn.withdraw_initialization();
    for (row, requested) in [
        ("a wave the account holds", id.as_str()),
        ("a waveID nothing holds", ABSENT_WAVE_ID),
    ] {
        let (status, _, raw) = delete_wave(&mgn, &json!({"waveID": requested})).await;
        let body: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
        assert_eq!(
            (status, error_code(&body)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {row:?}: expected {UNINITIALIZED_STATUS} {UNINITIALIZED}, got {status} with \
             {body:?}"
        );
    }
    assert!(
        mgn.store()
            .lock()
            .wave_of(EMULATOR_ACCOUNT, &id)
            .is_some(),
        "case {case:?}: a request the account gate refused must remove nothing"
    );
}
