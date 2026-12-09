Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.send-message-given-the-queue-arn-as-queue-url-rejected sqs.receive-message-given-the-queue-arn-rejected-without-hiding-a-message sqs.queue-url-with-an-extra-path-segment-rejected sqs.add-permission-account-arn-instead-of-account-id-rejected sqs.add-permission-ip-address-as-principal-rejected sqs.add-permission-stores-a-label-outside-the-documented-form-verbatim sqs.queue-policy-source-ip-condition-deny-rejects-send-outside-the-range sqs.trace-header-typed-other-than-string-is-digested-but-not-delivered sqs.empty-binary-trace-header-rejected
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.send-message-given-the-queue-arn-as-queue-url-rejected|run#10|AssertionError|assert got == want, f"SendMessage with the queue ARN as QueueUrl: expected {want!r}, got {got!r}"
Issue-Key: sqs.receive-message-given-the-queue-arn-rejected-without-hiding-a-message|run#10|AssertionError|assert got == want, f"ReceiveMessage with the queue ARN: expected {want!r}, got {got!r}"
Issue-Key: sqs.queue-url-with-an-extra-path-segment-rejected|run#8|AssertionError|assert got == exact, f"the URL with an extra segment was answered {got!r}"
Issue-Key: sqs.add-permission-account-arn-instead-of-account-id-rejected|run#7|AssertionError|assert got == ("InvalidParameterValue", want), (
Issue-Key: sqs.add-permission-ip-address-as-principal-rejected|run#8|AssertionError|assert got == ("InvalidParameterValue", want), (
Issue-Key: sqs|AddPermission|InvalidParameterValue
Issue-Key: sqs|SendMessage|AccessDenied
Issue-Key: sqs|SendMessage|InvalidParameterValue
Issue-Key: sqs.empty-binary-trace-header-rejected|run#6|AssertionError|assert (code, message) == ("InvalidParameterValue", _REFUSAL), (
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# sqs: 6 causes in queue-URL addressing, AddPermission, queue-policy IP conditions and AWSTraceHeader typing

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage

## Description
Six net-new root causes in the SQS addressing, permission and system-attribute surface, each grounded in failing behavioral checks of the `sqs` suite. They are independent and each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json.

--- Cause 1 of 6: the two QueueUrl refusal classes are inverted — an ARN gets NonExistentQueue and a well-formed URL with an extra path segment gets InvalidAddress ---
AWS: Smithy models both refusals distinctly: InvalidAddress ("The specified ID is invalid") is httpError 404 with awsQueryError code InvalidAddress, and QueueDoesNotExist is httpError 400 with awsQueryError code AWS.SimpleQueueService.NonExistentQueue ("Ensure that the QueueUrl is correct and that the queue has not been deleted"); both are bound to SendMessage and ReceiveMessage. Recorded behavior splits them by WHAT was supplied: a value that is not a queue address at all (a queue ARN passed as QueueUrl) is InvalidAddress with message "The address <the value supplied> is not valid for this endpoint." — fixed text "The address " / " is not valid for this endpoint.", with the variable part being the caller's own QueueUrl value; whereas a properly-shaped address that simply names no queue (a real queue URL, or an "<account>/<name>" path, with one extra path segment appended) is AWS.SimpleQueueService.NonExistentQueue with the entirely fixed message "The specified queue does not exist." Nothing is enqueued either way, and the same URL with only a trailing slash still sends.
Emulator: answers the opposite class in both directions. QueueUrl = the queue ARN -> ('AWS.SimpleQueueService.NonExistentQueue', 'The specified queue does not exist.') on both SendMessage and ReceiveMessage. QueueUrl = a valid queue URL plus "/inbound" -> ('InvalidAddress', 'The address https://<host>:<port>/ is not valid for this endpoint.'), and the address it names is the bare endpoint root rather than the address the caller supplied.
Why: the two codes carry different HTTP statuses (404 vs 400) and different client retry/classification semantics. A caller that mistakenly passes an ARN is told the queue does not exist and goes looking for a deleted queue, while a caller that mis-joins a path gets a 404 addressing error for a queue that genuinely is not there — and the InvalidAddress message does not even echo the offending address, so the operator cannot see what was rejected.
Fix: the QueueUrl resolution/parsing component shared by the data-plane handlers — it must classify a non-address value (ARN, or anything that is not a queue URL/relative path) as InvalidAddress carrying the supplied value verbatim, and a well-formed but unresolvable address as QueueDoesNotExist.
Traces: sqs.send-message-given-the-queue-arn-as-queue-url-rejected, sqs.receive-message-given-the-queue-arn-rejected-without-hiding-a-message, sqs.queue-url-with-an-extra-path-segment-rejected.

