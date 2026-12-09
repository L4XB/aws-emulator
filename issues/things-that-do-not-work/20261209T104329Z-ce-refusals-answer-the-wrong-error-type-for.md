Issue-Source: trace-sweep-divergence
Issue-Trace: anomaly-monitor-user-tag-limit
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: anomaly-monitor-user-tag-limit cost-explorer-delete-anomaly-monitor-malformed-reference-refusals cost-explorer-update-anomaly-monitor-reference-refusals cost-explorer-delete-anomaly-subscription-malformed-reference-refusals cost-explorer-update-anomaly-subscription-refusals cost-explorer-list-tags-for-resource-arn-refusals cost-explorer-get-anomaly-monitors-request-validation-refusals
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|TagResource|4xx->4xx|$.__type
Issue-Key: ce|TagResource|4xx->4xx|$.message
Issue-Key: ce|DeleteAnomalyMonitor|4xx->4xx|$.__type
Issue-Key: ce|DeleteAnomalyMonitor|4xx->4xx|$.message
Issue-Key: ce|UpdateAnomalyMonitor|4xx->4xx|$.__type
Issue-Key: ce|UpdateAnomalyMonitor|4xx->4xx|$.message
Issue-Key: ce|DeleteAnomalySubscription|4xx->4xx|$.__type
Issue-Key: ce|DeleteAnomalySubscription|4xx->4xx|$.message
Issue-Key: ce|UpdateAnomalySubscription|4xx->4xx|$.__type
Issue-Key: ce|UpdateAnomalySubscription|4xx->4xx|$.message
Issue-Key: ce|ListTagsForResource|4xx->4xx|$.__type
Issue-Key: ce|ListTagsForResource|4xx->4xx|$.message
Issue-Key: ce|GetAnomalyMonitors|4xx->4xx|$.Message
Issue-Key: ce|GetAnomalyMonitors|4xx->4xx|$.__type
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# ce refusals answer the wrong error type for malformed identifiers, tag limits and bad scalars

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Across seven refusal paths the emulator answers a different error type (the awsJson1_1 __type) than AWS, with its own message. In the identifier cases the emulator goes straight to a state lookup and reports the resource missing, where AWS rejects the identifier's shape first; in the tag-limit case it raises the modeled TooManyTagsException where AWS refuses at validation; and in the scalar-coercion case it raises a validation error where AWS raises a serialization error (and uses a different JSON key for the message). The status is 400 in all of them; the error code — the thing clients branch on — is wrong. This issue bundles 7 causes.

