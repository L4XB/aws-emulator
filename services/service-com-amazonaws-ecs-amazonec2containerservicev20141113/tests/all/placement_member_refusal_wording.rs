// SPDX-License-Identifier: CC0-1.0

//! How a PLACEMENT request's own members are refused: the sentence each violated member
//! earns, and the fact that the request is judged before any capacity is looked for —
//! driven end to end over the shared wire harness in [`crate::ecs_wire`], the same front
//! door a client uses, so nothing reaches into the state struct.
//!
//! Three rules, each asserted over a table that spans its class rather than over one
//! request:
//!
//! 1. Every member of `overrides` replaces something the STORED revision fixed, so each is
//!    weighed against that revision — and an `inferenceAcceleratorOverrides` entry overrides
//!    an accelerator of it: `InferenceAcceleratorOverride$deviceName` "must match a
//!    `deviceName` specified in the task definition", and such a device is one
//!    "referenced in a container definition as a `ResourceRequirement`"
//!    (`InferenceAccelerator$deviceName`; `ResourceRequirement$value` — "when the type is
//!    `InferenceAccelerator`, the `value` matches the `deviceName`"). An override naming a
//!    device no container of the revision reserves overrides nothing of it and is refused
//!    naming that device.
//! 2. `RunTask$propagateTags`: "An error will be received if you specify the SERVICE option
//!    when running a task" — a value the member's own enum admits and this call does not, so
//!    the refusal is the sentence that states exactly that, naming the member.
//! 3. `PlacementConstraint$expression` is "a cluster query language expression to apply to
//!    the constraint", so a `memberOf` entry stating text that language cannot read states
//!    no predicate over the candidates at all and is refused naming the expression.
//!
//! And the ORDERING all three turn on: a request is validated before a host is looked for,
//! so every refusal below is the same in a cluster that holds capacity and in one that holds
//! none — the message is the only thing that tells "your request is wrong", which is
//! permanent, from "the cluster has no capacity", which a client may retry.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, create_cluster, list, ok, refusal, register_instance, service,
};

/// The cluster holding one container instance, where a well-formed placement can run.
const STOCKED_CLUSTER: &str = "overridesstocked";

/// A cluster holding no container instance at all, so a placement that reached the capacity
/// check would be refused for capacity instead — which is how each row below shows that the
/// request is judged first.
const EMPTY_CLUSTER: &str = "overridesempty";

/// What a placement into [`EMPTY_CLUSTER`] earns once its request IS well formed: the
/// capacity sentence, which no row that states a bad member may earn.
const NO_CONTAINER_INSTANCES: &str = "No Container Instances were found in your cluster.";

/// The error code every refusal below carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The EC2 instance the `StartTask` rows place on.
const INSTANCE_ID: &str = "i-0d1e2f3a4b5c60718";

/// The image the containers start from; irrelevant to all three rules, so one value.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The family whose one container reserves NO accelerator at all.
const PLAIN_FAMILY: &str = "overridesplain";

/// The family whose one container RESERVES an Elastic Inference accelerator device.
const ACCELERATOR_FAMILY: &str = "overridesaccelerator";

/// The device name [`ACCELERATOR_FAMILY`]'s container references.
const RESERVED_DEVICE: &str = "device1";

/// The accelerator type an override names. `InferenceAcceleratorOverride$deviceType` is "the
/// Elastic Inference accelerator type to use"; one value is enough, since the rule is about
/// the device NAME.
const DEVICE_TYPE: &str = "eia2.medium";

/// `InvalidParameterException$message` for an override naming a device no container
/// references: fixed text around the device the request named.
fn unreferenced_device(device_name: &str) -> String {
    format!(
        "Override for inferenceAccelerator named {device_name} is not referenced in any \
         containers"
    )
}

/// How many `inferenceAcceleratorOverrides` entries one placement may state, read from the
/// service's own bound rather than copied here, so the row AT the bound and the row one past
/// it follow whatever that bound is.
const MAX_ACCELERATOR_OVERRIDES: usize =
    service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::MAX_INFERENCE_ACCELERATOR_OVERRIDES;

/// The sentence a list past that bound earns: the noun the member's entries are counted in and
/// the bound, in the one sentence this API bounds a caller-sized list with.
fn at_most_accelerator_overrides() -> String {
    format!("inference accelerator overrides can have at most {MAX_ACCELERATOR_OVERRIDES} items.")
}

