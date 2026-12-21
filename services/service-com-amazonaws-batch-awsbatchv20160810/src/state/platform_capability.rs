// SPDX-License-Identifier: CC0-1.0

//! Which PLATFORM CAPABILITY the jobs of a queue can run with: what the compute
//! environments behind a queue are able to place, and what a job definition asks for.
//!
//! `RegisterJobDefinition$platformCapabilities` is "the platform capability required by the
//! job definition" and `JobQueue`'s own compute environments are what a job of that queue is
//! placed on, so the two must agree where the capability DECIDES the capacity: jobs with the
//! `MANAGED_INSTANCES` capability "must use ecsProperties (not containerProperties)" and run
//! on Amazon ECS Managed Instances capacity alone, so a submit pairing such a queue with a
//! definition of another capability — or such a definition with a queue over other capacity —
//! names a job that could never be placed at all, and AWS Batch refuses it at the API rather
//! than admitting it. The capability an environment places is decided by the `CRType` of the
//! compute resources Batch manages for it, which is the same reading the queue's own type is
//! derived from ([`super::job_queue_type_of_compute_environment`]).

use super::*;

/// The platform capability the jobs placed through `environment` run with, and `None` for an
/// environment whose placement no `PlatformCapability` describes.
///
/// `platformCapabilities` has one value per kind of capacity a container job runs on
/// (`smithy_query(query="shape", shape="PlatformCapability")`): Fargate capacity
/// ([`super::FARGATE_COMPUTE_TYPES`]) places `FARGATE` jobs, Amazon ECS Managed Instances
/// places `MANAGED_INSTANCES` jobs, and Amazon EC2 capacity — `EC2`, `SPOT`, and an
/// environment Batch manages no compute resources for, whose jobs run on capacity the
/// account keeps — places `EC2` jobs. An environment orchestrated with Amazon EKS places
/// pods rather than tasks, and an Amazon EKS job definition carries no `platformCapabilities`
/// at all ("if the job runs on Amazon EKS resources, then you must not specify
/// platformCapabilities"), so no capability describes it.
pub fn compute_environment_capability(environment: &ComputeEnvironment) -> Option<&'static str> {
    if orchestration_type(environment.eks_configuration.as_ref()) == ORCHESTRATION_TYPE_EKS {
        return None;
    }
    let Some(resources) = environment.compute_resources.as_ref() else {
        return Some(PLATFORM_CAPABILITY_EC2);
    };
    if is_fargate_compute_type(&resources.r#type) {
        return Some(PLATFORM_CAPABILITY_FARGATE);
    }
    if resources.r#type == CR_TYPE_ECS_MANAGED_INSTANCES {
        return Some(PLATFORM_CAPABILITY_MANAGED_INSTANCES);
    }
    Some(PLATFORM_CAPABILITY_EC2)
}

/// The capabilities a job of this definition asks for: the ones it declares, and the
/// documented default for a definition that declares none.
///
/// `platformCapabilities`: "If no value is specified, it defaults to EC2" — the same default
/// `RegisterJobDefinition` holds the definition's own rules to.
pub fn declared_platform_capabilities(declared: Option<&[String]>) -> Vec<&str> {
    match declared {
        Some(values) if !values.is_empty() => values.iter().map(String::as_str).collect(),
        _ => vec![PLATFORM_CAPABILITY_EC2],
    }
}

