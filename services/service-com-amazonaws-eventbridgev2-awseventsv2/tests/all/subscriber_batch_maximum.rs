// SPDX-License-Identifier: CC0-1.0

//! The per-target MAXIMUM a subscriber's `MaxBatchSize` is resolved against.
//!
//! RULE: `BatchConfiguration$MaxBatchSize` is "the maximum number of events to
//! include in a single batch delivered to the target", with a "valid range …
//! 1-500 (default: 10, or the target API's per-batch maximum)" and fewer
//! delivered "when the batch window elapses or the target's per-batch limit is
//! smaller" (`smithy_query(query="shape", shape="BatchConfiguration")`), so the
//! service RESOLVES the maximum of the target the subscriber names and refuses a
//! request above it with `InvalidInputException` (400) — fixed text naming the
//! member at fault and the bounds that target resolved — writing nothing, while
//! a target that resolves no maximum of its own is bounded by the modelled range
//! alone. A state-machine target resolves 100.
//!
//! The same contract binds the CREATE that mints a subscriber and the UPDATE
//! that rewrites its batching: what a subscriber invokes is fixed at creation,
//! so an update cannot install a batch size the create would have refused.
//!
//! The rows span what the rule generalises over: the bounds of the resolved
//! range and the values either side of them, a target that resolves no maximum
//! at the same sizes, an omitted `BatchConfiguration`, and both operations that
//! write one.

use engine::InMemoryEngine;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::describe_subscriber::DescribeSubscriber;
use eventsv2::ops::types::{
    BatchConfiguration, DescribeSubscriberInput, StepFunctionsParameters, UpdateSubscriberInput,
};
use eventsv2::ops::update_subscriber::UpdateSubscriber;

use crate::modelled_input_refusal::{
    create_subscriber, fresh_client_token, refusal, rendered, subscriber_names, Wire,
    INVALID_INPUT_EXCEPTION, REGION,
};
use crate::webhook_event_source::ACCOUNT;

/// The most events one batch delivered to a STATE MACHINE may carry, the maximum
/// that target's own API resolves.
const STATE_MACHINE_MAX_BATCH_SIZE: i32 = 100;

/// The bottom of `BatchConfiguration$MaxBatchSize`'s modelled `@range 1..500`,
/// which every target shares.
const MAX_BATCH_SIZE_FLOOR: i32 = 1;

/// The top of that modelled range, which a target resolving no maximum of its
/// own is bounded by alone.
const MAX_BATCH_SIZE_CEILING: i32 = 500;

/// The whole `Message` of the refusal a batch size above the target's resolved
/// maximum is answered with, written out here so this suite pins the sentence a
/// client reads rather than reading it back off the service.
fn too_large(maximum: i32) -> String {
    format!("BatchConfiguration.MaxBatchSize must be between {MAX_BATCH_SIZE_FLOOR} and {maximum} for this target")
}

/// A state machine of the calling account, the target form AWS Step Functions
/// mints: `arn:aws:states:<region>:<account>:stateMachine:<name>`.
fn state_machine(name: &str) -> String {
    format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:{name}")
}

/// A queue of the calling account — a target this service resolves no per-batch
/// maximum for, so the modelled range alone bounds its batching.
fn queue(name: &str) -> String {
    format!("arn:aws:sqs:{REGION}:{ACCOUNT}:{name}")
}

/// What one row configures and what the create must then answer.
struct Row {
    case: &'static str,
    /// The target the subscriber invokes.
    target: fn(&str) -> String,
    /// Whether that target takes the Step Functions parameters block.
    state_machine_target: bool,
    /// The `MaxBatchSize` the request carries, or `None` for a request carrying
    /// no `BatchConfiguration` at all.
    max_batch_size: Option<i32>,
    /// The whole `Message` of the refusal, or `None` for a request the service
    /// serves.
    refused: Option<i32>,
}

