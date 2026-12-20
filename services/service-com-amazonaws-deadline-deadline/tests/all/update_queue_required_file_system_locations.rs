// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the precondition the storage profiles a queue allows stand
//! under: every one of them has to define every file system location the queue requires.
//!
//! The rules under test:
//!
//! * a queue states the locations its work needs BY NAME
//!   (`requiredFileSystemLocationNames`) and those names address locations of the storage
//!   profiles it allows (`allowedStorageProfileIds`), so a call that would pair a profile of
//!   the farm with a required location that profile does not define is refused with the
//!   modelled 400 — `ValidationException`, naming the offending profile id — and the queue is
//!   left exactly as it was;
//! * the precondition is on the profile's LOCATIONS and not on its id: the identical add is
//!   accepted once `UpdateStorageProfile` gives the profile the location the queue requires;
//! * both calls that configure a queue answer for the pairs they would establish — the create,
//!   which names both lists at once, and the patch, whichever of the two lists it adds to.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with, so
//! these tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};

/// Every value of the modeled `FileSystemLocationType`, from
/// `smithy_query(query="shape", shape="FileSystemLocationType")`: `SHARED`, `LOCAL`.
const LOCATION_TYPES: [&str; 2] = ["SHARED", "LOCAL"];

/// One file system location: `name`, `path` and `type` are all required
/// (`smithy_query(query="shape", shape="FileSystemLocation")`).
fn location(name: &str, path: &str, kind: &str) -> Value {
    json!({"name": name, "path": path, "type": kind})
}

/// The sentence a pairing this service refuses is refused with. The offending storage profile
/// id — the one the request named — is its only variable part.
fn refusal_message(storage_profile_id: &str) -> String {
    format!(
        "Storage profile id: {storage_profile_id} does not have required file system location."
    )
}

fn queue_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}")
}

/// Create a storage profile under `farm_id` defining `locations` (omitting the member when
/// `locations` is `None`) and return its id.
async fn create_profile(
    emulator: &Emulator,
    farm_id: &str,
    display_name: &str,
    locations: Option<&[Value]>,
) -> String {
    let mut request = json!({"displayName": display_name, "osFamily": "LINUX"});
    if let Some(locations) = locations {
        request["fileSystemLocations"] = json!(locations);
    }
    let (status, body) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/storage-profiles"),
            request,
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateStorageProfile {display_name}: expected 200, got {status} with {body}"
    );
    string_at(&body, "storageProfileId")
}

/// `POST /2023-10-12/farms/{farmId}/queues`, from
/// `smithy_query(query="operation", operation="CreateQueue")`.
async fn create_queue(emulator: &Emulator, farm_id: &str, request: Value) -> (u16, Value) {
    emulator
        .post(&format!("/2023-10-12/farms/{farm_id}/queues"), request)
        .await
}

