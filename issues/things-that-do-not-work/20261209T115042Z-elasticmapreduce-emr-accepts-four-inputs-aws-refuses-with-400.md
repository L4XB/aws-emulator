Issue-Source: trace-sweep-divergence
Issue-Trace: emr-cluster-tags-visibility-and-node-replacement
Issue-Step: task#24
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-cluster-tags-visibility-and-node-replacement emr-instance-fleet-cluster-list-and-resize emr-list-notebook-executions-editor-id-length-limit emr-security-configuration-name-charset
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|AddTags|4xx->2xx|$
Issue-Key: elasticmapreduce|AddTags|4xx->2xx|status
Issue-Key: elasticmapreduce|ModifyInstanceFleet|4xx->2xx|$
Issue-Key: elasticmapreduce|ModifyInstanceFleet|4xx->2xx|status
Issue-Key: elasticmapreduce|ListNotebookExecutions|4xx->2xx|$.__type
Issue-Key: elasticmapreduce|ListNotebookExecutions|4xx->2xx|$.message
Issue-Key: elasticmapreduce|ListNotebookExecutions|4xx->2xx|status
Issue-Key: elasticmapreduce|CreateSecurityConfiguration|4xx->2xx|$.Message
Issue-Key: elasticmapreduce|CreateSecurityConfiguration|4xx->2xx|$.__type
Issue-Key: elasticmapreduce|CreateSecurityConfiguration|4xx->2xx|status
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EMR accepts four inputs AWS refuses with 400, answering 200 and mutating state

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddTags

## Description
This issue bundles 4 net-new root causes in the EMR crate (service token `elasticmapreduce`) that share ONE fault: the emulator has no refusal at all for an input real EMR rejects, so it answers HTTP 200 where the recording shows HTTP 400 — and for the two write paths it also persists the rejected value, which then shows up in later reads.

In each cause the FIXED sentence text is the requirement; the names, ids and values inside it come from the request or from emulator state, never from one recording.

Cause 1 of 4: AddTags accepts a tag key in the reserved `aws:` namespace.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) AddTags(ResourceId required, Tags required) -> errors InternalServerException (500), InvalidRequestException (400) whose shape is InvalidRequestException{ErrorCode, Message}. Message text is recorded behavior only: HTTP 400, `__type` = `InvalidRequestException`, `ErrorCode` = `InvalidInputParameter`, `Message` = `Invalid tag key: '<key>'. Tag keys cannot start with the reserved prefix 'aws:'.` — fixed text with the offending tag key from the request as its only variable part.
Emulator: HTTP 200 with an empty body, and the `aws:`-prefixed tag is stored — a later DescribeCluster of the same cluster echoes it back in `Cluster.Tags`.
Why: AWS reserves the `aws:` tag namespace for service-managed tags; a client or IaC tool that relies on the refusal to catch a bad tag plan silently gets a cluster whose tag set cannot exist in AWS, and tag-driven cost/ownership tooling reads a key AWS would never return.
Fix: AddTags' tag validation in the EMR crate's handler, before the tags are written to cluster state.
Traces: emr-cluster-tags-visibility-and-node-replacement#task#24 (and the stored tag is visible at emr-cluster-tags-visibility-and-node-replacement#task#25).

Cause 2 of 4: ModifyInstanceFleet accepts a resize that specifies neither target capacity.
AWS: Smithy: ModifyInstanceFleet(ClusterId required, InstanceFleet: InstanceFleetModifyConfig required) -> InvalidRequestException (400). InstanceFleet.TargetOnDemandCapacity / TargetSpotCapacity are documented as "At least one of TargetSpotCapacity and TargetOnDemandCapacity should be greater than 0". Recorded behavior: HTTP 400 with `__type` = `InvalidRequestException`, `ErrorCode` = `MISSING_CAPACITY_FOR_INSTANCE_FLEET_MODIFICATION`, `Message` = `The instance fleet (<instanceFleetId>) should have both targetOnDemandCapacity and targetSpotCapacity specified.` — fixed text with the fleet id from the request in parentheses.
Emulator: HTTP 200 with an empty body; the no-op modify is accepted.
Why: the caller believes a resize was accepted and polls for capacity that will never change, instead of being told the request was incomplete.
Fix: ModifyInstanceFleet's input validation in the EMR crate.
Traces: emr-instance-fleet-cluster-list-and-resize#task#21.

