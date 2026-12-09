Issue-Source: trace-sweep-divergence
Issue-Trace: emr-add-tags-cluster-id-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-add-tags-cluster-id-length-bound emr-describe-persistent-app-ui-id-length-limit emr-list-instances-state-filter-enum emr-list-notebook-executions-editor-id-length-limit elasticmapreduce-over-bound-inputs-meet-resource-checks-first
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|AddTags|4xx->4xx|$.message
Issue-Key: elasticmapreduce|AddTags|4xx->4xx|$.ErrorCode
Issue-Key: elasticmapreduce|AddTags|4xx->4xx|$.Message
Issue-Key: elasticmapreduce|AddTags|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|DescribePersistentAppUI|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|DescribePersistentAppUI|4xx->4xx|$.message
Issue-Key: elasticmapreduce|ListInstances|4xx->4xx|$.message
Issue-Key: elasticmapreduce|ListNotebookExecutions|4xx->4xx|$.message
Issue-Key: elasticmapreduce|ListInstances|4xx->4xx|$.ErrorCode
Issue-Key: elasticmapreduce|ListInstances|4xx->4xx|$.Message
Issue-Key: elasticmapreduce|PutAutoScalingPolicy|4xx->4xx|$.message
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EMR identifier refusals answer a generic framework ValidationException instead of the service's own refusal

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddTags

## Description
This issue bundles 8 net-new root causes in the EMR crate (service token `elasticmapreduce`) that share ONE fault: when a request carries a malformed or out-of-bound identifier, the emulator answers with its generic request-validation layer (`ValidationException` plus a `1 validation error detected: Value '<v>' at '<member>' failed to satisfy constraint: ...` sentence), or runs a state lookup first, where real EMR answers its own identifier refusal — the sentence `<memberName> '<value>' is not valid.` (lowercase `message` on the validation plane) or an `InvalidRequestException` carrying `ErrorCode` plus `Message`. In every cause the HTTP status class is already right (400); what diverges is the exception type, the `ErrorCode`, the message wording, or the ORDER in which the checks run. Note that EMR does use the `1 validation error detected: ...` form on some surfaces (the security-configuration plane — see fixture emr-security-configuration-name-charset), so the fix is per-operation wording, not a global switch.

For every cause below, the FIXED text is the requirement and the variable parts are taken from the request (the member name, the rejected value) or from emulator state. The concrete ids/values in the recordings are per-run probe inputs and are NOT part of the template.

Cause 1 of 8: AddTags with an over-long cluster id blames a member the request did not even set.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) AddTags(ResourceId required, Tags required, ClusterId @length 0..256) -> errors InternalServerException (500), InvalidRequestException (400). Message text is recorded behavior only: the recording answers HTTP 400 whose `message` is `clusterId '<value>' is not valid.` — fixed text `clusterId '` + the cluster id from the request + `' is not valid.`; i.e. EMR accepts the request shape and refuses the `ClusterId` member it received.
Emulator: HTTP 400 with `message` = `1 validation error detected: Value null at 'resourceId' failed to satisfy constraint: Member must not be null` — it never looks at `ClusterId`, treats the absent `ResourceId` as the fault, and emits the generic framework sentence.
Why: a client that sent a cluster id and gets told `resourceId` must not be null is pointed at a member it cannot set through this call path, and no client can discover that the real fault is the cluster id's length.
Fix: AddTags' input validation in the EMR crate — validate the `ClusterId` alias before the `ResourceId`-not-null check and render `clusterId '<value>' is not valid.`
Traces: emr-add-tags-cluster-id-length-bound#task#1.

Cause 2 of 8: AddTags with a null resource id answers the wrong exception type and drops ErrorCode.
AWS: Smithy: com.amazonaws.emr#InvalidRequestException{ErrorCode (@length 1..256), Message} is the client error of AddTags. The recording answers HTTP 400 with `__type` = `InvalidRequestException`, `ErrorCode` = `MalformedResourceId` and `Message` = `Resource id '<value>' is not valid.` (fixed text `Resource id '` + the supplied resource id, rendered `null` when absent, + `' is not valid.`).
Emulator: HTTP 400 with `__type` = `ValidationException` and no `ErrorCode`/`Message` members at all (it serializes a lowercase `message` instead).
Why: callers switch on `__type` and on `ErrorCode`; an unmodeled `ValidationException` makes the error unmatchable by a generated SDK's error dispatcher for this operation, and the absent `ErrorCode` removes the only programmatic discriminator (`MalformedResourceId`).
Fix: AddTags' refusal branch and the EMR error serializer — raise `InvalidRequestException` with `ErrorCode`/`Message` populated.
Traces: emr-add-tags-cluster-id-length-bound#task#3.

