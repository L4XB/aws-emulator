// SPDX-License-Identifier: CC0-1.0

//! What the scaling activity of a capacity change that brought NO instance into service
//! DESCRIBES.
//!
//! RULE under test: `Activity$Description` is "a friendly, more verbose description of the
//! activity" (`smithy_query(query="doc",shape="Activity",member="Description")`), and the
//! narrative Amazon EC2 Auto Scaling writes for a unit of capacity whose launch produced no
//! instance IN SERVICE states the launch it set out to make and then the reason that launch
//! could not complete, named as the status reason — the reason itself being the activity's own
//! `StatusMessage`. The live-instance line, which names an instance and nothing else, is the
//! narrative of a launch that CARRIED THROUGH and of no other.
//!
//! What the narrative names beside the reason follows whether Amazon EC2 made an attempt for the
//! unit: a launch it ACCEPTED and then took back names the instance that attempt produced, the
//! launch having been made, and states the reason as it stands; a launch no attempt was ever
//! made for names no instance and closes the reason with the launch that was therefore not made.
//!
//! The rows span what the rule generalises over: whether an attempt was minted for the unit at
//! all (a volume key that will not serve has Amazon EC2 accept a launch and withdraw it; a
//! launch template the account no longer holds has it make no attempt), which key state refused
//! the volume, and — as the control the rule turns on — a launch that DOES place its instance,
//! whose narrative names that instance alone.
//!
//! Auto Scaling, Amazon EC2 and KMS are mounted on ONE engine and driven over their own wire
//! protocols, so every key, template, attempt and activity is written and read where a client
//! writes and reads it.

use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::launch_volume_encryption_key::{
    authorize_role_on_key, create_group, create_key, create_launch_template, emulator,
    group_instances, kms, set_desired_capacity, Volume, DEADLINE, POLL_PAUSE, ROOT_DEVICE,
};
use crate::support::{
    default_service_linked_role_arn, ec2_query, list_members, p, query, tag_value, tag_values,
    xml_unescape,
};

/// The tag Amazon EC2 Auto Scaling marks every instance it launches for a group with, written
/// out here rather than imported: it is how the account's own Amazon EC2 view is asked which
/// instances a group's launches produced, the withdrawn attempts among them.
const GROUP_NAME_TAG: &str = "aws:autoscaling:groupName";

/// The `ScalingActivityStatusCode` values a terminal activity reports, spelled as the model's
/// own `ScalingActivityStatusCode` enum does.
const STATUS_CANCELLED: &str = "Cancelled";
const STATUS_SUCCESSFUL: &str = "Successful";

/// `Activity$Progress` for an activity that has ended: the percentage is 0..100 and a step that
/// is over is complete.
const TERMINAL_PROGRESS: &str = "100";

/// What the cancelled activity of a launch whose volume key will not serve reports as its
/// reason.
///
/// Written out here rather than taken from the implementation, whose own literal a case that
/// re-used it would assert nothing about. Fixed text for this class: the instance never reached
/// `InService` and was taken back under Amazon EC2's own reason for a key in no state a
/// cryptographic operation can use.
const UNUSABLE_KEY_MESSAGE: &str = "Instance became unhealthy while waiting for instance to be \
                                    in InService state. Termination Reason: \
                                    Client.InvalidKMSKey.InvalidState: The KMS key provided is \
                                    in an incorrect state";

/// What the activity of a launch that was never MADE describes: the launch the group set out to
/// make, and the reason it could not be made named as the status reason, closed with the launch
/// that was therefore not made.
///
/// Written out here rather than taken from the implementation. A reason that is already a
/// closed sentence carries the closing sentence straight after it; one that is not is closed
/// first.
fn refused_launch_description(message: &str) -> String {
    let reason = if message.ends_with('.') {
        format!("{message} Launching EC2 instance failed.")
    } else {
        format!("{message}. Launching EC2 instance failed.")
    };
    format!("Launching a new EC2 instance.  Status Reason: {reason}")
}

/// What the activity of a launch Amazon EC2 MADE and then took back describes: the instance the
/// attempt produced, and the reason nothing came of it named as the status reason. Written out
/// here for the same reason.
fn withdrawn_launch_description(instance_id: &str, message: &str) -> String {
    format!("Launching a new EC2 instance: {instance_id}.  Status Reason: {message}")
}

