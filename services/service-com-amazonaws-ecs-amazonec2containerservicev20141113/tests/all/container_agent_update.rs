// SPDX-License-Identifier: CC0-1.0

//! The container AGENT a host runs: what a registration reports about it, and what
//! `UpdateContainerAgent` does to it. Driven end to end over the shared wire harness in
//! [`crate::ecs_wire`], with the Amazon EC2 service mounted beside this one so the host comes
//! up through that service's own API.
//!
//! # The rules under test
//!
//! > `ContainerInstance$versionInfo` is "the Docker and Amazon ECS container agent version
//! > information about a container instance" — `agentVersion` "the version number of the
//! > Amazon ECS container agent", `agentHash` "the Git commit hash for the ... agent build"
//! > and `dockerVersion` "the Docker version that's running on the container instance" — so a
//! > host whose agent this emulator provisioned reports ALL THREE, out of what is published
//! > about the image it booted rather than out of one value written into the service.
//!
//! > A registration reports every resource the agent holds, under the documented names
//! > ("the name of the resource, such as `CPU`, `MEMORY`, `PORTS`, `PORTS_UDP`, or a
//! > user-defined resource"), and `remainingResources` is that set with what the tasks on the
//! > host take off it — so a host running no task has all it registered remaining, and a
//! > container bound to a host port is reported under the resource of ITS OWN protocol
//! > (`PortMapping$protocol`: "valid values are `tcp` and `udp` ... The default is `tcp`").
//!
//! > `ContainerInstance$tags` is serialized whether or not `DescribeContainerInstances$include`
//! > asked for it: a caller that did not ask is told none — an empty list — rather than
//! > nothing.
//!
//! > `UpdateContainerAgent` "updates the Amazon ECS container agent on a specified container
//! > instance": where the release this emulator publishes is newer than the one the host runs
//! > the call is ACCEPTED, answering the instance in the first `AgentUpdateStatus` stage
//! > (`PENDING`), and the clock materialises `UPDATED` with the agent at that release — its
//! > version and build identifier moved, the Docker daemon beside it untouched. An agent with
//! > nothing to update to is refused with `NoUpdateAvailableException` and the sentence Amazon
//! > ECS sends for that class.
//!
//! > Every later read REPLAYS that state: `DeregisterContainerInstance` and
//! > `DescribeContainerInstances` report the stage the update reached and the same resource
//! > set, after the instance has been deregistered as before.
//!
//! Nothing here reaches into the state struct: every value asserted is read back over the
//! wire, through `DescribeContainerInstances` or `DeregisterContainerInstance`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, emulator_with_ec2, identity_document,
    identity_document_signature, list, ok, poll_until, refusal, service, string, SIGNED_REGION,
};

/// The cluster every host below joins.
const CLUSTER: &str = "agentupdates";

/// The AMI the launch boots — well-formed (`ami-<17 hexadecimal digits>`), which is all a
/// launch needs.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The CURRENT container-agent release, the one an accepted update brings a host to
/// (`state::LATEST_CONTAINER_AGENT_VERSION`). The agent is released on its own cadence, so it
/// is ahead of the release any image bakes in.
const CURRENT_AGENT_RELEASE: &str = "1.108.3";

/// `NoUpdateAvailableException`'s wire message: fixed text in full, with no variable part.
const NO_UPDATE_AVAILABLE: &str = "There is no update available for your container agent.";

/// The `AgentUpdateStatus` stages this suite reads: the first one an accepted update reports
/// and the terminal one the clock materialises.
const UPDATE_PENDING: &str = "PENDING";
const UPDATE_UPDATED: &str = "UPDATED";

/// The ports the agent on a launched host reports in use, in the order its own configuration
/// holds them: SSH, the Docker daemon's two ports and the two ports the agent itself listens
/// on ("the default reserved ports are 22 for SSH, the Docker ports 2375 and 2376, and the
/// Amazon ECS container agent ports 51678-51680", `PortMapping$hostPort`).
const AGENT_RESERVED_PORTS: [&str; 5] = ["22", "2376", "2375", "51678", "51679"];