/// Create a queue under `farm_id` requiring `required` and allowing nothing yet, and return
/// its id.
async fn create_queue_requiring(
    emulator: &Emulator,
    farm_id: &str,
    display_name: &str,
    required: &[&str],
) -> String {
    let (status, body) = create_queue(
        emulator,
        farm_id,
        json!({
            "displayName": display_name,
            "allowedStorageProfileIds": [],
            "requiredFileSystemLocationNames": required,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateQueue {display_name}: expected 200, got {status} with {body}"
    );
    string_at(&body, "queueId")
}

/// `PATCH /2023-10-12/farms/{farmId}/queues/{queueId}`, from
/// `smithy_query(query="operation", operation="UpdateQueue")`.
async fn update_queue(
    emulator: &Emulator,
    farm_id: &str,
    queue_id: &str,
    body: Value,
) -> (u16, Value) {
    emulator
        .call("PATCH", &queue_path(farm_id, queue_id), Some(body), None)
        .await
}

async fn get_queue(emulator: &Emulator, farm_id: &str, queue_id: &str) -> Value {
    let (status, body) = emulator.get(&queue_path(farm_id, queue_id)).await;
    assert_eq!(
        status, 200,
        "GetQueue: expected 200, got {status} with {body}"
    );
    body
}

/// The ids `ListStorageProfilesForQueue` reports for the queue, which is the queue's allowed
/// list read back through the operation a client walks.
async fn profiles_for_queue(emulator: &Emulator, farm_id: &str, queue_id: &str) -> Vec<String> {
    let (status, body) = emulator
        .get(&format!("{}/storage-profiles", queue_path(farm_id, queue_id)))
        .await;
    assert_eq!(
        status, 200,
        "ListStorageProfilesForQueue: expected 200, got {status} with {body}"
    );
    body["storageProfiles"]
        .as_array()
        .expect("storageProfiles is @required, so the response carries the list")
        .iter()
        .map(|summary| string_at(summary, "storageProfileId"))
        .collect()
}

/// One row of the table below: the case, the locations the profile defines (`None` for a
/// profile created without the member at all), the names the queue requires, and whether
/// allowing that profile on that queue is accepted.
type AllowCase<'a> = (&'a str, Option<Vec<Value>>, Vec<&'a str>, bool);

/// The rows every test of this suite shares: the rule generalises over which locations the
/// profile defines, how many names the queue requires, and how the two spellings differ, so the
/// rows differ along exactly those.
fn allow_cases() -> Vec<AllowCase<'static>> {
    vec![
        (
            "the one name the queue requires",
            Some(vec![location("Assets", "/mnt/assets", LOCATION_TYPES[0])]),
            vec!["Assets"],
            true,
        ),
        (
            "a required location of the other modeled type",
            Some(vec![location("Scratch", "/var/scratch", LOCATION_TYPES[1])]),
            vec!["Scratch"],
            true,
        ),
        (
            "a location under another name entirely",
            Some(vec![location("Scratch", "/var/scratch", LOCATION_TYPES[1])]),
            vec!["Assets"],
            false,
        ),
        (
            "no fileSystemLocations member at all",
            None,
            vec!["Assets"],
            false,
        ),
        ("an empty location list", Some(vec![]), vec!["Assets"], false),
        (
            "both names the queue requires",
            Some(vec![
                location("Assets", "/mnt/assets", LOCATION_TYPES[0]),
                location("Scratch", "/var/scratch", LOCATION_TYPES[1]),
            ]),
            vec!["Assets", "Scratch"],
            true,
        ),
        (
            "one of the two names the queue requires",
            Some(vec![location("Assets", "/mnt/assets", LOCATION_TYPES[0])]),
            vec!["Assets", "Scratch"],
            false,
        ),
        (
            "more locations than the queue requires",
            Some(vec![
                location("Assets", "/mnt/assets", LOCATION_TYPES[0]),
                location("Scratch", "/var/scratch", LOCATION_TYPES[1]),
                location("Renders", "/mnt/renders", LOCATION_TYPES[0]),
            ]),
            vec!["Renders"],
            true,
        ),
        (
            "a queue that requires nothing",
            Some(vec![location("Scratch", "/var/scratch", LOCATION_TYPES[1])]),
            vec![],
            true,
        ),
        (
            "a queue that requires nothing of a profile with no locations",
            None,
            vec![],
            true,
        ),
        // `FileSystemLocationName` is `@pattern ^[0-9A-Za-z ]*$`
        // (`smithy_query(query="shape", shape="FileSystemLocation")`), so both spellings of each
        // pair below are names the model admits and the queue requires the one it named.
        (
            "a name differing from the location's only in case",
            Some(vec![location("Assets", "/mnt/assets", LOCATION_TYPES[0])]),
            vec!["assets"],
            false,
        ),
        (
            "a name differing from the location's only by a space",
            Some(vec![location("Cache 2", "/local/cache", LOCATION_TYPES[1])]),
            vec!["Cache2"],
            false,
        ),
    ]
}

#[tokio::test]
async fn a_queue_allows_only_profiles_defining_every_location_it_requires() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Required location farm").await;

    for (case, locations, required, accepted) in &allow_cases() {
        let storage_profile_id =
            create_profile(&emulator, &farm_id, case, locations.as_deref()).await;
        let queue_id = create_queue_requiring(&emulator, &farm_id, case, required).await;

        let (status, body) = update_queue(
            &emulator,
            &farm_id,
            &queue_id,
            json!({"allowedStorageProfileIdsToAdd": [&storage_profile_id]}),
        )
        .await;
        let queue = get_queue(&emulator, &farm_id, &queue_id).await;
        let listed = profiles_for_queue(&emulator, &farm_id, &queue_id).await;

        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateQueue to answer 200, got {status} with {body}"
            );
            assert_eq!(
                (queue.get("allowedStorageProfileIds"), listed.as_slice()),
                (
                    Some(&json!([&storage_profile_id])),
                    [storage_profile_id.clone()].as_slice()
                ),
                "case {case:?}: expected the profile to be allowed on the queue, got {queue}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body), string_at(&body, "message")),
                (
                    400,
                    "ValidationException".to_string(),
                    refusal_message(&storage_profile_id)
                ),
                "case {case:?}: expected the add to be refused, got {status} with {body}"
            );
            assert_eq!(
                (
                    queue.get("allowedStorageProfileIds"),
                    queue.get("updatedAt"),
                    listed.as_slice(),
                ),
                (Some(&json!([])), None, [].as_slice()),
                "case {case:?}: expected the refused add to leave the queue untouched, got \
                 {queue}"
            );
        }
    }
}

