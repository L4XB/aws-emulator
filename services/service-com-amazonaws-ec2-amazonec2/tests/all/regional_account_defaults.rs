// SPDX-License-Identifier: CC0-1.0

//! Regional account state observed through EC2 Query, including instance launch inheritance.
use super::ec2_query::{call, emulator};
use super::wire::{child_text, document, param, set_items, Param};
use smithy_server_runtime::MultiServiceRouter;

const EAST: &str = "us-east-1";
const WEST: &str = "us-west-2";

async fn ok(router: &MultiServiceRouter, region: &str, action: &str, fields: &[Param]) -> String {
    let (status, body) = call(router, region, action, fields).await;
    assert_eq!(status, 200, "{region} {action} {body}");
    body
}

fn member(body: &str, name: &str) -> Option<String> {
    let xml = document("regional account defaults", body);
    xml.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == name)
        .and_then(|n| n.text())
        .map(str::to_owned)
}

async fn enabled(router: &MultiServiceRouter, region: &str) -> bool {
    let body = ok(router, region, "GetSerialConsoleAccessStatus", &[]).await;
    member(&body, "serialConsoleAccessEnabled")
        .unwrap()
        .parse()
        .unwrap()
}

#[tokio::test]
async fn serial_console_opt_in_and_opt_out_are_regional() {
    for (writer, peer) in [(EAST, WEST), (WEST, EAST)] {
        let (router, _) = emulator();
        assert!(!enabled(&router, writer).await);
        assert!(!enabled(&router, peer).await);
        ok(&router, writer, "EnableSerialConsoleAccess", &[]).await;
        assert!(enabled(&router, writer).await);
        assert!(!enabled(&router, peer).await);
        ok(&router, peer, "EnableSerialConsoleAccess", &[]).await;
        ok(&router, writer, "DisableSerialConsoleAccess", &[]).await;
        assert!(!enabled(&router, writer).await);
        assert!(enabled(&router, peer).await);
    }
}

async fn modify(router: &MultiServiceRouter, region: &str, fields: &[Param]) {
    ok(router, region, "ModifyInstanceMetadataDefaults", fields).await;
}

async fn reported(router: &MultiServiceRouter, region: &str) -> Vec<Option<String>> {
    let body = ok(router, region, "GetInstanceMetadataDefaults", &[]).await;
    [
        "httpTokens",
        "httpPutResponseHopLimit",
        "httpEndpoint",
        "instanceMetadataTags",
        "httpTokensEnforced",
    ]
    .map(|name| member(&body, name))
    .to_vec()
}

#[tokio::test]
async fn metadata_partial_updates_and_clears_are_regional() {
    for (writer, peer) in [(EAST, WEST), (WEST, EAST)] {
        let (router, _) = emulator();
        let initial = reported(&router, peer).await;
        modify(
            &router,
            writer,
            &[
                param("HttpTokens", "required"),
                param("HttpPutResponseHopLimit", "2"),
                param("HttpEndpoint", "enabled"),
                param("InstanceMetadataTags", "disabled"),
                param("HttpTokensEnforced", "enabled"),
            ],
        )
        .await;
        let mut written = reported(&router, writer).await;
        assert_eq!(
            written,
            ["required", "2", "enabled", "disabled", "enabled"].map(|v| Some(v.to_owned()))
        );
        assert_eq!(reported(&router, peer).await, initial);
        modify(&router, peer, &[param("HttpPutResponseHopLimit", "4")]).await;
        let mut other = initial.clone();
        other[1] = Some("4".into());
        assert_eq!(reported(&router, peer).await, other);
        assert_eq!(reported(&router, writer).await, written);
        modify(&router, writer, &[param("HttpPutResponseHopLimit", "-1")]).await;
        written[1] = None;
        assert_eq!(reported(&router, writer).await, written);
        assert_eq!(reported(&router, peer).await, other);
        modify(&router, peer, &[param("HttpPutResponseHopLimit", "-1")]).await;
        assert_eq!(reported(&router, peer).await, initial);
        assert_eq!(reported(&router, writer).await, written);
    }
}