/// Launch ONE host into [`CLUSTER`] through Amazon EC2's own API and answer the ARN of the
/// container instance its agent registered.
///
/// The registration is owed by the CLOCK — the agent on the machine makes it with no client
/// request in between — so the condition is polled for rather than slept on.
async fn launched_host(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", "10.91.0.0/16")], case).await,
        "vpcId",
        case,
    );
    let zone = format!("{SIGNED_REGION}a");
    let subnet = ec2_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.91.0.0/20"),
                ("AvailabilityZone", zone.as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );

    // The documented way of joining a cluster: the user-data program appends the agent's
    // cluster to its configuration file.
    use ::base64::Engine as _;
    let user_data = ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n"
    ));
    ec2_form(
        router,
        "RunInstances",
        &[
            ("ImageId", IMAGE_ID),
            ("InstanceType", "t3.micro"),
            ("SubnetId", subnet.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data.as_str()),
        ],
        case,
    )
    .await;

    let listed = poll_until(
        case,
        "the launched host to register as capacity",
        || {
            ok(
                router,
                "ListContainerInstances",
                json!({ "cluster": CLUSTER }),
                case,
            )
        },
        |body| !list(body, "containerInstanceArns", case).is_empty(),
    )
    .await;
    list(&listed, "containerInstanceArns", case)
        .first()
        .and_then(|arn| arn.as_str())
        .unwrap_or_else(|| panic!("case {case:?}: expected the registered host, got {listed}"))
        .to_string()
}

/// Read ONE container instance back through `DescribeContainerInstances` — the stored record,
/// never the answer of the call that wrote it. `include` is passed through, so a case can ask
/// for the tags or leave them out.
async fn describe(
    router: &MultiServiceRouter,
    arn: &str,
    include: Option<&str>,
    case: &str,
) -> Value {
    let mut request = json!({ "cluster": CLUSTER, "containerInstances": [arn] });
    if let Some(field) = include {
        request["include"] = json!([field]);
    }
    let body = ok(router, "DescribeContainerInstances", request, case).await;
    list(&body, "containerInstances", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected one instance back, got {body}"))
}

/// The string set a named resource of `member` carries on `instance`, or `None` where the
/// instance reports no such resource at all.
fn port_set(instance: &Value, member: &str, resource: &str) -> Option<Vec<String>> {
    instance[member]
        .as_array()?
        .iter()
        .find(|carried| carried["name"].as_str() == Some(resource))
        .map(|carried| {
            carried["stringSetValue"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|port| port.as_str().map(str::to_string))
                .collect()
        })
}

/// The `type` a named resource of `instance` is reported with.
fn resource_type(instance: &Value, member: &str, resource: &str) -> Option<String> {
    instance[member]
        .as_array()?
        .iter()
        .find(|carried| carried["name"].as_str() == Some(resource))
        .and_then(|carried| carried["type"].as_str())
        .map(str::to_string)
}

/// One resource of the reading below: the case it is, the `Resource$name` it is reported
/// under and the string set it carries — `None` for a resource reported as an AMOUNT rather
/// than as a set of strings.
struct ResourceRow {
    case: &'static str,
    resource: &'static str,
    ports: Option<&'static [&'static str]>,
}

/// The ports `expected` names, as the wire spells them.
fn port_strings(expected: &[&str]) -> Vec<String> {
    expected.iter().map(|port| (*port).to_string()).collect()
}

