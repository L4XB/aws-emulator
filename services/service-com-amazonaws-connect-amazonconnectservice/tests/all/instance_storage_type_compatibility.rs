// SPDX-License-Identifier: CC0-1.0

//! Which storage type may store which resource type — the compatibility gate
//! `AssociateInstanceStorageConfig` and `UpdateInstanceStorageConfig` hold a storage
//! configuration to, end to end over HTTP through the router the emulator serves with.
//!
//! The rules under test, each asserted over the WHOLE cross product of
//! `com.amazonaws.connect#InstanceStorageResourceType` and
//! `com.amazonaws.connect#StorageType` rather than one request:
//!
//! * a resource type's data is stored in the storage resources Connect keeps that kind
//!   of data in, so offering any OTHER storage type for it is refused with the modelled
//!   `InvalidRequestException` (HTTP 400) and the message "Storage type not supported
//!   for ResourceType: " followed by the request's own resource type;
//! * that refusal reads no existing state: it is the same whether or not the resource
//!   type already holds an association, so it comes ahead of the duplicate-association
//!   conflict, and a resource type that already holds one still lists exactly it;
//! * every supported pairing is still associated, and an association held by one
//!   storage type is still the modelled conflict (HTTP 409) for a second SUPPORTED
//!   configuration of that resource type — the gate refuses the unsupported request, not
//!   the conflicting one;
//! * a replacement configuration is held to the same gate: updating a stored
//!   association to an unsupported storage type is refused, and leaves what was stored.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::ops::types::{
    INSTANCE_STORAGE_RESOURCE_TYPE_VALUES, STORAGE_TYPE_VALUES,
};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    RESOURCE_TYPE_STORAGE_TYPES, STORAGE_TYPE_CONFIG_MEMBERS,
};

use super::harness::{connect_managed, Answer, Connect};

/// `AssociateInstanceStorageConfig`: `PUT /instance/{InstanceId}/storage-config`.
async fn associate(connect: &Connect, instance_id: &str, body: Value) -> Answer {
    connect
        .send_answer(
            "PUT",
            &format!("/instance/{instance_id}/storage-config"),
            Some(body),
        )
        .await
}

/// `UpdateInstanceStorageConfig`:
/// `POST /instance/{InstanceId}/storage-config/{AssociationId}?resourceType=…`.
async fn update(
    connect: &Connect,
    instance_id: &str,
    association_id: &str,
    resource_type: &str,
    config: Value,
) -> Answer {
    connect
        .send_answer(
            "POST",
            &format!(
                "/instance/{instance_id}/storage-config/{association_id}?resourceType={resource_type}"
            ),
            Some(json!({ "StorageConfig": config })),
        )
        .await
}

/// `DescribeInstanceStorageConfig`:
/// `GET /instance/{InstanceId}/storage-config/{AssociationId}?resourceType=…`.
async fn describe(
    connect: &Connect,
    instance_id: &str,
    association_id: &str,
    resource_type: &str,
) -> Answer {
    connect
        .send_answer(
            "GET",
            &format!(
                "/instance/{instance_id}/storage-config/{association_id}?resourceType={resource_type}"
            ),
            None,
        )
        .await
}

/// `ListInstanceStorageConfigs`:
/// `GET /instance/{InstanceId}/storage-configs?resourceType=…`.
async fn list(connect: &Connect, instance_id: &str, resource_type: &str) -> Answer {
    connect
        .send_answer(
            "GET",
            &format!("/instance/{instance_id}/storage-configs?resourceType={resource_type}"),
            None,
        )
        .await
}

