// SPDX-License-Identifier: CC0-1.0

//! `ArchiveWave` end to end over HTTP: which waves it can archive, what archiving WRITES,
//! and which requests it refuses.
//!
//! THE RULE UNDER TEST: `ArchiveWave` acts on one of the account's UNARCHIVED waves, and a
//! wave is archivable only while no application assigned to it is still active (unarchived)
//! — so a wave holding at least one active application is the modelled `ConflictException`
//! (409) with nothing written, and a wave holding none is archived: the archival status is
//! recorded on that wave's stored record, every other member of the record stays as it
//! stood, and the answer is the record every later reader reports. A `waveID` that names
//! none of the account's unarchived waves — nothing at all, a wave another account holds, or
//! one that is archived already — is the modelled `ResourceNotFoundException` (404), the
//! same rule `ArchiveApplication` resolves an application by, and an account this service
//! holds no initialization of is told about the ACCOUNT ahead of the wave
//! (`UninitializedAccountException`, 400).
//!
//! The rows differ along what the rule generalises over: what the wave carries (name only, a
//! description, tags, the modelled maximum lengths), how many applications it holds and
//! which of them are active, whether an application of ANOTHER wave is active at the same
//! time, how the wave is made archivable (archiving its application or taking the
//! application out of the wave), and whether the request names the served account
//! explicitly. The recorded `ArchiveWave(waveID=<one id>)` on a wave holding one active
//! application is one row.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the wave is read back through
//! this service's own `ListWaves`. The harness (`Mgn`) and the creation helpers are the ones
//! `application_lifecycle.rs` and `wave_application_membership.rs` define.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::Wave;

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};
use crate::wave_application_membership::{associate, create_application, disassociate};

/// The status the model states for `ArchiveWave`
/// (`smithy_query(query="operation",operation="ArchiveWave")`: `http.code` 200).
const ARCHIVE_STATUS: u16 = 200;

/// `CreateWave`'s modelled success status.
const CREATE_STATUS: u16 = 201;

/// `ListWaves`' modelled success status.
const LIST_STATUS: u16 = 200;

/// The modelled refusal for an id the account holds no record of
/// (`ResourceNotFoundException`, `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The modelled refusal for a request that conflicts with a resource's current state
/// (`ConflictException`, `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The modelled refusal for an account this service is not initialized in
/// (`UninitializedAccountException`, `httpError` 400).
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;

/// The `resourceType` a wave refusal names: the modelled resource shape
/// `com.amazonaws.mgn#WaveResource` without the `Resource` suffix.
const WAVE_RESOURCE_TYPE: &str = "Wave";

/// A `waveID` in the modelled shape (`^wave-[0-9a-zA-Z]{17}$`) that no wave holds.
const ABSENT_WAVE_ID: &str = "wave-ZZZZZZZZZZZZZZZZZ";

/// The sentence this service refuses archiving a wave that still holds an active
/// application with. Its one variable part is the wave the request named.
fn active_applications_message(wave_id: &str) -> String {
    format!(
        "Cannot archive wave {wave_id}. A wave cannot be archived if it has active applications."
    )
}

/// One archival case: the `CreateWave` body the record comes from, how many of the wave's
/// applications are archived before the wave is, and whether the archive call names the
/// served account.
struct Case {
    case: &'static str,
    create: Value,
    archived_applications: usize,
    names_the_account: bool,
}

