// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::ECS::CapacityProvider` Amazon ECS refused reports on its `CREATE_FAILED`
//! event, end to end over the awsQuery wire.
//!
//! RULE under test: **a resource provider reports a refused call as the exception IT raised for
//! it — the plugin's wording of the class the refusal falls in, naming the call the handler was
//! making, around the owning service's own sentence followed by the diagnostic of the SDK CLIENT
//! THAT PROVIDER HOLDS.** A resource provider is a per-TYPE artifact built against whichever
//! generation of its service's SDK it was published with, so the name and the shape in that
//! diagnostic belong to the provider and not to the service: this type's provider words
//! `Invalid request provided: <the call> error: <the service's sentence> (Service: Ecs, Status
//! Code: <status>, Request ID: <id>) (SDK Attempt Count: <n>)`, where the TASK DEFINITION
//! provider of the SAME service words a semicolon-separated envelope naming `AmazonECS`, the
//! error code and the proxy ([`crate::ecs_task_definition_refused_resource_reason`]). Which
//! refusal the create earned changes neither part.
//!
//! Why it matters: tooling and operators parse the handler reason to recover the failing
//! operation, the originating service and the status code. With the plugin's wrapper stripped
//! the reason is indistinguishable from any other message that service words, and the failing
//! API call is unidentifiable — so a rollback cannot be triaged as a template defect worth
//! re-templating rather than a condition worth retrying.
//!
//! The rows differ along what the rule generalises over: WHICH refusal the create earned — a
//! group Amazon EC2 Auto Scaling holds none of, a name under a prefix Amazon ECS keeps for its
//! own providers, a managed-scaling target capacity under and over the percentage its member
//! takes, and a scaling step-size pair that bounds no step — and so along the sentence that
//! service worded, while the wrapper, the diagnostic's shape and the class are the same for
//! every one of them. None of them waits out a span: each waits for the CONDITION — the
//! resource's event recorded, the stack settled — so what it observes never depends on how fast
//! the host runs.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_and_ecs_service_resources::ecs;
use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, envelope_parts, failed_resource_reason,
    is_a_request_id, router, settled_stack_status, REGION,
};

/// The SDK name THIS type's provider reports Amazon ECS under: that model's `sdkId` with only
/// the initial capitalised, which is the client the generation it was published with carries.
const ECS_SERVICE: &str = "Ecs";

/// The status the modelled error a create this service refuses answers carries
/// (`ClientException`, `@httpError(400)`).
const REFUSED_STATUS: u16 = 400;

/// The `HandlerErrorCode` class a refusal of the REQUEST falls in, which is also the class
/// whose exception the provider words.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The wording the resource-provider plugin puts on that class, and what this type's provider
/// writes after the name of the call it was making.
const INVALID_REQUEST_PROVIDED: &str = "Invalid request provided: ";
const CALL_LABEL_SUFFIX: &str = " error: ";

/// The call every row's refusal answers, which is the one the provider names in its label.
const CREATE_CAPACITY_PROVIDER: &str = "CreateCapacityProvider";

/// The statuses a failed resource and the stack it failed settle in.
const CREATE_FAILED: &str = "CREATE_FAILED";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The logical id of the capacity provider every template declares.
const PROVIDER_ID: &str = "Cap";

/// The group reference every row names: one no Auto Scaling group of the account answers to, so
/// nothing but the declaration decides the refusal.
const UNHELD_GROUP: &str = "a-group-nothing-created";

/// One row: the stack to deploy, the provider name and the declaration Amazon ECS refuses, and
/// the sentence that service worded for it.
struct Row {
    case: &'static str,
    stack: &'static str,
    name: &'static str,
    /// The `AutoScalingGroupProvider` members beyond the group reference, as YAML lines
    /// indented eight spaces.
    binding: &'static str,
    /// The owning service's own sentence, which the quoted message must carry verbatim.
    sentence: &'static str,
}

