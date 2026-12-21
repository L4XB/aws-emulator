Issue-Source: trace-sweep-divergence
Issue-Trace: rds-maintenance-and-account-attributes
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-maintenance-and-account-attributes
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|ApplyPendingMaintenanceAction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|ApplyPendingMaintenanceAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|ApplyPendingMaintenanceAction|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: bd5a1a11d0c6b9057fbb98c645162119c0a621cc

# rds: ApplyPendingMaintenanceAction for an unknown resource answers 404 ResourceNotFoundFault instead of AWS's 400 InvalidParameterValue 'Unknown resource: <arn>'

> _Note: this issue was identified against the code base at commit `bd5a1a11d0c6b9057fbb98c645162119c0a621cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ApplyPendingMaintenanceAction

## Description
Cause 1 of 1: ApplyPendingMaintenanceAction called with a `ResourceIdentifier` ARN that names no existing resource is refused with the wrong status, the wrong error code and emulator-authored message text.

  AWS: recorded behavior. When `ResourceIdentifier` is an RDS ARN that does not name a resource the account holds, RDS answers HTTP 400 with the awsQuery error envelope `ErrorResponse.Error` carrying `Type` = `Sender`, `Code` = `InvalidParameterValue` and `Message` = `Unknown resource: <ResourceIdentifier>`. The message template's fixed text is the literal `Unknown resource: `; its one variable part is the `ResourceIdentifier` value echoed back from the request exactly as supplied — the full ARN, not a shortened or re-derived identifier. The Smithy model (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) does bind `ResourceNotFoundFault` (errorKind client, httpError 404, awsQueryError code `ResourceNotFoundFault`/404) to ApplyPendingMaintenanceAction, but the recording shows AWS does not reach it for an unresolvable ARN of this form: it rejects the parameter value first, with the service-common `InvalidParameterValue` at 400. `InvalidParameterValue` is not a modelled shape on this operation — it is RDS's common parameter-validation error — which is consistent with the refusal happening in input validation, before resource lookup.

  Emulator: answers HTTP 404 with `ErrorResponse.Error.Code` = `ResourceNotFoundFault` and `ErrorResponse.Error.Message` = `Resource not found: nonexistent-db-probe` — i.e. it goes straight to resource lookup, raises the not-found fault, and writes its own message template (`Resource not found: ` + only the last ARN segment) instead of AWS's (`Unknown resource: ` + the whole ResourceIdentifier the caller sent).

  Why: a client cannot tell this refusal apart from a genuine missing resource, and cannot match it at all. SDK retry/branching logic keys on the HTTP status class and the error code: callers that catch `InvalidParameterValue` to report a bad maintenance-action target see an uncaught `ResourceNotFoundFault`; callers that treat 404 as "resource gone, stop polling" take that branch for what AWS reports as a malformed parameter. Error-message assertions also fail because the emulator both reworded the fixed text and dropped the ARN the caller supplied, echoing only the bare identifier.

  Fix: ApplyPendingMaintenanceAction's input validation in the rds handler — the `ResourceIdentifier` must be rejected as an invalid parameter value (400 / `InvalidParameterValue`) when it resolves to no resource, with the message built from the request's own `ResourceIdentifier` string, ahead of the ResourceNotFoundFault lookup path.

  Traces: rds-maintenance-and-account-attributes#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1, cluster verdict=mismatch, owned_by=[], stub_path="":

rds / ApplyPendingMaintenanceAction / fixture rds-maintenance-and-account-attributes / step task#3
  status: expected 400, got 404
  $.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidParameterValue', got 'ResourceNotFoundFault')
  $.ErrorResponse.Error.Message: value_mismatch (expected 'Unknown resource: arn:aws:rds:us-east-1:000000000000:db:nonexistent-db-probe', got 'Resource not found: nonexistent-db-probe')

Expected (AWS): 400 / Code `InvalidParameterValue` / Message `Unknown resource: <ResourceIdentifier>` where the fixed text is `Unknown resource: ` and `<ResourceIdentifier>` is the request's ResourceIdentifier echoed verbatim.
Actual (emulator): 404 / Code `ResourceNotFoundFault` / Message `Resource not found: <bare-identifier>`.

The ARN `arn:aws:rds:us-east-1:000000000000:db:nonexistent-db-probe` and the name `nonexistent-db-probe` are this recording's request values filling the template, not part of the requirement.

Smithy: ApplyPendingMaintenanceAction errors = InvalidDBClusterGroupStateFault(400), InvalidDBClusterStateFault(400), InvalidDBInstanceStateFault(400), ResourceNotFoundFault(404, awsQueryError code ResourceNotFoundFault). `InvalidParameterValue` is an RDS service-common parameter error, not a modelled shape on this operation.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture rds-maintenance-and-account-attributes and inspect step task#3: ApplyPendingMaintenanceAction with ResourceIdentifier set to an RDS db ARN that names no existing instance (plus ApplyAction and OptInType).
3. Observe the response is HTTP 404 with ErrorResponse.Error.Code = ResourceNotFoundFault and Message = 'Resource not found: <bare identifier>'.
4. AWS answers HTTP 400 with Code = InvalidParameterValue and Message = 'Unknown resource: <the ResourceIdentifier exactly as sent>'.
