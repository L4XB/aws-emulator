// SPDX-License-Identifier: CC0-1.0

//! The TASK record's own readings and moves: what a stored task answers about where it is in
//! its lifecycle, and the transitions it takes.
//!
//! Moved out of the module root unchanged, so the record's fields stay beside the maps that
//! hold them while the methods that read and move one live here.

use super::*;

impl TaskRecord {
    /// The `Task` every task-returning operation reports, built from what is stored.
    ///
    /// `include_tags` follows `DescribeTasks$include`: "Specifies whether you want to
    /// see the resource tags for the task. If TAGS is specified, the tags are included
    /// in the response. If this field is omitted, tags aren't included."
    pub fn view(&self, include_tags: bool) -> Task {
        // The size of the capacity Amazon ECS provisioned for this task, reported beside
        // the size the task itself states ([`Self::provisioned_size`]).
        let (provisioned_cpu, provisioned_memory) = match self.provisioned_size() {
            Some((cpu, memory)) => (Some(cpu), Some(memory)),
            None => (None, None),
        };
        Task {
            // `Task$attachments`: "The Elastic Network Adapter that's associated with the
            // task if the task uses the `awsvpc` network mode" — the attachments this task
            // actually holds, so a task that was allocated none reports an empty list
            // rather than one invented.
            attachments: Some(self.attachments.iter().map(AttachmentRecord::view).collect()),
            // `Task$attributes`: "The attributes of the task" — the processor architecture
            // the placement resolved for it, which is the attribute Amazon ECS records for
            // every task it places ([`ATTRIBUTE_CPU_ARCHITECTURE`]).
            attributes: Some(vec![Attribute {
                name: ATTRIBUTE_CPU_ARCHITECTURE.to_string(),
                value: Some(cpu_architecture_display(&self.cpu_architecture)),
                ..Attribute::default()
            }]),
            availability_zone: self.availability_zone.clone(),
            cluster_arn: Some(self.cluster_arn.clone()),
            connectivity: self.connectivity.clone(),
            connectivity_at: self.connectivity_at,
            container_instance_arn: self.container_instance_arn.clone(),
            containers: Some(
                self.containers
                    .iter()
                    .map(|container| container.view(&self.attachments))
                    .collect(),
            ),
            cpu: self.cpu.clone(),
            created_at: Some(self.created_at),
            desired_status: Some(self.desired_status.clone()),
            enable_execute_command: self.enable_execute_command,
            execution_stopped_at: self.execution_stopped_at,
            group: Some(self.group.clone()),
            health_status: Some(self.health_status().to_string()),
            last_status: Some(self.last_status.clone()),
            launch_type: self.launch_type.clone(),
            capacity_provider_name: self.capacity_provider_name.clone(),
            platform_version: self.platform_version.clone(),
            platform_family: self.platform_family.clone(),
            // `Task$ephemeralStorage` is "the ephemeral storage settings for the task" and
            // `Task$fargateEphemeralStorage` "the Fargate ephemeral storage settings for
            // the task": one amount of scratch space, reported through both members the
            // model carries for it.
            ephemeral_storage: self
                .ephemeral_storage_gib
                .map(|size_in_gi_b| EphemeralStorage { size_in_gi_b }),
            fargate_ephemeral_storage: self.ephemeral_storage_gib.map(|size_in_gi_b| {
                TaskEphemeralStorage {
                    size_in_gi_b,
                    // No `kmsKeyId`: nothing here encrypts a task's ephemeral storage
                    // with a customer key, so there is no key to report.
                    kms_key_id: None,
                }
            }),
            memory: self.memory.clone(),
            overrides: self.overrides.clone(),
            pull_started_at: self.pull_started_at,
            pull_stopped_at: self.pull_stopped_at,
            started_at: self.started_at,
            started_by: self.started_by.clone(),
            stop_code: self.stop_code.clone(),
            stopped_at: self.stopped_at,
            stopped_reason: self.stopped_reason.clone(),
            stopping_at: self.stopping_at,
            // `tags` is a LIST a described task always carries: `include` decides whether
            // the tag set is MATERIALISED, not whether the member is there, so a task read
            // without it reports an empty list — no tag of the task is included, which is
            // what the member documents — and a client may index it unconditionally. The
            // same shape a described cluster's own collection members take
            // ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::cluster_view`]).
            tags: Some(if include_tags {
                self.tags.clone()
            } else {
                Vec::new()
            }),
            task_arn: Some(self.task_arn.clone()),
            task_definition_arn: Some(self.task_definition_arn.clone()),
            // `taskComputeId`: the compute this task is allocated, which is the task's own
            // ([`task_compute_id`]).
            task_compute_id: Some(task_compute_id(&self.task_id)),
            version: self.version,
            provisioned_cpu,
            provisioned_memory,
            trusted_execution_summary: self.trusted_execution_summary(),
            ..Task::default()
        }
    }