/// A well-formed `InstanceStorageConfig` of `storage_type`, carrying the one member
/// that storage type names (`STORAGE_TYPE_CONFIG_MEMBERS`) — so nothing about the
/// configuration itself can be what a refusal is about. `label` keeps two
/// configurations of one storage type apart.
fn storage_config(storage_type: &str, label: &str) -> Value {
    match storage_type {
        "S3" => json!({
            "StorageType": "S3",
            "S3Config": {
                "BucketName": format!("connect-{label}"),
                "BucketPrefix": format!("{label}/data"),
            },
        }),
        "KINESIS_VIDEO_STREAM" => json!({
            "StorageType": "KINESIS_VIDEO_STREAM",
            "KinesisVideoStreamConfig": {
                "Prefix": label,
                "RetentionPeriodHours": 48,
                "EncryptionConfig": {
                    "EncryptionType": "KMS",
                    "KeyId": format!("arn:aws:kms:us-east-1:000000000000:key/{label}"),
                },
            },
        }),
        "KINESIS_STREAM" => json!({
            "StorageType": "KINESIS_STREAM",
            "KinesisStreamConfig": {
                "StreamArn": format!("arn:aws:kinesis:us-east-1:000000000000:stream/{label}"),
            },
        }),
        "KINESIS_FIREHOSE" => json!({
            "StorageType": "KINESIS_FIREHOSE",
            "KinesisFirehoseConfig": {
                "FirehoseArn":
                    format!("arn:aws:firehose:us-east-1:000000000000:deliverystream/{label}"),
            },
        }),
        other => panic!("the model names the storage type {other}, which this suite cannot build"),
    }
}

/// The `Message` member of an answered error — the member name the model gives it.
fn message_of(body: &Value) -> String {
    body["Message"].as_str().unwrap_or_default().to_string()
}

/// A readable label for one pairing, derived from the resource type.
fn label_for(resource_type: &str, suffix: &str) -> String {
    format!(
        "{}-{suffix}",
        resource_type.to_lowercase().replace('_', "-")
    )
}

/// The storage types the service says store `resource_type`.
fn supported(resource_type: &str) -> &'static [&'static str] {
    RESOURCE_TYPE_STORAGE_TYPES
        .iter()
        .copied()
        .find(|(candidate, _)| *candidate == resource_type)
        .unwrap_or_else(|| panic!("the resource type {resource_type} names no storage types"))
        .1
}

/// The refusal AWS words for a storage type that does not store this resource type:
/// fixed text plus the request's own `ResourceType`.
fn unsupported_message(resource_type: &str) -> String {
    format!("Storage type not supported for ResourceType: {resource_type}")
}

/// The catalog is written by hand, so it is pinned to the model's own value lists: an
/// entry naming anything else, or a modelled resource type with no entry at all, is a
/// stale catalog rather than a failing emulator.
#[test]
fn the_catalog_covers_every_modelled_resource_type_and_names_only_modelled_storage_types() {
    for resource_type in INSTANCE_STORAGE_RESOURCE_TYPE_VALUES {
        let entries = RESOURCE_TYPE_STORAGE_TYPES
            .iter()
            .filter(|(candidate, _)| candidate == resource_type)
            .count();
        assert_eq!(
            entries, 1,
            "case {resource_type:?}: expected exactly one catalog entry, got {entries}"
        );
    }
    for (resource_type, storage_types) in RESOURCE_TYPE_STORAGE_TYPES {
        assert!(
            INSTANCE_STORAGE_RESOURCE_TYPE_VALUES.contains(&resource_type),
            "case {resource_type:?}: InstanceStorageResourceType does not name it"
        );
        assert!(
            !storage_types.is_empty(),
            "case {resource_type:?}: expected at least one storage type, got none"
        );
        for storage_type in storage_types {
            assert!(
                STORAGE_TYPE_VALUES.contains(storage_type),
                "case {resource_type:?}: StorageType does not name {storage_type}"
            );
            assert!(
                STORAGE_TYPE_CONFIG_MEMBERS
                    .iter()
                    .any(|(named, _, _)| named == storage_type),
                "case {resource_type:?}: no configuration member is paired with {storage_type}"
            );
        }
    }
}