--- Cause 2 of 6: AddPermission's non-account-principal refusal names the wrong parameter and the wrong reason (and drops the value) ---
AWS: Smithy: AddPermission input members QueueUrl, Label, AWSAccountIds (list, required) and Actions (list, required). Recorded refusal when AWSAccountIds holds anything that is not a bare 12-digit account number (an account root ARN, an IP address) is 400 InvalidParameterValue with message "Value [<the supplied principal>] for parameter PrincipalId is invalid. Reason: Unable to verify." — fixed text "Value [", "] for parameter PrincipalId is invalid. Reason: Unable to verify.", with the single variable part being the rejected principal copied from the request, in square brackets. The parameter named in the message is PrincipalId (not the input member AWSAccountId), the reason is "Unable to verify.", and the refused call writes/changes no Policy attribute.
Emulator: answers InvalidParameterValue but with its own text: for an IP address, "Value 198.51.100.7 for parameter AWSAccountId is invalid. Reason: Amazon SQS AddPermission does not support adding a non-account principal."; for an account root ARN, "Value for parameter AWSAccountId is invalid. Reason: Amazon SQS AddPermission does not support adding a non-account principal." — i.e. the wrong parameter name, the wrong reason sentence, no square brackets, and in the ARN case the rejected value is omitted from the message entirely.
Why: the parameter name is what a caller or an SDK-level validator keys on to attribute the fault to a field; naming AWSAccountId instead of PrincipalId points at the wrong input, and the dropped value in the ARN case leaves an operator with no idea which principal was refused.
Fix: the AddPermission handler's AWSAccountIds validation and its error formatter — emit the PrincipalId/"Unable to verify." template with the rejected principal always interpolated in brackets.
Traces: sqs.add-permission-account-arn-instead-of-account-id-rejected, sqs.add-permission-ip-address-as-principal-rejected.

--- Cause 3 of 6: AddPermission over-validates Label, refusing labels AWS stores verbatim ---
AWS: Smithy: AddPermission.Label is a required plain String member with NO length or pattern constraint in the model. Recorded behavior: a label holding periods and a label 81 characters long are both accepted and stored unchanged as the generated statement's Sid, and RemovePermission by that exact label removes the statement again. The documented alphanumeric/hyphen/underscore "1 to 80" form is guidance, not an enforced constraint.
Emulator: refuses such a label with 400 InvalidParameterValue, "Value <label> for parameter Label is invalid. Reason: Label can only include alphanumeric characters, hyphens, or underscores. 1 to 80 in length", so the grant is never written and the check dies on the first AddPermission.
Why: a caller whose label comes from an existing naming convention (dotted names, or names at the 81-character boundary) can grant on AWS and cannot here; the policy statement that AWS would hold under that Sid never exists, and RemovePermission by that label has nothing to remove.
Fix: the AddPermission handler's Label validation — drop the charset/length rejection and store the label verbatim as the statement Sid (RemovePermission must match it byte-for-byte).
Traces: sqs.add-permission-stores-a-label-outside-the-documented-form-verbatim.

