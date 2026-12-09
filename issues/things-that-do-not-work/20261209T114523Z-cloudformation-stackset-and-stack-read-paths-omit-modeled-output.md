Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-stack-instance-describe-and-resource-drift
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-stack-instance-describe-and-resource-drift cloudformation-stack-set-operations-paged-one-per-page cloudformation-module-type-version-default-selection cfn-stack-and-event-timestamps-utc-iso8601 cfn-resource-drifts-status-filter-count-edge
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeStackInstance|2xx->2xx|$.DescribeStackInstanceResponse.DescribeStackInstanceResult.StackInstance.OrganizationalUnitId
Issue-Key: cloudformation|DescribeStackInstance|2xx->2xx|$.DescribeStackInstanceResponse.DescribeStackInstanceResult.StackInstance.ParameterOverrides
Issue-Key: cloudformation|DescribeStackSetOperation|2xx->2xx|$.DescribeStackSetOperationResponse.DescribeStackSetOperationResult.StackSetOperation.StatusDetails.Stages
Issue-Key: cloudformation|ListStackInstanceResourceDrifts|2xx->2xx|$.ListStackInstanceResourceDriftsResponse.ListStackInstanceResourceDriftsResult.Summaries.member.PhysicalResourceIdContext
Issue-Key: cloudformation|ListStackInstanceResourceDrifts|2xx->2xx|$.ListStackInstanceResourceDriftsResponse.ListStackInstanceResourceDriftsResult.Summaries.member.PropertyDifferences
Issue-Key: cloudformation|DescribeStackInstance|2xx->2xx|$.DescribeStackInstanceResponse.DescribeStackInstanceResult.StackInstance.LastOperationId
Issue-Key: cloudformation|ListStackSetOperations|2xx->2xx|$.ListStackSetOperationsResponse.ListStackSetOperationsResult.Summaries.member.StatusDetails.Stages
Issue-Key: cloudformation|ListStackSetOperations|2xx->2xx|$.ListStackSetOperationsResponse.ListStackSetOperationsResult.Summaries.member.StatusDetails.TotalStackInstancesCount
Issue-Key: cloudformation|ListStackSetOperations|2xx->2xx|$.ListStackSetOperationsResponse.ListStackSetOperationsResult.Summaries.member[*]
Issue-Key: cloudformation|DescribeTypeRegistration|2xx->2xx|$.DescribeTypeRegistrationResponse.DescribeTypeRegistrationResult.Description
Issue-Key: cloudformation|ListStacks|2xx->2xx|$.ListStacksResponse.ListStacksResult.StackSummaries.member[*]
Issue-Key: cloudformation|DescribeStackResourceDrifts|2xx->2xx|$.DescribeStackResourceDriftsResponse.DescribeStackResourceDriftsResult.StackResourceDrifts.member.PropertyDifferences
Issue-Related: 20261029T171940Z-cloudformation-drift-reporting-returns-live-resource-attributes-and.md
Issue-Related: 20261029T171940Z-cloudformation-stackset-operations-refuse-wrongly-and-stackset-summaries.md
Issue-Commit: 4acdbe645af2eef20638a40e0fb2b2afa27ad3ec

# StackSet and stack read paths omit modeled output members and misreport drift snapshots (9 causes)

