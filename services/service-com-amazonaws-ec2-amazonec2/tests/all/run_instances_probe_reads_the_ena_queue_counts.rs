// SPDX-License-Identifier: CC0-1.0

//! What a `RunInstances` PROBE answers a launch whose network interfaces ask their network card
//! for more ENA queues than it publishes — driven over the wire the service speaks (`ec2Query`,
//! an `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rule under test: a launch's requested ENA queue counts are read as the request's own
//! parameter validation, BEFORE the `DryRun` verdict is produced — "checks whether you have the
//! required permissions for the action, without actually making the request … the error response
//! is DryRunOperation" (`RunInstancesRequest$DryRun`), whose sentence says the request WOULD HAVE
//! SUCCEEDED, which a launch the hardware cannot serve would not. So a probe whose interface asks
//! for more queues than one interface of its card may be given
//! (`NetworkCardInfo$MaximumEnaQueueCountPerInterface`), or whose interfaces together ask for more
//! than that card hands out (`$MaximumEnaQueueCount`), is refused `InvalidParameterValue` with the
//! card and the figure it publishes, and only a probe the card CAN serve is answered the verdict.
//!
//! Every figure a row is held to is read back from `DescribeInstanceTypes` for that type rather
//! than written here, so the suite asserts the rule over whatever the catalog publishes; the rows
//! differ along the instance type (four families, two network-card ladders), along which of the
//! two bounds the request passes, and along whether the count is one interface's or the set's.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    self, call, described_instance_type, element, error_code, error_message, launch_interface,
    reported_network_cards,
};
use super::wire::{Param, param};

/// The Region every call here is signed for: the emulator's own default Region, whose default
/// VPC and subnets a fresh account already holds.
const REGION: &str = "us-east-1";

/// The image every launch here names; an instance is never minted, the point being what the
/// probe answers.
const AMI: &str = "ami-0123456789abcdef0";

/// The code EC2 refuses a bad parameter value with, and the code a probe of a servable launch
/// answers with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const DRY_RUN_OPERATION: &str = "DryRunOperation";

/// The types the table runs: two sizes of the family the recorded refusals were taken from and
/// two more from other families, so the rule is asserted over more than one published ladder.
const TYPES: &[&str] = &["m8a.24xlarge", "m8a.48xlarge", "m8i.8xlarge", "m8id.4xlarge"];

/// One `RunInstances` probe, as its HTTP status and XML body.
async fn probe(router: &MultiServiceRouter, instance_type: &str, interfaces: &[Param]) -> (u16, String) {
    let mut params = vec![
        param("ImageId", AMI),
        param("InstanceType", instance_type),
        param("MinCount", "1"),
        param("MaxCount", "1"),
        param("DryRun", "true"),
    ];
    params.extend_from_slice(interfaces);
    call(router, REGION, "RunInstances", &params).await
}

/// The account's first default subnet, over the wire.
async fn default_subnet(router: &MultiServiceRouter) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DescribeSubnets",
        &ec2_query::filters(&[("default-for-az", &["true"])]),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeSubnets, got {status} with body {body}"
    );
    element(&body, "subnetId").expect("a fresh account has a default subnet per zone")
}

/// What the first network card of `instance_type` publishes about its queues and its interfaces:
/// the most one interface may be given, the queues the whole card hands out, and how many
/// interfaces it holds.
async fn published_card_figures(
    case: &str,
    router: &MultiServiceRouter,
    instance_type: &str,
) -> (i32, i32, i32) {
    let body = described_instance_type(case, router, REGION, instance_type).await;
    let cards = reported_network_cards(case, &body);
    let card = cards
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: {instance_type} reports no network card"));
    let figure = |member: &str| -> i32 {
        card.get(member)
            .unwrap_or_else(|| {
                panic!("case {case:?}: {instance_type} card 0 reports no {member}: {card:?}")
            })
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: {member} must be a number: {card:?}"))
    };
    (
        figure("maximumEnaQueueCountPerInterface"),
        figure("maximumEnaQueueCount"),
        figure("maximumNetworkInterfaces"),
    )
}

