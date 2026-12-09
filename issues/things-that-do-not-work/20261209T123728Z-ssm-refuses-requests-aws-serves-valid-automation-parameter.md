Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-automation-rate-control-target-forms
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-automation-rate-control-target-forms ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed ssm-automation-step-filter-values-and-parent-iteration-key ssm-debian-release-parameter-tree-pages-by-path-and-rejects-an-unpublished-name ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids ssm-document-display-name-character-grammar ssm-get-ops-summary-unknown-type-name ssm-instance-patch-states-unissued-token-on-unknown-nodes ssm-update-automation-association-refuses-target-maps-beside-targets
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|StartAutomationExecution|2xx->4xx|$.AutomationExecutionId
Issue-Key: ssm|StartAutomationExecution|2xx->4xx|status
Issue-Key: ssm|DescribeAutomationStepExecutions|2xx->4xx|$.StepExecutions
Issue-Key: ssm|DescribeAutomationStepExecutions|2xx->4xx|status
Issue-Key: ssm|GetParametersByPath|2xx->4xx|$.NextToken
Issue-Key: ssm|GetParametersByPath|2xx->4xx|$.Parameters
Issue-Key: ssm|GetParametersByPath|2xx->4xx|status
Issue-Key: ssm|GetParameter|2xx->4xx|$.Parameter
Issue-Key: ssm|GetParameter|2xx->4xx|status
Issue-Key: ssm|UpdateDocument|2xx->4xx|$.DocumentDescription
Issue-Key: ssm|UpdateDocument|2xx->4xx|status
Issue-Key: ssm|GetOpsSummary|2xx->4xx|$.Entities
Issue-Key: ssm|GetOpsSummary|2xx->4xx|status
Issue-Key: ssm|DescribeInstancePatchStates|2xx->4xx|$.InstancePatchStates
Issue-Key: ssm|DescribeInstancePatchStates|2xx->4xx|status
Issue-Key: ssm|CreateAssociation|2xx->4xx|$.AssociationDescription
Issue-Key: ssm|CreateAssociation|2xx->4xx|status
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM refuses requests AWS serves: valid automation, parameter, document and patch calls answered 400

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
Eight net-new causes where the emulator refuses with HTTP 400 a request AWS answers 200. The direction matters: a client's correct call fails outright.

Cause 1 of 8: StartAutomationExecution refuses a valid rate-control target form.
AWS: Smithy: StartAutomationExecution takes TargetParameterName with Targets (length 0-1), MaxConcurrency and MaxErrors, and models InvalidTarget / InvalidAutomationExecutionParametersException only for invalid input. The recording shows HTTP 200 with an AutomationExecutionId for the rate-control form used here.
Emulator: HTTP 400, no AutomationExecutionId.
Why: rate-controlled automations cannot be started at all, so every downstream step (child executions, step metadata) is unreachable.
Fix: StartAutomationExecution target resolution/validation (accept the documented rate-control target forms, including a TargetParameterName whose values come from the request rather than from live instances).
Traces: ssm-automation-rate-control-target-forms#task#5 (cluster also covers ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed#task#6)

Cause 2 of 8: DescribeAutomationStepExecutions refuses valid step filters.
AWS: Smithy: the operation accepts Filters (1-6 StepExecutionFilter) and returns StepExecutions; a filter that matches nothing yields HTTP 200 with an empty StepExecutions list.
Emulator: HTTP 400 and no StepExecutions member.
Why: a client cannot query step executions by StepName/Action/StepExecutionStatus; an empty result is reported as a client error.
Fix: DescribeAutomationStepExecutions filter handling (support the modeled filter keys, return an empty list when nothing matches).
Traces: ssm-automation-step-filter-values-and-parent-iteration-key#task#5 (cluster also covers task#6 and task#7)

Cause 3 of 8: GetParametersByPath refuses the AWS-owned /aws/service public-parameter tree.
AWS: recorded HTTP 200 with a Parameters page (Type String) and a NextToken for a path under /aws/service/...; AWS serves the public parameter namespace to every caller.
Emulator: HTTP 400, no Parameters/NextToken.
Why: AMI/release lookups by path - the standard way to resolve published image ids - fail, so any client bootstrapping from public parameters is blocked.
Fix: the parameter store's public-parameter namespace (serve and paginate the /aws/service tree in GetParametersByPath).
Traces: ssm-debian-release-parameter-tree-pages-by-path-and-rejects-an-unpublished-name#task#1

