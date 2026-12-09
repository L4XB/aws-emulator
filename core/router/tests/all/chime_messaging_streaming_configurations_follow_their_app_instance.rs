// SPDX-License-Identifier: CC0-1.0

//! WHEN Chime SDK Messaging is asked about the data streaming configurations of an app
//! instance, the service that OWNS app instances decides whether there is an app instance to
//! answer about at all.
//!
//! RULE: **a request addressed in an app instance's scope is answered against the app
//! instance the Chime SDK family holds under that `AppInstanceArn`: while Chime SDK Identity
//! holds it the setting is read and written, and once it holds none — an ARN nothing ever
//! created, or an app instance it has deleted — the call is refused permanently with the
//! modelled `ForbiddenException` (HTTP 403, `Code` `Forbidden`), stating that the supplied
//! App Instance ARN is invalid in the first case and that the App Instance has been
//! suspended or deleted in the second.** An empty `StreamingConfigurations` list is what an
//! app instance that EXISTS and streams under nothing is reported with, so it is never the
//! answer for one that is not there.
//!
//! Only a cross-service suite can pin it: the app instance is created and deleted by one
//! crate and the refusal is served by another, off the directory the owner publishes. The
//! messaging crate's own `messaging_streaming_configurations` suite seeds that directory
//! itself, so it can prove what the service makes of each standing but not that a real
//! `CreateAppInstance` and `DeleteAppInstance` put the app instance in it.

use serde_json::{json, Value};

// The two services on one engine, the wire call, the hosts they answer on and the error-shape
// reader are stated once by the suite about the family's other identity hand-off, so this one
// shares them rather than building a second harness.
use crate::chime_app_instance_admin_authorization::{
    build_identity_and_messaging_router, call, Reply, IDENTITY_HOST, MESSAGING_HOST,
};
// Percent-encoding for one URI path segment, as an AWS SDK encodes an `@httpLabel`.
use crate::cloudfront_key_value_store_handshake::segment as encode;

/// The `Message` an app-instance ARN the family holds nothing under is refused with: fixed
/// text naming no value from the request.
const INVALID_APP_INSTANCE_ARN: &str =
    "An invalid App Instance ARN was supplied for the input parameter.";

/// The `Message` an app instance the family HELD and holds no longer is refused with.
const SUSPENDED_OR_DELETED_APP_INSTANCE: &str = "App Instance has been suspended or deleted.";

/// An `AppInstanceArn` of this account and Region that no `CreateAppInstance` ever minted —
/// the one ARN here this suite writes itself, because there is no create to take it from.
const UNCREATED_APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/absent";

/// The Amazon Kinesis data stream a setting names. No Kinesis is mounted in this suite, so
/// nothing is established about the stream and the messaging service refuses nothing on it —
/// that half of the contract is
/// `chime_messaging_streaming_configurations_resolve_in_kinesis.rs`.
const STREAM: &str = "arn:aws:kinesis:us-east-1:111122223333:stream/chime-data";

/// The path all three streaming-configuration operations address one app instance's setting
/// at.
fn path(app_instance_arn: &str) -> String {
    format!(
        "/app-instances/{}/streaming-configurations",
        encode(app_instance_arn)
    )
}