/// The sentence Amazon ECS words for a reference naming a group it resolves none of
/// (`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/state/\
/// auto_scaling_groups.rs`).
const UNRESOLVED_GROUP_SENTENCE: &str = "The specified Auto Scaling group does not exist. \
                                         Specify a valid Auto Scaling group and try again.";

/// The one it words for a name outside the rule `CreateCapacityProvider$name` documents — its
/// length, its character set, or a prefix Amazon ECS keeps for its own providers (that crate's
/// `CAPACITY_PROVIDER_NAME_INVALID_MESSAGE`).
const INVALID_NAME_SENTENCE: &str =
    "The specified capacity provider name is invalid. Up to 255 characters are allowed, \
     including letters (upper and lowercase), numbers, underscores, and hyphens. The name \
     cannot be prefixed with \"aws\", \"ecs\", or \"fargate\". Specify a valid name and try \
     again.";

/// The one it words for a `managedScaling$targetCapacity` outside the percentage that member
/// takes (that crate's `MANAGED_SCALING_TARGET_CAPACITY_MESSAGE`).
const INVALID_TARGET_CAPACITY_SENTENCE: &str =
    "The managed scaling target capacity value is invalid. Specify an integer greater than 0 \
     and less than or equal to 100 and try again.";

/// And the one it words for a step-size pair that bounds no scale-out step (that crate's
/// `MANAGED_SCALING_STEP_SIZE_MESSAGE`).
const INVALID_STEP_SIZE_SENTENCE: &str =
    "The minimum or maximum scaling step size value is invalid. Specify a minimum scaling step \
     size value that is less than or equal to the maximum scaling step size value and try \
     again.";

const ROWS: &[Row] = &[
    Row {
        case: "a declaration naming an Auto Scaling group the account does not hold",
        stack: "ecs-cp-reason-unheld-group",
        name: "cfn-cp-reason-unheld-group-provider",
        binding: "",
        sentence: UNRESOLVED_GROUP_SENTENCE,
    },
    Row {
        case: "a name under a prefix Amazon ECS keeps for its own providers",
        stack: "ecs-cp-reason-reserved-name",
        name: "aws-ecs-cp-reason-reserved",
        binding: "",
        sentence: INVALID_NAME_SENTENCE,
    },
    Row {
        case: "a managed-scaling target capacity under the percentage the member takes",
        stack: "ecs-cp-reason-target-too-low",
        name: "cfn-cp-reason-target-too-low-provider",
        binding: "        ManagedScaling:\n          Status: ENABLED\n          \
                  TargetCapacity: 0\n",
        sentence: INVALID_TARGET_CAPACITY_SENTENCE,
    },
    Row {
        case: "a managed-scaling target capacity over it",
        stack: "ecs-cp-reason-target-too-high",
        name: "cfn-cp-reason-target-too-high-provider",
        binding: "        ManagedScaling:\n          Status: ENABLED\n          \
                  TargetCapacity: 101\n",
        sentence: INVALID_TARGET_CAPACITY_SENTENCE,
    },
    Row {
        case: "a scaling step-size pair whose minimum is above its maximum",
        stack: "ecs-cp-reason-step-size",
        name: "cfn-cp-reason-step-size-provider",
        binding: "        ManagedScaling:\n          Status: ENABLED\n          \
                  TargetCapacity: 80\n          MinimumScalingStepSize: 9\n          \
                  MaximumScalingStepSize: 2\n",
        sentence: INVALID_STEP_SIZE_SENTENCE,
    },
];

/// The row's template: the capacity provider alone, bound onto a group nothing created, so the
/// only thing that can decide the outcome is the declaration itself.
fn template(row: &Row) -> String {
    format!(
        "Resources:\n  {PROVIDER_ID}:\n    Type: AWS::ECS::CapacityProvider\n    \
         Properties:\n      Name: {name}\n      AutoScalingGroupProvider:\n        \
         AutoScalingGroupArn: {UNHELD_GROUP}\n{binding}",
        name = row.name,
        binding = row.binding,
    )
}