/// The class an archivable wave spans: what the wave carries, how many archived
/// applications it holds (none, one, several), and whether the archive request names the
/// served account explicitly.
fn archival_cases() -> Vec<Case> {
    vec![
        Case {
            case: "name only, no applications",
            create: json!({"name": "cutover-wave"}),
            archived_applications: 0,
            names_the_account: false,
        },
        Case {
            case: "name, description and tags",
            create: json!({
                "name": "wave two",
                "description": "the second wave",
                "tags": {"env": "dev", "team": "migration"},
            }),
            archived_applications: 0,
            names_the_account: false,
        },
        Case {
            case: "a wave holding one archived application",
            create: json!({"name": "retired-wave", "description": "line one"}),
            archived_applications: 1,
            names_the_account: false,
        },
        Case {
            case: "a wave holding three archived applications",
            create: json!({"name": "SAP ERP  prod (wave 1)"}),
            archived_applications: 3,
            names_the_account: false,
        },
        Case {
            case: "the archive request names the served account",
            create: json!({"name": "explicit-account"}),
            archived_applications: 1,
            names_the_account: true,
        },
        Case {
            // The modelled maxima: `name` @length 1..256, `description` @length 0..600.
            case: "the modelled maximum name and description",
            create: json!({"name": "n".repeat(256), "description": "d".repeat(600)}),
            archived_applications: 0,
            names_the_account: false,
        },
        Case {
            case: "a single-character name and an empty description",
            create: json!({"name": "w", "description": ""}),
            archived_applications: 0,
            names_the_account: false,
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

/// `ArchiveWave` for `request`, answering the status and the parsed body.
async fn archive_wave(mgn: &Mgn, request: &Value) -> (u16, Value) {
    mgn.call("ArchiveWave", request).await
}

/// `ArchiveApplication`, asserting the modelled success.
async fn archive_application(mgn: &Mgn, case: &str, application_id: &str) {
    let (status, archived) = mgn
        .call(
            "ArchiveApplication",
            &json!({"applicationID": application_id}),
        )
        .await;
    assert_eq!(
        (status, archived["isArchived"].as_bool()),
        (ARCHIVE_STATUS, Some(true)),
        "case {case:?}: ArchiveApplication({application_id}) expected {ARCHIVE_STATUS} and an \
         archived record, got {status} with {archived:?}"
    );
}

/// The one wave `wave_id` names, as `ListWaves` reports it.
async fn listed(mgn: &Mgn, case: &str, wave_id: &str) -> Value {
    let (status, body) = mgn
        .call("ListWaves", &json!({"filters": {"waveIDs": [wave_id]}}))
        .await;
    assert_eq!(
        status, LIST_STATUS,
        "case {case:?}: ListWaves expected {LIST_STATUS}, got {status} with {body:?}"
    );
    let items = body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: ListWaves must report exactly {wave_id:?}, got {body:?}"
    );
    items[0].clone()
}

/// The `waveID`s `ListWaves` selects with the `isArchived` filter set to `archived`.
async fn ids_archived(mgn: &Mgn, case: &str, archived: bool) -> Vec<String> {
    let (status, body) = mgn
        .call("ListWaves", &json!({"filters": {"isArchived": archived}}))
        .await;
    assert_eq!(
        status, LIST_STATUS,
        "case {case:?}: ListWaves expected {LIST_STATUS}, got {status} with {body:?}"
    );
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item["waveID"].as_str().map(ToString::to_string))
        .collect()
}

/// Whether the stored wave `wave_id` names in the served account is archived, read straight
/// off the store for a case whose refusal leaves no operation able to report it.
fn stored_is_archived(mgn: &Mgn, case: &str, wave_id: &str) -> bool {
    mgn.store()
        .lock()
        .wave_of(EMULATOR_ACCOUNT, wave_id)
        .unwrap_or_else(|| panic!("case {case:?}: {wave_id:?} is in the store"))
        .is_archived
}

/// Put `count` applications in the wave and archive each of them, so the wave holds
/// applications but none of them is active.
async fn archived_applications_in(mgn: &Mgn, case: &str, wave_id: &str, count: usize) {
    for index in 0..count {
        let application_id = create_application(mgn, case, &format!("{case} app {index}")).await;
        associate(
            mgn,
            case,
            &json!({"waveID": wave_id, "applicationIDs": [application_id.clone()]}),
        )
        .await;
        archive_application(mgn, case, &application_id).await;
    }
}

/// RULE: a wave no active application holds is archived — the status is recorded on the
/// stored record, nothing else about it moves, and every reader of the wave reports what the
/// archive answered.
#[tokio::test]
async fn archiving_records_the_status_on_the_record_every_reader_reports() {
    for Case {
        case,
        create: request,
        archived_applications,
        names_the_account,
    } in archival_cases()
    {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let wave_id = create_wave_from(&mgn, case, &request).await;
        archived_applications_in(&mgn, case, &wave_id, archived_applications).await;

        let before = listed(&mgn, case, &wave_id).await;
        assert_eq!(
            before["isArchived"],
            json!(false),
            "case {case:?}: a created wave is not archived, got {before:?}"
        );

        let request = if names_the_account {
            json!({"waveID": wave_id, "accountID": EMULATOR_ACCOUNT})
        } else {
            json!({"waveID": wave_id})
        };
        let (status, archived) = archive_wave(&mgn, &request).await;
        assert_eq!(
            status, ARCHIVE_STATUS,
            "case {case:?}: ArchiveWave expected {ARCHIVE_STATUS}, got {status} with {archived:?}"
        );
        assert_eq!(
            archived["isArchived"],
            json!(true),
            "case {case:?}: the archived record reports isArchived true, got {archived:?}"
        );

        // Only the archival status and the instant the record was last modified move — the
        // wave's aggregated status, whose `totalApplications` counts the applications it
        // holds, included.
        for member in [
            "waveID",
            "arn",
            "name",
            "description",
            "tags",
            "creationDateTime",
            "waveAggregatedStatus",
        ] {
            assert_eq!(
                archived.get(member),
                before.get(member),
                "case {case:?}: archiving must leave {member} as it stood ({:?}), got {:?}",
                before.get(member),
                archived.get(member)
            );
        }
        assert_eq!(
            archived["waveAggregatedStatus"]["totalApplications"].as_u64(),
            u64::try_from(archived_applications).ok(),
            "case {case:?}: the archived wave still counts the applications it holds, got {:?}",
            archived["waveAggregatedStatus"]
        );
        // The model's `ISO8601DatetimeString`: 19..32 characters ending in `Z`. The fraction
        // is padded to a fixed width, so these strings order as their instants do and the
        // record was last modified no earlier than it was created.
        let last_modified = archived["lastModifiedDateTime"]
            .as_str()
            .unwrap_or("<absent>")
            .to_string();
        assert!(
            (19..=32).contains(&last_modified.len()) && last_modified.ends_with('Z'),
            "case {case:?}: lastModifiedDateTime must be an ISO8601 ...Z string of 19..32 \
             characters, got {last_modified:?}"
        );
        let created_at = before["creationDateTime"].as_str().unwrap_or("<absent>");
        assert!(
            last_modified.as_str() >= created_at,
            "case {case:?}: the archive records when it happened, no earlier than the creation \
             {created_at:?}, got {last_modified:?}"
        );

        // Every reader agrees with the record the archive answered.
        let after = listed(&mgn, case, &wave_id).await;
        assert_eq!(
            after, archived,
            "case {case:?}: ListWaves must report the record ArchiveWave answered \
             ({archived:?}), got {after:?}"
        );
        let archived_ids = ids_archived(&mgn, case, true).await;
        let unarchived_ids = ids_archived(&mgn, case, false).await;
        assert!(
            archived_ids.contains(&wave_id),
            "case {case:?}: the isArchived=true filter must select {wave_id:?}, got \
             {archived_ids:?}"
        );
        assert!(
            !unarchived_ids.contains(&wave_id),
            "case {case:?}: the isArchived=false filter must not select {wave_id:?}, got \
             {unarchived_ids:?}"
        );
    }
}

/// How a wave holding active applications is made archivable.
#[derive(Clone, Copy)]
enum MakeArchivable {
    /// Archive every active application of the wave.
    ArchiveThem,
    /// Take every active application out of the wave.
    DisassociateThem,
}

/// RULE: a wave is archivable only while no application assigned to it is still active, so
/// one that holds an active application is refused with the modelled conflict and nothing
/// written — and the same wave archives once none of its applications is active, whether
/// they were archived or taken out of the wave.
#[tokio::test]
async fn a_wave_holding_an_active_application_cannot_be_archived() {
    // (the case, how many active applications the wave holds, how many archived ones it
    // holds beside them, whether ANOTHER wave of the account holds an active application at
    // the same time, how the wave is then made archivable)
    let rows: Vec<(&str, usize, usize, bool, MakeArchivable)> = vec![
        (
            "one active application",
            1,
            0,
            false,
            MakeArchivable::ArchiveThem,
        ),
        (
            "three active applications",
            3,
            0,
            false,
            MakeArchivable::ArchiveThem,
        ),
        (
            "one active application beside an archived one",
            1,
            1,
            false,
            MakeArchivable::ArchiveThem,
        ),
        (
            "one active application, another wave holding one too",
            1,
            0,
            true,
            MakeArchivable::ArchiveThem,
        ),
        (
            "two active applications taken out of the wave instead",
            2,
            1,
            false,
            MakeArchivable::DisassociateThem,
        ),
    ];

    for (case, active, archived, another_wave, make_archivable) in rows {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let wave_id = create_wave_from(&mgn, case, &json!({"name": "cutover-wave"})).await;
        archived_applications_in(&mgn, case, &wave_id, archived).await;
        let mut active_ids = Vec::new();
        for index in 0..active {
            let application_id =
                create_application(&mgn, case, &format!("{case} active {index}")).await;
            associate(
                &mgn,
                case,
                &json!({"waveID": wave_id, "applicationIDs": [application_id.clone()]}),
            )
            .await;
            active_ids.push(application_id);
        }
        // A second wave with an active application of its own: membership is per
        // application, so another wave's active application is no part of this wave's
        // answer.
        let other_wave_id = if another_wave {
            let other = create_wave_from(&mgn, case, &json!({"name": "second-wave"})).await;
            let application_id = create_application(&mgn, case, &format!("{case} other")).await;
            associate(
                &mgn,
                case,
                &json!({"waveID": other, "applicationIDs": [application_id]}),
            )
            .await;
            Some(other)
        } else {
            None
        };

        let before = listed(&mgn, case, &wave_id).await;
        let (status, error_type, answer) = mgn
            .call_reporting_error_type("ArchiveWave", &json!({"waveID": wave_id}))
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (CONFLICT_STATUS, CONFLICT),
            "case {case:?}: expected {CONFLICT_STATUS} {CONFLICT}, got {status} with {answer:?}"
        );
        assert_eq!(
            error_type.as_deref().map(|value| value
                .rsplit_once('#')
                .map_or(value, |(_namespace, name)| name)
                .to_string()),
            Some(CONFLICT.to_string()),
            "case {case:?}: the answer's error type header must name {CONFLICT}, got \
             {error_type:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(active_applications_message(&wave_id).as_str()),
            "case {case:?}: the refusal names the wave it is about, got {:?}",
            answer["message"]
        );
        assert_eq!(
            (
                answer["resourceId"].as_str(),
                answer["resourceType"].as_str()
            ),
            (Some(wave_id.as_str()), Some(WAVE_RESOURCE_TYPE)),
            "case {case:?}: the refusal names the wave and its kind, got {answer:?}"
        );
        // Refused whole: the record is exactly what it was, timestamp included.
        assert_eq!(
            listed(&mgn, case, &wave_id).await,
            before,
            "case {case:?}: a refused archive must leave the record exactly as it was"
        );

        // Nothing is active in the wave any more, so the same request is now served.
        for application_id in &active_ids {
            match make_archivable {
                MakeArchivable::ArchiveThem => {
                    archive_application(&mgn, case, application_id).await;
                }
                MakeArchivable::DisassociateThem => {
                    disassociate(
                        &mgn,
                        case,
                        &json!({"waveID": wave_id, "applicationIDs": [application_id]}),
                    )
                    .await;
                }
            }
        }
        let (status, answer) = archive_wave(&mgn, &json!({"waveID": wave_id})).await;
        assert_eq!(
            (status, answer["isArchived"].as_bool()),
            (ARCHIVE_STATUS, Some(true)),
            "case {case:?}: a wave no active application holds must be archived, got {status} \
             with {answer:?}"
        );

        // The other wave still holds an active application of its own, so it is still
        // refused: the answer follows each wave's own applications.
        if let Some(other) = other_wave_id {
            let (status, refused) = archive_wave(&mgn, &json!({"waveID": other})).await;
            assert_eq!(
                (status, error_code(&refused)),
                (CONFLICT_STATUS, CONFLICT),
                "case {case:?}: the second wave still holds an active application, got {status} \
                 with {refused:?}"
            );
        }
    }
}

