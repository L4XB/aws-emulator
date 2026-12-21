// SPDX-License-Identifier: CC0-1.0

//! WHICH devices a command execution may be started on: the ones the account's IoT thing
//! registry HOLDS.
//!
//! RULE: an operation that starts work on one named device enqueues it only for a device
//! the account's registry holds; a `targetArn` whose thing name the registry does not hold
//! is refused with the modelled `ResourceNotFoundException` (HTTP 404) naming that device,
//! and nothing is persisted, announced or delivered for it. The ARN's FORM says nothing
//! about whether the thing was ever created, which is why the start resolves the device
//! through the registry exactly as it resolves its `commandArn` through the shared command
//! index.
//!
//! Every request goes over the wire (restJson1 through the multi-service router), so what
//! is asserted is the HTTP behaviour a client sees, and every refusal is followed by a read
//! of the target's own queue: a refused start leaves the device with nothing pending.

use serde_json::json;
use service_com_amazonaws_iot_awsiotservice::state::mqtt_jobs::notify_next_topic;
use service_common::iot_mqtt_broker::commands::{request_topic, JSON_FORMAT};

use crate::support::{error_code, error_message, Emulator, COMMAND_ARN};

/// A thing ARN for `thing_name`, the one target form this operation accepts.
fn thing_arn(thing_name: &str) -> String {
    format!("arn:aws:iot:us-east-1:111122223333:thing/{thing_name}")
}

/// How this plane states that a target names no thing the account holds, spelled out here
/// rather than read from the crate under test — so a wrong sentence in the handler fails
/// this check. It is the sentence the IoT control plane states for a `targets` entry its
/// registry does not hold, so one miss is worded once for the two ways work is pointed at a
/// device.
fn missing_device_message(thing_name: &str) -> String {
    format!("Thing {thing_name} cannot be found.")
}

/// RULE: a start whose `targetArn` names a device the registry does not hold is 404
/// `ResourceNotFoundException` naming that device, while the SAME request against a
/// registered device is served — so the refusal is about the device's absence and not about
/// the form of its name or of its ARN.
///
/// The rows span what the rule generalises over: the form of the device name (hyphens,
/// underscores, digits, mixed case, the colon the class admits, the shortest name and one of
/// exactly the modelled maximum length — `ThingName` is modelled len 1..128,
/// `^[a-zA-Z0-9:_-]+$`, the grammar `service_common::iot_job_executions` holds this family
/// to) and the partition, region and account the ARN carries. None of these changes the
/// rule: each is refused while unregistered and served once registered.
#[tokio::test]
async fn a_start_is_served_only_for_a_device_the_registry_holds() {
    const MAX_LEN: usize = ::service_common::iot_job_executions::MAX_THING_NAME_LEN;

    let longest = "L".repeat(MAX_LEN);
    // (case, the device name the target ARN carries, the whole target ARN)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a hyphenated device name",
            "laser-never-created".to_string(),
            thing_arn("laser-never-created"),
        ),
        (
            "an underscored name with digits",
            "laser_bay_42".to_string(),
            thing_arn("laser_bay_42"),
        ),
        (
            "a mixed-case name",
            "LaserBay".to_string(),
            thing_arn("LaserBay"),
        ),
        (
            "a name carrying the colon the class admits",
            "plant:laser:3".to_string(),
            thing_arn("plant:laser:3"),
        ),
        (
            "the shortest admissible name",
            "x".to_string(),
            thing_arn("x"),
        ),
        (
            "a name of exactly the modelled maximum length",
            longest.clone(),
            thing_arn(&longest),
        ),
        (
            "a device of another partition and region",
            "laser-cn".to_string(),
            "arn:aws-cn:iot:cn-north-1:444455556666:thing/laser-cn".to_string(),
        ),
        (
            "a device of another account",
            "laser-gov".to_string(),
            "arn:aws-us-gov:iot:us-gov-west-1:999988887777:thing/laser-gov".to_string(),
        ),
    ];

    let emulator = Emulator::new();
    let mut reported: Vec<String> = Vec::new();

    for (case, thing_name, target_arn) in &rows {
        let (status, body) = emulator.start_command(target_arn, COMMAND_ARN, None).await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a device the registry does not hold must be refused as the \
             modelled not-found error, got {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            missing_device_message(thing_name),
            "case {case:?}: the refusal must name the device the request named, got {body}"
        );
        assert!(
            reported.iter().all(|seen| seen != error_message(&body)),
            "case {case:?}: two refusals of two different devices must be distinguishable, \
             got {:?} again among {reported:?}",
            error_message(&body)
        );
        reported.push(error_message(&body).to_string());

        // A refused start persists NOTHING: the device it named keeps an empty queue.
        let (status, queue) = emulator.pending(thing_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the queue read, got {status} {queue}"
        );
        assert_eq!(
            queue["queuedJobs"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: a refused start must queue nothing, got {queue}"
        );
    }

    // The SAME requests, once each device is registered as `iot:CreateThing` leaves it:
    // every one of them is served and its execution is queued for that device.
    for (case, thing_name, target_arn) in &rows {
        emulator.register_thing(thing_name);
        let (status, body) = emulator.start_command(target_arn, COMMAND_ARN, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a registered device must be served, got {status} {body}"
        );
        let execution_id = body["executionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a served start mints an executionId, got {body}"))
            .to_string();
        let (status, queue) = emulator.pending(thing_name).await;
        assert_eq!(
            (status, queue["queuedJobs"][0]["jobId"].as_str()),
            (200, Some(execution_id.as_str())),
            "case {case:?}: the served start must queue its execution for the device, got \
             {status} {queue}"
        );
    }
}

