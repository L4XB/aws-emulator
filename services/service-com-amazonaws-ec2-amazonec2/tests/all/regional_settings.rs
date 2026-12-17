// SPDX-License-Identifier: CC0-1.0

//! Regional account settings through the EC2 Query protocol on one shared router.

use service_com_amazonaws_ec2_amazonec2::state::MAX_ENCRYPTION_BY_DEFAULT_REGIONS;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, emulator, error_code};
use super::wire::{child, child_text, document, param, Param};

const EAST: &str = "us-east-1";
const WEST: &str = "us-west-2";
const ENABLE: &str = "EnableSerialConsoleAccess";
const DISABLE: &str = "DisableSerialConsoleAccess";
const MODIFY: &str = "ModifyInstanceMetadataDefaults";

async fn success(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(status, 200, "{region} {action}: {body}");
    body
}

async fn enabled(router: &MultiServiceRouter, region: &str) -> bool {
    let body = success(router, region, "GetSerialConsoleAccessStatus", &[]).await;
    child_text(
        document(region, &body).root_element(),
        "serialConsoleAccessEnabled",
    )
    .expect("console status")
    .parse()
    .expect("boolean")
}

async fn read_defaults(router: &MultiServiceRouter, region: &str) -> [Option<String>; 4] {
    let body = success(router, region, "GetInstanceMetadataDefaults", &[]).await;
    let xml = document(region, &body);
    let account = child(xml.root_element(), "accountLevel").expect("account defaults");
    [
        "httpTokens",
        "httpEndpoint",
        "httpPutResponseHopLimit",
        "instanceMetadataTags",
    ]
    .map(|field| child_text(account, field))
}

fn fields(values: [&str; 4]) -> Vec<Param> {
    [
        "HttpTokens",
        "HttpEndpoint",
        "HttpPutResponseHopLimit",
        "InstanceMetadataTags",
    ]
    .into_iter()
    .zip(values)
    .map(|(key, value)| param(key, value))
    .collect()
}

#[tokio::test]
async fn enabling_and_disabling_console_access_are_both_regional() {
    for (target, other) in [(EAST, WEST), (WEST, EAST)] {
        let router = emulator().0;
        assert!(!enabled(&router, target).await);
        assert!(!enabled(&router, other).await);
        success(&router, target, ENABLE, &[]).await;
        assert!(enabled(&router, target).await);
        assert!(!enabled(&router, other).await);
        success(&router, other, ENABLE, &[]).await;
        success(&router, target, DISABLE, &[]).await;
        assert!(!enabled(&router, target).await);
        assert!(enabled(&router, other).await);
    }
}

#[tokio::test]
async fn metadata_changes_merge_and_clear_only_the_named_region() {
    let initial = ["optional", "disabled", "1", "enabled"];
    let changed = ["required", "enabled", "2", "disabled"];
    for (target, other) in [(EAST, WEST), (WEST, EAST)] {
        let router = emulator().0;
        success(&router, target, MODIFY, &fields(initial)).await;
        assert_eq!(
            read_defaults(&router, other).await,
            [None, None, None, None]
        );
        success(&router, other, MODIFY, &fields(initial)).await;
        success(&router, target, MODIFY, &fields(changed)).await;
        assert_eq!(
            read_defaults(&router, target).await,
            changed.map(|v| Some(v.into()))
        );
        assert_eq!(
            read_defaults(&router, other).await,
            initial.map(|v| Some(v.into()))
        );
        success(
            &router,
            other,
            MODIFY,
            &[param("HttpTokens", "no-preference")],
        )
        .await;
        let mut partial = initial.map(|v| Some(v.into()));
        partial[0] = None;
        assert_eq!(read_defaults(&router, other).await, partial);
        assert_eq!(
            read_defaults(&router, target).await,
            changed.map(|v| Some(v.into()))
        );
    }
}

#[tokio::test]
async fn regional_limits_allow_updates_and_release_empty_entries() {
    let router = emulator().0;
    let set = [param("HttpTokens", "required")];
    let clear = [param("HttpTokens", "no-preference")];
    for number in 0..MAX_ENCRYPTION_BY_DEFAULT_REGIONS {
        let region = format!("test-region-{number}");
        success(&router, &region, ENABLE, &[]).await;
        success(&router, &region, MODIFY, &set).await;
    }
    for (action, params) in [(ENABLE, &[][..]), (MODIFY, &set[..])] {
        let (status, body) = call(&router, EAST, action, params).await;
        assert_ne!(status, 200);
        assert_eq!(error_code(&body), "RequestLimitExceeded");
        success(&router, "test-region-0", action, params).await;
    }
    assert!(!enabled(&router, EAST).await);
    assert_eq!(read_defaults(&router, EAST).await, [None, None, None, None]);
    success(&router, EAST, MODIFY, &clear).await;
    success(&router, "test-region-0", DISABLE, &[]).await;
    success(&router, "test-region-0", MODIFY, &clear).await;
    success(&router, EAST, ENABLE, &[]).await;
    success(&router, EAST, MODIFY, &set).await;
    assert!(enabled(&router, EAST).await);
    assert_eq!(
        read_defaults(&router, EAST).await[0].as_deref(),
        Some("required")
    );
}

/// Check the consumer, too. Describe the specific instance instead of trusting
/// either the launch request or the account readback.
async fn launch_hop_limit(
    router: &MultiServiceRouter,
    region: &str,
    override_hop: Option<&str>,
) -> String {
    let images = success(router, region, "DescribeImages", &[]).await;
    let image_id = super::ec2_query::element(&images, "imageId").expect("regional AMI");
    let mut launch = vec![
        param("ImageId", &image_id),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    if let Some(value) = override_hop {
        launch.push(param("MetadataOptions.HttpPutResponseHopLimit", value));
    }
    let body = success(router, region, "RunInstances", &launch).await;
    let instance = super::ec2_query::element(&body, "instanceId").expect("launched instance");
    let described = success(
        router,
        region,
        "DescribeInstances",
        &[param("InstanceId.1", &instance)],
    )
    .await;
    assert_eq!(
        super::ec2_query::element(&described, "instanceId"),
        Some(instance)
    );
    super::ec2_query::element(&described, "httpPutResponseHopLimit").expect("effective hop limit")
}

#[tokio::test]
async fn launches_inherit_the_local_preference_and_respect_an_explicit_override() {
    let router = emulator().0;
    for (region, hop) in [(EAST, "3"), (WEST, "4")] {
        success(
            &router,
            region,
            MODIFY,
            &[param("HttpPutResponseHopLimit", hop)],
        )
        .await;
    }
    assert_eq!(launch_hop_limit(&router, EAST, None).await, "3");
    assert_eq!(launch_hop_limit(&router, WEST, None).await, "4");
    assert_eq!(launch_hop_limit(&router, EAST, Some("5")).await, "5");
    assert_eq!(launch_hop_limit(&router, EAST, None).await, "3");
}

#[tokio::test]
async fn template_consumers_use_the_launch_region_even_for_an_empty_template() {
    let (router, engine) = emulator();
    for (region, hop) in [(EAST, "6"), (WEST, "9")] {
        success(
            &router,
            region,
            MODIFY,
            &[param("HttpPutResponseHopLimit", hop)],
        )
        .await;
    }
    let state =
        service_com_amazonaws_ec2_amazonec2::state::service_state(&*engine).expect("EC2 state");
    let store = state.lock();
    let data = Default::default();
    for (region, hop) in [(EAST, 6), (WEST, 9)] {
        let detail = store.launch_template_instance_detail(region, &data, None);
        assert_eq!(detail.http_put_response_hop_limit, hop);
    }
}