/// RULE: a `waveID` that names none of the account's UNARCHIVED waves is the modelled
/// missing-resource refusal, and the store is left exactly as it was: an id nothing holds, a
/// wave another account holds, and a wave that is archived already are the same refusal.
#[tokio::test]
async fn a_wave_id_naming_no_unarchived_wave_of_the_account_is_refused() {
    let case = "no unarchived wave";
    let mgn = Mgn::new();
    mgn.initialize().await;

    // One archived wave: archived through the operation under test, so the row below asks
    // for a status the record already carries.
    let archived_id = create_wave_from(&mgn, case, &json!({"name": "retired"})).await;
    let (status, archived) = archive_wave(&mgn, &json!({"waveID": archived_id})).await;
    assert_eq!(
        status, ARCHIVE_STATUS,
        "case {case:?}: the first ArchiveWave expected {ARCHIVE_STATUS}, got {status} with \
         {archived:?}"
    );
    let archived_record = listed(&mgn, case, &archived_id).await;

    // A wave of ANOTHER account is not this account's to archive, exactly as an id nothing
    // holds is not. No sequence of calls can put it there, so it is seeded.
    let other_account_wave = "wave-00000000000000001";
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

    let rows: Vec<(&str, &str)> = vec![
        ("a waveID nothing holds", ABSENT_WAVE_ID),
        ("a wave another account holds", other_account_wave),
        ("a wave that is archived already", &archived_id),
    ];

    for (row, requested) in rows {
        let (status, error_type, answer) = mgn
            .call_reporting_error_type("ArchiveWave", &json!({"waveID": requested}))
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (NOT_FOUND_STATUS, NOT_FOUND),
            "case {row:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND}, got {status} with {answer:?}"
        );
        assert_eq!(
            error_type.as_deref().map(|value| value
                .rsplit_once('#')
                .map_or(value, |(_namespace, name)| name)
                .to_string()),
            Some(NOT_FOUND.to_string()),
            "case {row:?}: the answer's error type header must name {NOT_FOUND}, got \
             {error_type:?}"
        );
        // The refusal names the kind and the id the request asked for.
        assert_eq!(
            answer["message"].as_str(),
            Some(format!("Wave with Id: '{requested}' was not found").as_str()),
            "case {row:?}: the refusal names the kind and the requested id, got {:?}",
            answer["message"]
        );
        assert_eq!(
            answer["resourceId"].as_str(),
            Some(requested),
            "case {row:?}: the refusal's resourceId is the requested id, got {:?}",
            answer["resourceId"]
        );
    }

    // Refused whole: the archived wave is exactly the record the first archive left, so a
    // refused second archive moved neither its status nor its timestamp, and the other
    // account's wave is untouched.
    assert_eq!(
        listed(&mgn, case, &archived_id).await,
        archived_record,
        "case {case:?}: a refused archive must leave the record exactly as it was"
    );
    assert!(
        !mgn.store()
            .lock()
            .wave_of(OTHER_ACCOUNT, other_account_wave)
            .expect("the seeded wave is in the store")
            .is_archived,
        "case {case:?}: a refused archive must not archive another account's wave"
    );
}