/// A container definition that reserves `device` as an Elastic Inference accelerator, or
/// nothing at all when `device` is `None`.
fn container(device: Option<&str>) -> Value {
    let mut definition = json!({ "name": "web", "image": IMAGE, "memory": 128 });
    if let Some(device) = device {
        definition["resourceRequirements"] =
            json!([{ "type": "InferenceAccelerator", "value": device }]);
    }
    definition
}

/// Register one revision of `family` whose container reserves `device`.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    device: Option<&str>,
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "containerDefinitions": [container(device)],
        }),
        case,
    )
    .await;
}

/// A router holding both clusters and both revisions, and the container instance the
/// `StartTask` rows name.
async fn fixture() -> (MultiServiceRouter, String) {
    let router = service();
    cluster_with_capacity(&router, STOCKED_CLUSTER, "fixture").await;
    create_cluster(&router, EMPTY_CLUSTER, "fixture").await;
    let host = register_instance(&router, STOCKED_CLUSTER, INSTANCE_ID, "fixture").await;
    register(&router, PLAIN_FAMILY, None, "fixture").await;
    register(&router, ACCELERATOR_FAMILY, Some(RESERVED_DEVICE), "fixture").await;
    (router, host)
}

/// A `RunTask` request into `cluster` for `family`, with `extra` written over it.
fn run_task(cluster: &str, family: &str, extra: Value) -> Value {
    let mut request = json!({ "cluster": cluster, "taskDefinition": family, "count": 1 });
    crate::ecs_wire::with_members(&mut request, extra);
    request
}

/// The `overrides` an `inferenceAcceleratorOverrides` row carries.
fn accelerator_overrides(device_name: &str) -> Value {
    json!({
        "overrides": {
            "inferenceAcceleratorOverrides": [
                { "deviceName": device_name, "deviceType": DEVICE_TYPE },
            ],
        },
    })
}

#[tokio::test]
async fn an_accelerator_override_naming_an_unreferenced_device_is_refused_before_any_placement() {
    let (router, host) = fixture().await;

    // The rows differ along the revision the override is weighed against and along the device
    // name the request carries — a name no container reserves, one differing only in case from
    // the reserved one, and a long name — so the refusal is shown to turn on the reference and
    // on nothing else about the value.
    let long_name = format!("device-{}", "d".repeat(60));
    let rows: [(&str, &str, &str); 5] = [
        ("a device no container of the revision declares", PLAIN_FAMILY, RESERVED_DEVICE),
        ("another device name against the same revision", PLAIN_FAMILY, "gpu-0"),
        ("a long device name", PLAIN_FAMILY, long_name.as_str()),
        (
            "a name differing only in case from the one reserved",
            ACCELERATOR_FAMILY,
            "DEVICE1",
        ),
        ("a second device beside the one reserved", ACCELERATOR_FAMILY, "device2"),
    ];

    for (what, family, device_name) in rows {
        let expected = unreferenced_device(device_name);
        // The same refusal in BOTH clusters: the request is judged before a host is looked
        // for, so the cluster holding no capacity earns the request's own sentence rather than
        // the capacity one.
        for cluster in [STOCKED_CLUSTER, EMPTY_CLUSTER] {
            let case = format!("RunTask, {what}, cluster {cluster:?}");
            let (code, message) = refusal(
                &router,
                "RunTask",
                run_task(cluster, family, accelerator_overrides(device_name)),
                &case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, expected.as_str()),
                "case {case:?}: expected the unreferenced-device refusal, got {code} with \
                 {message:?}"
            );
            assert_ne!(
                message, NO_CONTAINER_INSTANCES,
                "case {case:?}: a malformed request must not be answered with the capacity \
                 sentence"
            );
        }

        // And the other placement that carries a `TaskOverride` is held to the same rule, so
        // an override one of them refuses cannot be run by the other.
        let case = format!("StartTask, {what}");
        let mut request = json!({
            "cluster": STOCKED_CLUSTER,
            "taskDefinition": family,
            "containerInstances": [host.clone()],
        });
        crate::ecs_wire::with_members(&mut request, accelerator_overrides(device_name));
        let (code, message) = refusal(&router, "StartTask", request, &case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected the unreferenced-device refusal, got {code} with \
             {message:?}"
        );
    }

    // The rule is about the REFERENCE: an override naming the device the revision's container
    // really reserves overrides that accelerator and the task is placed.
    let case = "an override naming the device a container reserves";
    let body = ok(
        &router,
        "RunTask",
        run_task(
            STOCKED_CLUSTER,
            ACCELERATOR_FAMILY,
            accelerator_overrides(RESERVED_DEVICE),
        ),
        case,
    )
    .await;
    assert_eq!(
        list(&body, "tasks", case).len(),
        1,
        "case {case:?}: expected the task to be placed, got {body}"
    );

    // An entry carrying NO device name names no device to override, so it is not reported as a
    // device the revision lacks: the placement is made.
    let case = "an override entry naming no device at all";
    let body = ok(
        &router,
        "RunTask",
        run_task(
            STOCKED_CLUSTER,
            ACCELERATOR_FAMILY,
            json!({
                "overrides": {
                    "inferenceAcceleratorOverrides": [{ "deviceType": DEVICE_TYPE }],
                },
            }),
        ),
        case,
    )
    .await;
    assert_eq!(
        list(&body, "tasks", case).len(),
        1,
        "case {case:?}: expected the task to be placed, got {body}"
    );

    // And the list is BOUNDED before it is walked: each entry is weighed against every
    // container of the revision, so what one request may ask that walk to do is capped —
    // a list at the bound is weighed, one past it is refused for its size.
    let entries = |count: usize| {
        let overrides: Vec<Value> = (0..count)
            .map(|index| json!({ "deviceName": format!("device{index}"), "deviceType": DEVICE_TYPE }))
            .collect();
        json!({ "overrides": { "inferenceAcceleratorOverrides": overrides } })
    };
    let case = "a list at the bound";
    let (code, message) = refusal(
        &router,
        "RunTask",
        run_task(STOCKED_CLUSTER, ACCELERATOR_FAMILY, entries(MAX_ACCELERATOR_OVERRIDES)),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, unreferenced_device("device0").as_str()),
        "case {case:?}: a list at the bound is weighed entry by entry, got {code} with \
         {message:?}"
    );
    let case = "a list one past the bound";
    let (code, message) = refusal(
        &router,
        "RunTask",
        run_task(
            STOCKED_CLUSTER,
            ACCELERATOR_FAMILY,
            entries(MAX_ACCELERATOR_OVERRIDES + 1),
        ),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, at_most_accelerator_overrides().as_str()),
        "case {case:?}: expected the list to be refused for its size, got {code} with \
         {message:?}"
    );

    // And a well-formed placement into the cluster holding NO capacity still earns the
    // capacity sentence, so the rows above were refused for their request and not because
    // that cluster refuses everything.
    let case = "a well-formed placement into the cluster with no capacity";
    let (code, message) = refusal(
        &router,
        "RunTask",
        run_task(EMPTY_CLUSTER, PLAIN_FAMILY, json!({})),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, NO_CONTAINER_INSTANCES),
        "case {case:?}: expected the capacity sentence, got {code} with {message:?}"
    );
}

