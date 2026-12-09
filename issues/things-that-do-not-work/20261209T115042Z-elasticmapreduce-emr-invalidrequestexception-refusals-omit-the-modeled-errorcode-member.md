Issue-Source: trace-sweep-divergence
Issue-Trace: emr-cluster-ui-link-and-spark-connect-sessions
Issue-Step: task#24
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-cluster-ui-link-and-spark-connect-sessions emr-instance-fleet-cluster-list-and-resize emr-instance-group-cluster-scaling-and-termination-policies
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|GetSession|4xx->4xx|$.ErrorCode
Issue-Key: elasticmapreduce|ModifyInstanceFleet|4xx->4xx|$.ErrorCode
Issue-Key: elasticmapreduce|ModifyCluster|4xx->4xx|$.ErrorCode
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EMR InvalidRequestException refusals omit the modeled ErrorCode member

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSession

## Description
This issue bundles 3 net-new root causes in the EMR crate (service token `elasticmapreduce`) that share ONE fault: on a 400 `InvalidRequestException` the emulator serializes the `Message` but not the `ErrorCode` member, so the error's programmatic discriminator is absent. The HTTP status (400), the exception type and the message already match the recordings in all three; only `ErrorCode` is missing.

AWS (common to all three causes): Smithy com.amazonaws.emr#InvalidRequestException is a client error, httpError 400, with members `ErrorCode` (target ErrorCode, @length 1..256, doc "The error code associated with the exception") and `Message`. It is the modeled 400 error of GetSession, ModifyInstanceFleet and ModifyCluster alike. The specific code values below are recorded behavior.

Cause 1 of 3: GetSession with a malformed session id.
AWS: GetSession(ClusterId required, SessionId required @length 0..256) -> InvalidRequestException (400) carrying `ErrorCode` = `MalformedSessionId` — fixed, state-independent code naming the member class that was malformed.
Emulator: 400 with the right message but `ErrorCode` absent.
Fix: GetSession's refusal branch / the EMR InvalidRequestException serializer.
Traces: emr-cluster-ui-link-and-spark-connect-sessions#task#24.

Cause 2 of 3: ModifyInstanceFleet with a malformed instance fleet id.
AWS: ModifyInstanceFleet(ClusterId required, InstanceFleet required) -> InvalidRequestException (400) carrying `ErrorCode` = `MalformedInstanceFleetId`.
Emulator: 400 with `ErrorCode` absent.
Fix: ModifyInstanceFleet's identifier refusal branch.
Traces: emr-instance-fleet-cluster-list-and-resize#task#22.

Cause 3 of 3: ModifyCluster with an out-of-range step concurrency level.
AWS: ModifyCluster(ClusterId required, StepConcurrencyLevel, ExtendedSupport) -> InvalidRequestException (400) carrying `ErrorCode` = `InvalidInputParameter` — the generic input-parameter code EMR uses when the value, not the identifier, is wrong.
Emulator: 400 with `ErrorCode` absent.
Fix: ModifyCluster's input validation refusal branch.
Traces: emr-instance-group-cluster-scaling-and-termination-policies#task#29.

Why (all three): `ErrorCode` is the only machine-readable discriminator on this exception — every input fault of every EMR operation shares the type `InvalidRequestException`, so clients, retry policies and runbooks branch on `ErrorCode`. With it absent, a generated SDK hands the caller an InvalidRequestException whose `errorCode()` is null and the caller must fall back to substring-matching the message, which AWS does not guarantee.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (759 steps, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false). All 3 clusters are net-new: empty `stub_path`, empty `owned_by`. In each the status matched (400->400) and `ErrorCode` was the only diverging key:

1. emr-cluster-ui-link-and-spark-connect-sessions#task#24 GetSession: `$.ErrorCode: missing (expected 'MalformedSessionId', got None)`; divergence_key service=elasticmapreduce|GetSession|status=400->400|keys=$.ErrorCode.
2. emr-instance-fleet-cluster-list-and-resize#task#22 ModifyInstanceFleet: `$.ErrorCode: missing (expected 'MalformedInstanceFleetId', got None)`; divergence_key service=elasticmapreduce|ModifyInstanceFleet|status=400->400|keys=$.ErrorCode.
3. emr-instance-group-cluster-scaling-and-termination-policies#task#29 ModifyCluster: `$.ErrorCode: missing (expected 'InvalidInputParameter', got None)`; divergence_key service=elasticmapreduce|ModifyCluster|status=400->400|keys=$.ErrorCode.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`):
1. emr-cluster-ui-link-and-spark-connect-sessions#task#24 — GetSession with a malformed SessionId; assert HTTP 400 and `ErrorCode` == `MalformedSessionId`.
2. emr-instance-fleet-cluster-list-and-resize#task#22 — ModifyInstanceFleet with a malformed instance fleet id; assert HTTP 400 and `ErrorCode` == `MalformedInstanceFleetId`.
3. emr-instance-group-cluster-scaling-and-termination-policies#task#29 — ModifyCluster with an invalid StepConcurrencyLevel; assert HTTP 400 and `ErrorCode` == `InvalidInputParameter`.