#[tokio::test]
async fn a_launched_host_reports_its_agent_and_every_resource_it_holds() {
    let router = emulator_with_ec2();
    let case = "a host launched into the cluster";
    create_cluster(&router, CLUSTER, case).await;
    let arn = launched_host(&router, case).await;
    let instance = describe(&router, &arn, None, case).await;

    // Every member of `VersionInfo` is reported, and the release is not the one an update
    // would bring the host to: a host boots with the release its image baked in, which is
    // behind the release the agent's own channel currently publishes.
    for member in ["agentVersion", "agentHash", "dockerVersion"] {
        assert!(
            instance["versionInfo"][member]
                .as_str()
                .is_some_and(|value| !value.trim().is_empty()),
            "case {case:?}: expected the agent's {member} to be reported, got {instance}"
        );
    }
    assert_ne!(
        instance["versionInfo"]["agentVersion"].as_str(),
        Some(CURRENT_AGENT_RELEASE),
        "case {case:?}: expected a release behind the current one, got {instance}"
    );

    // The resources the agent registered, under the documented names. The rows differ along
    // what the rule generalises over: the two resources reported as amounts and the two
    // reported as string sets, one of which the agent holds ports in and one of which it
    // holds none in.
    let rows: [ResourceRow; 4] = [
        ResourceRow {
            case: "the CPU the instance type offers",
            resource: "CPU",
            ports: None,
        },
        ResourceRow {
            case: "the memory it offers",
            resource: "MEMORY",
            ports: None,
        },
        ResourceRow {
            case: "the TCP ports the agent holds",
            resource: "PORTS",
            ports: Some(&AGENT_RESERVED_PORTS),
        },
        ResourceRow {
            case: "the UDP ports it holds",
            resource: "PORTS_UDP",
            ports: Some(&[]),
        },
    ];
    for member in ["registeredResources", "remainingResources"] {
        for ResourceRow {
            case: row,
            resource,
            ports,
        } in &rows
        {
            let case = format!("{case}, {row} in {member}");
            match ports {
                Some(expected) => {
                    assert_eq!(
                        resource_type(&instance, member, resource).as_deref(),
                        Some("STRINGSET"),
                        "case {case:?}: expected a string-set resource, got {instance}"
                    );
                    let reported = port_set(&instance, member, resource);
                    assert_eq!(
                        reported.as_deref(),
                        Some(port_strings(expected).as_slice()),
                        "case {case:?}: expected the ports the agent registered, got {instance}"
                    );
                }
                None => {
                    assert_eq!(
                        resource_type(&instance, member, resource).as_deref(),
                        Some("INTEGER"),
                        "case {case:?}: expected the amount the instance type offers, got \
                         {instance}"
                    );
                }
            }
        }
    }

    // "The remaining CPU and memory that wasn't already allocated to tasks": a host running
    // none has all it registered remaining, member for member.
    assert_eq!(
        instance["remainingResources"], instance["registeredResources"],
        "case {case:?}: expected a host running no task to have all it registered remaining, \
         got {instance}"
    );

    // The tags member is serialized either way: an empty list for a host carrying none,
    // whether or not the read asked for the tags.
    for include in [None, Some("TAGS")] {
        let read = describe(&router, &arn, include, case).await;
        assert_eq!(
            read["tags"],
            json!([]),
            "case {case:?} with include {include:?}: expected an empty tag list, got {read}"
        );
    }
}