/// Deploy one row's stack and answer the quoted provider message, the token of the resource
/// request and the class the failure was filed under.
async fn refusal_of(
    router: &MultiServiceRouter,
    row: &Row,
    stack: &str,
) -> (String, String, String) {
    let (status, body) = create_stack(router, stack, &template(row), &[]).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected HTTP 200 from CreateStack, got {status} with {body}",
        row.case
    );
    let reason =
        failed_resource_reason(row.case, router, REGION, stack, PROVIDER_ID, CREATE_FAILED).await;
    envelope_parts(row.case, &reason)
}

/// The exception the provider raised, with the plugin's wording and the provider's own label
/// stripped off the front — which is what the owning service's sentence and its SDK's
/// diagnostic make up.
fn raised_exception(case: &str, quoted: &str) -> String {
    let label = format!("{CREATE_CAPACITY_PROVIDER}{CALL_LABEL_SUFFIX}");
    quoted
        .strip_prefix(INVALID_REQUEST_PROVIDED)
        .and_then(|rest| rest.strip_prefix(label.as_str()))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the quoted message to open with \
                 {INVALID_REQUEST_PROVIDED:?}{label:?}, got {quoted:?}"
            )
        })
        .to_string()
}

/// The names Amazon ECS holds a capacity provider under among those asked for, which a refused
/// create leaves empty.
async fn held_providers(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<String> {
    let (code, answer) = ecs(
        router,
        "DescribeCapacityProviders",
        &json!({"capacityProviders": [name]}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from DescribeCapacityProviders, got {code} with {answer}"
    );
    answer["capacityProviders"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|provider| provider["name"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn a_refused_capacity_provider_carries_the_call_the_handler_was_making() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (quoted, token, class) = refusal_of(&router, row, row.stack).await;

        let exception = raised_exception(case, &quoted);
        assert!(
            exception.starts_with(row.sentence),
            "case {case:?}: expected the raised exception to open with the owning service's own \
             sentence {:?}, got {exception:?}",
            row.sentence
        );
        // The diagnostic is the one THIS provider's SDK client words: the comma-separated
        // envelope naming the service as `Ecs`, closed by the attempts that client made.
        assert_sdk_diagnostic_with_attempts(case, &exception, ECS_SERVICE, REFUSED_STATUS);
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?}"
        );
        assert!(
            is_a_request_id(&token),
            "case {case:?}: expected the resource request's own token, got {token:?}"
        );

        // The create that was refused created nothing, and the stack says so.
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled, ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack to roll back, got {settled:?}"
        );
        let held = held_providers(&router, case, row.name).await;
        assert!(
            held.is_empty(),
            "case {case:?}: expected Amazon ECS to hold no provider {:?}, got {held:?}",
            row.name
        );
    }
}

#[tokio::test]
async fn the_diagnostic_states_each_refused_calls_own_request_id() {
    // The id in the diagnostic identifies the CALL, so two deployments refused the same way
    // state two different ids: an id frozen into the wording would identify nothing.
    let case = "two stacks declaring a provider over a group nothing created";
    let row = &ROWS[0];
    let router = router();

    let mut ids = Vec::new();
    for stack in ["ecs-cp-reason-ids-first", "ecs-cp-reason-ids-second"] {
        let (quoted, _, _) = refusal_of(&router, row, stack).await;
        let exception = raised_exception(case, &quoted);
        assert_sdk_diagnostic_with_attempts(case, &exception, ECS_SERVICE, REFUSED_STATUS);
        let stated = exception
            .rsplit_once("Request ID: ")
            .map(|(_, tail)| {
                tail.split(')')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            })
            .unwrap_or_else(|| panic!("case {case:?}: expected a Request ID, got {exception:?}"));
        ids.push(stated);
    }
    assert_ne!(
        ids[0], ids[1],
        "case {case:?}: expected each refused call's own Request ID, got {ids:?}"
    );
}