> _Note: this issue was identified against the code base at commit `4acdbe645af2eef20638a40e0fb2b2afa27ad3ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackInstance

## Description
This bundle carries NINE causes: the read-path projections for stack instances, stack-set operations, type registrations, stack summaries and resource drift drop modeled output members that AWS always serializes (including the empty ones), and the drift snapshots carry the wrong property documents. All nine must be closed before submitting.

Cause 1 of 9 — DescribeStackInstance omits StackInstance.OrganizationalUnitId and StackInstance.ParameterOverrides.
AWS: Smithy StackInstance declares both members; AWS serializes them in the Query XML even when they are empty (the recorded body carries empty elements).
Emulator: both members are absent from the response.
Why: a client reading ParameterOverrides to decide whether an instance has overrides, or OrganizationalUnitId to attribute a service-managed instance, gets no element at all and must special-case a shape AWS never returns.
Fix: the StackInstance Query serializer / DescribeStackInstance projection. Traces: cloudformation-stack-instance-describe-and-resource-drift#task#8.

Cause 2 of 9 — DescribeStackSetOperation omits OperationPreferences and most of StatusDetails.
AWS: Smithy StackSetOperation declares OperationPreferences and StatusDetails -> StackSetOperationStatusDetails {Stages, TotalAccountsCount, TotalStackInstancesCount, FailedStackInstancesCount}. The recorded body carries OperationPreferences (with an empty RegionOrder), StatusDetails.Stages with a per-stage Status for StackInstancesDeployment and RoleProvisioning, and StatusDetails.TotalAccountsCount.
Emulator: OperationPreferences, StatusDetails.Stages and StatusDetails.TotalAccountsCount are all absent (only FailedStackInstancesCount is emitted).
Why: a client polling a stack-set operation cannot read per-stage progress or the targeted-account count, so progress reporting and completion heuristics break.
Fix: the StackSetOperation / StackSetOperationStatusDetails serializer and the stack-set operation state that should hold the stage records. Traces: cloudformation-stack-instance-describe-and-resource-drift#task#11.

Cause 3 of 9 — ListStackInstanceResourceDrifts omits PropertyDifferences and PhysicalResourceIdContext from each summary.
AWS: both members are serialized (empty elements when there is nothing to report).
Emulator: both absent.
Why: a drift consumer iterating PropertyDifferences has no element to iterate and cannot resolve the resource via its id context.
Fix: the StackInstanceResourceDriftsSummary serializer. Traces: cloudformation-stack-instance-describe-and-resource-drift#task#12.

Cause 4 of 9 — DescribeStackInstance after an operation omits the same two members AND reports a LastOperationId that is not the operation that last touched the instance.
AWS: StackInstance.LastOperationId (Smithy: ClientRequestToken, @length 1..128, @pattern ^[a-zA-Z0-9][-a-zA-Z0-9]*$) is the OperationId of the most recent stack-set operation performed on that instance — the id the operation call returned.
Emulator: returns a different id than the operation that last updated the instance (plus the Cause 1 omissions).
Why: a client correlating an instance's state with the operation it submitted cannot match the ids, so it cannot tell whether its own operation has landed.
Fix: the stack-instance state update that records the last operation id, and the StackInstance serializer. Traces: cloudformation-stack-instance-describe-and-resource-drift#task#15.

Cause 5 of 9 — ListStackSetOperations summaries omit OperationPreferences and the StatusDetails detail.
AWS: each summary carries OperationPreferences (empty RegionOrder), StatusDetails.Stages (StackInstancesDeployment with PendingStackInstancesCount, FailedStackInstancesCount, PercentageCompleted, CompletedStackInstancesCount, SucceededStackInstancesCount, SkippedStackInstancesCount, CancelledStackInstancesCount, Status; and RoleProvisioning with Status), StatusDetails.TotalStackInstancesCount and StatusDetails.TotalAccountsCount.
Emulator: all of those are absent; only StatusDetails.FailedStackInstancesCount is emitted.
Why/Fix: as Cause 2, in the list projection. Traces: cloudformation-stack-set-operations-paged-one-per-page#task#6.

Cause 6 of 9 — the same omissions on every member of a paged ListStackSetOperations response.
AWS: both summaries in the page carry the full StatusDetails/OperationPreferences surface (and millisecond-precision timestamps).
Emulator: both summaries are reduced to OperationId/Action/Status/CreationTimestamp/EndTimestamp/StatusDetails.FailedStackInstancesCount.
Why/Fix: as Cause 5; the timestamp precision in the same step is owned by the separate microsecond-precision bundle. Traces: cloudformation-stack-set-operations-paged-one-per-page#task#7.

Cause 7 of 9 — DescribeTypeRegistration omits Description.
AWS: Smithy DescribeTypeRegistration output declares Description (@length 1..1024) alongside ProgressStatus, TypeArn and TypeVersionArn, and the recorded responses carry it.
Emulator: Description is absent.
Why: a client waiting on a registration cannot read the progress description that explains the current ProgressStatus.
Fix: the DescribeTypeRegistration handler/serializer and the registration record it reads. Traces: cloudformation-module-type-version-default-selection#task#5 (cluster also covers task#7).

Cause 8 of 9 — ListStacks returns no summary for an existing stack.
AWS: Smithy StackSummary carries StackId, StackName, CreationTime, LastUpdatedTime, StackStatus, DriftInformation and LastOperations; the recorded response lists the UPDATE_COMPLETE stack with LastOperations (OperationId + OperationType 'UPDATE_STACK') and DriftInformation.StackDriftStatus 'NOT_CHECKED'.
Emulator: StackSummaries has no member at index 0 at all — the stack is missing from the listing.
Why: a client enumerating stacks does not see a stack that exists, so inventory and existence checks via ListStacks fail. Hypothesis: the status-filter/projection in the ListStacks handler drops the stack or the summary it cannot fully populate.
Fix: the ListStacks handler's summary projection (and the LastOperations/DriftInformation members it must fill). Traces: cfn-stack-and-event-timestamps-utc-iso8601#task#5.

Cause 9 of 9 — resource-drift snapshots carry the live provider payload instead of CloudFormation's property documents, and PropertyDifferences is omitted.
AWS: DescribeStackResourceDrifts reports ExpectedProperties and ActualProperties as the resource's CloudFormation property set (the template-declared properties, including Tags), and always serializes PropertyDifferences (empty when the resource is IN_SYNC).
Emulator: ActualProperties is the raw provider read-back (extra Version, LastModifiedDate, ARN, DataType keys), ExpectedProperties drops the declared Tags, and PropertyDifferences is absent.
Why: a drift consumer diffing expected against actual sees differences that are not drift (provider-only fields) and misses the declared Tags, and has no PropertyDifferences element to read; drift verdicts built on this are wrong.
Fix: the drift-detection snapshot builder (record the resource's CloudFormation properties, not the provider response) and the StackResourceDrift serializer. Traces: cfn-resource-drifts-status-filter-count-edge#task#7.

## Evidence
Cause 1 (cloudformation-stack-instance-describe-and-resource-drift#task#8, 200->200): StackInstance.OrganizationalUnitId missing (expected empty element, got None); StackInstance.ParameterOverrides missing (expected empty element, got None).
Cause 2 (same fixture, task#11): StackSetOperation.OperationPreferences missing (expected {'RegionOrder': ''}); StatusDetails.Stages missing (expected {'StackInstancesDeployment': {'Status': 'NOT_APPLICABLE'}, 'RoleProvisioning': {'Status': 'NOT_APPLICABLE'}}); StatusDetails.TotalAccountsCount missing (expected '1').
Cause 3 (same fixture, task#12): Summaries.member.PropertyDifferences and .PhysicalResourceIdContext missing (both expected as empty elements).
Cause 4 (same fixture, task#15): OrganizationalUnitId and ParameterOverrides missing; LastOperationId expected the id of the operation that last updated the instance ('ac37f4b9-…'), got a different id ('2248d29b-…').
Cause 5 (cloudformation-stack-set-operations-paged-one-per-page#task#6): Summaries.member.StatusDetails.Stages missing (expected StackInstancesDeployment with PendingStackInstancesCount/FailedStackInstancesCount/PercentageCompleted/CompletedStackInstancesCount/SucceededStackInstancesCount/SkippedStackInstancesCount/CancelledStackInstancesCount/Status plus RoleProvisioning.Status); StatusDetails.TotalStackInstancesCount missing (expected '0'); StatusDetails.TotalAccountsCount missing (expected '0'); OperationPreferences missing (expected {'RegionOrder': ''}).
Cause 6 (same fixture, task#7): both Summaries members reduced to {'OperationId', 'Action', 'Status', 'CreationTimestamp', 'EndTimestamp', 'StatusDetails': {'FailedStackInstancesCount'}} against recorded members carrying the full StatusDetails/Stages/OperationPreferences surface.
Cause 7 (cloudformation-module-type-version-default-selection#task#5): DescribeTypeRegistrationResult.Description missing.
Cause 8 (cfn-stack-and-event-timestamps-utc-iso8601#task#5): ListStacksResult.StackSummaries.member[0] missing (expected a summary with StackName, StackId, StackStatus 'UPDATE_COMPLETE', CreationTime, LastUpdatedTime, LastOperations.member {OperationId, OperationType 'UPDATE_STACK'} and DriftInformation.StackDriftStatus 'NOT_CHECKED'; got None).
Cause 9 (cfn-resource-drifts-status-filter-count-edge#task#7): StackResourceDrifts.member.PropertyDifferences missing; ActualProperties expected '{"Value":...,"Type":...,"Tags":{...},"Name":...}' but got the provider read-back '{"Name":...,"Type":...,"Value":...,"Version":1,"LastModifiedDate":...,"ARN":...,"DataType":"text"}'; ExpectedProperties expected to include the declared Tags but got '{"Name":...,"Type":...,"Value":...}'.
Smithy references: StackInstance {ParameterOverrides, OrganizationalUnitId, LastOperationId}; StackSetOperation {OperationPreferences, StatusDetails}; StackSetOperationStatusDetails {Stages, TotalAccountsCount, TotalStackInstancesCount, FailedStackInstancesCount}; StackSummary {DriftInformation, LastOperations}; DescribeTypeRegistration output {ProgressStatus, Description, TypeArn, TypeVersionArn}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay cloudformation-stack-instance-describe-and-resource-drift steps task#8, task#11, task#12 and task#15 (create a stack set, create an instance, run an operation, then describe the instance / operation / instance resource drifts) and diff the XML bodies against the recorded ones: OrganizationalUnitId, ParameterOverrides, OperationPreferences, StatusDetails.Stages, StatusDetails.TotalAccountsCount, PropertyDifferences and PhysicalResourceIdContext are absent, and LastOperationId does not match the operation id returned by the last operation.
3. Replay cloudformation-stack-set-operations-paged-one-per-page steps task#6 and task#7 and diff each ListStackSetOperations summary.
4. Replay cloudformation-module-type-version-default-selection step task#5 and look for DescribeTypeRegistrationResult.Description.
5. Replay cfn-stack-and-event-timestamps-utc-iso8601 step task#5 and check ListStacks for the UPDATE_COMPLETE stack's summary.
6. Replay cfn-resource-drifts-status-filter-count-edge step task#7 and compare ExpectedProperties/ActualProperties/PropertyDifferences with the recorded drift snapshot.
