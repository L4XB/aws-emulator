// SPDX-License-Identifier: CC0-1.0

//! Verify that regional writes to account settings do not leak to a second Region.

use super::ec2_query::{call, emulator};
use super::wire::{child, child_text, document, param, Param};
use smithy_server_runtime::MultiServiceRouter;

const EAST: &str = "us-east-1";
const WEST: &str = "us-west-2";

async fn ok(router: &MultiServiceRouter, region: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(status, 200, "{region} {action}: {body}");
    body
}

async fn enabled(router: &MultiServiceRouter, region: &str) -> bool {
    let body = ok(router, region, "GetSerialConsoleAccessStatus", &[]).await;
    let doc = document(region, &body);
    child_text(doc.root_element(), "serialConsoleAccessEnabled")
        .unwrap()
        .parse()
        .unwrap()
}

async fn metadata(router: &MultiServiceRouter, region: &str, field: &str) -> Option<String> {
    let body = ok(router, region, "GetInstanceMetadataDefaults", &[]).await;
    let doc = document(region, &body);
    child_text(child(doc.root_element(), "accountLevel").unwrap(), field)
}

#[tokio::test]
async fn serial_console_is_independent_in_each_region() {
    let (router, _) = emulator();
    assert!(!enabled(&router, EAST).await);
    ok(&router, WEST, "EnableSerialConsoleAccess", &[]).await;
    assert!(enabled(&router, WEST).await);
    assert!(!enabled(&router, EAST).await);
    ok(&router, EAST, "EnableSerialConsoleAccess", &[]).await;
    ok(&router, WEST, "DisableSerialConsoleAccess", &[]).await;
    assert!(!enabled(&router, WEST).await);
    assert!(enabled(&router, EAST).await);
    assert!(!enabled(&router, "eu-west-1").await);
}

#[tokio::test]
async fn metadata_updates_merge_and_clear_only_in_the_selected_region() {
    let (router, _) = emulator();
    let modify = "ModifyInstanceMetadataDefaults";
    ok(
        &router,
        WEST,
        modify,
        &[
            param("HttpTokens", "required"),
            param("HttpPutResponseHopLimit", "3"),
        ],
    )
    .await;
    assert_eq!(metadata(&router, EAST, "httpTokens").await, None);
    ok(&router, EAST, modify, &[param("HttpTokens", "optional")]).await;
    assert_eq!(
        metadata(&router, EAST, "httpPutResponseHopLimit").await,
        None
    );
    assert_eq!(
        metadata(&router, WEST, "httpTokens").await.as_deref(),
        Some("required")
    );
    ok(
        &router,
        WEST,
        modify,
        &[param("HttpTokens", "no-preference")],
    )
    .await;
    assert_eq!(metadata(&router, WEST, "httpTokens").await, None);
    assert_eq!(
        metadata(&router, WEST, "httpPutResponseHopLimit")
            .await
            .as_deref(),
        Some("3")
    );
    ok(
        &router,
        WEST,
        modify,
        &[param("HttpPutResponseHopLimit", "-1")],
    )
    .await;
    assert_eq!(
        metadata(&router, WEST, "httpPutResponseHopLimit").await,
        None
    );
    assert_eq!(
        metadata(&router, EAST, "httpTokens").await.as_deref(),
        Some("optional")
    );
}