--- Cause 4 of 6: a queue policy's aws:SourceIp condition is not evaluated — an IpAddress-scoped Deny denies a caller outside the range ---
AWS: recorded behavior only (the condition language is not in the Smithy model; reference: the SQS developer guide's custom access-policy examples). A queue Policy set through SetQueueAttributes whose single Deny statement is conditioned on {"IpAddress": {"aws:SourceIp": "198.51.100.0/24"}} must NOT apply to a caller whose source address is outside that range: SendMessage succeeds and the body is delivered. The twin queue, whose Deny is conditioned on {"NotIpAddress": {"aws:SourceIp": "198.51.100.0/24"}}, must refuse the same caller with AccessDenied and the message "User: <caller ARN from sts:GetCallerIdentity> is not authorized to perform: sqs:sendmessage on resource: <queue ARN> with an explicit deny in a resource-based policy" — fixed text with the caller identity and queue ARN as its only variable parts.
Emulator: refuses the IpAddress-scoped (control) queue too: SendMessage raises AccessDenied "User: arn:aws:iam::<account>:user/emulator is not authorized to perform: sqs:sendmessage on resource: <control queue ARN> with an explicit deny in a resource-based policy". The Deny matches regardless of the aws:SourceIp condition, so the condition block is being ignored and every conditioned Deny behaves as an unconditional one.
Why: resource-policy conditions are the whole point of an IP-scoped queue policy. A client or test suite that uploads an IP-scoped Deny to fence off one network finds every caller denied, and a policy intended to allow-by-default is turned into a total outage; conversely nothing in the emulator can distinguish an in-range from an out-of-range caller.
Fix: the queue-policy authorization evaluator (the resource-policy condition engine used by the data-plane handlers) — it must evaluate IpAddress/NotIpAddress on aws:SourceIp against the request's source address and only apply the statement when the condition matches.
Traces: sqs.queue-policy-source-ip-condition-deny-rejects-send-outside-the-range.

--- Cause 5 of 6: an AWSTraceHeader declared with a non-String DataType and a non-empty value is refused, where AWS accepts and digests it ---
AWS: Smithy: SendMessage.MessageSystemAttributes -> MessageBodySystemAttributeMap keyed by MessageSystemAttributeNameForSends (only value AWSTraceHeader) with value shape MessageSystemAttributeValue, whose required DataType documents the three logical types String, Number and Binary; the output carries MD5OfMessageSystemAttributes. Recorded behavior: an AWSTraceHeader declared Binary (with a BinaryValue) or Number (with a numeric StringValue) is ACCEPTED — the send answers 200, the attribute is folded into MD5OfMessageSystemAttributes — and only the String-typed header is surfaced as a trace header on receipt. Rejection is reserved for an actually absent/empty value.
Emulator: refuses the send outright with 400 InvalidParameterValue "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'." even though a present, non-empty value of a legitimately declared type was supplied, so nothing is enqueued and the digest can never be compared.
Why: a producer that stamps a trace header in a non-String type (or an SDK/agent that does) has its message rejected rather than accepted-and-ignored, so a send that works on AWS fails here; the digest contract for MD5OfMessageSystemAttributes is unobservable.
Fix: the SendMessage handler's MessageSystemAttributes validation — accept a non-empty value for any declared DataType, include it in MD5OfMessageSystemAttributes, and only treat the String-typed header as the delivered trace header. Related but distinct: open issue 20261209T122034Z-sqs-reports-the-wrong-validation-message-for-a.md covers the WRONG MESSAGE for a Number-typed header whose value cannot cast to a number; it does not cover refusing a well-formed non-String-typed header, which is this cause.
Traces: sqs.trace-header-typed-other-than-string-is-digested-but-not-delivered.

--- Cause 6 of 6: the empty-system-attribute refusal always names type 'String' instead of the declared DataType ---
AWS: Smithy: MessageSystemAttributeValue.DataType is required and documents String, Number and Binary; the shape doc states "Name, type, value and the message body must not be empty or null". Recorded refusal for an AWSTraceHeader declared Binary with an EMPTY BinaryValue is 400 InvalidParameterValue, "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'Binary'." — fixed text "Message system attribute '", "' must contain a non-empty value of type '", "'.", with TWO variable parts taken from the request: the system-attribute name and the DECLARED DataType. The same header with one byte of value is accepted and delivered.
Emulator: returns the right status and code but hard-codes the type: "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'." for a Binary-declared attribute.
Why: the message is the only thing telling the caller which typed member it left empty — being told to fill a String value for an attribute it declared Binary sends it to the wrong member, and a retry with the same (Binary) shape loops.
Fix: the same MessageSystemAttributes validation as Cause 5 — interpolate the entry's declared DataType into the non-empty-value message rather than the literal 'String'. (Same validator as the related open issue 20261209T122034Z; that issue's fix addresses the number-cast class, not the declared-type interpolation on the empty-value class.)
Traces: sqs.empty-binary-trace-header-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): 1869/2071 passed; service heading `### sqs`. None of the nine checks below is marked ALREADY FILED or OWNED.