#[tokio::test]
async fn creating_a_queue_that_allows_a_profile_lacking_a_required_location_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Created pairing farm").await;

    // The same rule, applied by the call that names both lists at once: the create holds
    // together exactly when every profile it allows defines every name it requires, and a
    // create that does not hold together makes no queue at all.
    for (case, locations, required, accepted) in &allow_cases() {
        let storage_profile_id =
            create_profile(&emulator, &farm_id, case, locations.as_deref()).await;
        let (status, body) = create_queue(
            &emulator,
            &farm_id,
            json!({
                "displayName": format!("Created {case}"),
                "allowedStorageProfileIds": [&storage_profile_id],
                "requiredFileSystemLocationNames": required,
            }),
        )
        .await;

        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected CreateQueue to answer 200, got {status} with {body}"
            );
            let queue_id = string_at(&body, "queueId");
            let queue = get_queue(&emulator, &farm_id, &queue_id).await;
            assert_eq!(
                queue.get("allowedStorageProfileIds"),
                Some(&json!([&storage_profile_id])),
                "case {case:?}: expected the created queue to allow the profile, got {queue}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body), string_at(&body, "message")),
                (
                    400,
                    "ValidationException".to_string(),
                    refusal_message(&storage_profile_id)
                ),
                "case {case:?}: expected the create to be refused, got {status} with {body}"
            );
            // A refused create makes nothing: the same request without the name the profile
            // does not define is what this farm's caller can create instead.
            let (status, made) = create_queue(
                &emulator,
                &farm_id,
                json!({
                    "displayName": format!("Created {case} without the requirement"),
                    "allowedStorageProfileIds": [&storage_profile_id],
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create without the requirement to answer 200, got \
                 {status} with {made}"
            );
        }
    }
}

#[tokio::test]
async fn giving_the_profile_the_location_lets_the_identical_add_succeed() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Amended profile farm").await;
    let storage_profile_id = create_profile(
        &emulator,
        &farm_id,
        "Scratch only",
        Some(&[location("Scratch", "/var/scratch", LOCATION_TYPES[1])]),
    )
    .await;
    let queue_id = create_queue_requiring(&emulator, &farm_id, "Assets queue", &["Assets"]).await;
    let add = json!({"allowedStorageProfileIdsToAdd": [&storage_profile_id]});

    // The rule: the refusal is a precondition on the profile's LOCATIONS, not on its id — so
    // the add this service refuses while the profile lacks the location is the add it accepts
    // once the profile defines it.
    let (status, body) = update_queue(&emulator, &farm_id, &queue_id, add.clone()).await;
    assert_eq!(
        (status, error_code(&body), string_at(&body, "message")),
        (
            400,
            "ValidationException".to_string(),
            refusal_message(&storage_profile_id)
        ),
        "while the profile lacks the location: expected the add to be refused, got {status} \
         with {body}"
    );

    let (status, body) = emulator
        .call(
            "PATCH",
            &format!("/2023-10-12/farms/{farm_id}/storage-profiles/{storage_profile_id}"),
            Some(json!({
                "fileSystemLocationsToAdd": [location("Assets", "/mnt/assets", LOCATION_TYPES[0])],
            })),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "UpdateStorageProfile adding the location: expected 200, got {status} with {body}"
    );

    let (status, body) = update_queue(&emulator, &farm_id, &queue_id, add).await;
    assert_eq!(
        status, 200,
        "once the profile defines the location: expected 200, got {status} with {body}"
    );
    let queue = get_queue(&emulator, &farm_id, &queue_id).await;
    assert_eq!(
        (
            queue.get("allowedStorageProfileIds"),
            profiles_for_queue(&emulator, &farm_id, &queue_id)
                .await
                .as_slice(),
        ),
        (
            Some(&json!([&storage_profile_id])),
            [storage_profile_id.clone()].as_slice()
        ),
        "expected the accepted add to be stored, got {queue}"
    );
}