Cause 3 of 8: DescribePersistentAppUI looks the id up before validating it, so a malformed id becomes a does-not-exist error.
AWS: Smithy: DescribePersistentAppUI(PersistentAppUIId required, target XmlStringMaxLen256 @length 0..256, @pattern ^[\u0020-\uD7FF...]*$) -> InternalServerException (500), InvalidRequestException (400). Recorded behavior: HTTP 400, `__type` = `ValidationException`, `message` = `persistentAppUIId '<value>' is not valid.` — the shape check runs FIRST and the sentence names the input member and quotes the value received.
Emulator: HTTP 400 with `__type` = `InvalidRequestException` and `message` = `PersistentAppUI with ID '<value>' does not exist (Service: EMRProfilers; Status Code: 400; Error Code: InvalidRequestException; Request ID: <generated uuid>; Proxy: null)` — it skipped the member's length/pattern check, performed a state lookup, reported absence, and appended an SDK-style trailer (the same trailer defect open issue 20261119T140639Z-elasticmapreduce-emr-400-refusal-messages-name-the-wrong-member.md describes for CreateStudio; that issue carries no replay key for this step, so it does not cover it).
Why: a caller cannot distinguish "you sent a syntactically impossible id" from "this UI is gone"; retry and provisioning logic keyed on the does-not-exist wording loops on an input it can never make exist.
Fix: DescribePersistentAppUI's handler in the EMR crate — run the member shape validation before the lookup, and drop the `(Service: ...; Request ID: ...; Proxy: null)` trailer from wire messages.
Traces: emr-describe-persistent-app-ui-id-length-limit#task#1.

Cause 4 of 8: DescribePersistentAppUI's length refusal uses the framework sentence instead of EMR's.
AWS: as above; the recording answers `message` = `persistentAppUIId '<value>' is not valid.`
Emulator: `message` = `1 validation error detected: Value '<value>... [257 bytes]' at 'persistentAppUIId' failed to satisfy constraint: Member must have length less than or equal to 256` — generic framework text, and it truncates the echoed value with a `... [N bytes]` marker AWS never emits.
Why: message-matching clients and operators see a different error sentence for the same refusal class, and the `[257 bytes]` marker leaks an emulator-internal rendering into the wire payload.
Fix: the EMR crate's validation-message renderer for this operation's identifier members.
Traces: emr-describe-persistent-app-ui-id-length-limit#task#2.

Cause 5 of 8: ListInstances' over-long cluster id refusal uses the framework sentence.
AWS: Smithy: ListInstances(ClusterId required @length 0..256, ...) -> InvalidRequestException (400). Recorded: `message` = `clusterId '<value>' is not valid.`
Emulator: `message` = `1 validation error detected: Value '<value>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256`.
Fix: ListInstances' identifier validation in the EMR crate.
Traces: emr-list-instances-state-filter-enum#task#3.

Cause 6 of 8: ListNotebookExecutions' over-long editor id refusal uses the framework sentence.
AWS: Smithy: ListNotebookExecutions(EditorId target XmlStringMaxLen256 @length 0..256) -> InvalidRequestException (400). Recorded: `message` = `editorId '<value>' is not valid.`
Emulator: `message` = `1 validation error detected: Value '<value>... [257 bytes]' at 'editorId' failed to satisfy constraint: Member must have length less than or equal to 256`.
Fix: ListNotebookExecutions' identifier validation in the EMR crate.
Traces: emr-list-notebook-executions-editor-id-length-limit#task#3.

Cause 7 of 8: ListInstances validates the InstanceStates filter before the cluster id, so the wrong fault is reported.
AWS: recorded behavior: with BOTH a malformed cluster id and an unsupported instance state, EMR answers HTTP 400 `ErrorCode` = `MalformedClusterId`, `Message` = `Cluster id '<value>' is not valid.` — the identifier is refused first.
Emulator: HTTP 400 `ErrorCode` = `InvalidInstanceStates`, `Message` = `Instance states [<states>] are not valid.` — it reports the filter-enum fault instead.
Why: the caller fixes the state filter, retries, and is then refused again for the id; precedence is part of the contract clients' error handling is written against.
Fix: ordering inside ListInstances' validation — identifier shape checks before optional filter enums.
Traces: emr-list-instances-state-filter-enum#task#1.

Cause 8 of 8: PutAutoScalingPolicy validates nested policy enums before checking that the instance group exists.
AWS: Smithy: PutAutoScalingPolicy(ClusterId, InstanceGroupId, AutoScalingPolicy all required). Recorded behavior: with a non-existent instance group id AND an out-of-set `adjustmentType`, EMR answers HTTP 400 with `message` = `Instance group id '<value>' is not valid.` — the resource check wins.
Emulator: HTTP 400 with `message` = `1 validation error detected: Value '<v>' at 'autoScalingPolicy.rules.1.member.action.simpleScalingPolicyConfiguration.adjustmentType' failed to satisfy constraint: Member must satisfy enum value set: [CHANGE_IN_CAPACITY, EXACT_CAPACITY, PERCENT_CHANGE_IN_CAPACITY]` — the deep enum fault is reported instead of the unknown instance group.
Why: same as cause 7 — a client is sent round a two-step fix loop and never learns the group does not exist.
Fix: ordering inside PutAutoScalingPolicy's handler — resolve ClusterId/InstanceGroupId before validating the nested AutoScalingPolicy members.
Traces: elasticmapreduce-over-bound-inputs-meet-resource-checks-first#task#3.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: 759 steps total, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false, divergence_count 43). All 8 clusters below are net-new: empty `stub_path`, empty `owned_by`.

