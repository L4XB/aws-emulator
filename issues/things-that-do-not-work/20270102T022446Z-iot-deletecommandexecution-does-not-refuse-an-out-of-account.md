Issue-Source: trace-sweep-divergence
Issue-Trace: iot-command-duplicate-and-execution-errors
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-command-duplicate-and-execution-errors
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|DeleteCommandExecution|4xx->2xx|$
Issue-Key: iot|DeleteCommandExecution|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot|DeleteCommandExecution|4xx->2xx|status
Issue-Key: iot|DeleteCommandExecution|4xx->4xx|$.Message
Issue-Key: iot|DeleteCommandExecution|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot|DeleteCommandExecution|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 19cdf0426a1b10dd69018a7217a010e526be199b

# DeleteCommandExecution does not refuse an out-of-account targetArn with 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `19cdf0426a1b10dd69018a7217a010e526be199b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCommandExecution

## Description
Two net-new causes in the emulator's IoT Commands plane, both rooted in the same missing gate: `DeleteCommandExecution` never refuses a `targetArn` that names a device outside the caller's account as an authorization failure. They are numbered below; each must be closed before this issue is submitted.

--- Cause 1 of 2: an out-of-account targetArn is answered HTTP 200 with an empty body instead of 403 AccessDeniedException ---
AWS: Smithy `DeleteCommandExecution` (DELETE /command-executions/{executionId}, success code 200, empty output) takes `targetArn` (`@httpQuery("targetArn")`, required, TargetArn @length 0..2048) - "The Amazon Resource Number (ARN) of the target device for which you want to delete command executions". The operation models only ConflictException (409), InternalServerException (500), ThrottlingException (400) and ValidationException (400); AccessDeniedException is NOT a per-operation modeled error, so this is recorded behavior only for the authorization class. The recorded response for a well-formed `targetArn` naming a thing that is not in the caller's account is HTTP 403 with header `x-amzn-errortype: AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/` and body `{"Message": "targetArn not found in account"}`. That message is entirely FIXED text - it interpolates no request value, no ARN and no id - and the body member is the capitalised `Message` of the Coral service framework, not the lowercase `message` the service's modeled exceptions use. Ownership of the target device is therefore decided BEFORE the request is treated as a delete at all.
Emulator: the same request is answered HTTP 200 with an empty JSON body `{}` and no `x-amzn-errortype` header at all - the handler treats an ARN outside the account as "nothing to delete" and returns the idempotent empty success.
Why: a client cannot tell a successful delete from a request it was never permitted to make. A caller that passes the wrong account's device ARN (a copy-paste between accounts, a stale ARN after a migration) is told the execution was deleted when nothing was deleted and nothing was authorized; cross-account fleet tooling that branches on AccessDenied to re-resolve the target, assume a different role or stop the sweep instead treats the call as done and silently drops the deletion. Nothing in the response distinguishes this from the genuine 200 the operation returns for an execution it really removed.
Fix: the `targetArn` authorization gate that belongs in FRONT of the handler - the handler's own doc comment already describes it ("refused in FRONT of the request's own shape, as the authorization refusal it is (`crate::service::command_execution_target`)") but nothing implements it: the handler's `CommandExecutionTargetRefusal::NotInAccount` arm returns `Ok(DeleteCommandExecutionOutput {})`. Move that refusal into the service-level authorization step and serve it as the framework's 403 AccessDeniedException with the fixed message above and the Coral `x-amzn-errortype` header, not as a modeled per-operation error and not as a success.
Traces: iot-command-duplicate-and-execution-errors#task#4.

--- Cause 2 of 2: member validation of executionId runs ahead of the targetArn authorization check ---
AWS: `executionId` is `@httpLabel`, required, CommandExecutionId @length 1..64 @pattern ^[a-zA-Z0-9_-]+$, so a value containing spaces and '!' does violate the modeled constraint - but the recording shows AWS does not reach that validation: a request carrying BOTH an out-of-account `targetArn` and a malformed `executionId` is answered the same HTTP 403 `AccessDeniedException` with body `{"Message": "targetArn not found in account"}` and the same Coral `x-amzn-errortype` header. The target's ownership is evaluated first and the request's own shape is never reported, so the authorization refusal takes precedence over ValidationException for this input pair.
Emulator: the request is answered HTTP 400 with `x-amzn-errortype: ValidationException` and the framework's constraint message - fixed text `<N> validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>`, whose count, value, member name and pattern are taken from the request and the model (in the recorded replay: one error, the `executionId` value as sent, member `executionId`, pattern `[a-zA-Z0-9_-]+`). The status, the error code and the message are all the wrong ones for this request because the precedence is inverted: deserialization/validation of the modeled members runs before the target is authorized.
Why: a client probing permissions learns the wrong thing about why its call failed - it is told to fix the execution id when the real and only blocker is that the target device belongs to another account, and fixing the id just moves the failure. It also leaks that the member shape was inspected for a target the caller may not address, and an IAM-retry path keyed on 403 never fires.
Fix: the same gate as Cause 1, ordered in front of the centralized deserialize -> validate -> handle walk for this operation: authorize `targetArn` (the account ownership read in `crate::state::command_execution_target`) before the input's `@httpLabel`/`@pattern` validation is reported, so an unauthorized target yields the 403 regardless of the rest of the request's shape. A malformed-but-authorized `targetArn` keeps its existing modeled 400 ValidationException behavior.
Traces: iot-command-duplicate-and-execution-errors#task#5.