/// The whole cross product of the two modelled value lists: every storage type the
/// catalog does not pair with a resource type is refused for it with the modelled
/// invalid-request error and AWS's message, and every one it does pair with associates.
///
/// The rows span the resource types the model names — including the ones the other
/// storage suites never associate (`SCHEDULED_REPORTS`, `CONTACT_EVALUATIONS`, the
/// deprecated `REAL_TIME_CONTACT_ANALYSIS_SEGMENTS`) — against all four storage types.
#[tokio::test]
async fn an_unsupported_storage_type_is_an_invalid_request_for_every_resource_type() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("storage-type-compatibility"))
        .await;

    for resource_type in INSTANCE_STORAGE_RESOURCE_TYPE_VALUES {
        let supported_here = supported(resource_type);
        for storage_type in STORAGE_TYPE_VALUES {
            let case = format!("{resource_type} stored in {storage_type}");
            let config = storage_config(storage_type, &label_for(resource_type, "offered"));
            let answer = associate(
                &connect,
                &instance_id,
                json!({ "ResourceType": resource_type, "StorageConfig": config }),
            )
            .await;

            if supported_here.contains(storage_type) {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected a supported pairing to answer HTTP 200, got {} {}",
                    answer.status, answer.body
                );
                // Leave the resource type free for the next storage type of this row,
                // so every pairing is offered to an instance that holds nothing for it.
                let association_id = answer.body["AssociationId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected an AssociationId, got {}", answer.body)
                    })
                    .to_string();
                let removed = connect
                    .send_answer(
                        "DELETE",
                        &format!(
                            "/instance/{instance_id}/storage-config/{association_id}\
                             ?resourceType={resource_type}"
                        ),
                        None,
                    )
                    .await;
                assert_eq!(
                    removed.status, 200,
                    "case {case:?}: expected the association to be removable, got {} {}",
                    removed.status, removed.body
                );
                continue;
            }

            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400 for an unsupported storage type, got {} {}",
                answer.status, answer.body
            );
            assert!(
                answer.error_code.contains("InvalidRequestException"),
                "case {case:?}: expected InvalidRequestException, got {:?} {}",
                answer.error_code,
                answer.body
            );
            let message = message_of(&answer.body);
            assert_eq!(
                message,
                unsupported_message(resource_type),
                "case {case:?}: expected the message {:?}, got {message:?}",
                unsupported_message(resource_type)
            );
        }
    }
}

/// The gate reads no state: an unsupported storage type is refused the same way once
/// the resource type ALREADY holds an association, so the refusal is the invalid
/// request and never the duplicate-association conflict — and the association it
/// already holds is left exactly as it was.
#[tokio::test]
async fn an_unsupported_storage_type_is_refused_before_the_duplicate_association_conflict() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("storage-type-gate-order"))
        .await;

    for resource_type in INSTANCE_STORAGE_RESOURCE_TYPE_VALUES {
        let supported_here = supported(resource_type);
        let held = supported_here[0];
        let stored_config = storage_config(held, &label_for(resource_type, "held"));
        let associated = associate(
            &connect,
            &instance_id,
            json!({ "ResourceType": resource_type, "StorageConfig": stored_config.clone() }),
        )
        .await;
        assert_eq!(
            associated.status, 200,
            "case {resource_type:?}: expected the first association to answer HTTP 200, got {} {}",
            associated.status, associated.body
        );
        let association_id = associated.body["AssociationId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {resource_type:?}: expected an AssociationId, got {}",
                    associated.body
                )
            })
            .to_string();

        for storage_type in STORAGE_TYPE_VALUES {
            let case = format!("{resource_type} already associated, now offered {storage_type}");
            let config = storage_config(storage_type, &label_for(resource_type, "second"));
            let answer = associate(
                &connect,
                &instance_id,
                json!({ "ResourceType": resource_type, "StorageConfig": config }),
            )
            .await;

            if supported_here.contains(storage_type) {
                // A SUPPORTED storage type for a resource type that is already
                // associated is the conflict the gate must not have swallowed.
                assert_eq!(
                    answer.status, 409,
                    "case {case:?}: expected HTTP 409 for a second association, got {} {}",
                    answer.status, answer.body
                );
                assert!(
                    answer.error_code.contains("ResourceConflictException"),
                    "case {case:?}: expected ResourceConflictException, got {:?} {}",
                    answer.error_code,
                    answer.body
                );
            } else {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400 whatever the instance already holds, \
                     got {} {}",
                    answer.status, answer.body
                );
                assert!(
                    answer.error_code.contains("InvalidRequestException"),
                    "case {case:?}: expected InvalidRequestException rather than a state \
                     conflict, got {:?} {}",
                    answer.error_code,
                    answer.body
                );
                let message = message_of(&answer.body);
                assert_eq!(
                    message,
                    unsupported_message(resource_type),
                    "case {case:?}: expected the message {:?}, got {message:?}",
                    unsupported_message(resource_type)
                );
            }

            // Whichever way it was refused, the refused call stored nothing: the
            // resource type still lists exactly the one association it held.
            let listed = list(&connect, &instance_id, resource_type).await;
            let configs = listed.body["StorageConfigs"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a StorageConfigs list, got {}",
                        listed.body
                    )
                })
                .clone();
            let mut expected = stored_config.clone();
            expected["AssociationId"] = json!(association_id);
            assert_eq!(
                configs,
                vec![expected.clone()],
                "case {case:?}: expected exactly [{expected}], got {configs:?}"
            );
        }

        // An idempotency token cannot get past the gate either: the token that made the
        // association carrying an unsupported configuration is not that association.
        let unsupported_here = STORAGE_TYPE_VALUES
            .iter()
            .find(|storage_type| !supported_here.contains(storage_type))
            .expect("no resource type is stored in every storage type");
        let token = format!("token-{resource_type}");
        let with_token = associate(
            &connect,
            &instance_id,
            json!({
                "ResourceType": resource_type,
                "ClientToken": token,
                "StorageConfig": storage_config(unsupported_here, &label_for(resource_type, "token")),
            }),
        )
        .await;
        assert_eq!(
            with_token.status, 400,
            "case {resource_type:?} with a client token: expected HTTP 400, got {} {}",
            with_token.status, with_token.body
        );
    }
}

