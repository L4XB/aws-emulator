// SPDX-License-Identifier: CC0-1.0

//! `ModifyInstanceAttribute` resizing a stopped instance ACROSS PROCESSOR ARCHITECTURES.
//!
//! The rule: an instance runs the machine code its image holds, so a type whose processor cannot
//! run the architecture the instance has is not a type that instance can take — "if the instance
//! type is not valid, the error returned is InvalidInstanceAttributeValue"
//! (`ModifyInstanceAttributeRequest$InstanceType`), HTTP 400, naming the type the request asked
//! for, the instance it was asked of and the architecture that instance runs. Nothing moves: the
//! instance keeps the type and the architecture it had, so a later read reports them unchanged.
//! A type of the instance's OWN architecture is accepted, whatever size it is.
//!
//! The rows span what that generalises over rather than the one pair a recording carries: both
//! directions across the two architectures the published catalog has instances of, several
//! families and sizes on each side, and the served rows beside the refused ones. Which
//! architecture a type has is read off the service's own catalog
//! (`DescribeInstanceTypes`/[`ec2::state::architecture_for`]) rather than asserted here.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{Param, child_text, document, param};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The AMI every launch here names: which image a launch resolves is not the subject.
const AMI: &str = "ami-0123456789abcdef0";

/// How long a poll of this suite keeps looking for the state the clock owes: far past the
/// service's own transition span, so a loaded or slow host never decides an outcome.
fn poll_deadline() -> Duration {
    ec2::state::TRANSITION_DELAY * 40
}

/// How long one look waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One call that must answer HTTP 200, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Look again until `instance_id` reports `wanted`, or [`poll_deadline`] passes.
async fn poll_until_state(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let state = super::ec2_query::described_instance_state(router, REGION, instance_id).await;
        if state == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} never reached {wanted:?}, last read {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `(instanceType, architecture)` `DescribeInstances` reports for one instance.
async fn reported_type_and_architecture(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> (String, String) {
    let body = ok(
        router,
        case,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await;
    let parsed = document(case, &body);
    let instance = parsed
        .descendants()
        .find(|node| {
            node.is_element() && child_text(*node, "instanceId").as_deref() == Some(instance_id)
        })
        .unwrap_or_else(|| panic!("case {case:?}: no reported instance in {body}"));
    (
        child_text(instance, "instanceType").unwrap_or_default(),
        child_text(instance, "architecture").unwrap_or_default(),
    )
}

/// Launch one instance of `instance_type` and bring it to `stopped`, which is the state
/// "to modify some attributes, the instance must be stopped" names for this attribute.
async fn stopped_instance(
    router: &MultiServiceRouter,
    case: &str,
    instance_type: &str,
) -> String {
    let body = ok(
        router,
        case,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("InstanceType", instance_type),
        ],
    )
    .await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {body}"));
    poll_until_state(router, case, &instance_id, "running").await;
    ok(
        router,
        case,
        "StopInstances",
        &[param("InstanceId.1", &instance_id)],
    )
    .await;
    poll_until_state(router, case, &instance_id, "stopped").await;
    instance_id
}

/// A type whose architecture is not the instance's is refused, and nothing moves.
#[tokio::test]
async fn a_type_of_another_architecture_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the type the instance is launched with, the type the modify asks for)
    let rows: [(&str, &str, &str); 4] = [
        (
            "an arm64 burstable type on an x86_64 instance",
            "t3.micro",
            "t4g.micro",
        ),
        (
            "an arm64 general-purpose type on an x86_64 instance",
            "m5.large",
            "m6g.2xlarge",
        ),
        (
            "an x86_64 burstable type on an arm64 instance",
            "t4g.small",
            "t3.large",
        ),
        (
            "an x86_64 compute type on an arm64 instance",
            "m6g.medium",
            "c5.xlarge",
        ),
    ];

    for (case, launched_type, requested_type) in rows {
        let instance_id = stopped_instance(&router, case, launched_type).await;
        let (before_type, architecture) =
            reported_type_and_architecture(&router, case, &instance_id).await;
        assert_eq!(
            before_type, launched_type,
            "case {case:?}: the instance must run the type it was launched with"
        );

        let (status, body) = call(
            &router,
            REGION,
            "ModifyInstanceAttribute",
            &[
                param("InstanceId", &instance_id),
                param("InstanceType.Value", requested_type),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInstanceAttributeValue",
            "case {case:?}: expected InvalidInstanceAttributeValue, got {body}"
        );
        let expected = format!(
            "'{requested_type}' is not a valid instance type for instance '{instance_id}' of \
             architecture '{architecture}'."
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );

        // The refused modify left the instance exactly as it stood.
        assert_eq!(
            reported_type_and_architecture(&router, case, &instance_id).await,
            (before_type, architecture),
            "case {case:?}: a refused resize must leave the type and the architecture alone"
        );
    }
}

/// A type of the instance's OWN architecture is accepted, and the instance reports it.
#[tokio::test]
async fn a_type_of_the_instances_own_architecture_is_accepted() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the type the instance is launched with, the type the modify asks for)
    let rows: [(&str, &str, &str); 3] = [
        ("a bigger x86_64 size", "t3.micro", "t3.large"),
        ("another x86_64 family", "m5.large", "c5.xlarge"),
        ("another arm64 family", "t4g.micro", "m6g.large"),
    ];

    for (case, launched_type, requested_type) in rows {
        let instance_id = stopped_instance(&router, case, launched_type).await;
        let (_, architecture) = reported_type_and_architecture(&router, case, &instance_id).await;
        ok(
            &router,
            case,
            "ModifyInstanceAttribute",
            &[
                param("InstanceId", &instance_id),
                param("InstanceType.Value", requested_type),
            ],
        )
        .await;
        assert_eq!(
            reported_type_and_architecture(&router, case, &instance_id).await,
            (requested_type.to_string(), architecture.clone()),
            "case {case:?}: the instance must report the type the modify set, on the \
             architecture it already ran"
        );
    }
}
