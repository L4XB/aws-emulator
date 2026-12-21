// SPDX-License-Identifier: CC0-1.0

//! The SYSTEM tag an instance launched by an EC2 Fleet carries, driven over the wire the
//! service actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! RULE: an instance a fleet launches is attributed to that fleet by the system tag
//! `aws:ec2:fleet-id`, whose value is the `FleetId` the create answered — which is how a client
//! attributes an instance back to the fleet that made it and how a fleet-scoped tag filter
//! selects one. It is reported BESIDE the tags the request's own `instance` tag specifications
//! ask for, by every report of a resource's tags.
//!
//! The rows below span that class rather than one recorded launch: fleets that launch one and
//! several instances, fleets whose request names instance tags and fleets that name none, and
//! both reports of a tag — `DescribeInstances` and `DescribeTags`.

use std::collections::BTreeMap;

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, FLEET_ID_TAG_KEY, FLEET_TYPE_INSTANT};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};
use super::wire::{child_text, document, param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// An AMI of the published catalog a fresh account can already see, read out of the service's
/// own state so the test cannot invent an id.
fn image_id() -> String {
    Ec2State::default()
        .images
        .keys()
        .next()
        .cloned()
        .expect("a fresh account must publish at least one image")
}

/// One launch template the fleets of this suite place from, as its `LaunchTemplateId`.
async fn launch_template(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "CreateLaunchTemplate",
        &[
            param("LaunchTemplateName", name),
            param("LaunchTemplateData.ImageId", &image_id()),
            param("LaunchTemplateData.InstanceType", "t3.micro"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLaunchTemplate must be served, got {status}: {body}"
    );
    element(&body, "launchTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: no launchTemplateId in {body}"))
}

/// The tags `DescribeInstances` reports for `instance_id`.
async fn instance_tags(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> BTreeMap<String, String> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances must be served, got {status}: {body}"
    );
    let parsed = document(case, &body);
    let mut tags = BTreeMap::new();
    for set in parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "tagSet")
    {
        for item in set.children().filter(roxmltree::Node::is_element) {
            if let (Some(key), Some(value)) = (child_text(item, "key"), child_text(item, "value")) {
                tags.insert(key, value);
            }
        }
    }
    tags
}

/// The tags `DescribeTags` reports for `instance_id`.
async fn described_tags(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> BTreeMap<String, String> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeTags",
        &[
            param("Filter.1.Name", "resource-id"),
            param("Filter.1.Value.1", instance_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeTags must be served, got {status}: {body}"
    );
    elements(&body, "key")
        .into_iter()
        .zip(elements(&body, "value"))
        .collect()
}

/// One row of the table: the case, the capacity the fleet places, and the `instance` tags the
/// request names for what it launches.
type Row = (&'static str, u32, Vec<(&'static str, &'static str)>);

/// RULE: every instance an `instant` fleet launches carries `aws:ec2:fleet-id` naming the
/// fleet that launched it, beside the tags the request asked for, in both reports of a tag.
#[tokio::test]
async fn every_instance_a_fleet_launches_carries_the_fleet_id_system_tag() {
    let (router, _engine) = super::ec2_query::emulator();

    let rows: Vec<Row> = vec![
        ("one instance and no tags of its own", 1, Vec::new()),
        (
            "one instance with a tag of its own",
            1,
            vec![("Name", "fleet-member")],
        ),
        (
            "three instances with two tags of their own",
            3,
            vec![("Name", "fleet-member"), ("stage", "test")],
        ),
    ];

    for (case, capacity, asked) in rows {
        let template_id =
            launch_template(&router, case, &format!("fleet-system-tags-{capacity}-{}", asked.len()))
                .await;
        let mut params = vec![
            param(
                "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                &template_id,
            ),
            param("Type", FLEET_TYPE_INSTANT),
            param(
                "TargetCapacitySpecification.TotalTargetCapacity",
                &capacity.to_string(),
            ),
            param(
                "TargetCapacitySpecification.DefaultTargetCapacityType",
                "on-demand",
            ),
        ];
        if !asked.is_empty() {
            params.push(param("TagSpecification.1.ResourceType", "instance"));
            for (index, (key, value)) in asked.iter().enumerate() {
                let at = index + 1;
                params.push(param(&format!("TagSpecification.1.Tag.{at}.Key"), key));
                params.push(param(&format!("TagSpecification.1.Tag.{at}.Value"), value));
            }
        }
        let (status, body) = call(&router, REGION, "CreateFleet", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateFleet must be served, got {status}: {body}"
        );
        let fleet_id = element(&body, "fleetId")
            .unwrap_or_else(|| panic!("case {case:?}: no fleetId in {body}"));
        let launched = elements(&body, "instanceIds");
        let instance_ids: Vec<String> = document(case, &body)
            .descendants()
            .filter(|node| node.is_element() && node.tag_name().name() == "instanceIds")
            .flat_map(|set| {
                set.children()
                    .filter(roxmltree::Node::is_element)
                    .map(|node| node.text().unwrap_or_default().to_string())
                    .collect::<Vec<String>>()
            })
            .collect();
        assert_eq!(
            instance_ids.len() as u32,
            capacity,
            "case {case:?}: the fleet must report the instances it launched ({launched:?}), got \
             {instance_ids:?}"
        );

        for instance_id in &instance_ids {
            let reported = instance_tags(&router, case, instance_id).await;
            assert_eq!(
                reported.get(FLEET_ID_TAG_KEY).map(String::as_str),
                Some(fleet_id.as_str()),
                "case {case:?}: instance {instance_id} must carry {FLEET_ID_TAG_KEY}={fleet_id}, \
                 its tags are {reported:?}"
            );
            for (key, value) in &asked {
                assert_eq!(
                    reported.get(*key).map(String::as_str),
                    Some(*value),
                    "case {case:?}: instance {instance_id} must still carry the tag the request \
                     asked for ({key}={value}), its tags are {reported:?}"
                );
            }
            let through_tags = described_tags(&router, case, instance_id).await;
            assert_eq!(
                through_tags.get(FLEET_ID_TAG_KEY).map(String::as_str),
                Some(fleet_id.as_str()),
                "case {case:?}: DescribeTags must report {FLEET_ID_TAG_KEY}={fleet_id} for \
                 {instance_id}, it reported {through_tags:?}"
            );
        }
    }
}