/// RULE: the account gate is read ahead of the record — an account this service is not
/// initialized in is told so, whichever `waveID` the request names, and nothing is archived.
#[tokio::test]
async fn an_uninitialized_account_is_refused_before_the_wave_is_read() {
    let case = "account gate";
    let mgn = Mgn::new();
    mgn.initialize().await;
    let wave_id = create_wave_from(&mgn, case, &json!({"name": "known"})).await;

    // An account this emulator does not serve has nothing initialized for it.
    let (status, answer) = archive_wave(
        &mgn,
        &json!({"waveID": wave_id, "accountID": OTHER_ACCOUNT}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answer)),
        (UNINITIALIZED_STATUS, UNINITIALIZED),
        "case {case:?}: an account this emulator does not serve must be refused by the gate, got \
         {status} with {answer:?}"
    );

    // Taking the served account's initialization back out closes the gate for it too, and
    // the gate answers ahead of the id: even a request naming nothing refused for the id.
    mgn.withdraw_initialization();
    for (row, requested) in [
        ("a wave the account holds", wave_id.as_str()),
        ("a waveID nothing holds", ABSENT_WAVE_ID),
    ] {
        let (status, answer) = archive_wave(&mgn, &json!({"waveID": requested})).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {row:?}: expected {UNINITIALIZED_STATUS} {UNINITIALIZED}, got {status} with \
             {answer:?}"
        );
    }
    assert!(
        !stored_is_archived(&mgn, case, &wave_id),
        "case {case:?}: a request the account gate refused must archive nothing"
    );
}