Cause 4 of 8: GetParameter refuses a published /aws/service parameter name.
AWS: recorded HTTP 200 with Parameter {Name '/aws/service/debian/release/12/latest/amd64', Type String, DataType text, ARN arn:aws:ssm:<region>::parameter/<name without leading slash>, Value an image id}.
Emulator: HTTP 400, no Parameter member.
Why: a single public-parameter read fails, so AMI resolution through SSM does not work. Related open issue 20261129T132721Z-ec2-ssm-ssm-getparameter-does-not-serve-the.md describes the Ubuntu path; this cluster is not owned by it and covers the Debian/minimal-AL paths.
Fix: the parameter store's public-parameter namespace (GetParameter resolution for /aws/service names, with the no-account ARN form).
Traces: ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids#task#1 (cluster also covers task#2)

Cause 5 of 8: UpdateDocument refuses a DisplayName the model permits.
AWS: Smithy: UpdateDocument.DisplayName @pattern ^[\w\.\-\:\/ ]*$ admits letters, digits, underscore, dot, dash, colon, slash and space. The recording shows HTTP 200 with the full DocumentDescription (Status 'Updating', DocumentVersion '2', the new DisplayName) for such a value.
Emulator: HTTP 400, no DocumentDescription.
Why: a legal rename fails; combined with Cause 2 of the validation bundle the grammar is enforced in exactly the wrong direction (illegal names accepted, legal ones refused).
Fix: UpdateDocument input validation (use the modeled anchored pattern, not a stricter hand-written one).
Traces: ssm-document-display-name-character-grammar#task#7

Cause 6 of 8: GetOpsSummary refuses a valid summary request.
AWS: Smithy: GetOpsSummary returns Entities; a request whose filters/aggregators match nothing yields HTTP 200 with an empty Entities list.
Emulator: HTTP 400, no Entities member.
Why: an ops-summary query that should return nothing is reported as a client error, so clients cannot distinguish 'no data' from 'bad request'.
Fix: the GetOpsSummary handler (empty result instead of a refusal; see also the error-code bundle for the code it uses when it does refuse).
Traces: ssm-get-ops-summary-unknown-type-name#task#2

Cause 7 of 8: DescribeInstancePatchStates refuses a request naming unknown nodes.
AWS: recorded HTTP 200 with an empty InstancePatchStates list when the named instance ids have no patch state.
Emulator: HTTP 400, no InstancePatchStates.
Why: a client polling patch state for nodes that have not reported yet gets an error instead of an empty list, which breaks patch-compliance loops.
Fix: the DescribeInstancePatchStates handler (unknown ids yield no entries, not a refusal).
Traces: ssm-instance-patch-states-unissued-token-on-unknown-nodes#task#2

Cause 8 of 8: CreateAssociation refuses a valid automation association.
AWS: Smithy: CreateAssociation accepts AutomationTargetParameterName with Targets, ApplyOnlyAtCronInterval, MaxConcurrency/MaxErrors and a cron ScheduleExpression; the recording shows HTTP 200 with the full AssociationDescription (AssociationVersion '1', DocumentVersion '$DEFAULT', the cron expression and the tag target).
Emulator: HTTP 400, no AssociationDescription.
Why: automation associations cannot be created, so the whole UpdateAssociation/TargetMaps scenario cannot even reach its subject.
Fix: CreateAssociation validation (accept AutomationTargetParameterName-style automation associations).
Traces: ssm-update-automation-association-refuses-target-maps-beside-targets#setup#3

## Evidence
Replay of simparity-wire-aws-v1, status 200 expected / 400 served:
1. StartAutomationExecution: expected 200 + AutomationExecutionId -> 400 (2 steps).
2. DescribeAutomationStepExecutions: expected 200 + StepExecutions [] -> 400 (3 steps).
3. GetParametersByPath: expected 200 + Parameters page + NextToken -> 400.
4. GetParameter: expected 200 + Parameter for '/aws/service/debian/release/12/latest/amd64' -> 400 (2 steps).
5. UpdateDocument: expected 200 + DocumentDescription (DisplayName 'Ops_Team: nightly/report-v2.0', DocumentVersion '2') -> 400.
6. GetOpsSummary: expected 200 + Entities [] -> 400.
7. DescribeInstancePatchStates: expected 200 + InstancePatchStates [] -> 400.
8. CreateAssociation: expected 200 + AssociationDescription (cron(0 2 ? * SAT *), AutomationTargetParameterName 'NodeId') -> 400.

## Steps to Reproduce
Replay the corpus and inspect ssm-automation-rate-control-target-forms#task#5, ssm-automation-step-filter-values-and-parent-iteration-key#task#5, ssm-debian-release-parameter-tree-pages-by-path-and-rejects-an-unpublished-name#task#1, ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids#task#1, ssm-document-display-name-character-grammar#task#7, ssm-get-ops-summary-unknown-type-name#task#2, ssm-instance-patch-states-unissued-token-on-unknown-nodes#task#2, ssm-update-automation-association-refuses-target-maps-beside-targets#setup#3.