#[tokio::test]
async fn an_accepted_agent_update_runs_to_the_published_release_and_is_replayed_by_every_read() {
    let router = emulator_with_ec2();
    let case = "a host whose agent has an update to make";
    create_cluster(&router, CLUSTER, case).await;
    let arn = launched_host(&router, case).await;

    let before = describe(&router, &arn, None, case).await;
    let registered_version = before["version"].as_i64().unwrap_or_default();
    let reported_before = before["versionInfo"].clone();

    // The update is ACCEPTED, and the instance it answers with is in the first stage of it.
    let accepted = ok(
        &router,
        "UpdateContainerAgent",
        json!({ "cluster": CLUSTER, "containerInstance": arn.clone() }),
        case,
    )
    .await;
    assert_eq!(
        accepted["containerInstance"]["agentUpdateStatus"].as_str(),
        Some(UPDATE_PENDING),
        "case {case:?}: expected the accepted update's first stage, got {accepted}"
    );

    // The stage the clock then owes, waited for as a CONDITION: the agent is at the release
    // this emulator publishes, with the build identifier of that release, and the Docker
    // daemon beside it is where it was — the update is of the agent, not of the daemon.
    let updated = poll_until(
        case,
        "the agent update to reach its terminal stage",
        || describe(&router, &arn, None, case),
        |instance| instance["agentUpdateStatus"].as_str() == Some(UPDATE_UPDATED),
    )
    .await;
    assert_eq!(
        updated["versionInfo"]["agentVersion"].as_str(),
        Some(CURRENT_AGENT_RELEASE),
        "case {case:?}: expected the current agent release, got {updated}"
    );
    assert_ne!(
        updated["versionInfo"]["agentHash"], reported_before["agentHash"],
        "case {case:?}: expected the build identifier of the new release, got {updated}"
    );
    assert_eq!(
        updated["versionInfo"]["dockerVersion"], reported_before["dockerVersion"],
        "case {case:?}: expected the Docker daemon to be left where it was, got {updated}"
    );
    // "Every time a container instance experiences a change ... the version counter is
    // incremented": the acceptance and the stage it reached are both changes.
    assert!(
        updated["version"].as_i64().unwrap_or_default() > registered_version,
        "case {case:?}: expected the version counter to have moved, got {updated}"
    );

    // An agent already on that release has nothing to update to, which is the refusal and
    // the sentence Amazon ECS sends for it — fixed text in full.
    let (code, message) = refusal(
        &router,
        "UpdateContainerAgent",
        json!({ "cluster": CLUSTER, "containerInstance": arn.clone() }),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        ("NoUpdateAvailableException", NO_UPDATE_AVAILABLE),
        "case {case:?}: expected the no-update refusal, got {code:?} with {message:?}"
    );

    // And every later read REPLAYS that state rather than computing one of its own: the
    // deregistration's own answer, and a describe taken after it.
    let deregistered = ok(
        &router,
        "DeregisterContainerInstance",
        json!({ "cluster": CLUSTER, "containerInstance": arn.clone() }),
        case,
    )
    .await;
    let reported = deregistered["containerInstance"].clone();
    let after = describe(&router, &arn, None, case).await;
    for (reader, instance) in [("the deregistration", &reported), ("a later describe", &after)] {
        let case = format!("{case}, as {reader} reports it");
        assert_eq!(
            instance["agentUpdateStatus"].as_str(),
            Some(UPDATE_UPDATED),
            "case {case:?}: expected the stage the update reached, got {instance}"
        );
        assert_eq!(
            instance["versionInfo"]["agentVersion"].as_str(),
            Some(CURRENT_AGENT_RELEASE),
            "case {case:?}: expected the release the update landed on, got {instance}"
        );
        for resource in ["PORTS", "PORTS_UDP"] {
            assert_eq!(
                port_set(instance, "registeredResources", resource),
                port_set(&updated, "registeredResources", resource),
                "case {case:?}: expected the registered {resource} to be replayed, got \
                 {instance}"
            );
        }
    }
}

/// One registration of the protocol reading below: the case it is, the `totalResources` it
/// reports and the UDP port set it leaves registered (`None` where it reports no UDP resource
/// at all).
struct RegistrationRow {
    case: &'static str,
    total_resources: Value,
    registered_udp: Option<&'static [&'static str]>,
}

/// One port resource of that reading: the case it is, the `Resource$name` it is reported
/// under, the set the REGISTRATION carries for it and the set the REMAINDER carries.
struct ReservationRow {
    case: &'static str,
    resource: &'static str,
    registered: Option<&'static [&'static str]>,
    remaining: &'static [&'static str],
}