#[tokio::test]
async fn a_batch_size_is_resolved_against_the_targets_own_maximum() {
    let wire = Wire::new();
    let bus = wire
        .active_bus("the bus every row is created on", "batch-maximum-bus")
        .await;

    let rows: [Row; 9] = [
        Row {
            case: "a state machine at the bottom of the range",
            target: state_machine,
            state_machine_target: true,
            max_batch_size: Some(MAX_BATCH_SIZE_FLOOR),
            refused: None,
        },
        Row {
            case: "a state machine at the maximum it resolves",
            target: state_machine,
            state_machine_target: true,
            max_batch_size: Some(STATE_MACHINE_MAX_BATCH_SIZE),
            refused: None,
        },
        Row {
            case: "a state machine one past that maximum",
            target: state_machine,
            state_machine_target: true,
            max_batch_size: Some(STATE_MACHINE_MAX_BATCH_SIZE + 1),
            refused: Some(STATE_MACHINE_MAX_BATCH_SIZE),
        },
        Row {
            case: "a state machine at the modelled ceiling, which that target is not",
            target: state_machine,
            state_machine_target: true,
            max_batch_size: Some(MAX_BATCH_SIZE_CEILING),
            refused: Some(STATE_MACHINE_MAX_BATCH_SIZE),
        },
        Row {
            case: "a state machine with no batching stated at all",
            target: state_machine,
            state_machine_target: true,
            max_batch_size: None,
            refused: None,
        },
        Row {
            case: "a queue one past the state machine's maximum",
            target: queue,
            state_machine_target: false,
            max_batch_size: Some(STATE_MACHINE_MAX_BATCH_SIZE + 1),
            refused: None,
        },
        Row {
            case: "a queue at the modelled ceiling",
            target: queue,
            state_machine_target: false,
            max_batch_size: Some(MAX_BATCH_SIZE_CEILING),
            refused: None,
        },
        Row {
            case: "a queue at the bottom of the range",
            target: queue,
            state_machine_target: false,
            max_batch_size: Some(MAX_BATCH_SIZE_FLOOR),
            refused: None,
        },
        Row {
            case: "a queue with no batching stated at all",
            target: queue,
            state_machine_target: false,
            max_batch_size: None,
            refused: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("batch-maximum-{index}");
        let mut input = create_subscriber(&name, &bus, Some(&fresh_client_token()));
        input.invoke_configuration.target_arn = (row.target)(&format!("target-{index}"));
        if row.state_machine_target {
            input.invoke_configuration.step_functions_parameters =
                Some(StepFunctionsParameters::default());
        }
        input.batch_configuration = row.max_batch_size.map(|size| BatchConfiguration {
            max_batch_size: Some(size),
            max_batch_window_in_seconds: Some(0),
        });

        let (status, body) = wire.call::<CreateSubscriber<InMemoryEngine>>(&input).await;
        match row.refused {
            Some(maximum) => {
                assert_eq!(
                    status,
                    400,
                    "case {case:?}: the create must be refused 400, got {status} with {:?}",
                    rendered(&body)
                );
                let (code, message) = refusal(case, &body);
                let wanted = too_large(maximum);
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    (INVALID_INPUT_EXCEPTION, wanted.as_str()),
                    "case {case:?}: expected {INVALID_INPUT_EXCEPTION} saying {wanted:?}, got \
                     {code:?} saying {message:?}"
                );
                // A refused create mints nothing, so the name it asked for is
                // not one the bus holds.
                let held = subscriber_names(&wire, case, &bus).await;
                assert!(
                    !held.contains(&name),
                    "case {case:?}: a refused create must mint nothing, got {held:?}"
                );
            }
            None => {
                assert_eq!(
                    status,
                    200,
                    "case {case:?}: the create must be served, got {status} with {:?}",
                    rendered(&body)
                );
                let held = subscriber_names(&wire, case, &bus).await;
                assert!(
                    held.contains(&name),
                    "case {case:?}: a served create mints its subscriber, got {held:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_update_cannot_install_a_batch_size_the_create_would_refuse() {
    let wire = Wire::new();
    let bus = wire
        .active_bus("the bus the updated subscriber is on", "batch-update-bus")
        .await;

    let case = "a state-machine subscriber batching at its target's maximum";
    let mut input = create_subscriber("batch-update", &bus, Some(&fresh_client_token()));
    input.invoke_configuration.target_arn = state_machine("updated-target");
    input.invoke_configuration.step_functions_parameters =
        Some(StepFunctionsParameters::default());
    input.batch_configuration = Some(BatchConfiguration {
        max_batch_size: Some(STATE_MACHINE_MAX_BATCH_SIZE),
        max_batch_window_in_seconds: Some(0),
    });
    let created = wire.ok::<CreateSubscriber<InMemoryEngine>>(case, &input).await;
    let arn = created
        .subscriber_arn
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a SubscriberArn"));

    // (case, the MaxBatchSize the update carries, the maximum its refusal names)
    let rows: [(&str, i32, Option<i32>); 3] = [
        (
            "an update one past the target's maximum",
            STATE_MACHINE_MAX_BATCH_SIZE + 1,
            Some(STATE_MACHINE_MAX_BATCH_SIZE),
        ),
        (
            "an update at the modelled ceiling",
            MAX_BATCH_SIZE_CEILING,
            Some(STATE_MACHINE_MAX_BATCH_SIZE),
        ),
        ("an update inside the resolved range", 7, None),
    ];

    for (case, size, refused) in rows {
        let (status, body) = wire
            .call::<UpdateSubscriber<InMemoryEngine>>(&UpdateSubscriberInput {
                subscriber_arn: arn.clone(),
                batch_configuration: Some(BatchConfiguration {
                    max_batch_size: Some(size),
                    max_batch_window_in_seconds: Some(0),
                }),
                ..Default::default()
            })
            .await;
        let described = wire
            .ok::<DescribeSubscriber<InMemoryEngine>>(
                case,
                &DescribeSubscriberInput {
                    subscriber_arn: arn.clone(),
                },
            )
            .await;
        let stored = described
            .batch_configuration
            .as_ref()
            .and_then(|batching| batching.max_batch_size);
        match refused {
            Some(maximum) => {
                assert_eq!(
                    status,
                    400,
                    "case {case:?}: the update must be refused 400, got {status} with {:?}",
                    rendered(&body)
                );
                let (code, message) = refusal(case, &body);
                let wanted = too_large(maximum);
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    (INVALID_INPUT_EXCEPTION, wanted.as_str()),
                    "case {case:?}: expected {INVALID_INPUT_EXCEPTION} saying {wanted:?}, got \
                     {code:?} saying {message:?}"
                );
                // A refused update leaves the stored batching untouched.
                assert_eq!(
                    stored,
                    Some(STATE_MACHINE_MAX_BATCH_SIZE),
                    "case {case:?}: a refused update must change nothing, got {described:?}"
                );
            }
            None => {
                assert_eq!(
                    status,
                    200,
                    "case {case:?}: the update must be served, got {status} with {:?}",
                    rendered(&body)
                );
                assert_eq!(
                    stored,
                    Some(size),
                    "case {case:?}: a served update writes the batch size it carried, got \
                     {described:?}"
                );
            }
        }
    }
}
