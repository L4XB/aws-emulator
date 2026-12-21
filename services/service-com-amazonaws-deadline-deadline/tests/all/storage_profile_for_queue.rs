// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `GetStorageProfileForQueue`: a storage profile read through
//! one of the queues it is allowed for.
//!
//! The rules under test:
//!
//! * the read reports the profile's own identity (`storageProfileId`, `displayName`,
//!   `osFamily`) and, for `fileSystemLocations`, "the location of the files for the storage
//!   profile within the queue" — the locations that queue requires BY NAME
//!   (`requiredFileSystemLocationNames`), in the order the profile holds them, whatever type
//!   each one is;
//! * the profile is reached through the queue's path, so a missing farm, a missing queue and
//!   a profile the farm does not hold are each a 404 naming the level that is missing, while a
//!   profile the farm DOES hold that the queue does not allow is the modelled 400 naming the
//!   profile and the queue;
//! * the read writes nothing: the profile answers the same to the next reader, and
//!   `GetStorageProfile` still reports every location it holds.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with, so
//! these tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};

/// Every value of the modeled `FileSystemLocationType`, from
/// `smithy_query(query="shape", shape="FileSystemLocationType")`: `SHARED`, `LOCAL`.
const LOCATION_TYPES: [&str; 2] = ["SHARED", "LOCAL"];

/// The locations the profile under test holds, in the order it holds them: both modeled
/// location types, twice each, so a row can require any mixture of them.
fn held_locations() -> Vec<Value> {
    vec![
        location("Assets", "/mnt/assets", LOCATION_TYPES[0]),
        location("Scratch", "/var/scratch", LOCATION_TYPES[1]),
        location("Renders", "/mnt/renders", LOCATION_TYPES[0]),
        location("Cache 2", "/local/cache", LOCATION_TYPES[1]),
    ]
}

/// One file system location: `name`, `path` and `type` are all required
/// (`smithy_query(query="shape", shape="FileSystemLocation")`).
fn location(name: &str, path: &str, kind: &str) -> Value {
    json!({"name": name, "path": path, "type": kind})
}

/// The held locations `names` names, in the order the profile holds them.
fn held_locations_named(names: &[&str]) -> Value {
    Value::Array(
        held_locations()
            .into_iter()
            .filter(|held| names.contains(&string_at(held, "name").as_str()))
            .collect(),
    )
}

fn queue_profile_path(farm_id: &str, queue_id: &str, storage_profile_id: &str) -> String {
    format!(
        "/2023-10-12/farms/{farm_id}/queues/{queue_id}/storage-profiles/{storage_profile_id}"
    )
}

fn profile_path(farm_id: &str, storage_profile_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/storage-profiles/{storage_profile_id}")
}

/// Create a storage profile under `farm_id` and return its id.
async fn create_profile(emulator: &Emulator, farm_id: &str, request: Value) -> String {
    let (status, body) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/storage-profiles"),
            request,
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateStorageProfile: expected 200, got {status} with {body}"
    );
    string_at(&body, "storageProfileId")
}

/// Create a queue under `farm_id` that allows `allowed` and requires `required` (when
/// `required` is `Some`), and return its id.
async fn create_queue(
    emulator: &Emulator,
    farm_id: &str,
    display_name: &str,
    allowed: &[&str],
    required: Option<&[&str]>,
) -> String {
    let mut request = json!({
        "displayName": display_name,
        "allowedStorageProfileIds": allowed,
    });
    if let Some(required) = required {
        request["requiredFileSystemLocationNames"] = json!(required);
    }
    let (status, body) = emulator
        .post(&format!("/2023-10-12/farms/{farm_id}/queues"), request)
        .await;
    assert_eq!(
        status, 200,
        "CreateQueue {display_name}: expected 200, got {status} with {body}"
    );
    string_at(&body, "queueId")
}

/// One row of the table below: the case name, the names the queue requires (`None` for a
/// queue created without the member at all), and the locations the read is then expected to
/// carry.
type RequiredCase<'a> = (&'a str, Option<Vec<&'a str>>, Vec<&'a str>);