Cause 1 — inverted addressing classes:
  [mismatch] sqs.send-message-given-the-queue-arn-as-queue-url-rejected
    expected ('InvalidAddress', 'The address arn:aws:sqs:<region>:<account>:<queue-name> is not valid for this endpoint.')
    got      ('AWS.SimpleQueueService.NonExistentQueue', 'The specified queue does not exist.')
  [mismatch] sqs.receive-message-given-the-queue-arn-rejected-without-hiding-a-message — identical divergence on ReceiveMessage.
  [mismatch] sqs.queue-url-with-an-extra-path-segment-rejected
    expected ('AWS.SimpleQueueService.NonExistentQueue', 'The specified queue does not exist.') for QueueUrl=<queue url>+"/inbound" and for QueueUrl="<account>/<name>/inbound"
    got      ('InvalidAddress', 'The address https://127.0.0.1:41961/ is not valid for this endpoint.') — note the address named is the endpoint root, not the supplied QueueUrl (the host:port is this run's and is not part of the requirement).

Cause 2 — AddPermission principal refusal:
  [mismatch] sqs.add-permission-account-arn-instead-of-account-id-rejected
    expected ('InvalidParameterValue', 'Value [arn:aws:iam::<account>:root] for parameter PrincipalId is invalid. Reason: Unable to verify.')
    got      ('InvalidParameterValue', 'Value for parameter AWSAccountId is invalid. Reason: Amazon SQS AddPermission does not support adding a non-account principal.')
  [mismatch] sqs.add-permission-ip-address-as-principal-rejected
    expected ('InvalidParameterValue', 'Value [198.51.100.7] for parameter PrincipalId is invalid. Reason: Unable to verify.')
    got      ('InvalidParameterValue', 'Value 198.51.100.7 for parameter AWSAccountId is invalid. Reason: Amazon SQS AddPermission does not support adding a non-account principal.')

Cause 3 — Label over-validation:
  [error] sqs.add-permission-stores-a-label-outside-the-documented-form-verbatim
    botocore ClientError (InvalidParameterValue) calling AddPermission: "Value Perm.with.dots for parameter Label is invalid. Reason: Label can only include alphanumeric characters, hyphens, or underscores. 1 to 80 in length"
    required: both the dotted label and an 81-character label accepted, each stored verbatim as the statement Sid, and removable by that exact label.

Cause 4 — aws:SourceIp condition ignored:
  [error] sqs.queue-policy-source-ip-condition-deny-rejects-send-outside-the-range
    botocore ClientError (AccessDenied) calling SendMessage on the CONTROL queue (whose Deny is conditioned on IpAddress aws:SourceIp 198.51.100.0/24, a range the caller is NOT in): "User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sqs:sendmessage on resource: arn:aws:sqs:us-west-2:000000000000:sim2real-ipctl-<id> with an explicit deny in a resource-based policy"
    required: that send succeeds and is delivered; only the NotIpAddress-conditioned twin refuses with AccessDenied.

Causes 5 and 6 — AWSTraceHeader typing:
  [error] sqs.trace-header-typed-other-than-string-is-digested-but-not-delivered
    botocore ClientError (InvalidParameterValue) calling SendMessage: "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'." for a header declared Binary/Number with a NON-empty value.
    required: 200, the attribute folded into MD5OfMessageSystemAttributes, only the String-typed header surfaced as a trace header on receipt.
  [mismatch] sqs.empty-binary-trace-header-rejected
    expected ('InvalidParameterValue', "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'Binary'.")
    got      ('InvalidParameterValue', "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'String'.")

The queue names, account id, region, host:port and principal values quoted are this run's; the requirements are the status, code and message templates with the request's own values interpolated.

## Steps to Reproduce
1. git clone the repo and let the behavioral suite build and boot the emulator.
2. Replay the behavioral suite (simparity-behavioral-aws-v1) and look at the `### sqs` section.
3. Cause 1 — re-replay sqs.send-message-given-the-queue-arn-as-queue-url-rejected and sqs.receive-message-given-the-queue-arn-rejected-without-hiding-a-message: pass the queue's ARN as QueueUrl; expect 404 InvalidAddress "The address <that ARN> is not valid for this endpoint." Then re-replay sqs.queue-url-with-an-extra-path-segment-rejected: pass <queue url>/inbound and "<account>/<name>/inbound"; expect 400 AWS.SimpleQueueService.NonExistentQueue "The specified queue does not exist.", while <queue url>/ still sends and the queue ends at depth 0.
4. Cause 2 — re-replay the two AddPermission principal checks: AddPermission with AWSAccountIds=["arn:aws:iam::<account>:root"], then with AWSAccountIds=["198.51.100.7"]. Each must answer InvalidParameterValue "Value [<the supplied principal>] for parameter PrincipalId is invalid. Reason: Unable to verify." and leave the queue's Policy attribute unchanged; the same grant to the bare account number must then succeed.
5. Cause 3 — re-replay sqs.add-permission-stores-a-label-outside-the-documented-form-verbatim: AddPermission with Label="Perm.with.dots" and with an 81-character label. Both must be accepted and read back as the statements' Sids verbatim, and RemovePermission by each exact label must remove them.
6. Cause 4 — re-replay sqs.queue-policy-source-ip-condition-deny-rejects-send-outside-the-range: SetQueueAttributes a Policy whose only statement is Deny sqs:SendMessage with Condition {"IpAddress": {"aws:SourceIp": "198.51.100.0/24"}} and send from outside that range — the send must SUCCEED and be receivable. The twin policy using NotIpAddress must refuse with AccessDenied and the explicit-deny message naming the sts:GetCallerIdentity ARN and the queue ARN.
7. Causes 5 and 6 — re-replay sqs.trace-header-typed-other-than-string-is-digested-but-not-delivered and sqs.empty-binary-trace-header-rejected: SendMessage with MessageSystemAttributes {"AWSTraceHeader": {DataType: "Binary", BinaryValue: <the header bytes>}} and with DataType "Number"/StringValue "1024" must be accepted (200, attribute in MD5OfMessageSystemAttributes, not surfaced as a trace header on receipt); with DataType "Binary" and an EMPTY BinaryValue it must be refused with "Message system attribute 'AWSTraceHeader' must contain a non-empty value of type 'Binary'." (declared type interpolated), while the String-typed empty case keeps naming 'String'.