#[tokio::test]
async fn a_bound_host_port_is_reserved_under_the_resource_of_its_own_protocol() {
    // The rows differ along what the rule generalises over: whether the registration reported
    // a resource for the OTHER protocol at all. Either way the reservation a task makes is
    // reported under the name its own protocol carries — a scheduler reading the remainder to
    // pick a host port must be able to see it.
    let rows: [RegistrationRow; 2] = [
        RegistrationRow {
            case: "a registration reporting a set for each protocol",
            total_resources: json!([
                { "name": "CPU", "type": "INTEGER", "integerValue": 4096 },
                { "name": "MEMORY", "type": "INTEGER", "integerValue": 8192 },
                { "name": "PORTS", "type": "STRINGSET", "stringSetValue": ["22"] },
                { "name": "PORTS_UDP", "type": "STRINGSET", "stringSetValue": [] },
            ]),
            registered_udp: Some(&[]),
        },
        RegistrationRow {
            case: "a registration reporting only the TCP ports",
            total_resources: json!([
                { "name": "CPU", "type": "INTEGER", "integerValue": 4096 },
                { "name": "MEMORY", "type": "INTEGER", "integerValue": 8192 },
                { "name": "PORTS", "type": "STRINGSET", "stringSetValue": ["22"] },
            ]),
            registered_udp: None,
        },
    ];
    for RegistrationRow {
        case,
        total_resources,
        registered_udp,
    } in rows
    {
        // One router per row, so the one host of the cluster is the host the placement goes to.
        let router = service();
        create_cluster(&router, CLUSTER, case).await;
        let registered = ok(
            &router,
            "RegisterContainerInstance",
            json!({
                "cluster": CLUSTER,
                "instanceIdentityDocument": identity_document("i-0a9b8c7d6e5f40312"),
                "instanceIdentityDocumentSignature": identity_document_signature(),
                "totalResources": total_resources,
            }),
            case,
        )
        .await;
        let arn = string(&registered["containerInstance"], "containerInstanceArn", case);

        // One revision whose container publishes a port over each protocol, at fixed host
        // ports so the test names the ports it then expects to be held.
        ok(
            &router,
            "RegisterTaskDefinition",
            json!({
                "family": "agentports",
                "networkMode": "bridge",
                "requiresCompatibilities": ["EC2"],
                "containerDefinitions": [{
                    "name": "app",
                    "image": "public.ecr.aws/nginx/nginx:latest",
                    "memory": 128,
                    "portMappings": [
                        { "containerPort": 80, "hostPort": 8080, "protocol": "tcp" },
                        { "containerPort": 5000, "hostPort": 5353, "protocol": "udp" },
                    ],
                }],
            }),
            case,
        )
        .await;
        let placed = ok(
            &router,
            "RunTask",
            json!({
                "cluster": CLUSTER,
                "taskDefinition": "agentports",
                "count": 1,
                "launchType": "EC2",
            }),
            case,
        )
        .await;
        assert_eq!(
            list(&placed, "failures", case),
            Vec::<Value>::new(),
            "case {case:?}: expected the placement to be made, got {placed}"
        );

        // "Any host port that was previously specified in a running task is also reserved
        // while the task is running ... The current reserved ports are displayed in the
        // `remainingResources` of `DescribeContainerInstances`" — each under the resource of
        // the protocol it was reserved over, while the registered set stays the agent's own
        // report.
        let instance = describe(&router, &arn, None, case).await;
        let reported: [ReservationRow; 2] = [
            ReservationRow {
                case: "the TCP ports",
                resource: "PORTS",
                registered: Some(&["22"]),
                remaining: &["22", "8080"],
            },
            ReservationRow {
                case: "the UDP ports",
                resource: "PORTS_UDP",
                registered: registered_udp,
                remaining: &["5353"],
            },
        ];
        for ReservationRow {
            case: row,
            resource,
            registered: registered_ports,
            remaining: remaining_ports,
        } in reported
        {
            let case = format!("{case}, {row}");
            assert_eq!(
                port_set(&instance, "registeredResources", resource).as_deref(),
                registered_ports.map(port_strings).as_deref(),
                "case {case:?}: expected registeredResources to carry what the agent \
                 registered, got {instance}"
            );
            assert_eq!(
                port_set(&instance, "remainingResources", resource).as_deref(),
                Some(port_strings(remaining_ports).as_slice()),
                "case {case:?}: expected remainingResources to carry {remaining_ports:?}, got \
                 {instance}"
            );
            assert_eq!(
                resource_type(&instance, "remainingResources", resource).as_deref(),
                Some("STRINGSET"),
                "case {case:?}: expected a string-set resource, got {instance}"
            );
        }
    }
}