/// What the activity of a launch that DID place its instance describes: the instance it
/// launched. Written out here for the same reason.
fn placed_launch_description(instance_id: &str) -> String {
    format!("Launching a new EC2 instance: {instance_id}")
}

/// One scaling activity, as a client reads the outcome of a capacity change off it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    description: String,
    status_code: String,
    status_message: String,
    progress: String,
}

/// The group's NEWEST scaling activity once it has reached a terminal status code.
///
/// Looked for again until it is terminal or [`DEADLINE`] passes: an activity the clock still
/// owes is reported in progress, so this waits for the OUTCOME rather than for any length of
/// time.
async fn settled(router: &MultiServiceRouter, case: &str, group: &str) -> Reported {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeScalingActivities",
            &[("AutoScalingGroupName", group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeScalingActivities expected 200, got {status}: {body}"
        );
        let members = list_members(&body, "Activities");
        let newest = members.first().copied().unwrap_or_default();
        let status_code = tag_value(newest, "StatusCode");
        if [STATUS_SUCCESSFUL, STATUS_CANCELLED, "Failed"].contains(&status_code.as_str()) {
            return Reported {
                description: xml_unescape(&tag_value(newest, "Description")),
                status_code,
                status_message: xml_unescape(&tag_value(newest, "StatusMessage")),
                progress: tag_value(newest, "Progress"),
            };
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the capacity change must record a terminal activity, got {body}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Every instance the account's own Amazon EC2 view holds for `group` — the attempts its
/// launches made, whichever state Amazon EC2 left each of them in.
async fn attempts(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let (status, body) = ec2_query(
        router,
        "DescribeInstances",
        &[
            p("Filter.1.Name", format!("tag:{GROUP_NAME_TAG}")),
            p("Filter.1.Value.1", group),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances expected 200, got {status}: {body}"
    );
    let mut ids = tag_values(&body, "instanceId");
    ids.sort();
    ids.dedup();
    ids
}

/// What a row does to the key its launch template names for the volume, which is what decides
/// whether that volume can be created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyState {
    /// Left as `kms:CreateKey` made it: a key KMS serves.
    Enabled,
    /// Disabled through `kms:DisableKey`.
    Disabled,
    /// Scheduled for deletion through `kms:ScheduleKeyDeletion`.
    PendingDeletion,
}

/// One row: what the launch runs into, and what the activity it records must then read like.
struct Row {
    case: &'static str,
    group: &'static str,
    template: &'static str,
    key_state: KeyState,
    /// Whether the launch template is DELETED before the capacity change, so Amazon EC2 makes
    /// no attempt at all.
    delete_template: bool,
    /// Whether the launch places its instance.
    places: bool,
    /// Whether Amazon EC2 mints an attempt for the unit it could not place.
    mints_an_attempt: bool,
}

/// Every launch that placed no instance describes the launch and names its reason as the status
/// reason; a launch that placed one names the instance it placed.
#[tokio::test]
async fn a_launch_that_placed_nothing_describes_the_reason_it_could_not_complete() {
    let rows = [
        Row {
            case: "a disabled key on the volume: Amazon EC2 takes the attempt back",
            group: "narrative-disabled-key",
            template: "lt-narrative-disabled-key",
            key_state: KeyState::Disabled,
            delete_template: false,
            places: false,
            mints_an_attempt: true,
        },
        Row {
            case: "a key scheduled for deletion: the attempt is taken back as well",
            group: "narrative-pending-deletion-key",
            template: "lt-narrative-pending-deletion-key",
            key_state: KeyState::PendingDeletion,
            delete_template: false,
            places: false,
            mints_an_attempt: true,
        },
        Row {
            case: "a launch template the account no longer holds: no attempt is made",
            group: "narrative-absent-template",
            template: "lt-narrative-absent-template",
            key_state: KeyState::Enabled,
            delete_template: true,
            places: false,
            mints_an_attempt: false,
        },
        Row {
            case: "a key KMS serves: the launch places its instance",
            group: "narrative-served-key",
            template: "lt-narrative-served-key",
            key_state: KeyState::Enabled,
            delete_template: false,
            places: true,
            mints_an_attempt: false,
        },
    ];

    for row in &rows {
        let case = row.case;
        // One emulator per row: the key, template and activities of one row are not the next
        // row's.
        let router = emulator();
        let role_arn = default_service_linked_role_arn();
        let (key_id, _) = create_key(&router, case).await;
        authorize_role_on_key(&router, case, &key_id, &role_arn).await;
        match row.key_state {
            KeyState::Enabled => {}
            KeyState::Disabled => {
                kms(&router, case, "DisableKey", json!({ "KeyId": &key_id })).await;
            }
            KeyState::PendingDeletion => {
                kms(
                    &router,
                    case,
                    "ScheduleKeyDeletion",
                    json!({ "KeyId": &key_id, "PendingWindowInDays": 7 }),
                )
                .await;
            }
        }
        let volumes = vec![Volume {
            device: ROOT_DEVICE,
            kms_key_id: Some(&key_id),
        }];
        let (template_id, _latest) =
            create_launch_template(&router, case, row.template, &volumes).await;
        create_group(&router, case, row.group, &template_id, "$Default").await;
        // The launch source of the row that has none: a launch template is the client's to
        // delete after a group was configured against it, and the group resolves it at the
        // instant of each launch.
        if row.delete_template {
            let (status, body) = ec2_query(
                &router,
                "DeleteLaunchTemplate",
                &[p("LaunchTemplateId", &template_id)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DeleteLaunchTemplate expected 200, got {status}: {body}"
            );
        }
        set_desired_capacity(&router, case, row.group, "1").await;

        let reported = settled(&router, case, row.group).await;
        let held = group_instances(&router, case, row.group).await;
        let made = attempts(&router, case, row.group).await;

        if row.places {
            assert_eq!(
                held.len(),
                1,
                "case {case:?}: the launch must place its instance, got {held:?}"
            );
            assert_eq!(
                (
                    reported.description.as_str(),
                    reported.status_code.as_str(),
                    reported.status_message.as_str(),
                    reported.progress.as_str(),
                ),
                (
                    placed_launch_description(&held[0].0).as_str(),
                    STATUS_SUCCESSFUL,
                    "",
                    TERMINAL_PROGRESS,
                ),
                "case {case:?}: a launch that carried through names the instance it placed and \
                 states no reason, got {reported:?}"
            );
            continue;
        }

        // The reason the launch could not complete, and the narrative that names it: the
        // activity states what the launch set out to do and then that reason.
        let expected_message = if row.delete_template {
            // Amazon EC2's own sentence for a launch naming a template the account no longer
            // holds, written out here rather than taken from either implementation.
            format!("The specified launch template, with template ID {template_id}, does not exist.")
        } else {
            UNUSABLE_KEY_MESSAGE.to_string()
        };
        assert_eq!(
            (
                reported.status_code.as_str(),
                reported.status_message.as_str(),
                reported.progress.as_str(),
            ),
            (STATUS_CANCELLED, expected_message.as_str(), TERMINAL_PROGRESS),
            "case {case:?}: a launch that placed nothing is cancelled carrying its reason, got \
             {reported:?}"
        );
        assert!(
            held.is_empty(),
            "case {case:?}: the group must hold no instance for a launch that placed nothing, \
             got {held:?}"
        );
        assert_eq!(
            !made.is_empty(),
            row.mints_an_attempt,
            "case {case:?}: expected an attempt minted: {}, got {made:?}",
            row.mints_an_attempt
        );
        // The narrative either way states the reason as the status reason; what differs is
        // whether there is an attempt for it to name. A launch Amazon EC2 MADE and took back
        // names the instance it produced — the launch WAS made — and states the reason as it
        // stands; a launch no attempt was made for names no instance and closes the reason with
        // the launch that was therefore never made.
        if row.mints_an_attempt {
            let narratives: Vec<String> = made
                .iter()
                .map(|attempt| withdrawn_launch_description(attempt, &expected_message))
                .collect();
            assert!(
                narratives.contains(&reported.description),
                "case {case:?}: expected the narrative to name an attempt of this group and the \
                 reason as it stands, got {reported:?} against {narratives:?}"
            );
        } else {
            assert_eq!(
                reported.description,
                refused_launch_description(&expected_message),
                "case {case:?}: expected the launch narrative with the status reason, got \
                 {reported:?}"
            );
        }
    }
}
