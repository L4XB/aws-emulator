Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-attribute-refusal-precedence-in-both-key-orders
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-attribute-refusal-precedence-in-both-key-orders sqs-fifo-refusal-precedence-out-of-range-values sqs-queue-policy-statement-condition-and-principal-limits sqs-set-queue-attributes-multi-attribute-refusal-precedence sqs-set-queue-attributes-refusal-precedence-malformed-values sqs-set-queue-attributes-refusal-precedence-out-of-range-values sqs-set-queue-attributes-refusal-precedence-peel sqs-fifo-multi-attribute-refusal-precedence sqs-fifo-refusal-precedence-malformed-values sqs-set-queue-attributes-refusal-order-and-policy-principal-forms sqs-create-queue-multi-attribute-refusal-precedence sqs-create-queue-refusal-precedence-malformed-values sqs-create-queue-refusal-precedence-out-of-range-values sqs-queue-attribute-refusal-precedence
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.message
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.__type
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|CreateQueue|4xx->4xx|$.__type
Issue-Key: sqs|CreateQueue|4xx->4xx|$.message
Issue-Key: sqs|CreateQueue|4xx->4xx|$headers.x-amzn-query-error
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 18ac3eb46a6eba46fa6b85a2ee6aab5408a01585

# sqs: multi-fault attribute refusals name the wrong attribute and wrong error class (4 causes)

> _Note: this issue was identified against the code base at commit `18ac3eb46a6eba46fa6b85a2ee6aab5408a01585`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetQueueAttributes

## Description
Four independent root causes in how the emulator chooses WHICH fault to report when one CreateQueue/SetQueueAttributes request carries more than one faulty attribute. Each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json.

Related open issue 20261218T012245Z-sqs-queue-attribute-refusals-pick-the-wrong-fault.md describes the name-vs-value precedence for these same two operations, but in the OPPOSITE direction (there SetQueueAttributes must report the value fault and CreateQueue the name fault) and from different fixture steps; the replay reports no owner for the four clusters below, so none of their replay keys is carried by that issue and the steps here are not covered by it. Causes 2 and 3 below are the counter-direction cases that prove the emulator applies one fixed kind-precedence where AWS's choice varies with the attribute pair; they must be reconciled with that issue rather than fixed by flipping a global ordering.

--- Cause 1 of 4: SetQueueAttributes names Policy where AWS names DelaySeconds when several attribute values are invalid ---
AWS: Smithy: SetQueueAttributes.Attributes is a required QueueAttributeMap keyed by QueueAttributeName (enum: All, Policy, VisibilityTimeout, MaximumMessageSize, MessageRetentionPeriod, ..., DelaySeconds, ReceiveMessageWaitTimeSeconds, ...); InvalidAttributeValue is a client error, httpError 400, doc "A queue attribute value is invalid.". Recorded behavior for a request carrying SEVERAL attributes whose values are each invalid: 400 / __type com.amazonaws.sqs#InvalidAttributeValue / x-amzn-query-error "InvalidAttributeValue;Sender" / message "Invalid value for the parameter <AttributeName>." — fixed text "Invalid value for the parameter " and ".", the only variable part being the attribute name taken verbatim from the request key. Which attribute is named is decided by AWS's own evaluation order and NOT by the request's key order: this fixture submits the faulty keys in both orders and records the same attribute being named either way. Recorded: the scalar attribute (DelaySeconds in this fixture) is named ahead of Policy. Hypothesis: AWS evaluates the scalar/numeric attributes before it parses the Policy document.
Emulator: right status, right __type and right header, but names the Policy attribute instead — message "Invalid value for the parameter Policy." — i.e. it reports whichever attribute its own iteration reaches first rather than AWS's fixed order.
Why: the attribute name in the message is the only machine-readable indication of WHICH submitted value a client must fix. A caller told to fix Policy strips or rewrites a policy document that AWS would have accepted, re-submits, and is refused again on the attribute it was never told about — an unbounded remediation loop for a request with two faults.
Fix: the SetQueueAttributes handler's attribute validation — evaluate the submitted map in AWS's fixed attribute order (scalars before the Policy document), independent of map/iteration order, and report the first offender.
Traces: sqs-attribute-refusal-precedence-in-both-key-orders#task#12 (representative; 37 affected steps, also in sqs-fifo-refusal-precedence-out-of-range-values, sqs-queue-policy-statement-condition-and-principal-limits, sqs-set-queue-attributes-multi-attribute-refusal-precedence, sqs-set-queue-attributes-refusal-precedence-malformed-values, sqs-set-queue-attributes-refusal-precedence-out-of-range-values).

