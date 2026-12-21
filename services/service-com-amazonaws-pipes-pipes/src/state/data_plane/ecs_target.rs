// SPDX-License-Identifier: CC0-1.0

//! A Fargate target places a task for one event. The target ARN identifies
//! the cluster; RunTask is authorized on the exact task definition revision.
//! https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-pipes-event-target.html
//! https://docs.aws.amazon.com/AmazonECS/latest/APIReference/API_RunTask.html

use super::{resolved_parameter, CallFailure, Clients, Delivery, LiveRecord, PipeTargetParameters};
use ::aws_sdk_ecs::types::{
    AssignPublicIp, AwsVpcConfiguration, ContainerOverride, KeyValuePair, LaunchType,
    NetworkConfiguration, TaskOverride,
};
use ::serde_json::Value;
use ::smithy_server_runtime::EmbeddedEmulator;

pub(super) const ACTION: &str = "ecs:RunTask";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Task {
    region: String,
    definition: String,
    count: i32,
    subnets: Vec<String>,
    groups: Option<Vec<String>>,
    public_ip: String,
    group: Option<String>,
    platform: Option<String>,
    containers: Vec<Container>,
}

#[derive(Debug, PartialEq, Eq)]
struct Container {
    name: String,
    environment: Vec<(String, String)>,
    command: Option<Vec<String>>,
    cpu: Option<i32>,
    memory: Option<i32>,
    reservation: Option<i32>,
}

fn valid_name(name: &str, max: usize) -> bool {
    !name.is_empty()
        && name.len() <= max
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}

pub(super) fn resolve(
    arn: &::service_common::arn::Arn<'_>,
    parameters: Option<&PipeTargetParameters>,
) -> Result<Box<Task>, String> {
    let params = parameters.ok_or("missing ECS parameters")?;
    let p = params
        .ecs_task_parameters
        .as_ref()
        .ok_or("missing EcsTaskParameters")?;
    let definition = ::service_common::arn::parse(&p.task_definition_arn)
        .ok_or("invalid task definition ARN")?;
    let (family, revision) = definition
        .resource
        .strip_prefix("task-definition/")
        .and_then(|v| v.split_once(':'))
        .ok_or("expected an explicit task revision")?;
    if arn.account != ::engine::emulator_account_id()
        || arn.region.is_empty()
        || !valid_name(
            arn.resource.strip_prefix("cluster/").unwrap_or_default(),
            255,
        )
        || definition.vendor != "ecs"
        || definition.account != arn.account
        || definition.region != arn.region
        || definition.partition != arn.partition
        || !valid_name(family, 255)
        || revision.parse::<u32>().unwrap_or_default() == 0
    {
        return Err("expected a local ECS cluster and task definition in the same region".into());
    }
    let count = p.task_count.unwrap_or(1);
    if p.launch_type.as_deref() != Some("FARGATE")
        || !(1..=10).contains(&count)
        || p.capacity_provider_strategy.is_some()
        || p.enable_ecs_managed_tags
        || p.enable_execute_command
        || p.placement_constraints.is_some()
        || p.placement_strategy.is_some()
        || p.propagate_tags.is_some()
        || p.reference_id.is_some()
        || p.tags.is_some()
        || params.input_template.is_some()
    {
        return Err("unsupported ECS task settings for Fargate delivery".into());
    }
    let net = p
        .network_configuration
        .as_ref()
        .and_then(|n| n.awsvpc_configuration.as_ref())
        .ok_or("missing awsvpc configuration")?;
    let public_ip = net.assign_public_ip.as_deref().unwrap_or("DISABLED");
    if !matches!(public_ip, "DISABLED" | "ENABLED")
        || !(1..=16).contains(&net.subnets.len())
        || net.security_groups.as_ref().is_some_and(|g| g.len() > 5)
    {
        return Err("invalid awsvpc configuration".into());
    }
    let mut containers = Vec::new();
    if let Some(overrides) = &p.overrides {
        if overrides.execution_role_arn.is_some()
            || overrides.task_role_arn.is_some()
            || overrides.inference_accelerator_overrides.is_some()
            || overrides.ephemeral_storage.is_some()
            || overrides.cpu.is_some()
            || overrides.memory.is_some()
        {
            return Err("unsupported task-level override".into());
        }
        for item in overrides.container_overrides.iter().flatten() {
            if item.environment_files.is_some() || item.resource_requirements.is_some() {
                return Err("unsupported container override".into());
            }
            let name = item
                .name
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or("missing container name")?;
            let mut environment = Vec::new();
            for pair in item.environment.iter().flatten() {
                let key = pair
                    .name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .ok_or("missing variable name")?;
                let value = pair.value.as_ref().ok_or("missing variable value")?;
                environment.push((key.to_owned(), value.clone()));
            }
            containers.push(Container {
                name: name.to_owned(),
                environment,
                command: item.command.clone(),
                cpu: item.cpu,
                memory: item.memory,
                reservation: item.memory_reservation,
            });
        }
    }
    Ok(Box::new(Task {
        region: arn.region.into(),
        definition: p.task_definition_arn.clone(),
        count,
        subnets: net.subnets.clone(),
        groups: net.security_groups.clone(),
        public_ip: public_ip.into(),
        platform: p.platform_version.clone(),
        group: p.group.clone(),
        containers,
    }))
}