/// How AWS Batch states that the queue a submit names is attached to compute capacity that
/// cannot run the job's capability: the capability the definition asked for, and nothing
/// else of the request.
///
/// Recorded for `SubmitJob` of an `EC2` job definition onto a queue backed by an Amazon ECS
/// Managed Instances environment, answered BARE — this refusal carries no frontend envelope
/// around it — with the modelled `ClientException` (HTTP 400).
pub fn queue_cannot_run_capability_message(capability: &str) -> String {
    format!(
        "Job Queue is attached to Compute Environment that can not run Jobs with capability \
         {capability}."
    )
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// The detail a submit of a definition asking for `capabilities` onto `queue` is refused
    /// with, and `None` when the queue's compute environments can place one of them.
    ///
    /// AMAZON ECS MANAGED INSTANCES CAPACITY RUNS ONLY MANAGED INSTANCES JOBS: that capability
    /// is the one whose definitions "must use ecsProperties (not containerProperties)"
    /// (`platformCapabilities`), so a queue attached to such an environment can place nothing
    /// else, and a definition asking for it can be placed on nothing else. Either pairing is
    /// refused naming the capability the definition asked for
    /// ([`queue_cannot_run_capability_message`]).
    ///
    /// The queue's own order is what decides, whatever STATE those environments are in: the
    /// mismatch is about what the capacity IS, not about what it is doing. A queue that orders
    /// no compute environment this service holds — one over service environments, or one whose
    /// environments have since been deleted — places nothing through compute capacity, so
    /// there is no capability to contradict and the submit is left to the rules that judge the
    /// queue itself.
    pub fn queue_capability_refusal(
        &self,
        queue: &JobQueue,
        capabilities: &[&str],
    ) -> Option<String> {
        let placed: Vec<&'static str> = queue
            .compute_environment_order
            .iter()
            .filter_map(|entry| self.compute_environment(&entry.compute_environment))
            .filter_map(compute_environment_capability)
            .collect();
        if placed.is_empty() {
            return None;
        }
        let managed_instances = capabilities
            .iter()
            .chain(placed.iter())
            .any(|capability| *capability == PLATFORM_CAPABILITY_MANAGED_INSTANCES);
        if !managed_instances {
            return None;
        }
        capabilities
            .iter()
            .all(|capability| !placed.contains(capability))
            .then(|| {
                queue_cannot_run_capability_message(capabilities.first().copied().unwrap_or_default())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A compute environment placing jobs through `compute_resources`.
    fn environment(compute_type: Option<&str>) -> ComputeEnvironment {
        ComputeEnvironment {
            name: "ce".to_string(),
            arn: "arn".to_string(),
            ce_type: CE_TYPE_MANAGED.to_string(),
            state: STATE_ENABLED.to_string(),
            status: STATUS_VALID.to_string(),
            status_reason: None,
            status_due_at: None,
            capacity_ready_at: None,
            capacity_release_due_at: None,
            uuid: "uuid".to_string(),
            ecs_cluster_name: None,
            ecs_cluster_arn: None,
            unmanagedv_cpus: None,
            compute_resources: compute_type.map(|compute_type| ComputeResource {
                r#type: compute_type.to_string(),
                maxv_cpus: 16,
                ..ComputeResource::default()
            }),
            update_policy: None,
            service_role: None,
            eks_configuration: None,
            ecs_settings: None,
            context: None,
            tags: None,
        }
    }

    /// RULE: the capability an environment places follows the compute resources Batch
    /// manages for it, over every `CRType` the model declares and the environment that has
    /// none.
    #[test]
    fn each_compute_type_places_its_own_capability() {
        // (case, the CRType the environment manages, the capability it places)
        let rows: &[(&str, Option<&str>, Option<&str>)] = &[
            ("EC2", Some("EC2"), Some(PLATFORM_CAPABILITY_EC2)),
            ("SPOT", Some("SPOT"), Some(PLATFORM_CAPABILITY_EC2)),
            ("FARGATE", Some("FARGATE"), Some(PLATFORM_CAPABILITY_FARGATE)),
            (
                "FARGATE_SPOT",
                Some("FARGATE_SPOT"),
                Some(PLATFORM_CAPABILITY_FARGATE),
            ),
            (
                "ECS_MANAGED_INSTANCES",
                Some(CR_TYPE_ECS_MANAGED_INSTANCES),
                Some(PLATFORM_CAPABILITY_MANAGED_INSTANCES),
            ),
            ("no compute resources", None, Some(PLATFORM_CAPABILITY_EC2)),
        ];

        for (case, compute_type, capability) in rows {
            let built = compute_environment_capability(&environment(*compute_type));
            assert_eq!(
                built, *capability,
                "case {case}: expected {capability:?}, got {built:?}"
            );
        }

        // An environment orchestrated with Amazon EKS places pods, which no capability
        // describes.
        let mut eks = environment(Some("EC2"));
        eks.eks_configuration = Some(EksConfiguration {
            eks_cluster_arn: "arn:aws:eks:us-east-1:000000000000:cluster/c".to_string(),
            kubernetes_namespace: "batch-jobs".to_string(),
            access_entry: None,
        });
        let built = compute_environment_capability(&eks);
        assert_eq!(
            built, None,
            "case an Amazon EKS environment: expected no capability, got {built:?}"
        );
    }

    /// RULE: a definition that declares no `platformCapabilities` asks for the documented
    /// default, and one that declares them asks for exactly those.
    #[test]
    fn a_definition_that_declares_none_asks_for_the_default() {
        let fargate = vec![PLATFORM_CAPABILITY_FARGATE.to_string()];
        let empty: Vec<String> = Vec::new();

        for (case, declared, expected) in [
            ("none at all", None, vec![PLATFORM_CAPABILITY_EC2]),
            (
                "an empty list",
                Some(empty.as_slice()),
                vec![PLATFORM_CAPABILITY_EC2],
            ),
            (
                "FARGATE",
                Some(fargate.as_slice()),
                vec![PLATFORM_CAPABILITY_FARGATE],
            ),
        ] {
            let built = declared_platform_capabilities(declared);
            assert_eq!(
                built, expected,
                "case {case}: expected {expected:?}, got {built:?}"
            );
        }
    }
}