--- Cause 2 of 4: SetQueueAttributes reports a value fault where AWS reports the unknown attribute name ---
AWS: Smithy binds BOTH InvalidAttributeName (client error, httpError 400, doc "The specified attribute doesn't exist.") and InvalidAttributeValue (400) to SetQueueAttributes. Recorded behavior for this pairing of an unrecognised attribute key with a recognised attribute carrying an illegal value: the NAME fault wins — 400 / __type com.amazonaws.sqs#InvalidAttributeName / x-amzn-query-error "InvalidAttributeName;Sender" / message "Unknown Attribute <Name>." with fixed text "Unknown Attribute " and "." and the unrecognised key copied from the request.
Emulator: answers the VALUE fault — __type com.amazonaws.sqs#InvalidAttributeValue / x-amzn-query-error "InvalidAttributeValue;Sender" / "Invalid value for the parameter <AttributeName>." naming the recognised attribute (ReceiveMessageWaitTimeSeconds in this fixture).
Why: the __type and the query-error code are what an SDK or client branches on to decide whether to DROP an unsupported attribute key or CORRECT a value. Being handed the value class sends the caller to fix a value while the unrecognised key it must drop is never reported; with the opposite-direction step already filed in 20261218T012245Z-sqs-queue-attribute-refusals-pick-the-wrong-fault.md, no single global precedence can satisfy both, so the handler must select by attribute order rather than by fault kind.
Fix: the SetQueueAttributes handler's validation ordering — select the reported fault by the attribute's position in AWS's evaluation order, not by a fixed name-before-value or value-before-name rule.
Traces: sqs-attribute-refusal-precedence-in-both-key-orders#task#13 (23 affected steps, also in sqs-fifo-multi-attribute-refusal-precedence, sqs-fifo-refusal-precedence-malformed-values, sqs-set-queue-attributes-multi-attribute-refusal-precedence, sqs-set-queue-attributes-refusal-order-and-policy-principal-forms, sqs-set-queue-attributes-refusal-precedence-malformed-values, sqs-set-queue-attributes-refusal-precedence-out-of-range-values).

--- Cause 3 of 4: CreateQueue reports an unknown attribute name where AWS reports the invalid attribute value ---
AWS: the same two errors (InvalidAttributeName 400, InvalidAttributeValue 400) are bound to CreateQueue, whose Attributes member is the same QueueAttributeMap. Recorded behavior for a create carrying both an unrecognised attribute key and a recognised attribute with an illegal value: the VALUE fault wins — 400 / __type com.amazonaws.sqs#InvalidAttributeValue / x-amzn-query-error "InvalidAttributeValue;Sender" / "Invalid value for the parameter <AttributeName>." naming the recognised attribute (VisibilityTimeout in this fixture).
Emulator: answers the NAME fault — __type com.amazonaws.sqs#InvalidAttributeName / "InvalidAttributeName;Sender" / "Unknown Attribute <Name>." naming the unrecognised key.
Why: a queue that fails to create reports the wrong remediation class; the caller drops an attribute key and retries, only to be refused again for the value it was never told about. Combined with Cause 2 the emulator is wrong in BOTH directions on BOTH operations, so the precedence is not merely swapped between operations.
Fix: the CreateQueue handler's attribute validation ordering (or the shared validator both handlers call) — same ordering requirement as Cause 2.
Traces: sqs-create-queue-multi-attribute-refusal-precedence#task#3 (15 affected steps, also in sqs-create-queue-refusal-precedence-malformed-values, sqs-create-queue-refusal-precedence-out-of-range-values, sqs-queue-attribute-refusal-precedence, sqs-set-queue-attributes-refusal-order-and-policy-principal-forms).

--- Cause 4 of 4: CreateQueue names DelaySeconds where AWS names VisibilityTimeout among several invalid values ---
AWS: InvalidAttributeValue (400) is bound to CreateQueue; the refusal message template is the same "Invalid value for the parameter <AttributeName>.". Recorded behavior when a create carries several invalid scalar values: VisibilityTimeout is named ahead of DelaySeconds, matching the QueueAttributeName enum order (VisibilityTimeout precedes DelaySeconds), and again independent of the request's key order.
Emulator: names DelaySeconds — "Invalid value for the parameter DelaySeconds." — reporting a different offender than AWS for the same request.
Why: same client consequence as Cause 1 on the creation path: the caller fixes the attribute it was told about and is refused again on another, so a create with two bad values never converges and the error text cannot be used to drive automatic correction.
Fix: the CreateQueue handler's attribute validation — evaluate in AWS's fixed attribute order and report the first offender.
Traces: sqs-create-queue-refusal-precedence-malformed-values#task#3 (7 affected steps, also in sqs-create-queue-refusal-precedence-out-of-range-values, sqs-queue-attribute-refusal-precedence, sqs-set-queue-attributes-refusal-order-and-policy-principal-forms).