Cause 3 of 4: ListNotebookExecutions accepts an EditorId longer than the member allows.
AWS: Smithy: ListNotebookExecutions(EditorId target XmlStringMaxLen256, @length 0..256) -> InvalidRequestException (400). Recorded behavior: HTTP 400 with `__type` = `ValidationException` and `message` = `editorId '<value>' is not valid.` — fixed text with the over-long editor id from the request.
Emulator: HTTP 200 with no `__type`/`message` at all — the over-long id is treated as an ordinary filter that simply matches nothing.
Why: a client that mis-assembles an editor id gets an empty, successful page rather than a refusal, so a paging loop concludes "no executions" instead of "bad request" — a silent wrong answer. (Note the SAME operation does refuse at step task#3 of this fixture, with the wrong wording; that wording defect is bundled in the identifier-refusal issue filed alongside this one.)
Fix: ListNotebookExecutions' input validation in the EMR crate, applied before the state query.
Traces: emr-list-notebook-executions-editor-id-length-limit#task#2.

Cause 4 of 4: CreateSecurityConfiguration accepts a name containing a control character.
AWS: Smithy: CreateSecurityConfiguration(Name required, target XmlString @length 0..10280, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; SecurityConfiguration required) -> InvalidRequestException (400). Recorded behavior: HTTP 400, `__type` = `InvalidRequestException`, `Message` = `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*` — fixed text with the rejected name from the request as the variable part (this surface is where EMR genuinely uses the `1 validation error detected: ...` form).
Emulator: HTTP 200 with no error members — the configuration is created under a name whose bytes AWS forbids.
Why: the name is a resource identifier; once stored it is echoed by DescribeSecurityConfiguration and attachable to clusters, so the emulator admits a resource whose identifier cannot exist in AWS and no client can reproduce the state it is testing against.
Fix: CreateSecurityConfiguration's `Name` pattern validation in the EMR crate's handler, before the configuration is inserted into state. The same pattern check is missing on the sibling surface reported under service token `emr` (fixture emr-security-configuration-name-character-range) — filed separately because the two divergences carry different service tokens.
Traces: emr-security-configuration-name-charset#task#1.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (759 steps, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false). All 4 clusters are net-new: empty `stub_path`, empty `owned_by`.

1. emr-cluster-tags-visibility-and-node-replacement#task#24 AddTags, expected 400 / actual 200: `status: expected 400, got 200` and `$: empty_body (expected {'__type': 'InvalidRequestException', 'ErrorCode': 'InvalidInputParameter', 'Message': "Invalid tag key: 'aws:reserved-prefix'. Tag keys cannot start with the reserved prefix 'aws:'."}, got {})`. The follow-on read at task#25 shows `$.Cluster.Tags[Key="aws:reserved-prefix"]: extra (expected None, got {'Key': 'aws:reserved-prefix', 'Value': 'x'})`, proving the rejected tag was persisted.
2. emr-instance-fleet-cluster-list-and-resize#task#21 ModifyInstanceFleet, expected 400 / actual 200: `status: expected 400, got 200` and `$: empty_body (expected {'__type': 'InvalidRequestException', 'ErrorCode': 'MISSING_CAPACITY_FOR_INSTANCE_FLEET_MODIFICATION', 'Message': 'The instance fleet (if-0000000000002) should have both targetOnDemandCapacity and targetSpotCapacity specified.'}, got {})`. `if-0000000000002` is the fleet id of this run and fills the template.
3. emr-list-notebook-executions-editor-id-length-limit#task#2 ListNotebookExecutions, expected 400 / actual 200: `status: expected 400, got 200`, `$.__type: missing (expected 'ValidationException', got None)`, `$.message: missing (expected "editorId 'e-SIM2REALQQQ...' is not valid.", got None)`.
4. emr-security-configuration-name-charset#task#1 CreateSecurityConfiguration, expected 400 / actual 200 (cluster also covers task#2): `status: expected 400, got 200`, `$.__type: missing (expected 'InvalidRequestException', got None)`, `$.Message: missing (expected "1 validation error detected: Value 'sim2real-probe-emr-sc-246d6322\u0001' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*", got None)`. The probe name is per-run; the requirement is that a name containing U+0001 is refused with that sentence.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`). All four must pass:
1. emr-cluster-tags-visibility-and-node-replacement#task#24 — AddTags on a live cluster with a tag key starting `aws:`; assert HTTP 400, `__type` `InvalidRequestException`, `ErrorCode` `InvalidInputParameter`, `Message` `Invalid tag key: '<key>'. Tag keys cannot start with the reserved prefix 'aws:'.`, and then (task#25) assert DescribeCluster does NOT list that tag.
2. emr-instance-fleet-cluster-list-and-resize#task#21 — ModifyInstanceFleet naming a fleet but neither TargetOnDemandCapacity nor TargetSpotCapacity; assert HTTP 400 with `ErrorCode` `MISSING_CAPACITY_FOR_INSTANCE_FLEET_MODIFICATION` and the fleet id in the message.
3. emr-list-notebook-executions-editor-id-length-limit#task#2 — ListNotebookExecutions with an EditorId over 256 chars; assert HTTP 400 `ValidationException` instead of an empty 200 page.
4. emr-security-configuration-name-charset#task#1 — CreateSecurityConfiguration whose Name contains a control character (U+0001); assert HTTP 400 `InvalidRequestException` with the pattern sentence, and that no configuration is created.
