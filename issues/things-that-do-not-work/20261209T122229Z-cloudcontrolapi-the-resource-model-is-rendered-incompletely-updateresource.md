Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-log-group-read-and-patch
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-log-group-read-and-patch cloudcontrol-ssm-parameter-read-and-patch
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|UpdateResource|2xx->2xx|$.ProgressEvent.EventTime
Issue-Key: cloudcontrolapi|UpdateResource|2xx->2xx|$.ProgressEvent.ResourceModel
Issue-Key: cloudcontrolapi|GetResource|2xx->2xx|$.ResourceDescription.Properties
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# cloudcontrolapi: the resource model is rendered incompletely — UpdateResource omits ProgressEvent.ResourceModel and GetResource drops schema properties (2 causes)

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResource

## Description
Two net-new causes, both in how this service renders a resource's MODEL: the model a mutating request reports back, and the model a read reports. They share one root — the emulator projects only the properties the backing service's store happens to hold, and reports no model at all before the request's deferred work has been applied — so a fixer that makes the projection complete must make both paths report it.

Cause 1 of 2: UpdateResource's ProgressEvent carries no ResourceModel at all.
AWS: recorded behavior only (Smithy documents ProgressEvent.ResourceModel as "A JSON string containing the resource model, consisting of each resource property and its current value", target Properties, len 1..262144, @sensitive, and says nothing about when it is populated). The recording shows AWS answering UpdateResource with ProgressEvent.ResourceModel present and carrying the resource model the patch leaves behind — every property of the type's model with its post-patch value, including the properties the type's schema reports with their default values and NOT only the ones the patch touched.
Emulator: the member is absent from the response ($.ProgressEvent.ResourceModel: missing). The same step also serves ProgressEvent.EventTime with sub-millisecond precision, which is filed as "cloudcontrolapi: ProgressEvent.EventTime carries sub-millisecond precision on every resource-operation response" — BOTH fixes are needed for this step to pass, and that issue does not cover the missing member.
Hypothesis: a RequestRecord is minted with `resource_model: None` and only filled in when the request's owed work is materialised (state.rs:374 and state.rs:669-675), so the synchronous answer — which already knows the patched model it is about to store — reports nothing.
Why: a client that takes the updated model from the UpdateResource response (the documented way to see the values an update leaves behind without a second GetResource) gets nothing, so an SDK field reads as absent and any code that diffs the returned model against its desired state breaks on a call that succeeded.
Fix: the UpdateResource handler plus the shared ProgressEvent renderer in the Cloud Control crate's state module — report the model the update submits on the ProgressEvent the call answers with, rendered through the same projection as a read.

Cause 2 of 2: GetResource's ResourceDescription.Properties omits properties the type's read handler reports.
AWS: recorded behavior only (Smithy: ResourceDescription.Properties is "A list of the resource properties and their current values"). The recording shows AWS reporting the type's FULL resource model for AWS::Logs::LogGroup — LogGroupName, Arn, LogGroupClass, RetentionInDays AND FieldIndexPolicies ([]), BearerTokenAuthenticationEnabled (false), DeletionProtectionEnabled (false) and DataProtectionPolicy ({}) — i.e. the properties the resource type's schema reports, with their effective/default values, not only the ones that were set.
Emulator: Properties carries only the four properties the CloudWatch Logs store holds for the group ({"LogGroupName":...,"Arn":...,"LogGroupClass":"STANDARD","RetentionInDays":7}); FieldIndexPolicies, BearerTokenAuthenticationEnabled, DeletionProtectionEnabled and DataProtectionPolicy are absent. Status 200 expected and served.
Why: Cloud Control API is the uniform read of a resource's model, so a client that reads a property AWS always reports (for example DataProtectionPolicy or DeletionProtectionEnabled) gets an absent key instead of its effective value, and the model it then feeds back as a patch base or compares against a template is wrong. The same projection is what ListResources reports, so the gap is not confined to one call.
Fix: the resource-model projection in the Cloud Control crate's state module (crate::state::reported_model / rendered_properties, shared by resource_description for GetResource and ListResources) together with the native provider that reads the type's resources — complete the model from the resource type's registry schema so every property that type reports is present with its effective value.
Note: an open issue records a neighbouring but distinct gap in this same projection for a different type — 20261208T055754Z-cloudcontrol-getresource-drops-an-explicitly-configured-empty-environment--r2.md (empty vs absent Environment on AWS::Lambda::Function) — and 20261102T095426Z-cloudcontrol-9-net-new-causes-desiredstate-patchdocument-are.md covers schema VALIDATION of DesiredState/PatchDocument, not what a read reports. Neither covers these two causes.

Traces: cloudcontrol-log-group-read-and-patch#task#4 (representative, cause 1) and cloudcontrol-log-group-read-and-patch#task#3 (cause 2).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up). Two clusters, both verdict=mismatch with expected_status 200 and actual_status 200:

Cause 1 — divergence_key service=cloudcontrolapi|UpdateResource|status=200->200|keys=$.ProgressEvent.EventTime,$.ProgressEvent.ResourceModel; fixture cloudcontrol-log-group-read-and-patch, step task#4 (affected also cloudcontrol-ssm-parameter-read-and-patch#task#4; 2 steps). Detail verbatim:
  "$.ProgressEvent.EventTime: value_mismatch (expected '<shaped-not-asserted>', got 1796818510.0947702)"
  "$.ProgressEvent.ResourceModel: missing (expected '{\"FieldIndexPolicies\":[],\"RetentionInDays\":90,\"BearerTokenAuthenticationEnabled\":false,\"LogGroupClass\":\"STANDARD\",\"LogGroupName\":\"sim2real-probe-cloudcontrol-lg-b6aa421e\",\"DeletionProtectionEnabled\":false,\"DataProtectionPolicy\":{}}', got None)"
Requirement vs run values: the presence of ResourceModel and the property NAMES with their effective/default values ([] for FieldIndexPolicies, false for BearerTokenAuthenticationEnabled and DeletionProtectionEnabled, {} for DataProtectionPolicy) are the requirement; the log-group name and the patched RetentionInDays (90) are values from the request and state.

Cause 2 — divergence_key service=cloudcontrolapi|GetResource|status=200->200|keys=$.ResourceDescription.Properties; fixture cloudcontrol-log-group-read-and-patch, step task#3 (affected also task#6 and task#8; 3 steps). Detail verbatim: "$.ResourceDescription.Properties: value_mismatch (expected '{\"FieldIndexPolicies\":[],\"RetentionInDays\":7,\"BearerTokenAuthenticationEnabled\":false,\"LogGroupClass\":\"STANDARD\",\"LogGroupName\":\"sim2real-probe-cloudcontrol-lg-b6aa421e\",\"Arn\":\"arn:aws:logs:us-west-2:000000000000:log-group:sim2real-probe-cloudcontrol-lg-b6aa421e:*\",\"DeletionProtectionEnabled\":false,\"DataProtectionPolicy\":{}}', got '{\"LogGroupName\":\"sim2real-probe-cloudcontrol-lg-b6aa421e\",\"Arn\":\"arn:aws:logs:us-west-2:000000000000:log-group:sim2real-probe-cloudcontrol-lg-b6aa421e:*\",\"LogGroupClass\":\"STANDARD\",\"RetentionInDays\":7}')". The four missing keys are the divergence; the name, ARN, account id and RetentionInDays value are this run's values.

Smithy evidence (services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json): UpdateResource output {ProgressEvent}; ProgressEvent.ResourceModel -> Properties, length 1..262144, pattern ^[\s\S]*$, @sensitive, "A JSON string containing the resource model, consisting of each resource property and its current value". GetResource output {TypeName, ResourceDescription}; ResourceDescription.Properties -> Properties, "A list of the resource properties and their current values".

Code citations: services/service-com-amazonaws-cloudcontrol-cloudapiservice/src/state.rs:374 (`resource_model: None` at record construction), :669-675 (filled only when the owed work materialises), :2660-2677 (`progress_event`, line 2671 `resource_model: record.resource_model.clone()`), :1372-1375 (`rendered_properties` -> `reported_model`), :2701-2708 (`resource_description`, shared by GetResource and ListResources); src/ops/update_resource.rs:610-711 (the patched model is computed and stored, then `progress_event(&record)` answers without it).

## Steps to Reproduce
1. cloudcontrolapi:CreateResource TypeName=AWS::Logs::LogGroup with a DesiredState naming a log group and RetentionInDays=7; poll GetResourceRequestStatus until SUCCESS.
2. cloudcontrolapi:GetResource TypeName=AWS::Logs::LogGroup Identifier=<that group>.
   Expected: ResourceDescription.Properties carries the type's full model — LogGroupName, Arn, LogGroupClass, RetentionInDays, FieldIndexPolicies ([]), BearerTokenAuthenticationEnabled (false), DeletionProtectionEnabled (false), DataProtectionPolicy ({}).
   Emulator: only LogGroupName, Arn, LogGroupClass, RetentionInDays.
3. cloudcontrolapi:UpdateResource on the same identifier with PatchDocument [{"op":"replace","path":"/RetentionInDays","value":90}].
   Expected: HTTP 200 with ProgressEvent.ResourceModel present, carrying the post-patch model (RetentionInDays 90 plus every other property the type reports).
   Emulator: ProgressEvent has no ResourceModel member at all.
4. Replay fixtures cloudcontrol-log-group-read-and-patch (task#3, task#4) and cloudcontrol-ssm-parameter-read-and-patch (task#4) and confirm both keys pass (task#4 also needs the EventTime precision fix filed separately).