#[tokio::test]
async fn a_queue_read_carries_the_locations_that_queue_requires() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Queue storage farm").await;
    let create = json!({
        "displayName": "Shared and local storage",
        "osFamily": "LINUX",
        "fileSystemLocations": held_locations(),
    });
    let storage_profile_id = create_profile(&emulator, &farm_id, create.clone()).await;

    // The rule: the locations a profile read through a queue carries are the ones that queue
    // requires by name. The rows differ along what the queue requires — nothing at all, an
    // empty list, one location of each modeled type, several in an order other than the
    // profile's, and every name the profile defines. Every row requires only names this
    // profile defines, because a queue may allow a profile only when the profile defines
    // every name the queue requires (`update_queue_required_file_system_locations`).
    let cases: Vec<RequiredCase> = vec![
        ("no requiredFileSystemLocationNames at all", None, vec![]),
        ("an empty required list", Some(vec![]), vec![]),
        (
            "one SHARED location",
            Some(vec!["Assets"]),
            vec!["Assets"],
        ),
        (
            "one LOCAL location",
            Some(vec!["Scratch"]),
            vec!["Scratch"],
        ),
        (
            "two names in the reverse of the order the profile holds them",
            Some(vec!["Renders", "Assets"]),
            vec!["Assets", "Renders"],
        ),
        (
            "one of each type",
            Some(vec!["Cache 2", "Renders"]),
            vec!["Renders", "Cache 2"],
        ),
        (
            "every location the profile holds",
            Some(vec!["Assets", "Scratch", "Renders", "Cache 2"]),
            vec!["Assets", "Scratch", "Renders", "Cache 2"],
        ),
    ];

    for (case, required, expected) in &cases {
        let queue_id = create_queue(
            &emulator,
            &farm_id,
            case,
            &[storage_profile_id.as_str()],
            required.as_deref(),
        )
        .await;
        let (status, body) = emulator
            .get(&queue_profile_path(&farm_id, &queue_id, &storage_profile_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetStorageProfileForQueue to answer 200, got {status} \
             with {body}"
        );
        assert_eq!(
            (
                string_at(&body, "storageProfileId"),
                string_at(&body, "displayName"),
                string_at(&body, "osFamily"),
            ),
            (
                storage_profile_id.clone(),
                string_at(&create, "displayName"),
                string_at(&create, "osFamily"),
            ),
            "case {case:?}: expected the profile's own identity, got {body}"
        );
        assert_eq!(
            body.get("fileSystemLocations"),
            Some(&held_locations_named(expected)),
            "case {case:?}: expected only the locations the queue requires, got {body}"
        );

        // A read does not change what the next reader sees, through this queue or at the
        // profile itself.
        let (_, again) = emulator
            .get(&queue_profile_path(&farm_id, &queue_id, &storage_profile_id))
            .await;
        assert_eq!(
            again, body,
            "case {case:?}: a second read answered differently, got {again}"
        );
        let (status, profile) = emulator
            .get(&profile_path(&farm_id, &storage_profile_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetStorageProfile to answer 200, got {status} with \
             {profile}"
        );
        assert_eq!(
            profile.get("fileSystemLocations"),
            create.get("fileSystemLocations"),
            "case {case:?}: expected the profile itself to keep every location, got {profile}"
        );
    }

    // A name the profile has no location for adds nothing to the read. The queue may only be
    // given a profile that defines every name it requires, so that state is reached the way a
    // caller reaches it: the profile is allowed while it defines both names, and
    // `UpdateStorageProfile` then takes one of those locations away.
    let queue_id = create_queue(
        &emulator,
        &farm_id,
        "Both names required",
        &[storage_profile_id.as_str()],
        Some(&["Assets", "Renders"]),
    )
    .await;
    let (status, body) = emulator
        .call(
            "PATCH",
            &profile_path(&farm_id, &storage_profile_id),
            Some(json!({
                "fileSystemLocationsToRemove": held_locations_named(&["Renders"]),
            })),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "UpdateStorageProfile removing a required location: expected 200, got {status} with \
         {body}"
    );
    let (status, body) = emulator
        .get(&queue_profile_path(&farm_id, &queue_id, &storage_profile_id))
        .await;
    assert_eq!(
        (status, body.get("fileSystemLocations")),
        (200, Some(&held_locations_named(&["Assets"]))),
        "a required name the profile no longer has a location for: expected only the location \
         it still defines, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_profile_with_no_locations_carries_none_through_a_queue() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Locationless farm").await;

    // The rule applied to a profile that has no location to be required: the member is
    // reported exactly as the profile carries it — absent when the create named none, the
    // empty list when it named an empty one. The queue requires nothing, which is the only
    // configuration such a profile may be allowed on at all: a queue may allow a profile only
    // when the profile defines every name the queue requires
    // (`update_queue_required_file_system_locations`).
    let cases: Vec<(&str, Value, Option<Value>)> = vec![
        (
            "no fileSystemLocations member at all",
            json!({"displayName": "No locations", "osFamily": "WINDOWS"}),
            None,
        ),
        (
            "an empty location list",
            json!({
                "displayName": "Empty locations",
                "osFamily": "MACOS",
                "fileSystemLocations": [],
            }),
            Some(json!([])),
        ),
    ];

    for (case, create, expected) in &cases {
        let storage_profile_id = create_profile(&emulator, &farm_id, create.clone()).await;
        let queue_id = create_queue(
            &emulator,
            &farm_id,
            case,
            &[storage_profile_id.as_str()],
            Some(&[]),
        )
        .await;
        let (status, body) = emulator
            .get(&queue_profile_path(&farm_id, &queue_id, &storage_profile_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetStorageProfileForQueue to answer 200, got {status} \
             with {body}"
        );
        assert_eq!(
            body.get("fileSystemLocations"),
            expected.as_ref(),
            "case {case:?}: expected the locations the profile carries, got {body}"
        );
    }
}

#[tokio::test]
async fn a_profile_is_reachable_only_through_a_queue_that_allows_it() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Owning farm").await;
    let other_farm_id = emulator.farm("Other farm").await;
    let create = json!({
        "displayName": "Allowed storage",
        "osFamily": "LINUX",
        "fileSystemLocations": held_locations(),
    });
    let storage_profile_id = create_profile(&emulator, &farm_id, create.clone()).await;
    let other_profile_id = create_profile(&emulator, &other_farm_id, create).await;
    let queue_id = create_queue(
        &emulator,
        &farm_id,
        "Allowing queue",
        &[storage_profile_id.as_str(), other_profile_id.as_str()],
        Some(&["Assets"]),
    )
    .await;
    let strict_queue_id = create_queue(
        &emulator,
        &farm_id,
        "Allowing nothing",
        &[],
        Some(&["Assets"]),
    )
    .await;
    let other_queue_id = create_queue(
        &emulator,
        &other_farm_id,
        "Queue of the other farm",
        &[storage_profile_id.as_str()],
        Some(&["Assets"]),
    )
    .await;
    let absent_farm = absent_id("farm", "00000000000000000000000000000001");
    let absent_queue = absent_id("queue", "00000000000000000000000000000002");
    let absent_profile = absent_id("sp", "00000000000000000000000000000003");

    // The rule: the profile is reached through the queue's path, so each level is resolved
    // in the order the path nests them and a level that is missing — or a profile the queue
    // does not allow — is a 404 naming it.
    let cases: Vec<(&str, &str, &str, &str, &str, &str)> = vec![
        (
            "an unheld farm",
            &absent_farm,
            &queue_id,
            &storage_profile_id,
            "farm",
            &absent_farm,
        ),
        (
            "an unheld queue under a held farm",
            &farm_id,
            &absent_queue,
            &storage_profile_id,
            "queue",
            &absent_queue,
        ),
        (
            "a queue of another farm",
            &farm_id,
            &other_queue_id,
            &storage_profile_id,
            "queue",
            &other_queue_id,
        ),
        (
            "an unheld profile under a queue that allows nothing like it",
            &farm_id,
            &queue_id,
            &absent_profile,
            "storage-profile",
            &absent_profile,
        ),
        (
            "a profile of another farm the queue allows",
            &farm_id,
            &queue_id,
            &other_profile_id,
            "storage-profile",
            &other_profile_id,
        ),
    ];

    for (case, farm, queue, profile, resource_type, resource_id) in &cases {
        let (status, body) = emulator.get(&queue_profile_path(farm, queue, profile)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected GetStorageProfileForQueue to answer 404, got {status} \
             with {body}"
        );
        assert_eq!(
            (
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
                string_at(&body, "message"),
            ),
            (
                "ResourceNotFoundException".to_string(),
                (*resource_type).to_string(),
                (*resource_id).to_string(),
                format!("Resource of type {resource_type} with id {resource_id} does not exist."),
            ),
            "case {case:?}: expected the 404 to name the missing level, got {body}"
        );
    }

    // A profile the FARM holds is a resource that exists, so a queue that does not allow it
    // answers for the request's own values rather than for something missing: the modelled 400
    // naming the profile and the queue it was read under. The sentence ends in a space, which
    // is part of the text the service answers with.
    let (status, body) = emulator
        .get(&queue_profile_path(
            &farm_id,
            &strict_queue_id,
            &storage_profile_id,
        ))
        .await;
    assert_eq!(
        (status, error_code(&body), string_at(&body, "message")),
        (
            400,
            "ValidationException".to_string(),
            format!(
                "Storage profile {storage_profile_id} not in allowed list of storage profiles \
                 for {strict_queue_id} "
            ),
        ),
        "a profile the queue does not allow: expected the modelled 400, got {status} with {body}"
    );
    assert_eq!(
        string_at(&body, "reason"),
        "FIELD_VALIDATION_FAILED",
        "a profile the queue does not allow: expected the field-validation reason, got {body}"
    );

    // The queue that does allow the profile still serves it, so the refusals above are about
    // what each request named and not about this profile.
    let (status, body) = emulator
        .get(&queue_profile_path(&farm_id, &queue_id, &storage_profile_id))
        .await;
    assert_eq!(
        status, 200,
        "the allowing queue: expected 200, got {status} with {body}"
    );
    assert_eq!(
        body.get("fileSystemLocations"),
        Some(&held_locations_named(&["Assets"])),
        "the allowing queue: expected the required location, got {body}"
    );
}
