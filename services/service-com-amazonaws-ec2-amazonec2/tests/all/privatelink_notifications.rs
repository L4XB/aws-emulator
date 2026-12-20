// SPDX-License-Identifier: CC0-1.0

//! EC2 Query lifecycle for a service-wide subscription with a changing event mask.

use super::ec2_query::{call, element, elements, error_code};
use super::wire::{param, Param};
use smithy_server_runtime::MultiServiceRouter;

const REGION: &str = "us-east-1";
const ADD: &str = "CreateVpcEndpointConnectionNotification";
const LIST: &str = "DescribeVpcEndpointConnectionNotifications";
const EDIT: &str = "ModifyVpcEndpointConnectionNotification";
const REMOVE: &str = "DeleteVpcEndpointConnectionNotifications";

async fn ok(router: &MultiServiceRouter, op: &str, values: &[Param]) -> String {
    let (status, body) = call(router, REGION, op, values).await;
    assert_eq!(status, 200, "{op}: {body}");
    body
}

async fn setup() -> (MultiServiceRouter, Vec<Param>) {
    let (router, _engine) = super::ec2_query::emulator();
    let account = engine::emulator_account_id();
    let arn = format!("arn:aws:elasticloadbalancing:{REGION}:{account}:loadbalancer/net/warehouse/0123456789abcdef");
    let body = ok(
        &router,
        "CreateVpcEndpointServiceConfiguration",
        &[
            param("NetworkLoadBalancerArn.1", &arn),
            param("AcceptanceRequired", "true"),
        ],
    )
    .await;
    let service = element(&body, "serviceId").unwrap();
    (
        router,
        vec![
            param("ServiceId", &service),
            param(
                "ConnectionNotificationArn",
                &format!("arn:aws:sns:{REGION}:{account}:loss"),
            ),
            param("ConnectionEvents.1", "Reject"),
            param("ConnectionEvents.2", "Delete"),
            param("ClientToken", "one-window"),
        ],
    )
}

#[tokio::test]
async fn a_registration_survives_retry_and_mask_changes_then_disappears() {
    let (router, params) = setup().await;
    let created = ok(&router, ADD, &params).await;
    let id = element(&created, "connectionNotificationId").unwrap();
    assert_eq!(
        element(&created, "clientToken").as_deref(),
        Some("one-window")
    );
    assert_eq!(
        element(&ok(&router, ADD, &params).await, "connectionNotificationId"),
        Some(id.clone())
    );
    let listing = ok(&router, LIST, &[]).await;
    assert_eq!(
        elements(&listing, "connectionNotificationId"),
        vec![id.clone()]
    );
    assert_eq!(
        element(&listing, "connectionNotificationState").as_deref(),
        Some("Enabled")
    );
    assert!(listing.contains(">Delete<") && listing.contains(">Reject<"));
    let edit = [
        param("ConnectionNotificationId", &id),
        param("ConnectionEvents.1", "Accept"),
    ];
    ok(&router, EDIT, &edit).await;
    let updated = ok(&router, LIST, &[]).await;
    assert!(
        updated.contains(">Accept<")
            && !updated.contains(">Delete<")
            && !updated.contains(">Reject<")
    );
    let removed = ok(&router, REMOVE, &[param("ConnectionNotificationId.1", &id)]).await;
    assert!(!removed.contains("<error>"));
    assert!(elements(&ok(&router, LIST, &[]).await, "connectionNotificationId").is_empty());
}

#[tokio::test]
async fn changed_retry_invalid_edit_and_dry_run_leave_the_original_untouched() {
    let (router, mut params) = setup().await;
    let id = element(&ok(&router, ADD, &params).await, "connectionNotificationId").unwrap();
    params[2] = param("ConnectionEvents.1", "Accept");
    let (status, body) = call(&router, REGION, ADD, &params).await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(error_code(&body), "IdempotentParameterMismatch");
    let (status, _) = call(
        &router,
        REGION,
        EDIT,
        &[
            param("ConnectionNotificationId", &id),
            param("ConnectionEvents.1", "Unknown"),
        ],
    )
    .await;
    assert_eq!(status, 400);
    let (_, body) = call(
        &router,
        REGION,
        REMOVE,
        &[
            param("ConnectionNotificationId.1", &id),
            param("DryRun", "true"),
        ],
    )
    .await;
    assert_eq!(error_code(&body), "DryRunOperation");
    let listing = ok(&router, LIST, &[]).await;
    assert_eq!(elements(&listing, "connectionNotificationId"), vec![id]);
    assert!(
        listing.contains(">Delete<")
            && listing.contains(">Reject<")
            && !listing.contains(">Accept<")
    );
}
#[tokio::test]
async fn retarget_only_preserves_mask_and_batch_delete_reports_missing_items() {
    let (router, params) = setup().await;
    let mut dry = params.clone();
    dry.push(param("DryRun", "true"));
    let (_, body) = call(&router, REGION, ADD, &dry).await;
    assert_eq!(error_code(&body), "DryRunOperation");
    assert!(elements(&ok(&router, LIST, &[]).await, "connectionNotificationId").is_empty());
    let id = element(&ok(&router, ADD, &params).await, "connectionNotificationId").unwrap();
    let account = engine::emulator_account_id();
    let topic = format!("arn:aws:sns:{REGION}:{account}:loss-v2");
    ok(
        &router,
        EDIT,
        &[
            param("ConnectionNotificationId", &id),
            param("ConnectionNotificationArn", &topic),
        ],
    )
    .await;
    let listing = ok(&router, LIST, &[]).await;
    assert_eq!(
        element(&listing, "connectionNotificationArn").as_deref(),
        Some(topic.as_str())
    );
    assert!(listing.contains(">Delete<") && listing.contains(">Reject<"));
    let missing = "vpce-nfn-abcde12345abcdef0";
    let removed = ok(
        &router,
        REMOVE,
        &[
            param("ConnectionNotificationId.1", &id),
            param("ConnectionNotificationId.2", missing),
        ],
    )
    .await;
    assert_eq!(elements(&removed, "resourceId"), vec![missing.to_owned()]);
    assert!(elements(&ok(&router, LIST, &[]).await, "connectionNotificationId").is_empty());
}