#[tokio::test]
async fn propagating_a_services_tags_from_a_standalone_placement_names_the_member() {
    let (router, host) = fixture().await;

    /// The sentence a value the operation does not accept earns: the fixed words and the
    /// member as the API publishes its name.
    const INVALID_VALUE: &str = "Invalid value for propagateTags";

    // The rows span the member's own value set (`smithy_query(query="shape",
    // shape="PropagateTags")`: TASK_DEFINITION, SERVICE, NONE): only the value naming a
    // SERVICE's tag set is refused, because a task a client places belongs to no service.
    let rows: [(&str, &str, bool); 3] = [
        ("the task definition's tags", "TASK_DEFINITION", true),
        ("no tags at all", "NONE", true),
        ("a service's tags", "SERVICE", false),
    ];
    for (what, value, accepted) in rows {
        for cluster in [STOCKED_CLUSTER, EMPTY_CLUSTER] {
            // A placement into the cluster with no capacity is refused for its capacity once
            // the request is well formed, so only the SERVICE row is compared there.
            if accepted && cluster == EMPTY_CLUSTER {
                continue;
            }
            let case = format!("RunTask, {what}, cluster {cluster:?}");
            let request = run_task(cluster, PLAIN_FAMILY, json!({ "propagateTags": value }));
            if accepted {
                let body = ok(&router, "RunTask", request, &case).await;
                assert_eq!(
                    list(&body, "tasks", &case).len(),
                    1,
                    "case {case:?}: expected the task to be placed, got {body}"
                );
                continue;
            }
            let (code, message) = refusal(&router, "RunTask", request, &case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, INVALID_VALUE),
                "case {case:?}: expected the member-naming refusal, got {code} with {message:?}"
            );
        }
    }

    // The other placement words it the same way: the rule is the member's, not one call's.
    let case = "StartTask asking for a service's tags";
    let (code, message) = refusal(
        &router,
        "StartTask",
        json!({
            "cluster": STOCKED_CLUSTER,
            "taskDefinition": PLAIN_FAMILY,
            "containerInstances": [host],
            "propagateTags": "SERVICE",
        }),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, INVALID_VALUE),
        "case {case:?}: expected the member-naming refusal, got {code} with {message:?}"
    );
}

