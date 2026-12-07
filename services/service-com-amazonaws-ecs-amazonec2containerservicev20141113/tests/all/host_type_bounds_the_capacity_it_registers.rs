// SPDX-License-Identifier: CC0-1.0

//! The CAPACITY an Amazon EC2 instance launched into a cluster gives it, in the amounts the
//! machine's INSTANCE TYPE publishes — driven end to end over the shared wire harness in
//! [`crate::ecs_wire`] with the Amazon EC2 service mounted beside this one on one engine, so
//! each host is launched through EC2's own `RunInstances` and every number asserted is read
//! back through `ListContainerInstances`, `DescribeContainerInstances`,
//! `DescribeInstanceTypes` and `RunTask`.
//!
//! # The rule under test
//!
//! > A running Amazon EC2 instance of the account whose user data configures the container
//! > agent with a cluster of the account registers as an `ACTIVE`, agent-connected container
//! > instance of that cluster whose `registeredResources` are the amounts its INSTANCE TYPE
//! > offers — `ContainerInstance$registeredResources` is "the amount of each resource that was
//! > available on the container instance when the container agent registered it", the memory
//! > being that type's published `MemoryInfo$SizeInMiB` and the CPU its published
//! > `VCpuInfo$DefaultVCpus` counted in the units Amazon ECS expresses CPU in ("1024 CPU units
//! > is the equivalent of 1 vCPU", `TaskDefinition$cpu`) — so the largest `EC2` task the
//! > cluster can place on that host is one reserving exactly the memory the type publishes,
//! > and a run reserving one MiB more places nothing: it answers 200 with `tasks` empty and one
//! > `Failure` per candidate host, `Failure$reason` carrying the structured `RESOURCE:MEMORY`
//! > code of the resource that ran out and `Failure$arn` naming the host by its id alone.
//!
//! No client call stands between the launch and the capacity: `RegisterContainerInstance` is
//! "only used by the Amazon ECS agent, and it is not intended for use outside of the agent",
//! and the agent runs ON the machine — so each row launches the instance the documented way
//! ("echo ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config" in its user data), with no Auto Scaling
//! group and no capacity provider, and then POLLS the listing exactly as a client waiting for
//! its capacity does.
//!
//! # What the rows span
//!
//! The INSTANCE TYPE the capacity comes from, which is what the rule generalises over: two
//! sizes of one burstable family, two families of the same memory with different vCPU counts,
//! and a memory-optimized type an order of magnitude larger than the smallest row. Each row
//! carries the memory and the vCPUs AWS publishes for its type (`DescribeInstanceTypes`
//! `MemoryInfo.SizeInMiB` and `VCpuInfo.DefaultVCpus`), and the row is also checked against
//! what Amazon EC2's own API publishes for the type in this emulator — so neither a figure the
//! rows got wrong nor a registration reading some other type's figures can pass. The
//! placement boundary each row proves is derived from that memory rather than written down, so
//! every row tests a different pair of (placeable, refused) task sizes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, emulator_with_ec2, list, ok, poll_until, string,
    xml_element, ACCOUNT, SIGNED_REGION,
};

/// The cluster each row launches its one host into.
const CLUSTER: &str = "typedcapacity";

/// The AMI every launch boots. Well-formed (`ami-<17 hexadecimal digits>`), which is all a
/// launch needs: which AMI carries the container agent is not a fact this emulator publishes,
/// so it is not what the registration is keyed on.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// `ContainerInstance$status` of a registered host.
const ACTIVE: &str = "ACTIVE";

/// The two `Resource$name`s a registration reports an AMOUNT for, spelled out here rather than
/// imported so a wrong constant in the implementation cannot make a row pass.
const RESOURCE_CPU: &str = "CPU";
const RESOURCE_MEMORY: &str = "MEMORY";

/// The CPU units one vCPU is: "1024 CPU units is the equivalent of 1 vCPU"
/// (`TaskDefinition$cpu`).
const CPU_UNITS_PER_VCPU: i64 = 1024;

/// `Failure$reason` a placement no host had the memory for carries: the structured
/// `RESOURCE:<name>` code over the memory resource's own name.
const MEMORY_RAN_OUT: &str = "RESOURCE:MEMORY";

/// The container every revision below runs, and the MiB it is presented. A container cannot be
/// presented more memory than its task carries, and the smallest row's type publishes far more
/// than this, so one figure serves every row.
const CONTAINER: &str = "web";
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";
const CONTAINER_MEMORY: i64 = 128;

/// The families a row registers its revisions under: one sized at exactly the memory the host
/// registered, one at a single MiB more.
const FITS_FAMILY: &str = "typedfits";
const OVERSIZED_FAMILY: &str = "typedover";

