Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Commit: 066a5eff012d0acc091009740aae9ef8cd59d962

# StartCommandExecution enqueues a pending job execution for the device without the notify-next announcement every other enqueue in this emulator makes

_Filed: 2026-12-08T04:46:37Z_
_Operation: StartCommandExecution | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `066a5eff012d0acc091009740aae9ef8cd59d962`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartCommandExecution` is the one operation of this crate that CREATES and ENQUEUES an execution for a device: it mints an id, builds a `JobExecutionRecord::queued(..)` for the thing its `targetArn` names and inserts it into the shared job-execution store. The device's next pending work therefore changes at that instant — the inserted record is QUEUED and `is_pending()`, so it is exactly what `StartNextPendingJobExecution` would hand out next and what `GetPendingJobExecutions` now lists.

The announcement a device listens for on `$aws/things/{thingName}/jobs/notify-next` is owed on that event, and this crate already makes it: `UpdateJobExecution` calls `::service_com_amazonaws_iot_awsiotservice::state::notify_next(&*self.engine, &thing_name)` on the requeue path, with a comment stating the rule as "exactly as it does for an execution a create enqueues", and the helper's own doc states it is "called by the operation that ENQUEUES an execution for the device". `StartCommandExecution` skips it: after `try_insert_execution` succeeds it drops the store guard and publishes only the command REQUEST on the commands topic (`CommandsPlane::deliver_request`), never the jobs notify-next announcement.

So a device subscribed to `$aws/things/{thingName}/jobs/notify-next` is told about work queued by `iot:CreateJob`, by `AssociateTargetsWithJob`, by `CreateOTAUpdate` and by a retry this plane requeues, but is told nothing about the execution a command start just queued on it — it has to poll `$next` to discover work the store already holds for it. This is not a new feature: the helper exists, the dependency that provides it is already declared in this crate's Cargo.toml for exactly this purpose, and a sibling path of this same crate already calls it.

## Evidence

The rule, as THIS crate states it where it already calls the helper — services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/ops/update_job_execution.rs:502-512: "// A requeued execution is work the device is owed again, so its NEXT pending / // execution has changed — which the IoT control plane's reserved-topic exchange / // announces on `$aws/things/{thingName}/jobs/notify-next`, exactly as it does / // for an execution a create enqueues. The announcement is that service's own / // (`state::notify_next`) and is made with this store released. / if settled.requeued { ::service_com_amazonaws_iot_awsiotservice::state::notify_next( &*self.engine, &thing_name, ); }".

The helper's own stated trigger — services/service-com-amazonaws-iot-awsiotservice/src/state/mqtt_jobs.rs:633-636: "Called by the operation that ENQUEUES an execution for the device, because that is the moment the device's next work changes — which is what a device listening on this topic is waiting for." and :23-26: "`notify-next` — what the SERVICE publishes about the device's next execution: it is published when an execution is enqueued for the device ([`notify_next`], called by the operation that creates one), so a device listening there learns of its work without asking."

The path that enqueues and does NOT announce — services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/ops/start_command_execution.rs:599-620: "let execution_id = crate::state::mint_execution_id(&mut state); let mut record = JobExecutionRecord::queued( execution_id.clone(), thing_name.clone(), Some(document), now, );" ... "if let Err(quota) = state.try_insert_execution(record) { return Err(quota_exceeded(quota)); }" followed by :638-644: "drop(state); if let (Some(broker), Some(commands)) = ( ::service_common::iot_mqtt_broker::broker_state(&*self.engine), ::service_common::iot_mqtt_broker::commands::CommandsPlane::of(&*self.engine), ) { commands.deliver_request(&broker, &thing_name, &execution_id, &input.command_arn); }" — grep for `notify_next` in this crate matches only update_job_execution.rs:508.

That the inserted record really is the device's pending job execution, in this crate's own terms — tests/all/job_execution_lifecycle.rs:175-177: "RULE: a started command execution is PERSISTED as a queued job execution of the thing its `targetArn` names, whatever its parameters, and the response carries the stored execution's id — so reading it back reports what was stored."

The dependency is already declared for this purpose — services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/Cargo.toml:39-44: "# The IoT CONTROL plane, in the SAME shared engine: ... the announcement a device listens for (`$aws/things/{thingName}/jobs/notify-next`) is that service's reserved-topic exchange — published through its own `state::notify_next` rather than through a second rendering of that message here. service-com-amazonaws-iot-awsiotservice = { workspace = true }".

Test coverage: tests/all/job_execution_lifecycle.rs and tests/all/command_execution_concurrency.rs pin the persisted record, the minted id and the device's concurrency slot; no test in this crate mentions `notify`, `mqtt` or `broker` (grep -i over the whole crate matches only the Cargo.toml comment, the two handler comment blocks and the command-request delivery), so the announcement gap is unpinned and adding it changes no asserted response.

## Steps to Reproduce

1. Register a command in the shared command index (iot control plane CreateCommand) and have a device open an MQTT session subscribed to `$aws/things/laser-1/jobs/notify-next`.
2. POST /command-executions with targetArn=arn:aws:iot:us-east-1:123456789012:thing/laser-1 and that commandArn — the response carries an executionId and the store now holds a QUEUED execution for laser-1.
3. Observe the device receives the command request on `$aws/commands/things/laser-1/executions/{executionId}/request/json`, but NOTHING on `$aws/things/laser-1/jobs/notify-next`.
4. Confirm the queue really changed: GET /things/laser-1/jobs now lists that execution under queuedJobs, and PUT /things/laser-1/jobs/$next hands it out.
5. Contrast with the sibling path: target a job at laser-1 with jobExecutionsRetryConfig, report FAILED through POST /things/laser-1/jobs/{jobId}, and the requeued attempt IS announced on `$aws/things/laser-1/jobs/notify-next` by update_job_execution.rs:508 — the same store change, announced from one enqueue site and not the other.
