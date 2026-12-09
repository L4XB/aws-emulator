Issue-Source: trace-sweep-divergence
Issue-Trace: dms-endpoint-settings-names-as-connection-attributes
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-endpoint-settings-names-as-connection-attributes dms-assessment-run-start-input-refusals
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|CreateEndpoint|4xx->2xx|$.__type
Issue-Key: dms|CreateEndpoint|4xx->2xx|$.message
Issue-Key: dms|CreateEndpoint|4xx->2xx|status
Issue-Key: dms|DescribeEndpoints|4xx->2xx|$.__type
Issue-Key: dms|DescribeEndpoints|4xx->2xx|$.message
Issue-Key: dms|DescribeEndpoints|4xx->2xx|status
Issue-Key: dms|StartReplicationTaskAssessmentRun|4xx->4xx|$.__type
Issue-Key: dms|StartReplicationTaskAssessmentRun|4xx->4xx|$.message
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# dms endpoint and assessment-run input refusals are missing or misordered

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpoint

## Description
3 causes where the emulator does not refuse a request AWS refuses, or refuses it for the wrong reason — i.e. the refusal is absent or evaluated in the wrong order, not merely re-worded.

Cause 1 of 3: CreateEndpoint accepts an unknown extra-connection-attribute name.
  AWS: Smithy: CreateEndpoint.ExtraConnectionAttributes is a free-form String member, so the constraint is service-side; the recording shows AWS validating each attribute name against the engine's supported set and refusing an unknown one with HTTP 400 `InvalidParameterValueException`, message fixed text "Unsupported value '", the offending attribute name taken from the request, "' for extra connection attributes".
  Emulator: HTTP 200 — the endpoint is created and no error body is produced at all (`__type` and `message` absent).
  Why: a client that mis-spells a connection attribute gets a successfully created endpoint that would never have existed on AWS; the typo surfaces far later (or never), and negative tests covering attribute validation pass against the emulator.
  Fix: CreateEndpoint's validation — validate ExtraConnectionAttributes names against the engine's supported set before creating state, and refuse with InvalidParameterValueException and the unsupported-value message.
  Traces: dms-endpoint-settings-names-as-connection-attributes#task#4.

Cause 2 of 3: DescribeEndpoints answers 200 with an empty result where AWS refuses a filter that matches nothing.
  AWS: Smithy: DescribeEndpoints models `ResourceNotFoundFault` (client error, HTTP 400). The recording shows AWS answering 400 `ResourceNotFoundFault` with fixed text "No Endpoints found matching provided filters" when the supplied Filters select no endpoint.
  Emulator: HTTP 200 with an empty Endpoints list and no error body.
  Why: a client distinguishing "no such endpoint" from "an empty page of results" (DMS filters are an existence check, not a search) takes the wrong branch — a missing resource reads as a successful empty describe, so waiters and existence probes never fail.
  Fix: DescribeEndpoints' handler — when an explicit Filters selection matches nothing, raise the modelled ResourceNotFoundFault with that message instead of returning an empty list.
  Traces: dms-endpoint-settings-names-as-connection-attributes#task#6.

Cause 3 of 3: StartReplicationTaskAssessmentRun checks IncludeOnly/Exclude before the replication task exists.
  AWS: Smithy: StartReplicationTaskAssessmentRun requires ReplicationTaskArn and models `ResourceNotFoundFault` (HTTP 400). The recording shows AWS resolving the replication task FIRST: for an ARN naming no task it answers 400 `ResourceNotFoundFault`, message fixed text "Replication Task with ARN ", the ARN taken from the request, " could not be found." — even when IncludeOnly and Exclude are both supplied.
  Emulator: 400 `ValidationException` with "IncludeOnly and Exclude must not both be specified" — the mutually-exclusive-list check preempts the task lookup, so the wrong condition is reported and the wrong error code is returned.
  Why: a client whose task ARN is wrong is told its test-selection arguments are at fault and never learns the task is missing; code branching on ResourceNotFoundFault (create-then-assess flows) does not fire.
  Fix: this operation's handler/validation ordering — resolve ReplicationTaskArn and raise ResourceNotFoundFault before evaluating the IncludeOnly/Exclude exclusivity rule.
  Traces: dms-assessment-run-start-input-refusals#task#4 (also dms-assessment-run-start-input-refusals#task#5).

The open issue 20261209T104213Z-dms-startreplicationtaskassessmentrun-the-s3accessdeniedfault-message-for-an-unusable.md concerns the same operation's S3AccessDeniedFault message and does not carry this ordering/code cause.

## Evidence
Expected (recorded AWS) vs actual (emulator):
1. CreateEndpoint — expected HTTP 400 __type 'InvalidParameterValueException', message "Unsupported value 'noSuchSettingName' for extra connection attributes"; got HTTP 200 with no __type and no message (dms-endpoint-settings-names-as-connection-attributes#task#4)
2. DescribeEndpoints — expected HTTP 400 __type 'ResourceNotFoundFault', message "No Endpoints found matching provided filters"; got HTTP 200 with no __type and no message (dms-endpoint-settings-names-as-connection-attributes#task#6)
3. StartReplicationTaskAssessmentRun — expected HTTP 400 __type 'ResourceNotFoundFault', message "Replication Task with ARN <task ARN from the request> could not be found."; got HTTP 400 __type 'ValidationException', message "IncludeOnly and Exclude must not both be specified" (dms-assessment-run-start-input-refusals#task#4, same cluster #task#5)

Model evidence (smithy_query query=operation): DescribeEndpoints errors = [ResourceNotFoundFault]; StartReplicationTaskAssessmentRun requires ReplicationTaskArn and errors include ResourceNotFoundFault; CreateEndpoint.ExtraConnectionAttributes is an unconstrained String (service-side rule).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: CreateEndpoint with ExtraConnectionAttributes naming an attribute the engine does not support (fixture dms-endpoint-settings-names-as-connection-attributes, step task#4) — the emulator answers 200 and creates the endpoint.
3. Cause 2: DescribeEndpoints with Filters selecting no endpoint (same fixture, step task#6) — the emulator answers 200 with an empty list instead of 400 ResourceNotFoundFault.
4. Cause 3: StartReplicationTaskAssessmentRun with a ReplicationTaskArn that names no task AND both IncludeOnly and Exclude supplied (fixture dms-assessment-run-start-input-refusals, step task#4) — the emulator reports the IncludeOnly/Exclude conflict instead of ResourceNotFoundFault.