## Evidence
Wire corpus replay (simparity-wire-aws-v1): emulator_up true, bootstrap_signal false, 1006/1129 steps passed, 122 mismatched, score 89.1%. None of the four clusters below carries a stub_path or an owned_by, i.e. none is already filed.

Cause 1 — [mismatch] sqs-attribute-refusal-precedence-in-both-key-orders#task#12, SetQueueAttributes, status 400 -> 400, 37 affected steps:
  $.message: expected 'Invalid value for the parameter DelaySeconds.', got 'Invalid value for the parameter Policy.'

Cause 2 — [mismatch] sqs-attribute-refusal-precedence-in-both-key-orders#task#13, SetQueueAttributes, status 400 -> 400, 23 affected steps:
  $.__type: expected 'com.amazonaws.sqs#InvalidAttributeName', got 'com.amazonaws.sqs#InvalidAttributeValue'
  $.message: expected 'Unknown Attribute Bogus.', got 'Invalid value for the parameter ReceiveMessageWaitTimeSeconds.'
  $headers.x-amzn-query-error: expected 'InvalidAttributeName;Sender', got 'InvalidAttributeValue;Sender'

Cause 3 — [mismatch] sqs-create-queue-multi-attribute-refusal-precedence#task#3, CreateQueue, status 400 -> 400, 15 affected steps:
  $.__type: expected 'com.amazonaws.sqs#InvalidAttributeValue', got 'com.amazonaws.sqs#InvalidAttributeName'
  $.message: expected 'Invalid value for the parameter VisibilityTimeout.', got 'Unknown Attribute Zeta.'
  $headers.x-amzn-query-error: expected 'InvalidAttributeValue;Sender', got 'InvalidAttributeName;Sender'

Cause 4 — [mismatch] sqs-create-queue-refusal-precedence-malformed-values#task#3, CreateQueue, status 400 -> 400, 7 affected steps:
  $.message: expected 'Invalid value for the parameter VisibilityTimeout.', got 'Invalid value for the parameter DelaySeconds.'

The particular attribute names and the unrecognised keys ('Bogus', 'Zeta') are this corpus's values; the requirements are the status, the __type, the x-amzn-query-error code and the message templates 'Invalid value for the parameter <AttributeName>.' / 'Unknown Attribute <Name>.' with the request's own keys interpolated, and above all WHICH of the request's faulty attributes is selected.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1 — re-replay sqs-attribute-refusal-precedence-in-both-key-orders#task#12: SetQueueAttributes with an invalid Policy value AND an invalid DelaySeconds value, in either key order. Expect 400 / com.amazonaws.sqs#InvalidAttributeValue / x-amzn-query-error 'InvalidAttributeValue;Sender' / 'Invalid value for the parameter DelaySeconds.' (the scalar, not Policy).
4. Cause 2 — re-replay sqs-attribute-refusal-precedence-in-both-key-orders#task#13: SetQueueAttributes with an unrecognised attribute key plus an illegal ReceiveMessageWaitTimeSeconds value. Expect 400 / com.amazonaws.sqs#InvalidAttributeName / 'InvalidAttributeName;Sender' / 'Unknown Attribute <the unrecognised key>.'
5. Cause 3 — re-replay sqs-create-queue-multi-attribute-refusal-precedence#task#3: CreateQueue with an unrecognised attribute key plus an illegal VisibilityTimeout value. Expect 400 / com.amazonaws.sqs#InvalidAttributeValue / 'InvalidAttributeValue;Sender' / 'Invalid value for the parameter VisibilityTimeout.'
6. Cause 4 — re-replay sqs-create-queue-refusal-precedence-malformed-values#task#3: CreateQueue with several invalid scalar attribute values including VisibilityTimeout and DelaySeconds, in either key order. Expect 'Invalid value for the parameter VisibilityTimeout.'
7. Re-replay the full corpus to confirm the 82 steps clustered under these four keys pass.