// Resolve paths on the event, never the serialized target body. A missing path
// is a failed attempt and must leave the message on its source.
fn value(field: &str, text: &str, event: &Value) -> Result<String, String> {
    resolved_parameter(field, Some(text), event)?.ok_or_else(|| format!("missing {field}"))
}

fn values(field: &str, items: &[String], event: &Value) -> Result<Vec<String>, String> {
    items.iter().map(|s| value(field, s, event)).collect()
}

fn overrides(task: &Task, event: &Value) -> Result<Option<TaskOverride>, String> {
    if task.containers.is_empty() {
        return Ok(None);
    }
    let mut result = TaskOverride::builder();
    for item in &task.containers {
        let mut container = ContainerOverride::builder()
            .name(value("Name", &item.name, event)?)
            .set_command(
                item.command
                    .as_ref()
                    .map(|v| values("Command", v, event))
                    .transpose()?,
            )
            .set_cpu(item.cpu)
            .set_memory(item.memory)
            .set_memory_reservation(item.reservation);
        for (key, val) in &item.environment {
            container = container.environment(
                KeyValuePair::builder()
                    .name(value("Environment.name", key, event)?)
                    .value(value("Environment.value", val, event)?)
                    .build(),
            );
        }
        result = result.container_overrides(container.build());
    }
    Ok(Some(result.build()))
}