/// The form fields of a launch's interfaces: one entry per count, each at its own device index
/// on the default network card and in `subnet_id`.
fn interfaces(subnet_id: &str, counts: &[i32]) -> Vec<Param> {
    let mut params = Vec::new();
    for (position, count) in counts.iter().enumerate() {
        let device_index = position.to_string();
        let count = count.to_string();
        params.extend(launch_interface(
            position + 1,
            &[
                ("DeviceIndex", device_index.as_str()),
                ("SubnetId", subnet_id),
                ("EnaQueueCount", count.as_str()),
            ],
        ));
    }
    params
}

/// A probe of a launch whose interfaces ask for queues the named card does not hand out is
/// refused the card's own figure, rather than told the launch would have succeeded — and a probe
/// of a launch the card CAN serve is told the verdict.
#[tokio::test]
async fn a_probe_is_held_to_the_cards_published_queue_figures() {
    let (router, _engine) = ec2_query::emulator();
    let subnet = default_subnet(&router).await;
    for instance_type in TYPES {
        let (ceiling, pool, held_interfaces) =
            published_card_figures(instance_type, &router, instance_type).await;
        // The interfaces at the card's ceiling its pool serves, and the one past them.
        let fits = pool / ceiling;
        assert!(
            fits >= 1 && fits < held_interfaces,
            "case {instance_type:?}: the published figures leave no room for this row (ceiling \
             {ceiling}, pool {pool}, {held_interfaces} interfaces on the card)"
        );
        let over_the_ceiling = format!(
            "The ENA queue count for an interface on network card 0 exceeds the maximum allowed \
             value of {ceiling}"
        );
        let over_the_pool = format!(
            "The sum of ENA queue counts for all interfaces on network card 0 exceeds the \
             maximum allowed value of {pool}"
        );
        let at_the_pool: Vec<i32> = (0..fits).map(|_| ceiling).collect();
        let over_the_pool_counts: Vec<i32> = (0..fits + 1).map(|_| ceiling).collect();

        // (case, the counts the interfaces ask for, the refusal the probe earns — `None` for a
        // launch the card serves, which is answered the verdict instead)
        let rows: [(&str, Vec<i32>, Option<&str>); 5] = [
            (
                "one interface at twice the per-interface ceiling",
                vec![ceiling.saturating_mul(2)],
                Some(over_the_ceiling.as_str()),
            ),
            (
                "one interface one queue past the per-interface ceiling",
                vec![ceiling + 1],
                Some(over_the_ceiling.as_str()),
            ),
            (
                "one interface more than the card's pool serves",
                over_the_pool_counts,
                Some(over_the_pool.as_str()),
            ),
            (
                "one interface at the per-interface ceiling",
                vec![ceiling],
                None,
            ),
            ("the interfaces the pool serves", at_the_pool, None),
        ];

        for (row, counts, refusal) in rows {
            let case = format!("{instance_type}: {row}");
            let (status, body) = probe(&router, instance_type, &interfaces(&subnet, &counts)).await;
            let (code, message) = (error_code(&body), error_message(&body));
            match refusal {
                Some(expected) => {
                    assert_eq!(
                        status, 400,
                        "case {case:?}: expected the probe to be refused, got {status} with body \
                         {body}"
                    );
                    assert_eq!(
                        (code.as_str(), message.as_str()),
                        (INVALID_PARAMETER_VALUE, expected),
                        "case {case:?}: expected ({INVALID_PARAMETER_VALUE}, {expected:?}), got \
                         ({code:?}, {message:?})"
                    );
                }
                None => {
                    assert_eq!(
                        code, DRY_RUN_OPERATION,
                        "case {case:?}: expected the probe of a servable launch to answer \
                         {DRY_RUN_OPERATION}, got {code:?} with body {body}"
                    );
                }
            }
            assert!(
                element(&body, "instanceId").is_none(),
                "case {case:?}: a probe minted an instance: {body}"
            );
        }
    }

    // A probe makes nothing, whichever answer it earned.
    let (status, body) = call(&router, REGION, "DescribeInstances", &[]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeInstances, got {status} with body {body}"
    );
    assert!(
        element(&body, "instanceId").is_none(),
        "expected no instance to have been minted by the probes, got {body}"
    );
}
