// SPDX-License-Identifier: CC0-1.0

//! Where an instance's source/destination checking is REPORTED, driven over the wire the
//! service actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! RULE: an instance's `SourceDestCheck` and its primary network interface's are ONE setting,
//! so a change made through the instance is reported by every read path of both — the
//! instance's own attribute, the interface the instance reports, the interface's own describe
//! and that interface's attribute describe — and a reset puts all four back to the documented
//! default together. An appliance or NAT-instance setup verifies the flag on the INTERFACE, so
//! a client that cannot read its own change there cannot confirm it at all.
//!
//! The rows below span that class rather than one recorded call: the value is written off, on
//! again and off a second time, and the four views are compared as a set every time.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, DEFAULT_SOURCE_DEST_CHECK, TRANSITION_DELAY,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::{child, child_text, document, param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// How long a poll waits for the launch to settle: generously past [`TRANSITION_DELAY`].
fn generous_deadline() -> Duration {
    TRANSITION_DELAY * 40
}

/// An AMI of the published catalog a fresh account can already see.
fn image_id() -> String {
    Ec2State::default()
        .images
        .keys()
        .next()
        .cloned()
        .expect("a fresh account must publish at least one image")
}

/// One call that must be served, as the body it answered.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must be served, got {status}: {body}"
    );
    body
}

/// The four views of one instance's source/destination checking, as `(view name, value)`.
async fn four_views(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    interface_id: &str,
) -> BTreeMap<&'static str, Option<String>> {
    let mut views: BTreeMap<&'static str, Option<String>> = BTreeMap::new();

    let body = served(
        router,
        case,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await;
    // The instance's own member, and the one the interface it reports carries: both live in
    // this one answer, so they are read off it rather than off two calls.
    let parsed = document(case, &body);
    let instance = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "instancesSet")
        .and_then(|set| child(set, "item"));
    views.insert(
        "instance",
        instance.and_then(|node| child_text(node, "sourceDestCheck")),
    );
    let reported_interface = instance
        .and_then(|node| child(node, "networkInterfaceSet"))
        .and_then(|set| child(set, "item"));
    views.insert(
        "instance.NetworkInterfaces[0]",
        reported_interface.and_then(|node| child_text(node, "sourceDestCheck")),
    );

    let body = served(
        router,
        case,
        "DescribeNetworkInterfaces",
        &[param("NetworkInterfaceId.1", interface_id)],
    )
    .await;
    views.insert(
        "DescribeNetworkInterfaces",
        element(&body, "sourceDestCheck"),
    );

    let body = served(
        router,
        case,
        "DescribeNetworkInterfaceAttribute",
        &[
            param("NetworkInterfaceId", interface_id),
            param("Attribute", "sourceDestCheck"),
        ],
    )
    .await;
    views.insert(
        "DescribeNetworkInterfaceAttribute",
        element(&body, "value").or_else(|| element(&body, "sourceDestCheck")),
    );

    views
}

/// RULE: all four views of one instance's source/destination checking agree, whichever value
/// it was moved to.
#[tokio::test]
async fn a_source_dest_check_change_is_visible_on_the_primary_interface() {
    let case = "an instance whose source/destination checking is moved";
    let (router, _engine) = super::ec2_query::emulator();

    let body = served(
        &router,
        case,
        "RunInstances",
        &[
            param("ImageId", &image_id()),
            param("InstanceType", "t3.micro"),
            param("MinCount", "1"),
            param("MaxCount", "1"),
        ],
    )
    .await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: no instanceId in {body}"));

    // The launch's primary interface: look again until the instance reports one, or a generous
    // deadline passes — the CONDITION, never a span of the clock.
    let deadline = Instant::now() + generous_deadline();
    let interface_id = loop {
        let body = served(
            &router,
            case,
            "DescribeInstances",
            &[param("InstanceId.1", &instance_id)],
        )
        .await;
        if let Some(interface_id) = element(&body, "networkInterfaceId") {
            break interface_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the launch must give the instance a primary interface, last report \
             was {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    };

    // Every view agrees at the documented default before anything is written, so what follows
    // is a change these calls made.
    let expected = DEFAULT_SOURCE_DEST_CHECK.to_string();
    let views = four_views(&router, case, &instance_id, &interface_id).await;
    for (view, value) in &views {
        assert_eq!(
            value.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: before any change the {view} view must report {expected}, got \
             {value:?} (all four: {views:?})"
        );
    }

    // (case, the parameters the modification carries, the value every view must then report)
    type Row = (&'static str, Vec<(String, String)>, &'static str);
    let rows: [Row; 3] = [
        (
            "disabling it",
            vec![param("SourceDestCheck.Value", "false")],
            "false",
        ),
        (
            "enabling it again",
            vec![param("SourceDestCheck.Value", "true")],
            "true",
        ),
        (
            "disabling it again, which changes nothing",
            vec![param("SourceDestCheck.Value", "false")],
            "false",
        ),
    ];

    for (row, params, wanted) in rows {
        let mut body = vec![param("InstanceId", &instance_id)];
        body.extend(params.iter().cloned());
        served(&router, row, "ModifyInstanceAttribute", &body).await;
        let views = four_views(&router, row, &instance_id, &interface_id).await;
        for (view, value) in &views {
            assert_eq!(
                value.as_deref(),
                Some(wanted),
                "case {row:?}: the {view} view must report {wanted}, got {value:?} (all four: \
                 {views:?})"
            );
        }
    }

    // ... and a reset puts every view back to the documented default together.
    let row = "resetting it";
    served(
        &router,
        row,
        "ResetInstanceAttribute",
        &[
            param("InstanceId", &instance_id),
            param("Attribute", "sourceDestCheck"),
        ],
    )
    .await;
    let views = four_views(&router, row, &instance_id, &interface_id).await;
    for (view, value) in &views {
        assert_eq!(
            value.as_deref(),
            Some(expected.as_str()),
            "case {row:?}: after the reset the {view} view must report {expected}, got {value:?} \
             (all four: {views:?})"
        );
    }
}