    /// `Task$trustedExecutionSummary`: "a read-only view of the configuration that was set
    /// on the task definition", for a task of a revision that set one.
    ///
    /// `isolationMode` "mirrors the `isolationMode` that was set in the task definition's
    /// `TrustedExecutionConfiguration`", so it is that mode and nothing else.
    /// `attestationPolicyStatus` is "present only for tasks that use the
    /// `CONFIDENTIAL_SANDBOX` isolation mode", and its one value states that "an attestation
    /// policy is configured for the task" — so it is reported for such a task whose revision
    /// carries the policy ("This parameter is required when `isolationMode` is
    /// `CONFIDENTIAL_SANDBOX`") and left out for every other task.
    ///
    /// "This summary never includes the attestation policy itself": the policy envelope the
    /// registration supplied is reported only through the task definition.
    pub(super) fn trusted_execution_summary(&self) -> Option<TrustedExecutionSummary> {
        let configuration = self.trusted_execution_configuration.as_ref()?;
        Some(TrustedExecutionSummary {
            isolation_mode: configuration.isolation_mode.clone(),
            attestation_policy_status: (configuration.isolation_mode
                == ISOLATION_MODE_CONFIDENTIAL_SANDBOX
                && configuration.attestation_policy.is_some())
            .then(|| ATTESTATION_POLICY_CONFIGURED.to_string()),
        })
    }

    /// Whether this task still occupies its cluster: anything that has not reached
    /// `STOPPED` yet.
    pub fn is_active(&self) -> bool {
        self.last_status != STATUS_STOPPED
    }