/// The `Message` an answer states, under either spelling a refusal here can carry.
fn message_of(reply: &Reply) -> &str {
    reply
        .body
        .get("Message")
        .or_else(|| reply.body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
}

/// Create an app instance through Chime SDK Identity and answer the ARN it minted.
async fn create_app_instance(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> String {
    let created = call(
        router,
        IDENTITY_HOST,
        None,
        "POST",
        "/app-instances",
        Some(json!({ "Name": name, "ClientRequestToken": format!("instance-{name}") })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "CreateAppInstance({name}) must answer 201, got {} {:?}",
        created.status, created.body
    );
    created.body["AppInstanceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateAppInstance({name}) returns an AppInstanceArn"))
        .to_string()
}

/// The three operations of the surface, each answered for `app_instance_arn`.
async fn every_operation(
    router: &smithy_server_runtime::MultiServiceRouter,
    app_instance_arn: &str,
) -> Vec<(&'static str, Reply)> {
    let configurations = json!({
        "StreamingConfigurations": [{ "DataType": "Channel", "ResourceArn": STREAM }],
    });
    vec![
        (
            "GetMessagingStreamingConfigurations",
            call(
                router,
                MESSAGING_HOST,
                None,
                "GET",
                &path(app_instance_arn),
                None,
            )
            .await,
        ),
        (
            "PutMessagingStreamingConfigurations",
            call(
                router,
                MESSAGING_HOST,
                None,
                "PUT",
                &path(app_instance_arn),
                Some(configurations),
            )
            .await,
        ),
        (
            "DeleteMessagingStreamingConfigurations",
            call(
                router,
                MESSAGING_HOST,
                None,
                "DELETE",
                &path(app_instance_arn),
                None,
            )
            .await,
        ),
    ]
}

/// Assert that every operation of the surface refuses `app_instance_arn` with `sentence`.
async fn refused(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    app_instance_arn: &str,
    sentence: &str,
) {
    for (operation, reply) in every_operation(router, app_instance_arn).await {
        assert_eq!(
            reply.status, 403,
            "case {case:?}: {operation} must refuse it with 403, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "ForbiddenException",
            "case {case:?}: {operation} must name the modelled ForbiddenException, got {:?}",
            reply.body
        );
        assert_eq!(
            reply.body["Code"],
            json!("Forbidden"),
            "case {case:?}: {operation} must carry the modelled Code Forbidden, got {:?}",
            reply.body
        );
        assert_eq!(
            message_of(&reply),
            sentence,
            "case {case:?}: {operation} must state {sentence:?}, got {:?}",
            message_of(&reply)
        );
    }
}

#[tokio::test]
async fn the_streaming_configurations_surface_follows_the_app_instance_identity_holds() {
    let router = build_identity_and_messaging_router();
    // Two app instances created the same way: the one whose instance is deleted below, and
    // the control whose answers that deletion must leave exactly as they are.
    let deleted = create_app_instance(&router, "streaming-deleted").await;
    let kept = create_app_instance(&router, "streaming-kept").await;

    // While Chime SDK Identity holds them, the setting is written and read back for each.
    for (case, app_instance) in [("deleted later", &deleted), ("kept", &kept)] {
        let stored = call(
            &router,
            MESSAGING_HOST,
            None,
            "PUT",
            &path(app_instance),
            Some(json!({
                "StreamingConfigurations": [{ "DataType": "Channel", "ResourceArn": STREAM }],
            })),
        )
        .await;
        assert_eq!(
            stored.status, 200,
            "case {case:?}: the Put must be served for an app instance Identity holds, got {} \
             {:?}",
            stored.status, stored.body
        );
        let read = call(
            &router,
            MESSAGING_HOST,
            None,
            "GET",
            &path(app_instance),
            None,
        )
        .await;
        assert_eq!(
            (read.status, &read.body["StreamingConfigurations"]),
            (
                200,
                &json!([{ "DataType": "Channel", "ResourceArn": STREAM }])
            ),
            "case {case:?}: the read must report the stored setting, got {} {:?}",
            read.status,
            read.body
        );
    }

    // An ARN no create ever minted is refused by every operation of the surface, and nothing
    // of it is stored: the refusal is not a propagation delay but the standing of the ARN.
    refused(
        &router,
        "an app-instance ARN no CreateAppInstance minted",
        UNCREATED_APP_INSTANCE,
        INVALID_APP_INSTANCE_ARN,
    )
    .await;

    // The app instance is deleted through the service that owns it.
    let gone = call(
        &router,
        IDENTITY_HOST,
        None,
        "DELETE",
        &format!("/app-instances/{}", encode(&deleted)),
        None,
    )
    .await;
    assert_eq!(
        gone.status, 204,
        "DeleteAppInstance must answer 204, got {} {:?}",
        gone.status, gone.body
    );

    // Every operation of the surface now refuses it, with the sentence that standing earns —
    // and the first refusal is the one a caller polling for teardown sees, so no wait is
    // needed for it.
    refused(
        &router,
        "an app instance Identity has deleted",
        &deleted,
        SUSPENDED_OR_DELETED_APP_INSTANCE,
    )
    .await;

    // The control: the other app instance is served exactly as before, so what the deletion
    // withdrew is ONE instance's scope and not the surface itself.
    let read = call(&router, MESSAGING_HOST, None, "GET", &path(&kept), None).await;
    assert_eq!(
        (read.status, &read.body["StreamingConfigurations"]),
        (
            200,
            &json!([{ "DataType": "Channel", "ResourceArn": STREAM }])
        ),
        "case {:?}: another app instance's setting must still be reported, got {} {:?}",
        "kept",
        read.status,
        read.body
    );
}