pub(super) async fn authorize(
    callback: &EmbeddedEmulator,
    clients: &mut Clients,
    record: &LiveRecord<'_>,
    cluster: &str,
    task: &Task,
) -> Result<(), String> {
    let role = record.role_arn().ok_or("missing execution role")?;
    let iam = record.iam.ok_or("missing IAM state")?;
    if clients
        .identity
        .as_ref()
        .and_then(|id| id.session())
        .is_none()
    {
        return Err("no pipe role session".into());
    }
    let check = |action: &str, resource: &str, key: &str, v: &str| {
        let store = iam.lock();
        if store
            .principal_policies(&role)
            .is_none_or(|p| !p.uncarried.is_empty())
        {
            return Err("unavailable execution role policies".to_owned());
        }
        match super::super::execution_role::call_refusal_with_context(
            &role,
            action,
            resource,
            &store,
            &[(key.into(), v.into())],
        ) {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    };
    check(ACTION, &task.definition, "ecs:cluster", cluster)?;
    // Read the immutable revision before passing either of its roles. No IAM
    // lock is kept over a service call and role overrides were rejected above.
    let response = clients
        .ecs(callback, &task.region)
        .describe_task_definition()
        .task_definition(&task.definition)
        .send()
        .await
        .map_err(|_| "could not read target task definition")?;
    let definition = response
        .task_definition()
        .filter(|d| d.task_definition_arn() == Some(task.definition.as_str()))
        .ok_or("missing or different ECS task revision")?;
    for passed in [definition.task_role_arn(), definition.execution_role_arn()]
        .into_iter()
        .flatten()
    {
        check(
            "iam:PassRole",
            passed,
            "iam:PassedToService",
            "ecs-tasks.amazonaws.com",
        )?;
    }
    if record.role_arn().as_ref() != Some(&role) {
        return Err("pipe role changed".into());
    }
    Ok(())
}

pub(super) async fn launch(
    callback: &EmbeddedEmulator,
    clients: &mut Clients,
    cluster: &str,
    task: &Task,
    deliveries: &[Delivery<'_>],
) -> Result<(), CallFailure> {
    let [delivery] = deliveries else {
        return Err(String::from("ECS requires a single event").into());
    };
    let event = delivery.event();
    let network = AwsVpcConfiguration::builder()
        .set_subnets(Some(values("Subnets", &task.subnets, event)?))
        .set_security_groups(
            task.groups
                .as_ref()
                .map(|g| values("SecurityGroups", g, event))
                .transpose()?,
        )
        .assign_public_ip(AssignPublicIp::from(task.public_ip.as_str()))
        .build()
        .map_err(|e| e.to_string())?;
    let reply = clients
        .ecs(callback, &task.region)
        .run_task()
        .cluster(cluster)
        .task_definition(&task.definition)
        .launch_type(LaunchType::Fargate)
        .count(task.count)
        .network_configuration(
            NetworkConfiguration::builder()
                .awsvpc_configuration(network)
                .build(),
        )
        .set_group(resolved_parameter("Group", task.group.as_deref(), event)?)
        .set_platform_version(resolved_parameter(
            "PlatformVersion",
            task.platform.as_deref(),
            event,
        )?)
        .set_overrides(overrides(task, event)?)
        .send()
        .await
        .map_err(|e| {
            format!(
                "ECS RunTask failed ({})",
                ::aws_smithy_types::error::display::DisplayErrorContext(&e)
            )
        })?;
    check_output(&reply, cluster, task)
}

fn check_output(
    reply: &::aws_sdk_ecs::operation::run_task::RunTaskOutput,
    cluster: &str,
    task: &Task,
) -> Result<(), CallFailure> {
    let mut ids = std::collections::BTreeSet::new();
    // RunTask can report failed placements in a successful HTTP response.
    if !reply.failures().is_empty()
        || reply.tasks().len() != task.count as usize
        || reply.tasks().iter().any(|t| {
            t.task_arn()
                .is_none_or(|id| id.is_empty() || !ids.insert(id))
                || t.cluster_arn() != Some(cluster)
                || t.task_definition_arn() != Some(task.definition.as_str())
        })
    {
        return Err(String::from("ECS did not place the requested tasks").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        AwsVpcConfiguration as Vpc, EcsContainerOverride, EcsEnvironmentVariable, EcsTaskOverride,
        NetworkConfiguration as Network, PipeTargetEcsTaskParameters as Parameters,
    };
    use ::aws_sdk_ecs::{
        operation::run_task::RunTaskOutput,
        types::{Failure, Task as Placed},
    };
    use ::serde_json::json;

    fn config() -> Parameters {
        Parameters {
            task_definition_arn: format!(
                "arn:aws:ecs:us-east-1:{}:task-definition/convert:2",
                ::engine::emulator_account_id()
            ),
            launch_type: Some("FARGATE".to_owned()),
            network_configuration: Some(Network {
                awsvpc_configuration: Some(Vpc {
                    subnets: vec!["subnet-a".into()],
                    ..Default::default()
                }),
            }),
            overrides: Some(EcsTaskOverride {
                container_overrides: Some(vec![EcsContainerOverride {
                    name: Some("consumer".into()),
                    environment: Some(vec![EcsEnvironmentVariable {
                        name: Some("JOB".into()),
                        value: Some("$.body.job".into()),
                    }]),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn task(p: Parameters) -> Result<Box<Task>, String> {
        let cluster = format!(
            "arn:aws:ecs:us-east-1:{}:cluster/jobs",
            ::engine::emulator_account_id()
        );
        resolve(
            &::service_common::arn::parse(&cluster).unwrap(),
            Some(&PipeTargetParameters {
                ecs_task_parameters: Some(p),
                ..Default::default()
            }),
        )
    }

    #[test]
    fn resolves_each_event_and_refuses_missing_or_structured_values() {
        let target = task(config()).unwrap();
        assert_eq!(target.public_ip, "DISABLED");
        for (input, expected) in [(json!("alpha"), "alpha"), (json!(23), "23")] {
            let result = overrides(&target, &json!({"body":{"job":input}}))
                .unwrap()
                .unwrap();
            let item = &result.container_overrides()[0];
            assert_eq!(item.name(), Some("consumer"));
            assert_eq!(item.environment()[0].name(), Some("JOB"));
            assert_eq!(item.environment()[0].value(), Some(expected));
        }
        assert!(overrides(&target, &json!({})).is_err());
        assert!(overrides(&target, &json!({"body":{"job":[]}})).is_err());
    }

    #[test]
    fn only_supports_explicit_local_fargate_targets_and_supported_overrides() {
        for count in [0, 11] {
            assert!(task(Parameters {
                task_count: Some(count),
                ..config()
            })
            .is_err());
        }
        let mut p = config();
        p.task_definition_arn = p.task_definition_arn.replace("us-east-1", "us-east-2");
        assert!(task(p).is_err());
        let mut p = config();
        p.task_definition_arn = p.task_definition_arn.replace(":2", "");
        assert!(task(p).is_err());
        assert!(task(Parameters {
            network_configuration: None,
            ..config()
        })
        .is_err());
        assert!(task(Parameters {
            launch_type: Some("EC2".into()),
            ..config()
        })
        .is_err());
        let mut p = config();
        p.overrides.as_mut().unwrap().task_role_arn = Some("other".into());
        assert!(task(p).is_err());
    }

    #[test]
    fn only_complete_distinct_placements_are_acknowledged() {
        let target = task(Parameters {
            task_count: Some(2),
            ..config()
        })
        .unwrap();
        let item = |id: &str| {
            Placed::builder()
                .task_arn(id)
                .cluster_arn("jobs")
                .task_definition_arn(&target.definition)
                .build()
        };
        let first = RunTaskOutput::builder().tasks(item("one"));
        assert!(check_output(&first.clone().build(), "jobs", &target).is_err());
        assert!(check_output(&first.clone().tasks(item("one")).build(), "jobs", &target).is_err());
        let both = first.tasks(item("two"));
        assert!(check_output(&both.clone().build(), "jobs", &target).is_ok());
        assert!(check_output(&both.clone().build(), "other", &target).is_err());
        assert!(check_output(
            &both
                .failures(Failure::builder().reason("capacity").build())
                .build(),
            "jobs",
            &target
        )
        .is_err());
    }
}