#[tokio::test]
async fn requiring_a_location_an_allowed_profile_lacks_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("New requirement farm").await;
    let storage_profile_id = create_profile(
        &emulator,
        &farm_id,
        "Assets only",
        Some(&[location("Assets", "/mnt/assets", LOCATION_TYPES[0])]),
    )
    .await;
    let queue_id = create_queue_requiring(&emulator, &farm_id, "Allowing queue", &[]).await;
    let (status, body) = update_queue(
        &emulator,
        &farm_id,
        &queue_id,
        json!({"allowedStorageProfileIdsToAdd": [&storage_profile_id]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "allowing the profile: expected 200, got {status} with {body}"
    );

    // The rule holds whichever of the two lists the patch adds to: requiring a location the
    // queue's own allowed profile does not define is the same pairing, refused the same way
    // and naming that profile.
    let (status, body) = update_queue(
        &emulator,
        &farm_id,
        &queue_id,
        json!({"requiredFileSystemLocationNamesToAdd": ["Renders"]}),
    )
    .await;
    assert_eq!(
        (status, error_code(&body), string_at(&body, "message")),
        (
            400,
            "ValidationException".to_string(),
            refusal_message(&storage_profile_id)
        ),
        "requiring a location the allowed profile lacks: expected a refusal, got {status} with \
         {body}"
    );
    let queue = get_queue(&emulator, &farm_id, &queue_id).await;
    assert_eq!(
        queue.get("requiredFileSystemLocationNames"),
        Some(&json!([])),
        "expected the refused requirement to leave the queue untouched, got {queue}"
    );

    // A name that profile DOES define is accepted, so the refusal above is about the pairing
    // and not about the member.
    let (status, body) = update_queue(
        &emulator,
        &farm_id,
        &queue_id,
        json!({"requiredFileSystemLocationNamesToAdd": ["Assets"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "requiring a location the allowed profile defines: expected 200, got {status} with \
         {body}"
    );
    let queue = get_queue(&emulator, &farm_id, &queue_id).await;
    assert_eq!(
        queue.get("requiredFileSystemLocationNames"),
        Some(&json!(["Assets"])),
        "expected the accepted requirement to be stored, got {queue}"
    );
}

#[tokio::test]
async fn an_id_naming_no_profile_of_the_farm_is_not_refused_by_this_precondition() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Unheld id farm").await;
    let queue_id = create_queue_requiring(&emulator, &farm_id, "Assets queue", &["Assets"]).await;
    // An id of the modeled form (`^sp-[0-9a-f]{32}$`) that names no profile of this farm.
    let unheld = absent_id("sp", &format!("{:032x}", 0x61));

    // The precondition is about the locations a profile DEFINES, and an id naming no profile of
    // the farm defines none this service can read, so it is not what this refusal is about:
    // the add is applied, and the queue reports it exactly as it reports any other.
    let (status, body) = update_queue(
        &emulator,
        &farm_id,
        &queue_id,
        json!({"allowedStorageProfileIdsToAdd": [&unheld]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "an unheld id: expected UpdateQueue to answer 200, got {status} with {body}"
    );
    let queue = get_queue(&emulator, &farm_id, &queue_id).await;
    assert_eq!(
        queue.get("allowedStorageProfileIds"),
        Some(&json!([&unheld])),
        "an unheld id: expected the add to be applied, got {queue}"
    );
    // The farm holds no such profile, so the queue's own reader reports none.
    assert!(
        profiles_for_queue(&emulator, &farm_id, &queue_id)
            .await
            .is_empty(),
        "an unheld id: expected the queue to report no profile, got the list of one"
    );
}