No open issue covers either cause: 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md is the nearest Commands-plane issue but concerns CreateJob/CancelJob/StartCommandExecution and the reserved MQTT topics, and names neither DeleteCommandExecution nor any targetArn authorization behavior. The replay reported no `owned_by` and no `stub_path` for either cluster.

## Evidence
Replay of trace set simparity-wire-aws-v1 (252 fixtures, 1558 steps, 1507 passed, score 96.7%); both clusters carry empty stub_path and empty owned_by, so neither is already filed.

Cause 1 - fixture iot-command-duplicate-and-execution-errors, step task#4, operation DeleteCommandExecution:
  expected: HTTP 403; body {"Message": "targetArn not found in account"}; header x-amzn-errortype: AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/
  actual:   HTTP 200; body {} (empty_body); header x-amzn-errortype absent (None)
  divergence_key: service=iot|DeleteCommandExecution|status=403->200|keys=$,$headers.x-amzn-errortype,status

Cause 2 - fixture iot-command-duplicate-and-execution-errors, step task#5, operation DeleteCommandExecution (same out-of-account targetArn, executionId 'bad id with spaces!'):
  expected: HTTP 403; $.Message = "targetArn not found in account"; header x-amzn-errortype: AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/
  actual:   HTTP 400; $.Message = "1 validation error detected: Value 'bad id with spaces!' at 'executionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]+"; header x-amzn-errortype: ValidationException
  divergence_key: service=iot|DeleteCommandExecution|status=403->400|keys=$.Message,$headers.x-amzn-errortype,status

Source of the behavior, for both causes - services/service-com-amazonaws-iot-awsiotservice/src/ops/delete_command_execution.rs:218-226 maps `CommandExecutionTargetRefusal::NotInAccount` to `return Ok(DeleteCommandExecutionOutput {})`, and lines 20-39 of the module doc assert an authorization refusal happens in `crate::service::command_execution_target` ahead of the handler; the replay shows no such refusal is served.

Model facts used (smithy_query, services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json): DeleteCommandExecution http DELETE /command-executions/{executionId} code 200; executionId @httpLabel required, @length 1..64, @pattern ^[a-zA-Z0-9_-]+$; targetArn @httpQuery("targetArn") required @length 0..2048; errors ConflictException(409), InternalServerException(500), ThrottlingException(400), ValidationException(400) - AccessDeniedException is not among them.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. replay_wire_corpus() and look at the two DeleteCommandExecution clusters of fixture iot-command-duplicate-and-execution-errors.
3. Cause 1: call DeleteCommandExecution with a syntactically valid thing ARN whose account is NOT the caller's and a well-formed executionId - i.e. `DELETE /command-executions/<valid-id>?targetArn=arn:aws:iot:<region>:<other-account>:thing/<thing>`. Observe HTTP 200 with an empty body and no x-amzn-errortype header, instead of HTTP 403 AccessDeniedException with body {"Message": "targetArn not found in account"}. Replay iot-command-duplicate-and-execution-errors#task#4.
4. Cause 2: repeat the same call with a malformed executionId (e.g. 'bad id with spaces!'), i.e. `DELETE /command-executions/bad%20id%20with%20spaces!?targetArn=<out-of-account thing ARN>`. Observe HTTP 400 ValidationException reporting the executionId pattern, instead of the same HTTP 403 AccessDeniedException the out-of-account target is owed before any member validation is reported. Replay iot-command-duplicate-and-execution-errors#task#5.
5. Re-replay both steps after the fix; both must answer 403 with the Coral x-amzn-errortype header and the fixed message "targetArn not found in account".