/// A replacement configuration stores the same resource type, so it is held to the same
/// catalog: `UpdateInstanceStorageConfig` refuses an unsupported storage type with the
/// modelled invalid-request error, and the stored configuration is the one the
/// association was given.
#[tokio::test]
async fn an_update_to_an_unsupported_storage_type_is_refused_and_stores_nothing() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("storage-type-update-gate"))
        .await;

    for resource_type in INSTANCE_STORAGE_RESOURCE_TYPE_VALUES {
        let supported_here = supported(resource_type);
        let stored_config = storage_config(
            supported_here[0],
            &label_for(resource_type, "update-stored"),
        );
        let associated = associate(
            &connect,
            &instance_id,
            json!({ "ResourceType": resource_type, "StorageConfig": stored_config.clone() }),
        )
        .await;
        assert_eq!(
            associated.status, 200,
            "case {resource_type:?}: expected the association to answer HTTP 200, got {} {}",
            associated.status, associated.body
        );
        let association_id = associated.body["AssociationId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {resource_type:?}: expected an AssociationId, got {}",
                    associated.body
                )
            })
            .to_string();

        for storage_type in STORAGE_TYPE_VALUES {
            if supported_here.contains(storage_type) {
                continue;
            }
            let case = format!("{resource_type} updated to {storage_type}");
            let answer = update(
                &connect,
                &instance_id,
                &association_id,
                resource_type,
                storage_config(storage_type, &label_for(resource_type, "update-offered")),
            )
            .await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} {}",
                answer.status, answer.body
            );
            assert!(
                answer.error_code.contains("InvalidRequestException"),
                "case {case:?}: expected InvalidRequestException, got {:?} {}",
                answer.error_code,
                answer.body
            );
            let message = message_of(&answer.body);
            assert_eq!(
                message,
                unsupported_message(resource_type),
                "case {case:?}: expected the message {:?}, got {message:?}",
                unsupported_message(resource_type)
            );

            let read = describe(&connect, &instance_id, &association_id, resource_type).await;
            let mut expected = stored_config.clone();
            expected["AssociationId"] = json!(association_id);
            assert_eq!(
                read.body["StorageConfig"], expected,
                "case {case:?}: expected the refused update to leave {expected}, got {}",
                read.body["StorageConfig"]
            );
        }

        // Replacing it with ANOTHER supported storage type, where the catalog names
        // one, is still served: the gate refuses the unsupported change only.
        if let Some(other) = supported_here.get(1) {
            let case = format!("{resource_type} updated to {other}");
            let replacement = storage_config(other, &label_for(resource_type, "update-replacement"));
            let answer = update(
                &connect,
                &instance_id,
                &association_id,
                resource_type,
                replacement.clone(),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected HTTP 200, got {} {}",
                answer.status, answer.body
            );
            let read = describe(&connect, &instance_id, &association_id, resource_type).await;
            let mut expected = replacement;
            expected["AssociationId"] = json!(association_id);
            assert_eq!(
                read.body["StorageConfig"], expected,
                "case {case:?}: expected the stored config {expected}, got {}",
                read.body["StorageConfig"]
            );
        }
    }
}