/// RULE, the consequence for the DEVICE-facing side of the start: a start refused because
/// the registry holds no such device tells that device nothing — neither the command
/// request on its own request topic nor the announcement of a next pending execution — and
/// its per-device reads report no work, while a registered device's start does all three.
///
/// The rows are the two sides of that one rule, driven with the same request document, and
/// the device's whole reserved-topic traffic is read back from the broker.
#[tokio::test]
async fn an_unregistered_target_is_told_nothing_and_reports_nothing() {
    // (case, the device, whether the registry holds it, the status its start is answered
    //  with, the topics its session must be handed)
    let rows: [(&str, &str, bool, u16); 2] = [
        ("a device the registry does not hold", "laser-absent", false, 404),
        ("a device the registry holds", "laser-present", true, 200),
    ];

    for (case, thing, registered, expect_status) in rows {
        let emulator = Emulator::new();
        // The command carries the literal payload its create recorded, so a served start has
        // bytes to hand the device on its request topic.
        emulator.with_static_command_payload(COMMAND_ARN);
        // The device listens on both of its reserved topics: the request topic a start
        // publishes the command on, and the notify-next topic every enqueue is announced on.
        emulator.subscribe_to(
            thing,
            &[
                notify_next_topic(thing),
                format!("$aws/commands/things/{thing}/executions/+/request/{JSON_FORMAT}"),
            ],
        );
        if registered {
            emulator.register_thing(thing);
        }

        let (status, body) = emulator
            .start_command(&thing_arn(thing), COMMAND_ARN, None)
            .await;
        assert_eq!(
            status, expect_status,
            "case {case:?}: expected {expect_status} from the start, got {status} {body}"
        );

        let published: Vec<String> = emulator
            .announcements(thing)
            .into_iter()
            .map(|(topic, _)| topic)
            .collect();
        let expected: Vec<String> = if registered {
            let execution_id = body["executionId"].as_str().unwrap_or_default();
            vec![
                request_topic(thing, execution_id, JSON_FORMAT),
                notify_next_topic(thing),
            ]
        } else {
            Vec::new()
        };
        assert_eq!(
            published, expected,
            "case {case:?}: expected the device to be handed {expected:?}, got {published:?}"
        );

        // What the device's own reads report: nothing at all for the device the registry
        // does not hold, and the started execution for the one it holds.
        let (status, queue) = emulator.pending(thing).await;
        let queued = queue["queuedJobs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a queued list, got {queue}"))
            .len();
        assert_eq!(
            (status, queued),
            (200, usize::from(registered)),
            "case {case:?}: expected {} queued execution(s), got {status} {queue}",
            usize::from(registered)
        );

        let (status, handed) = emulator.start_next(thing, json!({})).await;
        assert_eq!(
            (status, handed["execution"].is_null()),
            (200, !registered),
            "case {case:?}: expected the device's poll to hand out work only where a start \
             was served, got {status} {handed}"
        );
    }
}
