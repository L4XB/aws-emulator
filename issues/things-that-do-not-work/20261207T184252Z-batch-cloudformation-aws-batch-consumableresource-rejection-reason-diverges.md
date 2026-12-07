Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__cloudformation.deploy-consumable-resource-rejects-negative-quantity
Issue-Key: batch__cloudformation.deploy-consumable-resource-rejects-negative-quantity|run#16|AssertionError|assert got == _REJECTED, f"CR reason {got!r}, expected {_REJECTED!r}"
Issue-Commit: c3452dc29dbaaa2d8fb39c95785f85b542049728

# batch/cloudformation: AWS::Batch::ConsumableResource rejection reason diverges — validation message names "Quantity" instead of "totalQuantity", and the handler reason omits the SDK service/status/request-id suffix

> _Note: this issue was identified against the code base at commit `c3452dc29dbaaa2d8fb39c95785f85b542049728`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConsumableResource

## Description
Creating an AWS::Batch::ConsumableResource with a negative TotalQuantity is correctly refused and correctly rolls the stack back (ROLLBACK_COMPLETE, CREATE_FAILED on the CR resource, HandlerErrorCode InvalidRequest), and nothing is listed by the resource's name. Only the text of the resource's CREATE_FAILED ResourceStatusReason diverges, in two independent ways. This issue carries 2 root causes; both must be closed before submitting.

Cause 1 of 2 — Batch's validation message names the wrong request member.
AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810): CreateConsumableResource input member is `totalQuantity` (target Long); the refusal is modeled as ClientException (errorKind client, httpError 400). Recorded behavior: for a negative value Batch answers HTTP 400 ClientException with message `Error executing request, Exception : totalQuantity cannot be a negative number., RequestId: <request id>`. Fixed text: `Error executing request, Exception : `, then the offending input member's name, then ` cannot be a negative number., RequestId: `; variable parts: the member name taken from the request shape (`totalQuantity` for CreateConsumableResource — note the sibling UpdateConsumableResource models the member as `quantity`, so the name is per-operation) and the per-request request id. The emulator instead produces `Error executing request, Exception : Quantity cannot be a negative number., RequestId: <id>` — the member token is `Quantity`, which is neither operation's modeled member name (wrong case and missing the `total` prefix). Hypothesis: a shared negative-quantity validator hard-codes one label rather than naming the member of the operation being validated.
Why: a client (or a CloudFormation consumer) that parses or asserts on the refusal reason to learn WHICH property it set wrongly is told about a property named `Quantity` that does not exist on the resource; template authors are pointed at the wrong property, and tests pinned to AWS's wording fail.
Fix: the CreateConsumableResource handler's input validation in the batch service crate — the negative-quantity check must name the member of the operation it is validating.
Traces: batch__cloudformation.deploy-consumable-resource-rejects-negative-quantity.

Cause 2 of 2 — the resource-handler failure reason omits the SDK error suffix.
AWS: recorded behavior only. The reason CloudFormation records for the failed resource is `Resource handler returned message: "<service message> (Service: Batch, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)`. The inner message therefore ends with two parenthesised groups: fixed text `(Service: `, the service's SDK id (`Batch`), `, Status Code: `, the HTTP status of the refusal (400, from the ClientException's httpError), `, Request ID: `, the request id, `) (SDK Attempt Count: `, the attempt count, `)`. The emulator's inner message stops after `RequestId: <id>` — the whole `(Service: Batch, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)` tail is absent. The outer wrapper, the RequestToken and HandlerErrorCode=InvalidRequest are all already correct.
Why: the status code and service that caused a stack rollback are carried only in this reason string. A client reading DescribeStackEvents to classify a rollback (did the call 4xx or 5xx? which service refused?) cannot, because the emulator's reason exposes neither the status nor the service; tooling that regex-matches AWS's reason format gets no match.
Why this is one issue with Cause 1: they land in the same string but in different components — Cause 1 is Batch's message text, Cause 2 is how the resource handler wraps whatever Batch said.
Fix: the AWS::Batch::ConsumableResource resource-handler error propagation in the CloudFormation emulator — when a downstream service call is refused, the handler message must append the SDK service/status/request-id/attempt-count suffix derived from that response before CloudFormation records it as ResourceStatusReason.
Traces: batch__cloudformation.deploy-consumable-resource-rejects-negative-quantity.

Not covered by any open issue: 20261204T204046Z-batch-a-consumable-resource-s-totalquantity-does-not.md concerns totalQuantity failing to gate job placement at runtime, not the wording or wrapping of the create-time refusal.

## Evidence
Check batch__cloudformation.deploy-consumable-resource-rejects-negative-quantity, assertion at check line 224:

  AssertionError: CR reason ('Error executing request, Exception : Quantity cannot be a negative number., RequestId: <id>', 'InvalidRequest'), expected ('Error executing request, Exception : totalQuantity cannot be a negative number., RequestId: <id> (Service: Batch, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest')

Expected (AWS, request ids / tokens / attempt counts masked by the check):
  inner message: Error executing request, Exception : totalQuantity cannot be a negative number., RequestId: <id> (Service: Batch, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)
  HandlerErrorCode: InvalidRequest
Actual (emulator):
  inner message: Error executing request, Exception : Quantity cannot be a negative number., RequestId: <id>
  HandlerErrorCode: InvalidRequest

Deltas:
  1. member token `Quantity` where AWS writes `totalQuantity` (the CreateConsumableResource input member per the Smithy model).
  2. missing tail ` (Service: Batch, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)`.
Everything else in the scenario matched: stack reached ROLLBACK_COMPLETE, exactly one CREATE_FAILED row for logical id CR, HandlerErrorCode InvalidRequest, and ListConsumableResources filtered by CONSUMABLE_RESOURCE_NAME returned nothing for the rejected name; the positive control (TotalQuantity 10) created and listed as (arn, REPLENISHABLE, 10).

## Steps to Reproduce
1. Deploy a CloudFormation stack whose only resource is AWS::Batch::ConsumableResource with Properties {ConsumableResourceName: <unique name>, ResourceType: REPLENISHABLE, TotalQuantity: -5}.
2. Poll DescribeStacks until a terminal status — it reaches ROLLBACK_COMPLETE, as AWS does.
3. Read DescribeStackEvents and take the single CREATE_FAILED row for logical id CR; parse its ResourceStatusReason with ^Resource handler returned message: "(?P<message>.*)" \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\)$.
4. Observe the inner message is `Error executing request, Exception : Quantity cannot be a negative number., RequestId: <id>`; AWS's is `Error executing request, Exception : totalQuantity cannot be a negative number., RequestId: <id> (Service: Batch, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)`.
5. Equivalently, call Batch CreateConsumableResource directly with consumableResourceName=<name>, resourceType=REPLENISHABLE, totalQuantity=-5 and read the ClientException message: it names `Quantity` rather than `totalQuantity`.
