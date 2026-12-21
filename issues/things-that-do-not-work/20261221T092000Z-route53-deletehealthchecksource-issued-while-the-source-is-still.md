Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.delete-health-check-source-while-creating-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.delete-health-check-source-while-creating-rejected|_refusal#8|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: a2b5e2b81ccd3747839bef810ce6374954546e72

# route53: DeleteHealthCheckSource issued while the source is still creating is accepted (200 DELETE_PENDING) instead of refused with PriorRequestNotComplete

> _Note: this issue was identified against the code base at commit `a2b5e2b81ccd3747839bef810ce6374954546e72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteHealthCheckSource

## Description
Cause 1 of 1: a health check source created by CreateHealthCheckSource reaches CREATE_COMPLETED so quickly that a delete issued immediately after the create is ACCEPTED rather than refused, so the PriorRequestNotComplete path of DeleteHealthCheckSource is never surfaced to a client. Failing check: route53.delete-health-check-source-while-creating-rejected.

AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json) models DeleteHealthCheckSource with errors InvalidInput (400), NoSuchHealthCheckSource (404) and PriorRequestNotComplete (400), and documents: "The request also fails ... if the status of the health check source is CREATE_PENDING or CREATE_IN_PROGRESS. Wait until the status is CREATE_COMPLETED or CREATE_FAILED, and then try again." CreateHealthCheckSource is asynchronous (initial HealthCheckSourceStatus CREATE_PENDING) and provisions network interfaces in two or three Availability Zones, so on AWS a source stays in CREATE_PENDING/CREATE_IN_PROGRESS for minutes — long enough that a delete sent right after the create is refused, and the refusal survives the SDK's own retries (botocore treats PriorRequestNotComplete as retryable for Route 53, so the refusal must still hold after the default retry window of several seconds and be raised to the caller). Recorded behavior for the refusal: HTTP 400, error code PriorRequestNotComplete, message "DeleteHealthCheckSource is not allowed for health check source <HealthCheckSourceId> in status <HealthCheckSourceStatus>." — the fixed text is "DeleteHealthCheckSource is not allowed for health check source " / " in status " / the trailing period; the variable parts are the HealthCheckSourceId taken from the request and the source's current status taken from emulator state (CREATE_PENDING or CREATE_IN_PROGRESS). The refused delete must leave the create untouched, so the source still settles at CREATE_COMPLETED, and only then does an identical delete succeed with DELETE_PENDING.

Emulator: the delete that the check issues immediately after the create returns HTTP 200 with {"HealthCheckSourceId": "<id>", "HealthCheckSourceStatus": "DELETE_PENDING"} (the replay shows RetryAttempts 3 / MaxAttemptsReached true, i.e. the first attempts were refused and a later retry was accepted). The refusal gate itself is implemented, so the cause is the lifecycle clock, not the handler's branch: the source's status is derived from a 5-second provisioning span, of which only the first half is CREATE_PENDING and the second half CREATE_IN_PROGRESS, so the create completes inside the client's retry window and the delete is accepted. A client therefore never observes PriorRequestNotComplete at all.

Why: a client that must wait out an in-flight create cannot see the condition it is supposed to wait for — the refusal it codes against is never raised, and instead a source that AWS would still be building is silently scheduled for deletion. Any caller that distinguishes "source still creating, retry later" from "delete accepted" takes the wrong branch, and error-handling for the documented CREATE_PENDING/CREATE_IN_PROGRESS case goes untested against the emulator.

Fix: the health check source lifecycle state — the provisioning span and derived phases that drive HealthCheckSourceStatus — must keep a newly created source in CREATE_PENDING/CREATE_IN_PROGRESS long enough that an immediate delete stays refused across a client's default retries of PriorRequestNotComplete, instead of completing within a few seconds. The DeleteHealthCheckSource handler's status gate and its message need no change.

Traces: see Traces below; file/line citations there.

## Evidence
Check route53.delete-health-check-source-while-creating-rejected, after CreateHealthCheckSource over a fresh VPC with three subnets, calls DeleteHealthCheckSource(HealthCheckSourceId=<id>) at once and expects a refusal.

Expected (AWS, per the modeled error set and the operation's documentation): HTTP 400, Error.Code = "PriorRequestNotComplete", Error.Message = "DeleteHealthCheckSource is not allowed for health check source <HealthCheckSourceId> in status <status>." with <status> in {CREATE_PENDING, CREATE_IN_PROGRESS}; the source then still settles at CREATE_COMPLETED and only a later, identical delete answers DELETE_PENDING.

Actual (emulator): HTTP 200 with HealthCheckSourceStatus "DELETE_PENDING" for the immediate delete. Replay assertion:
  AssertionError: the call was expected to be refused but answered {... 'HTTPStatusCode': 200, ... 'HealthCheckSourceId': '<id>', 'HealthCheckSourceStatus': 'DELETE_PENDING'} (MaxAttemptsReached: True, RetryAttempts: 3)

Root cause in the checkout: services/service-com-amazonaws-route53-awsdnsv20130401/src/state/health_check_source.rs:39 sets SOURCE_PROVISIONING = Duration::from_secs(5), and phase_of() (same file, lines 168-182) reports CREATE_PENDING only for the first half of that span and CREATE_IN_PROGRESS for the second half, so the source is CREATE_COMPLETED about 5 s after CreateHealthCheckSource (src/ops/create_health_check_source.rs:357 records created_at). The refusal branch in src/ops/delete_health_check_source.rs:191-204 is correct and does fire on the first attempts, but the create completes before the SDK's retries of PriorRequestNotComplete are exhausted, so the last retry is accepted and a 200 is what the caller sees.

## Steps to Reproduce
1. Create a VPC with three subnets in three distinct Availability Zones and a security group (ec2).
2. route53 CreateHealthCheckSource(CallerReference=<uuid>, HealthCheckSourceConfig={VpcId, SubnetConfigurationList of the three subnets}).
3. Immediately call route53 DeleteHealthCheckSource(HealthCheckSourceId=<id from step 2>) with a default botocore client (which retries PriorRequestNotComplete up to 3 times).
4. Observe the emulator answers HTTP 200 with HealthCheckSourceStatus "DELETE_PENDING"; AWS answers HTTP 400 PriorRequestNotComplete with "DeleteHealthCheckSource is not allowed for health check source <id> in status CREATE_PENDING." (or CREATE_IN_PROGRESS) and leaves the create to settle at CREATE_COMPLETED.
5. Re-replay: route53.delete-health-check-source-while-creating-rejected.