    /// The `healthStatus` this task reports.
    ///
    /// `Task$healthStatus`: "The health status for the task. It's determined by the health of
    /// the essential containers in the task. If all essential containers in the task are
    /// reporting as `HEALTHY`, the task status also reports as `HEALTHY`. If any essential
    /// containers in the task are reporting as `UNHEALTHY` or `UNKNOWN`, the task status also
    /// reports as `UNHEALTHY` or `UNKNOWN`" — read off the containers' own readings in the
    /// priority order the `HealthCheck` doc publishes ([`aggregate_health_status`]), so the
    /// task and its containers can never disagree.
    pub fn health_status(&self) -> &'static str {
        aggregate_health_status(
            self.containers
                .iter()
                .filter(|container| container.essential)
                .map(ContainerRecord::health_status),
        )
    }

    /// Whether this task is one Amazon ECS has accepted but not PLACED: its capacity
    /// provider still has to acquire the capacity to place it on, so nothing is owed on it
    /// at all ([`awaits_provisioned_capacity`]).
    ///
    /// Read off what the clock owes rather than off a flag: a task that has been placed is
    /// owed either its `PENDING` ([`Self::pending_due_at`]) or its start
    /// ([`Self::running_due_at`]), and one that has already reached a later status is past
    /// the question.
    pub fn is_awaiting_placement(&self) -> bool {
        self.last_status == STATUS_PROVISIONING
            && self.pending_due_at.is_none()
            && self.running_due_at.is_none()
    }

    /// Whether this task is one the `PENDING` task counts count: Amazon ECS has accepted
    /// it and is still bringing it up, so it has not started.
    ///
    /// `Service$pendingCount` and `Cluster$pendingTasksCount` are "the number of tasks in
    /// the cluster that are in the `PENDING` state" — the tasks on their way up. A task
    /// Amazon ECS still has a provisioning step to take for ([`STATUS_PROVISIONING`]: the
    /// capacity it has to be placed on, or the interface it has to be given) is on its way
    /// up too, and counting it anywhere else would report a service that is bringing its
    /// tasks up as holding none at all. So is one Amazon ECS still has TASK-LEVEL work to
    /// finish for ([`STATUS_ACTIVATING`]: the target group it has to register the task with),
    /// which is work the task is not yet RUNNING through
    /// ([`load_balancer_target_health`]).
    pub fn is_pending(&self) -> bool {
        self.last_status == STATUS_PENDING
            || self.last_status == STATUS_PROVISIONING
            || self.last_status == STATUS_ACTIVATING
    }

    /// Whether this task's workload is UP: its containers have been started, whether or not
    /// the task-level work Amazon ECS finishes after that is done
    /// ([`STATUS_ACTIVATING`]).
    ///
    /// What the readers of a task's workload ask — the container data plane, the probes of
    /// its containers, the target a load balancer may check — as against what the task's own
    /// `lastStatus` REPORTS, which is `ACTIVATING` until that work is finished.
    pub fn is_up(&self) -> bool {
        self.last_status == STATUS_RUNNING || self.last_status == STATUS_ACTIVATING
    }

    /// The `ProtectedTask` a task-protection operation reports for this task: the
    /// protection it holds, read off the expiry the clock keeps.
    pub fn protection_view(&self) -> ProtectedTask {
        ProtectedTask {
            task_arn: Some(self.task_arn.clone()),
            // "If scale-in protection is turned on for a task, the value is true.
            // Otherwise, it is false."
            protection_enabled: self.protection_expires_at.is_some(),
            // "The epoch time when protection for the task will expire" — absent for a
            // task that is not protected, which has no expiry to report.
            expiration_date: self.protection_expires_at.map(reported_instant),
        }
    }

    /// Whether this task is one a task-protection call may act on: "This operation is
    /// only supported for tasks belonging to an Amazon ECS service."
    pub fn is_protectable(&self) -> bool {
        self.service_name.is_some()
    }

    /// Whether scale-in protection is turned ON for this task right now.
    ///
    /// `ProtectedTask$protectionEnabled`: "If scale-in protection is turned on for a task,
    /// the value is true" — which is the expiry the record holds, the same value
    /// [`Self::protection_view`] reports, so what the scheduler passes over
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::stop_unprotected_service_tasks`])
    /// is exactly what `GetTaskProtection` answers. An expiry the clock has already run past
    /// is cleared by the clock pass, so a lapsed protection protects nothing.
    pub fn is_protected(&self) -> bool {
        self.protection_expires_at.is_some()
    }

    /// Report this task `CONNECTED` as of `at`, if the networking it runs with is in place
    /// and it is not reported connected already.
    ///
    /// `Task$connectivity` is "the connectivity status of a task" and `connectivityAt`
    /// "the time when the task last went into `CONNECTED` status". A task that is
    /// allocated its own elastic network interface is reachable exactly when that
    /// interface is attached, so the instant every interface it holds reports
    /// [`ATTACHMENT_STATUS_ATTACHED`] is the instant it went `CONNECTED`; a task that was
    /// allocated no interface of its own shares the networking of the host that runs it,
    /// so it is connected once it has STARTED there.
    ///
    /// Answers whether anything changed, which is what makes the task's `version` counter
    /// move ("Every time a task experiences a change ... the version counter is
    /// incremented").
    pub fn report_connected(&mut self, at: SystemTime) -> bool {
        if self.connectivity.is_some() {
            return false;
        }
        let connected = if self.holds_interface() {
            self.interfaces_attached()
        } else {
            self.is_up()
        };
        if !connected {
            return false;
        }
        self.connectivity = Some(CONNECTIVITY_CONNECTED.to_string());
        self.connectivity_at = Some(reported_instant(at));
        true
    }

    /// Whether this task was allocated an elastic network interface of its own, which is
    /// what the `awsvpc` network mode gets it.
    pub fn holds_interface(&self) -> bool {
        self.attachments
            .iter()
            .any(AttachmentRecord::is_elastic_network_interface)
    }

    /// Whether every elastic network interface this task was allocated is in place —
    /// vacuously so for a task that was allocated none, which shares the networking of the
    /// host that runs it.
    ///
    /// Amazon ECS attaches that interface BEFORE it launches the task ("PROVISIONING:
    /// Amazon ECS has to perform additional steps before the task is launched. For
    /// example, for tasks that use the `awsvpc` network mode, the elastic network
    /// interface needs to be provisioned", the ECS task lifecycle), so this is what the
    /// task's own `PROVISIONING` -> `PENDING` transition waits for.
    pub fn interfaces_attached(&self) -> bool {
        self.attachments
            .iter()
            .filter(|attachment| attachment.is_elastic_network_interface())
            .all(AttachmentRecord::is_attached)
    }

    /// Whether the work this task was placed to do is still going: it is running, and it is
    /// still wanted running.
    ///
    /// What decides whether the end of that work ([`Self::work_done_due_at`]) is still owed:
    /// a task something else has already stopped — a caller's `StopTask`, a scheduler's
    /// stop, an agent's report — is on its way out for THAT reason, so the instant its work
    /// would have finished at is not a transition anything will materialise, and the clock
    /// pump does not wait for it ([`next_task_due_at`]).
    pub fn work_is_running(&self) -> bool {
        self.last_status == STATUS_RUNNING && self.desired_status == STATUS_RUNNING
    }

    /// Whether an ESSENTIAL container of this task has EXITED: one that reports an
    /// `exitCode`, which is "the exit code returned from the container"
    /// (`Container$exitCode`) and is therefore recorded only for a container process that
    /// really ended — by the run this emulator performed for it
    /// ([`container_runtime`]) or by the agent's own report of it
    /// (`SubmitContainerStateChange`).
    ///
    /// What the stop [`STOP_CODE_ESSENTIAL_CONTAINER_EXITED`] states ("The task stopped
    /// because an essential container exited"), so it is what that stop WAITS for: a task no
    /// container of which produced an exit status has had no container exit, whatever of its
    /// containers' programs this emulator was unable to perform.
    pub fn essential_container_exited(&self) -> bool {
        self.containers
            .iter()
            .any(|container| container.essential && container.exit_code.is_some())
    }

    /// Whether an ESSENTIAL container of this task is still performing its program, given
    /// the container ARNs whose runs are still going (`running`).
    ///
    /// What the end of a standalone task's work waits on: the stop it earns is
    /// [`STOP_CODE_ESSENTIAL_CONTAINER_EXITED`] — "The task stopped because an essential
    /// container exited" — so a task whose essential container is STILL RUNNING its program
    /// ([`container_runtime`]) has not earned it, however long ago the span that end was
    /// scheduled at fell due. A container whose launch names no program at all runs nothing,
    /// so it holds nothing open.
    pub fn essential_programs_running(&self, running: &HashSet<String>) -> bool {
        self.containers
            .iter()
            .filter(|container| container.essential)
            .any(|container| running.contains(&container.container_arn))
    }

    /// Stop this task because an ESSENTIAL container of it has exited, as of `at`, which is
    /// how the work a standalone task was placed to do ends.
    ///
    /// Only ever reached for a task an essential container of which really exited
    /// ([`Self::essential_container_exited`]): that exit is what the stop recorded here
    /// states, so a task whose containers produced no exit status is never stopped by it.
    ///
    /// The stop a task that RAN earns, as against the one a task that could not be launched
    /// at all earns ([`TaskRecord::fail_launch`]): the task keeps the `startedAt` it
    /// reached, and the stop carries [`STOP_CODE_ESSENTIAL_CONTAINER_EXITED`] with the
    /// reason Amazon ECS words for that code. The task is on its way out from this instant
    /// — `desiredStatus` is `STOPPED`, which is what a `ListTasks` narrowed to stopped
    /// tasks reports it under — and `STOPPED` itself falls due one [`TRANSITION_SPAN`]
    /// later, the same two-step stop every other stop of a task is recorded as.
    ///
    /// The exit statuses the containers reported are left as they are: each is the status
    /// its own process ended with, written where that end was observed, and this stop claims
    /// none of its own.
    pub fn finish_work(&mut self, at: SystemTime) {
        self.work_done_due_at = None;
        self.desired_status = STATUS_STOPPED.to_string();
        // The first status of a stop: "DEACTIVATING" is where a task that is on its way out
        // is, with `stoppingAt` recorded — the same two-step stop `StopTask` records.
        self.last_status = STATUS_DEACTIVATING.to_string();
        self.stopped_reason = Some(ESSENTIAL_CONTAINER_EXITED_REASON.to_string());
        self.stop_code = Some(STOP_CODE_ESSENTIAL_CONTAINER_EXITED.to_string());
        self.stopping_at = Some(reported_instant(at));
        self.stopped_due_at = Some(at + TRANSITION_SPAN);
        for container in &mut self.containers {
            container.advance_to(STATUS_DEACTIVATING);
        }
    }
}