/// One row: the instance type a host is launched as, and the memory and vCPUs AWS publishes
/// for that type (`DescribeInstanceTypes`: `MemoryInfo.SizeInMiB`, `VCpuInfo.DefaultVCpus`).
struct Row {
    case: &'static str,
    instance_type: &'static str,
    memory_mib: i64,
    vcpus: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "the smallest burstable size",
        instance_type: "t3.micro",
        memory_mib: 1_024,
        vcpus: 2,
    },
    Row {
        case: "a larger size of the same burstable family",
        instance_type: "t3.small",
        memory_mib: 2_048,
        vcpus: 2,
    },
    Row {
        case: "a general-purpose type",
        instance_type: "m5.large",
        memory_mib: 8_192,
        vcpus: 2,
    },
    Row {
        case: "a compute-optimized type of the same memory and twice the vCPUs",
        instance_type: "c5.xlarge",
        memory_mib: 8_192,
        vcpus: 4,
    },
    Row {
        case: "a memory-optimized type an order of magnitude larger",
        instance_type: "r5.large",
        memory_mib: 16_384,
        vcpus: 2,
    },
];

/// What Amazon EC2's OWN API publishes for `instance_type`: its memory in MiB and its default
/// vCPUs, read through `DescribeInstanceTypes` rather than out of a store.
async fn published_facts(
    router: &MultiServiceRouter,
    instance_type: &str,
    case: &str,
) -> (i64, i64) {
    let described = ec2_form(
        router,
        "DescribeInstanceTypes",
        &[("InstanceType.1", instance_type)],
        case,
    )
    .await;
    let memory = xml_element(&described, "sizeInMiB")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected Amazon EC2 to publish the memory of {instance_type}, \
                 got {described}"
            )
        });
    let vcpus = xml_element(&described, "defaultVCpus")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected Amazon EC2 to publish the vCPUs of {instance_type}, \
                 got {described}"
            )
        });
    (memory, vcpus)
}

/// Launch ONE instance of `instance_type` into the cluster the documented way — the agent's
/// `ECS_CLUSTER` assignment appended to its configuration file, base64 as a launch carries it
/// ("user data must be base64-encoded") — with no Auto Scaling group and no capacity provider,
/// and answer the Amazon EC2 instance id the launch minted.
async fn launch(router: &MultiServiceRouter, instance_type: &str, case: &str) -> String {
    use ::base64::Engine as _;

    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", "10.70.0.0/16")], case).await,
        "vpcId",
        case,
    );
    let subnet = ec2_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.70.0.0/20"),
                ("AvailabilityZone", format!("{SIGNED_REGION}a").as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let user_data = ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n"
    ));
    ec2_element(
        &ec2_form(
            router,
            "RunInstances",
            &[
                ("ImageId", IMAGE_ID),
                ("InstanceType", instance_type),
                ("SubnetId", subnet.as_str()),
                ("MinCount", "1"),
                ("MaxCount", "1"),
                ("UserData", user_data.as_str()),
            ],
            case,
        )
        .await,
        "instanceId",
        case,
    )
}

/// The one container instance of the cluster, waited for: the registration is the AGENT's and
/// falls due on the CLOCK, so this polls the listing for the condition rather than sleeping.
async fn registered_host(router: &MultiServiceRouter, case: &str) -> String {
    let listed = poll_until(
        case,
        "the launched instance to register as container-instance capacity",
        || {
            ok(
                router,
                "ListContainerInstances",
                json!({ "cluster": CLUSTER }),
                case,
            )
        },
        |body| {
            body["containerInstanceArns"]
                .as_array()
                .is_some_and(|arns| arns.len() == 1)
        },
    )
    .await;
    list(&listed, "containerInstanceArns", case)
        .into_iter()
        .next()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected one container-instance ARN, got {listed}")
        })
}

/// That registration, as `DescribeContainerInstances` reports it now.
async fn described_host(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let described = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": CLUSTER, "containerInstances": [arn] }),
        case,
    )
    .await;
    list(&described, "containerInstances", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the registration back, got {described}"))
}

/// The amount a named resource of `instance` reports, out of the named resource LIST.
fn amount(instance: &Value, list_member: &str, name: &str, case: &str) -> i64 {
    instance[list_member]
        .as_array()
        .into_iter()
        .flatten()
        .find(|resource| resource["name"].as_str() == Some(name))
        .and_then(|resource| resource["integerValue"].as_i64())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {list_member} to report {name}, got {instance}")
        })
}

/// Register one `EC2`-compatible revision of `family` reserving `memory` MiB for the whole
/// task (`TaskDefinition$memory`: "the amount of memory (in MiB) used by the task").
async fn register_revision(router: &MultiServiceRouter, family: &str, memory: i64, case: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "memory": memory.to_string(),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": CONTAINER_MEMORY,
            }],
        }),
        case,
    )
    .await;
}

/// One `RunTask` of `family` on the cluster's own capacity, answered with the whole body.
async fn run_task(router: &MultiServiceRouter, family: &str, case: &str) -> Value {
    ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "count": 1,
            "launchType": "EC2",
        }),
        case,
    )
    .await
}