1. emr-add-tags-cluster-id-length-bound#task#1 AddTags, 400->400: `$.message: value_mismatch (expected "clusterId 'j-KKK...KK' is not valid.", got "1 validation error detected: Value null at 'resourceId' failed to satisfy constraint: Member must not be null")`; divergence_key service=elasticmapreduce|AddTags|status=400->400|keys=$.message. The `j-KKK...` value is this probe's input, not part of the requirement.
2. emr-add-tags-cluster-id-length-bound#task#3 AddTags, 400->400: `$.__type: value_mismatch (expected 'InvalidRequestException', got 'ValidationException')`, `$.ErrorCode: missing (expected 'MalformedResourceId', got None)`, `$.Message: missing (expected "Resource id 'null' is not valid.", got None)`.
3. emr-describe-persistent-app-ui-id-length-limit#task#1 DescribePersistentAppUI, 400->400: `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`, `$.message: value_mismatch (expected "persistentAppUIId '<256+ char id>' is not valid.", got "PersistentAppUI with ID '<id>' does not exist (Service: EMRProfilers; Status Code: 400; Error Code: InvalidRequestException; Request ID: ce03ab82-ad7f-41e4-96fa-73715be3ee03; Proxy: null)")`. The request id is a per-run value and is not itself the requirement.
4. emr-describe-persistent-app-ui-id-length-limit#task#2 DescribePersistentAppUI, 400->400: `$.message: value_mismatch (expected "persistentAppUIId '<id>' is not valid.", got "1 validation error detected: Value '<id>... [257 bytes]' at 'persistentAppUIId' failed to satisfy constraint: Member must have length less than or equal to 256")`.
5. emr-list-instances-state-filter-enum#task#3 ListInstances, 400->400: `$.message: value_mismatch (expected "clusterId '<id>' is not valid.", got "1 validation error detected: Value '<id>... [257 bytes]' at 'clusterId' failed to satisfy constraint: Member must have length less than or equal to 256")`.
6. emr-list-notebook-executions-editor-id-length-limit#task#3 ListNotebookExecutions, 400->400: `$.message: value_mismatch (expected "editorId '<id>' is not valid.", got "1 validation error detected: Value '<id>... [257 bytes]' at 'editorId' failed to satisfy constraint: Member must have length less than or equal to 256")`.
7. emr-list-instances-state-filter-enum#task#1 ListInstances, 400->400: `$.ErrorCode: value_mismatch (expected 'MalformedClusterId', got 'InvalidInstanceStates')`, `$.Message: value_mismatch (expected "Cluster id 'j-2Q7XKV0M4ZRTB' is not valid.", got 'Instance states [STOPPED] are not valid.')`.
8. elasticmapreduce-over-bound-inputs-meet-resource-checks-first#task#3 PutAutoScalingPolicy, 400->400: `$.message: value_mismatch (expected "Instance group id 'ig-2ABSENTGROUPX' is not valid.", got "1 validation error detected: Value 'PERCENT_CHANGE' at 'autoScalingPolicy.rules.1.member.action.simpleScalingPolicyConfiguration.adjustmentType' failed to satisfy constraint: Member must satisfy enum value set: [CHANGE_IN_CAPACITY, EXACT_CAPACITY, PERCENT_CHANGE_IN_CAPACITY]")`.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`). All eight must pass before this issue is closed:
1. emr-add-tags-cluster-id-length-bound#task#1 — AddTags naming only a cluster id longer than 256 chars; assert 400 and `message` == `clusterId '<that id>' is not valid.`
2. emr-add-tags-cluster-id-length-bound#task#3 — AddTags with no resource id; assert 400, `__type` `InvalidRequestException`, `ErrorCode` `MalformedResourceId`, `Message` `Resource id 'null' is not valid.`
3. emr-describe-persistent-app-ui-id-length-limit#task#1 — DescribePersistentAppUI with an id over 256 chars; assert 400, `__type` `ValidationException`, `message` == `persistentAppUIId '<id>' is not valid.` and NO `(Service: ...; Request ID: ...; Proxy: null)` trailer.
4. emr-describe-persistent-app-ui-id-length-limit#task#2 — same operation; assert the EMR sentence, not `1 validation error detected: ...`.
5. emr-list-instances-state-filter-enum#task#3 — ListInstances with a 257-char cluster id; assert `message` == `clusterId '<id>' is not valid.`
6. emr-list-notebook-executions-editor-id-length-limit#task#3 — ListNotebookExecutions with a 257-char editor id; assert `message` == `editorId '<id>' is not valid.`
7. emr-list-instances-state-filter-enum#task#1 — ListInstances with BOTH a malformed cluster id and an unsupported InstanceStates entry; assert `ErrorCode` `MalformedClusterId` and `Message` `Cluster id '<id>' is not valid.`
8. elasticmapreduce-over-bound-inputs-meet-resource-checks-first#task#3 — PutAutoScalingPolicy naming an absent instance group AND an out-of-set adjustmentType; assert `message` == `Instance group id '<id>' is not valid.`