async fn launch(router: &MultiServiceRouter, region: &str, hop: Option<&str>) -> String {
    let images = ok(router, region, "DescribeImages", &[]).await;
    let xml = document("regional AMI", &images);
    let id = set_items(xml.root_element(), "imagesSet")
        .into_iter()
        .find_map(|v| child_text(v, "imageId"))
        .expect("an image in the requested region");
    let mut fields = vec![
        param("ImageId", &id),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    if let Some(value) = hop {
        fields.push(param("MetadataOptions.HttpPutResponseHopLimit", value));
    }
    let instance = ok(router, region, "RunInstances", &fields).await;
    member(&instance, "instanceId").unwrap()
}

#[tokio::test]
async fn instances_inherit_only_their_launch_regions_defaults() {
    let (router, _) = emulator();
    modify(
        &router,
        EAST,
        &[
            param("HttpTokens", "required"),
            param("HttpPutResponseHopLimit", "2"),
        ],
    )
    .await;
    modify(
        &router,
        WEST,
        &[
            param("HttpTokens", "optional"),
            param("HttpPutResponseHopLimit", "4"),
        ],
    )
    .await;
    let east = launch(&router, EAST, None).await;
    let west = launch(&router, WEST, None).await;
    let explicit = launch(&router, EAST, Some("7")).await;
    modify(&router, EAST, &[param("HttpPutResponseHopLimit", "3")]).await;
    let later = launch(&router, EAST, None).await;
    for (region, id, tokens, hop) in [
        (EAST, east, "required", "2"),
        (WEST, west, "optional", "4"),
        (EAST, explicit, "required", "7"),
        (EAST, later, "required", "3"),
    ] {
        let data = ok(
            &router,
            region,
            "DescribeInstances",
            &[param("InstanceId.1", &id)],
        )
        .await;
        assert_eq!(member(&data, "instanceId").as_deref(), Some(id.as_str()));
        assert_eq!(member(&data, "httpTokens").as_deref(), Some(tokens));
        assert_eq!(
            member(&data, "httpPutResponseHopLimit").as_deref(),
            Some(hop)
        );
    }
}

#[tokio::test]
async fn regional_caps_preserve_existing_settings_and_reuse_cleared_slots() {
    use service_com_amazonaws_ec2_amazonec2::state::MAX_ACCOUNT_SETTING_REGIONS;
    let (router, _) = emulator();
    let setting = [param("HttpTokens", "required")];
    let clear = [param("HttpTokens", "no-preference")];
    let first = "ap-slot0-1";
    for n in 0..MAX_ACCOUNT_SETTING_REGIONS {
        let region = format!("ap-slot{n}-1");
        ok(&router, &region, "EnableSerialConsoleAccess", &[]).await;
        modify(&router, &region, &setting).await;
    }
    ok(&router, first, "EnableSerialConsoleAccess", &[]).await;
    modify(&router, first, &setting).await;
    for (action, fields) in [
        ("EnableSerialConsoleAccess", &[][..]),
        ("ModifyInstanceMetadataDefaults", &setting[..]),
    ] {
        let (status, body) = call(&router, EAST, action, fields).await;
        assert_eq!(status, 503, "{body}");
        assert_eq!(super::ec2_query::error_code(&body), "RequestLimitExceeded");
    }
    assert!(enabled(&router, first).await);
    assert!(!enabled(&router, EAST).await);
    assert_eq!(
        reported(&router, first).await[0].as_deref(),
        Some("required")
    );
    assert!(reported(&router, EAST).await.iter().all(Option::is_none));
    modify(&router, EAST, &clear).await;
    modify(&router, first, &clear).await;
    modify(&router, EAST, &setting).await;
    assert!(reported(&router, first).await.iter().all(Option::is_none));
    assert_eq!(
        reported(&router, EAST).await[0].as_deref(),
        Some("required")
    );
    assert!(enabled(&router, first).await);
    ok(&router, first, "DisableSerialConsoleAccess", &[]).await;
    ok(&router, EAST, "EnableSerialConsoleAccess", &[]).await;
    assert!(enabled(&router, EAST).await);
    assert!(!enabled(&router, first).await);
}

#[test]
fn scaling_launch_templates_inherit_per_field_from_the_requested_region() {
    use ec2::ops::types::RequestLaunchTemplateData;
    use ec2::state::{AccountInstanceMetadataDefaults, ComAmazonawsEc2Amazonec2State};
    use service_com_amazonaws_ec2_amazonec2 as ec2;

    let mut store = ComAmazonawsEc2Amazonec2State::default();
    for (region, tokens, hops) in [(EAST, "required", 2), (WEST, "optional", 4)] {
        store.set_instance_metadata_defaults(
            region,
            AccountInstanceMetadataDefaults {
                http_tokens: Some(tokens),
                http_put_response_hop_limit: Some(hops),
                ..Default::default()
            },
        );
    }
    let mut template = RequestLaunchTemplateData::default();
    for (region, tokens, hops) in [(EAST, "required", 2), (WEST, "optional", 4)] {
        let detail = store.launch_template_instance_detail(&template, None, region);
        assert_eq!(
            (detail.http_tokens, detail.http_put_response_hop_limit),
            (tokens, hops)
        );
    }
    template
        .metadata_options
        .get_or_insert_with(Default::default)
        .http_tokens = Some("required".into());
    let west = store.launch_template_instance_detail(&template, None, WEST);
    assert_eq!(
        (west.http_tokens, west.http_put_response_hop_limit),
        ("required", 4)
    );
    assert_eq!(
        store.instance_metadata_defaults(WEST).http_tokens,
        Some("optional")
    );
}
