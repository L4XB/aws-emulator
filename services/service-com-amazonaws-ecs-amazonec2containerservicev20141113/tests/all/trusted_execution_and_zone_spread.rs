// SPDX-License-Identifier: CC0-1.0

//! The ISOLATION a revision asks its tasks to run under, and WHERE a Fargate service places the
//! tasks it keeps — driven end to end over the shared wire harness in [`crate::ecs_wire`], with
//! the Amazon EC2 service mounted beside this one for the network half, so every value asserted
//! is read back through `RegisterTaskDefinition`, `DescribeTasks` and `DescribeTaskDefinition`.
//!
//! # The rules under test
//!
//! > "Trusted execution is supported only for Amazon ECS Managed Instances"
//! > (`TrustedExecutionConfiguration`): the isolation is a property of the machine a task runs
//! > on, which no other launch type's capacity presents anything of — so a revision that asks
//! > for it is validated against that launch type alone (`TaskDefinition$compatibilities`, "the
//! > task launch types the task definition was validated against"), and a registration that
//! > REQUIRES any OTHER launch type and asks for it is refused naming the member, before any
//! > revision of the family is minted.
//!
//! > A placement whose `awsvpcConfiguration` names subnets in several Availability Zones is
//! > balanced across those zones: each further task goes into the zone holding the fewest of
//! > its group's running tasks, so a two-task service over two zones runs one task in each.
//!
//! # What the rows span
//!
//! The isolation rows span every `IsolationMode` the API publishes
//! (`smithy_query(query="shape",shape="com.amazonaws.ecs#IsolationMode")`), each read both ways
//! — the launch types the stored revision reports, and the refusal a Fargate registration of it
//! earns — beside a revision asking for no isolation at all. The refusal rows span every
//! `Compatibility` a registration may require
//! (`smithy_query(query="shape",shape="com.amazonaws.ecs#Compatibility")`): the three launch
//! types the isolation is served on none of, the one it is served on, and a registration that
//! requires nothing at all.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    count, create_cluster, ec2_element, ec2_form, emulator_with_ec2, list, ok, poll_until, refusal,
    service, string, SIGNED_REGION,
};

/// The one launch type a revision asking for trusted execution is validated against.
const MANAGED_INSTANCES: &str = "MANAGED_INSTANCES";

/// The sentence a Fargate registration asking for it is refused with — the one sentence this
/// API states for a member Fargate capacity provides nothing for, naming that member.
const TRUSTED_EXECUTION_UNSUPPORTED: &str =
    "Fargate compatible task definitions do not support trustedExecutionConfiguration";

/// The same sentence for the launch type `word` names.
fn unsupported_for(word: &str) -> String {
    format!("{word} compatible task definitions do not support trustedExecutionConfiguration")
}

/// Every `IsolationMode` the API publishes
/// (`smithy_query(query="shape",shape="com.amazonaws.ecs#IsolationMode")`).
const ISOLATION_MODES: [&str; 3] = ["SHARED", "ISOLATED_SANDBOX", "CONFIDENTIAL_SANDBOX"];

/// The attestation policy `CONFIDENTIAL_SANDBOX` requires ("this parameter is required when
/// `isolationMode` is `CONFIDENTIAL_SANDBOX`"), as the base64 envelope that member carries.
const ATTESTATION_POLICY: &str = "eyJwb2xpY3kiOiJhbGxvdyJ9";

/// The `trustedExecutionConfiguration` for `mode`, with the attestation policy the mode that
/// requires one carries.
fn isolation(mode: &str) -> Value {
    let mut configuration = json!({ "isolationMode": mode });
    if mode == "CONFIDENTIAL_SANDBOX" {
        configuration["attestationPolicy"] = json!(ATTESTATION_POLICY);
    }
    configuration
}

/// The body of a registration of `family`, with `extra` written over it.
fn registration(family: &str, extra: Value) -> Value {
    let mut body = json!({
        "family": family,
        "networkMode": "awsvpc",
        "cpu": "256",
        "memory": "512",
        "containerDefinitions": [{
            "name": "app",
            "image": "public.ecr.aws/nginx/nginx:latest",
        }],
    });
    crate::ecs_wire::with_members(&mut body, extra);
    body
}

