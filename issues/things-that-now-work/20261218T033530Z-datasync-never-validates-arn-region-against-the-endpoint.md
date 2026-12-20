Issue-Source: trace-sweep-divergence
Issue-Trace: datasync-cancel-task-execution-arn-length-limit
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datasync-cancel-task-execution-arn-length-limit datasync-delete-agent-arn-length-limit
Issue-Shape-Id: com.amazonaws.datasync#FmrsService
Issue-Key: datasync|CancelTaskExecution|4xx->4xx|$.errorCode
Issue-Key: datasync|CancelTaskExecution|4xx->4xx|$.message
Issue-Key: datasync|CancelTaskExecution|4xx->4xx|$.__type
Issue-Key: datasync|DeleteAgent|4xx->4xx|$.errorCode
Issue-Key: datasync|DeleteAgent|4xx->4xx|$.message
Issue-Key: datasync|DeleteAgent|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.datasync#FmrsService
Issue-Trace-Services: com.amazonaws.datasync#FmrsService
Issue-Commit: 8628b5353ec2d7614ee19799ddf4446edcda75b8

# DataSync never validates ARN region against the endpoint region: CancelTaskExecution and DeleteAgent answer NotFound or a length ValidationException (4 causes)

> _Note: this issue was identified against the code base at commit `8628b5353ec2d7614ee19799ddf4446edcda75b8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelTaskExecution

## Description
The emulator has no ARN-region validation step on DataSync operations that take a resource ARN. AWS rejects an ARN whose region segment is not the region the endpoint serves BEFORE it validates the member's length constraint and BEFORE it looks the resource up in state; the emulator does neither, so it answers either a resource-not-found error (when the ARN is short enough to pass the @length constraint) or a generic length ValidationException (when the bogus region pushes the ARN past 128 characters). This issue bundles 4 causes, all one root cause expressed on two operations and on both sides of the length boundary; all 4 must be closed.

Cause 1 of 4 — CancelTaskExecution, ARN with a wrong region that still fits in 128 characters (fixture datasync-cancel-task-execution-arn-length-limit, step task#1).
AWS: Smithy: CancelTaskExecution.TaskExecutionArn is @required, @length min 0 max 128, @pattern ^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):datasync:[a-z\-0-9]+:[0-9]{12}:task/task-[0-9a-f]{17}/execution/exec-[0-9a-f]{17}$; the only modeled client error is InvalidRequestException (HTTP 400). The recorded response is HTTP 400 with __type 'InvalidRequestException', member errorCode 'InvalidParameter' and message "Invalid parameter: ARN region (<region>) must match service endpoint region." The fixed text of that message is "Invalid parameter: ARN region (" ... ") must match service endpoint region."; the single variable part is the region segment copied verbatim out of the ARN in the request. Note the region segment here satisfies the modeled pattern's [a-z\-0-9]+ character class — it is a syntactically legal region that is simply not this endpoint's region.
Emulator: HTTP 400 but errorCode 'SyncTaskNotFound' and message "Task execution <execution-id> is not found." — the handler skipped straight to a state lookup keyed on the execution id and reported the miss.
Why: a client that builds an ARN for the wrong region (a copy-pasted ARN, a mis-set client region) is told the task execution does not exist. That is a different error class: NotFound reads as "the resource was deleted or never created" and is commonly treated as terminal/idempotent success by delete-and-cancel wrappers, whereas InvalidParameter tells the caller its request is malformed and must be rebuilt. Code that branches on errorCode takes the wrong branch and silently drops a cancel that never happened.
Fix: CancelTaskExecution's input validation, which must run an ARN-region check against the endpoint region before any state lookup.
Traces: datasync-cancel-task-execution-arn-length-limit#task#1.

Cause 2 of 4 — CancelTaskExecution, same wrong region one character longer so the whole ARN exceeds 128 characters (fixture datasync-cancel-task-execution-arn-length-limit, step task#2).
AWS: same model facts as Cause 1. The recorded response is again HTTP 400 with __type 'InvalidRequestException', errorCode 'InvalidParameter' and the SAME "Invalid parameter: ARN region (<region>) must match service endpoint region." message — i.e. AWS evaluates the ARN-region rule BEFORE the @length max 128 constraint, so an over-long ARN with a bad region still reports the region fault, not a length fault.
Emulator: HTTP 400 with __type 'ValidationException' (not InvalidRequestException), NO errorCode member at all, and the generic constraint message "1 validation error detected: Value '<arn>' at 'taskExecutionArn' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: both the error shape and the validation ORDER diverge. A client gets a wire error type the operation does not even model here, loses the errorCode member it switches on, and is told its ARN is too long when the real fault is the region — so the caller truncates or regenerates the ARN instead of fixing the region and the next attempt fails the same way.
Fix: the ordering in CancelTaskExecution's validation pipeline — the ARN-region check must precede member-length/pattern constraint validation — plus the error serializer so the emitted shape is InvalidRequestException carrying errorCode.
Traces: datasync-cancel-task-execution-arn-length-limit#task#2.

Cause 3 of 4 — DeleteAgent, ARN with a wrong region that still fits in 128 characters (fixture datasync-delete-agent-arn-length-limit, step task#1).
AWS: Smithy: DeleteAgent.AgentArn is @required, @length min 0 max 128, @pattern ^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):datasync:[a-z\-0-9]+:[0-9]{12}:agent/agent-[0-9a-z]{17}$; only modeled client error InvalidRequestException (400). Recorded: HTTP 400, __type 'InvalidRequestException', errorCode 'InvalidParameter', message "Invalid parameter: ARN region (<region>) must match service endpoint region." — same fixed text as Cause 1, variable part again the request ARN's region segment.
Emulator: HTTP 400 with errorCode 'AgentNotFound' and message "<agent-id> does not exist or has been deleted."
Why: identical to Cause 1 but on the delete path, where mistaking InvalidParameter for NotFound is worse: a teardown routine treats the bogus-region delete as already-done and leaves the real agent registered.
Fix: DeleteAgent's input validation — same missing ARN-region check.
Traces: datasync-delete-agent-arn-length-limit#task#1.

Cause 4 of 4 — DeleteAgent, wrong region long enough to push the ARN past 128 characters (fixture datasync-delete-agent-arn-length-limit, step task#2).
AWS: same model facts as Cause 3; recorded response is again __type 'InvalidRequestException' + errorCode 'InvalidParameter' + the ARN-region message, confirming the region rule outranks @length on this operation too.
Emulator: HTTP 400 with __type 'ValidationException', no errorCode member, and "1 validation error detected: Value '<arn>' at 'agentArn' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: same as Cause 2 — wrong error type, missing errorCode, and a message that blames the wrong member property, sending the caller to fix a length that is not the problem.
Fix: DeleteAgent validation ordering + the error serializer (InvalidRequestException with errorCode).
Traces: datasync-delete-agent-arn-length-limit#task#2.

Not covered by any open issue: the open DataSync issues concern task read state (20261029T180920Z-datasync-task-reads-never-settle-to-available-omit.md), CloudFormation resource types, a CreateLocationFsxLustre stub and the transfer/list surface; none of them touches ARN-region validation on CancelTaskExecution or DeleteAgent.

## Evidence
Fixture datasync-cancel-task-execution-arn-length-limit, step task#1 (CancelTaskExecution, expected 400 / actual 400):
  expected $.errorCode = 'InvalidParameter'; actual 'SyncTaskNotFound'
  expected $.message = 'Invalid parameter: ARN region (qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq) must match service endpoint region.'; actual 'Task execution exec-0fedcba98765432a1 is not found.'

Fixture datasync-cancel-task-execution-arn-length-limit, step task#2 (CancelTaskExecution, expected 400 / actual 400):
  expected $.__type = 'InvalidRequestException'; actual 'ValidationException'
  expected $.errorCode = 'InvalidParameter'; actual missing (None)
  expected $.message = 'Invalid parameter: ARN region (qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq) must match service endpoint region.'; actual "1 validation error detected: Value 'arn:aws:datasync:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq:000000000000:task/task-0123456789abcdef0/execution/exec-0fedcba98765432a1' at 'taskExecutionArn' failed to satisfy constraint: Member must have length less than or equal to 128"

Fixture datasync-delete-agent-arn-length-limit, step task#1 (DeleteAgent, expected 400 / actual 400):
  expected $.errorCode = 'InvalidParameter'; actual 'AgentNotFound'
  expected $.message = 'Invalid parameter: ARN region (qqqq...<68 q>) must match service endpoint region.'; actual 'agent-0a1b2c3d4e5f6a7b8 does not exist or has been deleted.'

Fixture datasync-delete-agent-arn-length-limit, step task#2 (DeleteAgent, expected 400 / actual 400):
  expected $.__type = 'InvalidRequestException'; actual 'ValidationException'
  expected $.errorCode = 'InvalidParameter'; actual missing (None)
  expected $.message = 'Invalid parameter: ARN region (qqqq...<69 q>) must match service endpoint region.'; actual "1 validation error detected: Value 'arn:aws:datasync:<69 q>:000000000000:agent/agent-0a1b2c3d4e5f6a7b8' at 'agentArn' failed to satisfy constraint: Member must have length less than or equal to 128"

Model grounding (services/service-com-amazonaws-datasync-fmrsservice/smithy-model/com-amazonaws-datasync-fmrsservice.json): CancelTaskExecution errors = [InternalException(500), InvalidRequestException(400)]; DeleteAgent errors = [InternalException(500), InvalidRequestException(400)]. ValidationException is not a modeled error of either operation. The region-vs-endpoint rule itself is recorded behavior only (not expressed in the model, which only constrains the region segment's character class).

The literal region strings, account id 000000000000, task/execution/agent ids above are this recording's values filling the message template; the requirement is the fixed text plus the region segment taken from the caller's own ARN.

## Steps to Reproduce
1. Boot the emulator and point a DataSync client at it.
2. Call CancelTaskExecution with TaskExecutionArn = arn:aws:datasync:<37-character bogus region>:000000000000:task/task-0123456789abcdef0/execution/exec-0fedcba98765432a1 (total length <= 128). Expect HTTP 400, __type InvalidRequestException, errorCode 'InvalidParameter', message 'Invalid parameter: ARN region (<that region>) must match service endpoint region.'; observe errorCode 'SyncTaskNotFound' and a 'is not found.' message instead.
3. Repeat step 2 with a 38-character bogus region so the ARN exceeds 128 characters. Expect the SAME InvalidRequestException/InvalidParameter ARN-region response; observe __type ValidationException, no errorCode, and a 'Member must have length less than or equal to 128' message.
4. Call DeleteAgent with AgentArn = arn:aws:datasync:<68-character bogus region>:000000000000:agent/agent-0a1b2c3d4e5f6a7b8. Expect InvalidRequestException/InvalidParameter ARN-region; observe errorCode 'AgentNotFound'.
5. Repeat step 4 with a 69-character bogus region (ARN > 128 characters). Expect the same ARN-region response; observe the length ValidationException.
6. Equivalent: replay fixtures datasync-cancel-task-execution-arn-length-limit (steps task#1, task#2) and datasync-delete-agent-arn-length-limit (steps task#1, task#2).