/// Text that is no expression of the cluster query language, each malformed in a different
/// way the grammar can be malformed: a comparison with no value, a dangling join, an
/// unclosed grouping, a keyword on its own, a value list that is never closed, and a pattern
/// that is no regular expression.
const UNREADABLE_EXPRESSIONS: [(&str, &str); 6] = [
    ("a comparison with no value", "attribute:ecs.os-type =="),
    ("a dangling join", "attribute:ecs.os-type == linux and"),
    ("an unclosed grouping", "(attribute:ecs.os-type == linux"),
    ("a keyword on its own", "and"),
    ("a value list never closed", "attribute:slot in [alpha"),
    ("a pattern that is no regular expression", "attribute:slot =~ ["),
];

/// Expressions the language DOES read, spanning the tests and joins the guide publishes —
/// so the refusal above is shown to be about unreadable text and not about constraints.
const READABLE_EXPRESSIONS: [(&str, &str); 4] = [
    ("equality on an attribute", "attribute:ecs.os-type == linux"),
    ("a subject of the instance itself", "agentConnected == true"),
    ("a pattern test", "attribute:ecs.instance-type =~ t3.*"),
    (
        "a conjunction",
        "attribute:ecs.os-type == linux and agentConnected == true",
    ),
];

/// `InvalidParameterException$message` for a `memberOf` entry stating text the language
/// cannot read: fixed text around the expression the request carried.
fn unreadable_expression(expression: &str) -> String {
    format!("memberOf expression '{expression}' is invalid.")
}

/// The `placementConstraints` a `memberOf` row carries.
fn member_of(expression: &str) -> Value {
    json!({ "placementConstraints": [{ "type": "memberOf", "expression": expression }] })
}

#[tokio::test]
async fn a_member_of_constraint_stating_text_the_language_cannot_read_is_refused() {
    let (router, _) = fixture().await;
    let service_name = "memberofservice";
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": STOCKED_CLUSTER,
            "serviceName": service_name,
            "taskDefinition": PLAIN_FAMILY,
            "desiredCount": 0,
            "launchType": "EC2",
        }),
        "fixture",
    )
    .await;

    for (what, expression) in UNREADABLE_EXPRESSIONS {
        let expected = unreadable_expression(expression);
        // Every operation that takes the member is held to the rule: the launch, and the two
        // service calls that state a placement policy.
        let requests: [(&str, Value); 3] = [
            (
                "RunTask",
                run_task(STOCKED_CLUSTER, PLAIN_FAMILY, member_of(expression)),
            ),
            ("CreateService", {
                let mut request = json!({
                    "cluster": STOCKED_CLUSTER,
                    "serviceName": format!("created-{}", expression.len()),
                    "taskDefinition": PLAIN_FAMILY,
                    "desiredCount": 0,
                    "launchType": "EC2",
                });
                crate::ecs_wire::with_members(&mut request, member_of(expression));
                request
            }),
            ("UpdateService", {
                let mut request = json!({
                    "cluster": STOCKED_CLUSTER,
                    "service": service_name,
                    "desiredCount": 0,
                });
                crate::ecs_wire::with_members(&mut request, member_of(expression));
                request
            }),
        ];
        for (operation, request) in requests {
            let case = format!("{operation}, {what}: {expression:?}");
            let (code, message) = refusal(&router, operation, request, &case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, expected.as_str()),
                "case {case:?}: expected the unreadable-expression refusal, got {code} with \
                 {message:?}"
            );
        }

        // And the same text in the cluster that holds no capacity earns the same sentence: the
        // expression is read off the request, before any candidate is weighed against it.
        let case = format!("RunTask into the empty cluster, {what}");
        let (code, message) = refusal(
            &router,
            "RunTask",
            run_task(EMPTY_CLUSTER, PLAIN_FAMILY, member_of(expression)),
            &case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected the request's own sentence, got {code} with {message:?}"
        );
    }

    // An expression the language reads states a predicate the placement is held to, so the
    // call is answered rather than refused — whether or not any host holds of it.
    for (what, expression) in READABLE_EXPRESSIONS {
        let case = format!("RunTask, {what}: {expression:?}");
        ok(
            &router,
            "RunTask",
            run_task(STOCKED_CLUSTER, PLAIN_FAMILY, member_of(expression)),
            &case,
        )
        .await;
    }
}