#[tokio::test]
async fn a_launched_host_registers_the_capacity_its_instance_type_publishes() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row, so the capacity a row reads is the one ITS launch gave.
        let router = emulator_with_ec2();
        create_cluster(&router, CLUSTER, case).await;

        // What Amazon EC2 publishes for the type, through its own API — the figures the
        // registration has to report, and the ones the rows above state independently.
        let (memory_mib, vcpus) = published_facts(&router, row.instance_type, case).await;
        assert_eq!(
            (memory_mib, vcpus),
            (row.memory_mib, row.vcpus),
            "case {case:?}: expected Amazon EC2 to publish {} MiB and {} vCPUs for {}, got {} \
             MiB and {} vCPUs",
            row.memory_mib,
            row.vcpus,
            row.instance_type,
            memory_mib,
            vcpus
        );

        let instance_id = launch(&router, row.instance_type, case).await;
        let arn = registered_host(&router, case).await;
        let host = described_host(&router, &arn, case).await;

        // 1. The registration is the machine's, live and agent-connected.
        assert_eq!(
            string(&host, "ec2InstanceId", case),
            instance_id,
            "case {case:?}: expected the registration of the launched host {instance_id}, got \
             {host}"
        );
        assert_eq!(
            host["status"].as_str(),
            Some(ACTIVE),
            "case {case:?}: expected the host {instance_id} to be {ACTIVE}, got {host}"
        );
        assert_eq!(
            host["agentConnected"].as_bool(),
            Some(true),
            "case {case:?}: expected the agent of {instance_id} to be connected, got {host}"
        );

        // 2. And it reports the amounts its instance type offers: the memory as published, the
        //    CPU in the units Amazon ECS counts CPU in.
        let registered_memory = amount(&host, "registeredResources", RESOURCE_MEMORY, case);
        assert_eq!(
            registered_memory, memory_mib,
            "case {case:?}: expected a {} host to register the {} MiB its type publishes as \
             {RESOURCE_MEMORY}, got {registered_memory} in {host}",
            row.instance_type, memory_mib
        );
        let registered_cpu = amount(&host, "registeredResources", RESOURCE_CPU, case);
        assert_eq!(
            registered_cpu,
            vcpus * CPU_UNITS_PER_VCPU,
            "case {case:?}: expected a {} host to register its {vcpus} vCPUs as {} \
             {RESOURCE_CPU} units, got {registered_cpu} in {host}",
            row.instance_type,
            vcpus * CPU_UNITS_PER_VCPU
        );

        // The ARN the listing reports carries the cluster the host registered into; a FAILURE
        // about the same host names it by its id alone.
        let host_id = arn.rsplit('/').next().unwrap_or_default().to_string();
        assert_eq!(
            arn,
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:container-instance/{CLUSTER}/{host_id}"),
            "case {case:?}: expected the cluster-scoped container-instance ARN, got {arn}"
        );
        let failure_arn =
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:container-instance/{host_id}");

        // 3. One MiB past what the type publishes is past what the cluster can place: a 200
        //    that placed nothing and reports the resource that ran out on the one candidate
        //    host.
        register_revision(&router, OVERSIZED_FAMILY, memory_mib + 1, case).await;
        let refused = run_task(&router, OVERSIZED_FAMILY, case).await;
        assert_eq!(
            list(&refused, "tasks", case),
            Vec::<Value>::new(),
            "case {case:?}: expected a run of {} MiB on a {} host to place no task, got {refused}",
            memory_mib + 1,
            row.instance_type
        );
        let failures = list(&refused, "failures", case);
        assert_eq!(
            failures.len(),
            1,
            "case {case:?}: expected one failure for the cluster's one candidate host, got \
             {refused}"
        );
        let failure = failures
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the list holds one failure"));
        assert_eq!(
            failure["reason"].as_str(),
            Some(MEMORY_RAN_OUT),
            "case {case:?}: expected the structured code of the resource that ran out, got \
             {failure}"
        );
        assert_eq!(
            failure["arn"].as_str(),
            Some(failure_arn.as_str()),
            "case {case:?}: expected the failure to name the host by its id alone as \
             {failure_arn}, got {failure}"
        );

        // 4. Exactly what the type publishes still fits, and placing it takes the whole host:
        //    the boundary is that number and nothing else.
        register_revision(&router, FITS_FAMILY, memory_mib, case).await;
        let placed = run_task(&router, FITS_FAMILY, case).await;
        assert_eq!(
            list(&placed, "failures", case),
            Vec::<Value>::new(),
            "case {case:?}: expected a run of exactly {memory_mib} MiB to be placed on a {} \
             host, got {placed}",
            row.instance_type
        );
        let tasks = list(&placed, "tasks", case);
        assert_eq!(
            tasks.len(),
            1,
            "case {case:?}: expected exactly one placed task, got {placed}"
        );
        let task = tasks
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the list holds one task"));
        assert_eq!(
            task["containerInstanceArn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the task to be placed on the launched host {arn}, got {task}"
        );
        let left = amount(
            &described_host(&router, &arn, case).await,
            "remainingResources",
            RESOURCE_MEMORY,
            case,
        );
        assert_eq!(
            left, 0,
            "case {case:?}: expected a host whose whole memory one task reserves to report none \
             left, got {left} of {memory_mib} MiB"
        );
    }
}