#[tokio::test]
async fn trusted_execution_narrows_the_launch_types_and_fargate_refuses_it() {
    let router = service();
    let case = "a revision asking for trusted execution";

    // The control: the identical revision asking for NO isolation is validated against every
    // launch type its parameters support, which is what the narrowing is read against.
    let plain = ok(
        &router,
        "RegisterTaskDefinition",
        registration("isolationplain", json!({})),
        case,
    )
    .await;
    let plain_compatibilities: BTreeSet<String> = list(&plain["taskDefinition"], "compatibilities", case)
        .into_iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect();
    assert!(
        plain_compatibilities.len() > 1 && plain_compatibilities.contains(MANAGED_INSTANCES),
        "case {case:?}: expected a plain revision to be validated against several launch types, \
         got {plain}"
    );

    for (index, mode) in ISOLATION_MODES.into_iter().enumerate() {
        let case = format!("{case}: {mode}");
        let family = format!("isolation{index}");
        let registered = ok(
            &router,
            "RegisterTaskDefinition",
            registration(
                &family,
                json!({ "trustedExecutionConfiguration": isolation(mode) }),
            ),
            &case,
        )
        .await;
        // The configuration is STORED, and the launch types the revision reports are narrowed
        // to the one capacity that serves it.
        assert_eq!(
            registered["taskDefinition"]["trustedExecutionConfiguration"]["isolationMode"].as_str(),
            Some(mode),
            "case {case:?}: expected the isolation to be stored, got {registered}"
        );
        assert_eq!(
            list(&registered["taskDefinition"], "compatibilities", &case),
            vec![Value::String(MANAGED_INSTANCES.to_string())],
            "case {case:?}: expected only the managed-instances launch type, got {registered}"
        );
        // Read back through the operation that owns the stored revision, so the narrowing is
        // the record's rather than the answer of the call that wrote it.
        let read = ok(
            &router,
            "DescribeTaskDefinition",
            json!({ "taskDefinition": family.clone() }),
            &case,
        )
        .await;
        assert_eq!(
            list(&read["taskDefinition"], "compatibilities", &case),
            vec![Value::String(MANAGED_INSTANCES.to_string())],
            "case {case:?}: expected the stored revision to report the same, got {read}"
        );

        // And a registration that REQUIRES Fargate and asks for the same isolation is refused,
        // naming the member the caller has to take out.
        let (code, message) = refusal(
            &router,
            "RegisterTaskDefinition",
            registration(
                &format!("isolationfargate{index}"),
                json!({
                    "requiresCompatibilities": ["FARGATE"],
                    "trustedExecutionConfiguration": isolation(mode),
                }),
            ),
            &case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("ClientException", TRUSTED_EXECUTION_UNSUPPORTED),
            "case {case:?}: expected the Fargate refusal, got {code} with {message:?}"
        );
    }
}