Cause 1 of 7: TagResource with more user tags than a resource may carry.
AWS: recorded behavior only for the chosen error (Smithy: TagResource models errors LimitExceededException, ResourceNotFoundException and TooManyTagsException, and TooManyTagsException's doc is "Can occur if you specify a number of tags for a resource greater than the maximum 50 user tags per resource"; ResourceTagList is @length(0, 200)). The recording shows 400 with __type "ValidationException" and message "The request exceeds the maximum number of tags allowed per resource." — entirely fixed text, no value from the request or state.
Emulator: 400 with __type "TooManyTagsException" and message "You can assign a maximum of 50 user-tags to one resource".
Why: a client that catches ValidationException for a rejected tag batch sees an unexpected TooManyTagsException instead, and SDK error-type dispatch takes the wrong branch.
Fix: TagResource's handler/validation in the ce crate — the per-resource user-tag ceiling must be enforced as the validation refusal AWS returns, with AWS's fixed sentence.
Traces: anomaly-monitor-user-tag-limit#task#5 (same cluster: task#8).

Cause 2 of 7: DeleteAnomalyMonitor with a MonitorArn that is not a monitor ARN.
AWS: recorded behavior only (Smithy: MonitorArn targets GenericString with @pattern "^[\\S\\s]*$", so the model imposes no ARN shape; the modeled UnknownMonitorException is @httpError(404)). 400 with __type "ValidationException" and message "Invalid MonitorArn specified" — fixed text, no variable part.
Emulator: 400 with __type "UnknownMonitorException" and message "No monitor present with resourceId: <id parsed from the request>".
Why: AWS distinguishes "this is not a MonitorArn" from "no such monitor"; the emulator collapses them, so a client cannot tell a malformed argument from a missing resource, and retry/branch logic keyed on the error type misfires. The emulator also answers 400 for its own UnknownMonitorException, which the model declares @httpError(404).
Fix: DeleteAnomalyMonitor's handler — validate the MonitorArn's shape before the state lookup and refuse with AWS's validation error.
Traces: cost-explorer-delete-anomaly-monitor-malformed-reference-refusals#task#1.

Cause 3 of 7: UpdateAnomalyMonitor with a MonitorArn that is not a monitor ARN — same divergence as cause 2.
AWS: 400 __type "ValidationException", message "Invalid MonitorArn specified".
Emulator: 400 __type "UnknownMonitorException", message "No monitor present with resourceId: <id>".
Why: same as cause 2.
Fix: UpdateAnomalyMonitor's handler.
Traces: cost-explorer-update-anomaly-monitor-reference-refusals#task#1.

Cause 4 of 7: DeleteAnomalySubscription with a SubscriptionArn that is not a subscription ARN.
AWS: recorded behavior only (Smithy: SubscriptionArn targets GenericString @pattern "^[\\S\\s]*$"; UnknownSubscriptionException is modeled @httpError(404)). 400 __type "ValidationException", message "Invalid SubscriptionArn specified" — fixed text.
Emulator: 400 __type "UnknownSubscriptionException", message "No anomaly subscription present with resourceId: <id>".
Why: same as cause 2.
Fix: DeleteAnomalySubscription's handler.
Traces: cost-explorer-delete-anomaly-subscription-malformed-reference-refusals#task#1.

Cause 5 of 7: UpdateAnomalySubscription with a malformed subscription/monitor reference.
AWS: recorded behavior only. 400 __type "ValidationException", message "Invalid SubscriptionArn or MonitorArn specified" — fixed text covering both members.
Emulator: 400 __type "UnknownSubscriptionException", message "No anomaly subscription present with resourceId: <id>".
Why: same as cause 2.
Fix: UpdateAnomalySubscription's handler.
Traces: cost-explorer-update-anomaly-subscription-refusals#task#2.

Cause 6 of 7: ListTagsForResource with an ARN belonging to another service.
AWS: recorded behavior only for the error shape (Smithy: ResourceArn targets Arn, @length(20, 2048), @pattern "^arn:aws[-a-z0-9]*:[a-z0-9]+:[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+$"; the modeled ResourceNotFoundException is @httpError(404)). 400 __type "ValidationException", message "1 validation error detected: Value '<arn>' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[-a-z0-9]*:(ce):[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+" — fixed template and pattern literal, with the rejected ARN and member path from the request.
Emulator: 400 __type "ResourceNotFoundException", message "Resource not found".
Why: AWS refuses a non-ce ARN as a malformed argument, never as a missing resource; a client that treats ResourceNotFoundException as "the tag set is empty / the resource was deleted" silently mis-handles a programming error.
Fix: ListTagsForResource's validation — apply the ce-scoped ARN pattern before any lookup.
Traces: cost-explorer-list-tags-for-resource-arn-refusals#task#2.

Cause 7 of 7: GetAnomalyMonitors with a JSON string where MaxResults is an integer.
AWS: recorded behavior only for the error shape (Smithy: MaxResults targets PageSize, an integer; protocol awsJson1_1). 400 with __type "SerializationException" and the message carried under the JSON key "Message" with value "STRING_VALUE can not be converted to an Integer" — fixed text; the "STRING_VALUE" token is part of AWS's fixed wording for this coercion failure, not the request's value.
Emulator: 400 with __type "ValidationException" and the message under the key "message" with value "expected number, got string".
Why: a body that cannot be deserialized is a protocol-level failure AWS reports as SerializationException with a capital-M "Message" member; a client keying on the error type or reading $.Message gets nothing and cannot distinguish a malformed payload from a semantically invalid one.
Fix: the ce crate's awsJson1_1 request deserializer — scalar coercion failures must surface as the serialization error with AWS's member name and wording, before constraint validation runs.
Traces: cost-explorer-get-anomaly-monitors-request-validation-refusals#task#2.

## Evidence
Cause 1 — expected $.__type "ValidationException" / $.message "The request exceeds the maximum number of tags allowed per resource."; actual "TooManyTagsException" / "You can assign a maximum of 50 user-tags to one resource". Status 400 both.
Cause 2 — expected "ValidationException" / "Invalid MonitorArn specified"; actual "UnknownMonitorException" / "No monitor present with resourceId: 9b8a7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d".
Cause 3 — same expected pair; actual the same UnknownMonitorException message.
Cause 4 — expected "ValidationException" / "Invalid SubscriptionArn specified"; actual "UnknownSubscriptionException" / "No anomaly subscription present with resourceId: 5d0c1f2e-7a3b-4c6d-9e8f-0a1b2c3d4e5f".
Cause 5 — expected "ValidationException" / "Invalid SubscriptionArn or MonitorArn specified"; actual "UnknownSubscriptionException" / "No anomaly subscription present with resourceId: d4b2e8f1-6a3c-4e97-b051-8c2f7a9e1d36".
Cause 6 — expected "ValidationException" / "1 validation error detected: Value 'arn:aws:sqs:us-west-2:000000000000:...' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[-a-z0-9]*:(ce):[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+"; actual "ResourceNotFoundException" / "Resource not found".
Cause 7 — expected $.__type "SerializationException" and $.Message "STRING_VALUE can not be converted to an Integer"; actual $.__type "ValidationException" and $.Message "expected number, got string".
(The uuids and ARNs above are the recorded runs' generated values and fill the message templates' value slots; the error type, status and fixed wording are the requirement.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture anomaly-monitor-user-tag-limit step task#5 (TagResource on an anomaly monitor with a tag batch above the per-resource user-tag ceiling) and compare $.__type and $.message.
3. Replay cost-explorer-delete-anomaly-monitor-malformed-reference-refusals#task#1 and the other identifier fixtures in trace_ids: each answers the service's Unknown*/ResourceNotFound exception instead of AWS's ValidationException.
4. Replay cost-explorer-get-anomaly-monitors-request-validation-refusals#task#2 (GetAnomalyMonitors with MaxResults sent as a JSON string) and compare $.__type and $.Message.