#[tokio::test]
async fn trusted_execution_is_refused_for_every_required_launch_type_that_serves_none_of_it() {
    let router = service();
    let family = "isolationrequired";
    let case = "a family whose revisions ask for trusted execution";

    // The two registrations Amazon ECS accepts, which the refusals below are read against: the
    // revision asking for no isolation, and the one asking for it while requiring the capacity
    // that serves it.
    let first = ok(
        &router,
        "RegisterTaskDefinition",
        registration(
            family,
            json!({ "requiresCompatibilities": [MANAGED_INSTANCES] }),
        ),
        case,
    )
    .await;
    assert_eq!(
        count(&first["taskDefinition"], "revision", case),
        1,
        "case {case:?}: expected the first registration to mint revision 1, got {first}"
    );
    let second = ok(
        &router,
        "RegisterTaskDefinition",
        registration(
            family,
            json!({
                "requiresCompatibilities": [MANAGED_INSTANCES],
                "trustedExecutionConfiguration": isolation("SHARED"),
            }),
        ),
        case,
    )
    .await;
    assert_eq!(
        (
            count(&second["taskDefinition"], "revision", case),
            list(&second["taskDefinition"], "compatibilities", case),
        ),
        (2, vec![Value::String(MANAGED_INSTANCES.to_string())]),
        "case {case:?}: expected revision 2 validated against the managed instances alone, got \
         {second}"
    );

    // And what every OTHER launch type a registration may require earns for asking for it: the
    // launch types come from `Compatibility`, and the word each row expects is the one this
    // API's sentence names that launch type by.
    // (case, what the registration requires, the word the refusal names)
    let rows: &[(&str, &[&str], &str)] = &[
        ("requires Fargate", &["FARGATE"], "Fargate"),
        (
            "requires the caller's own Amazon EC2 capacity",
            &["EC2"],
            "EC2",
        ),
        (
            "requires the machines of the caller's own premises",
            &["EXTERNAL"],
            "External",
        ),
        (
            "requires the capacity that serves it beside one that does not",
            &[MANAGED_INSTANCES, "EC2"],
            "EC2",
        ),
    ];
    for (row, required, word) in rows {
        for mode in ISOLATION_MODES {
            let case = format!("{row}, isolation {mode}");
            let (code, message) = refusal(
                &router,
                "RegisterTaskDefinition",
                registration(
                    family,
                    json!({
                        "requiresCompatibilities": required,
                        "trustedExecutionConfiguration": isolation(mode),
                    }),
                ),
                &case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                ("ClientException", unsupported_for(word).as_str()),
                "case {case:?}: expected the refusal naming {word}, got {code} with {message:?}"
            );
        }
    }

    // None of those refusals minted anything: the family still holds exactly the two revisions
    // the accepted registrations wrote, read back through the listing that owns them.
    let listed = ok(
        &router,
        "ListTaskDefinitions",
        json!({ "familyPrefix": family }),
        case,
    )
    .await;
    let revisions: Vec<String> = list(&listed, "taskDefinitionArns", case)
        .iter()
        .filter_map(|arn| arn.as_str().map(str::to_string))
        .filter_map(|arn| arn.rsplit('/').next().map(str::to_string))
        .collect();
    assert_eq!(
        revisions,
        vec![format!("{family}:1"), format!("{family}:2")],
        "case {case:?}: expected the family to hold revisions 1 and 2 only, got {listed}"
    );
}

/// Create one VPC and one subnet in each named zone through Amazon EC2's own API, and answer
/// the subnet ids.
async fn network(router: &MultiServiceRouter, zones: &[String], case: &str) -> Vec<String> {
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", "10.93.0.0/16")], case).await,
        "vpcId",
        case,
    );
    let mut subnets = Vec::new();
    for (index, zone) in zones.iter().enumerate() {
        let cidr = format!("10.93.{index}.0/24");
        let created = ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", cidr.as_str()),
                ("AvailabilityZone", zone.as_str()),
            ],
            case,
        )
        .await;
        subnets.push(ec2_element(&created, "subnetId", case));
    }
    subnets
}

#[tokio::test]
async fn a_fargate_service_spreads_its_tasks_over_the_zones_of_its_subnets() {
    let router = emulator_with_ec2();
    let case = "a two-task Fargate service over two zones";
    let cluster = "zonespread";
    create_cluster(&router, cluster, case).await;
    let zones: Vec<String> = ["a", "b"]
        .iter()
        .map(|suffix| format!("{SIGNED_REGION}{suffix}"))
        .collect();
    let subnets = network(&router, &zones, case).await;
    ok(
        &router,
        "RegisterTaskDefinition",
        registration("zonespread", json!({ "requiresCompatibilities": ["FARGATE"] })),
        case,
    )
    .await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": "spread",
            "taskDefinition": "zonespread",
            "desiredCount": 2,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": subnets.clone(),
                    "securityGroups": ["sg-0123456789abcdef0"],
                },
            },
        }),
        case,
    )
    .await;

    // The tasks the scheduler placed, read back through the operation that owns them.
    let listed = poll_until(
        case,
        "the service's two tasks",
        || {
            ok(
                &router,
                "ListTasks",
                json!({ "cluster": cluster, "serviceName": "spread" }),
                case,
            )
        },
        |body| list(body, "taskArns", case).len() == 2,
    )
    .await;
    let task_arns: Vec<Value> = list(&listed, "taskArns", case);
    let described = ok(
        &router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": task_arns }),
        case,
    )
    .await;
    let placed: BTreeSet<String> = list(&described, "tasks", case)
        .iter()
        .map(|task| string(task, "availabilityZone", case))
        .collect();
    assert_eq!(
        placed,
        zones.iter().cloned().collect::<BTreeSet<String>>(),
        "case {case:?}: expected one task in each zone of the service's subnets, got {described}"
    );
}
