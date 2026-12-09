Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-automation-rate-control-target-forms
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-automation-rate-control-target-forms ssm-compliance-items-filter-name-not-defined ssm-get-ops-summary-unknown-type-name ssm-instance-information-filter-key-outside-vocabulary ssm-parameter-label-naming-rules-reported-invalid ssm-patch-group-states-non-integer-filter-value ssm-resource-compliance-summaries-unknown-filter-key ssm-update-association-refuses-bad-schedule-parameters-target-maps-and-document-type ssm-update-document-content-refusals
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|StartAutomationExecution|4xx->4xx|$.Message
Issue-Key: ssm|StartAutomationExecution|4xx->4xx|$.__type
Issue-Key: ssm|ListComplianceItems|4xx->4xx|$.Message
Issue-Key: ssm|ListComplianceItems|4xx->4xx|$.__type
Issue-Key: ssm|GetOpsSummary|4xx->4xx|$.Message
Issue-Key: ssm|GetOpsSummary|4xx->4xx|$.__type
Issue-Key: ssm|DescribeInstanceInformation|4xx->4xx|$.__type
Issue-Key: ssm|GetParameter|4xx->4xx|$.__type
Issue-Key: ssm|GetParameter|4xx->4xx|$.message
Issue-Key: ssm|DescribeInstancePatchStatesForPatchGroup|4xx->4xx|$.Message
Issue-Key: ssm|DescribeInstancePatchStatesForPatchGroup|4xx->4xx|$.__type
Issue-Key: ssm|ListResourceComplianceSummaries|4xx->4xx|$.Message
Issue-Key: ssm|ListResourceComplianceSummaries|4xx->4xx|$.__type
Issue-Key: ssm|UpdateAssociation|4xx->4xx|$.Message
Issue-Key: ssm|UpdateAssociation|4xx->4xx|$.__type
Issue-Key: ssm|UpdateDocument|4xx->4xx|$.Message
Issue-Key: ssm|UpdateDocument|4xx->4xx|$.__type
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM refusals carry the wrong error code, so clients branch on an error AWS never returns

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpsSummary

## Description
Nine net-new causes: the emulator refuses with the right HTTP status but the wrong modeled error code in __type (and, in most, a message of its own). An error code is a requirement - clients and SDK retry/branch logic key on it.

Cause 1 of 9: StartAutomationExecution reports InvalidTarget for an invalid target VALUE.
AWS: Smithy: StartAutomationExecution models both InvalidTarget and InvalidAutomationExecutionParametersException (client, httpError 400). For a target whose VALUE is not acceptable for the key, the recording shows "__type": "InvalidAutomationExecutionParametersException" with Message 'Invalid target value for key InstanceIds' - fixed text 'Invalid target value for key ' + the target key from the request.
Emulator: "__type": "InvalidTarget" with Message 'Targets resolved no resource in this Region to run the automation for'.
Why: the emulator reports an empty-resolution condition where AWS reports a parameter-shape refusal, so a client cannot tell a malformed request from a target that matched nothing.
Fix: StartAutomationExecution target validation (classify value-shape failures as InvalidAutomationExecutionParametersException before resolution).
Traces: ssm-automation-rate-control-target-forms#task#3 (cluster also covers task#4)

Cause 2 of 9: ListComplianceItems reports ValidationException for an undefined filter attribute.
AWS: Smithy: ListComplianceItems models InvalidFilter (client, httpError 400); recorded "__type": "InvalidFilter" with Message "Attribute name 'Colour' is not defined for the given type" - fixed text "Attribute name '" + the requested filter key + "' is not defined for the given type".
Emulator: "__type": "ValidationException" and no Message member at all.
Why: the modeled error is replaced by a generic one and the diagnostic naming the attribute disappears.
Fix: ListComplianceItems filter validation and its error mapping.
Traces: ssm-compliance-items-filter-name-not-defined#task#2 (cluster also covers task#3)

Cause 3 of 9: GetOpsSummary reports InvalidAggregatorException for an invalid type NAME.
AWS: Smithy: GetOpsSummary models InvalidTypeNameException and InvalidAggregatorException separately (both client, 400). For an unknown resource type name the recording shows "__type": "InvalidTypeNameException" with Message 'Resource type name [<name>] is invalid. Type name is case sensitive, such as AWS:OPsITeM is invalid;  Type name must start with either 'AWS:' or 'Custom:';  Custom inventory type name must satisfy regular expression pattern: ^(Custom:)([a-zA-Z0-9]{3,93})$' - the only variable part is the bracketed type name from the request.
Emulator: "__type": "InvalidAggregatorException" with Message "The specified aggregator isn't valid for the group type. Verify that the aggregator you provided is supported."
Why: a bad type name is reported as a bad aggregator, so the caller fixes the wrong field.
Fix: GetOpsSummary validation ordering (validate TypeName before the aggregator and raise InvalidTypeNameException).
Traces: ssm-get-ops-summary-unknown-type-name#task#3

Cause 4 of 9: DescribeInstanceInformation reports ValidationException for a filter key outside the legacy vocabulary.
AWS: Smithy: DescribeInstanceInformation models InvalidInstanceInformationFilterValue and InvalidFilterKey (client, 400); recorded "__type": "InvalidInstanceInformationFilterValue".
Emulator: "__type": "ValidationException".
Why: clients that catch the modeled InvalidInstanceInformationFilterValue never see it.
Fix: DescribeInstanceInformation filter validation error mapping.
Traces: ssm-instance-information-filter-key-outside-vocabulary#task#3

Cause 5 of 9: GetParameter reports ParameterVersionNotFound for a label that breaks the label grammar.
AWS: recorded "__type": "ValidationException" with message 'Invalid label format awsrelease. A label name can\'t be prefixed with numbers, "ssm", or "aws" (case-insensitive). You can specify letters, numbers, and the following symbols: period (.), dash (-), or underscore (_).' - fixed text with the offending label taken from the request.
Emulator: "__type": "ParameterVersionNotFound" with message 'Systems Manager could not find a version of <name> that has the specified label, <label>. Verify the parameter label and try again.'
Why: a grammatically invalid label is reported as a missing version, so a client retries a lookup that can never succeed instead of correcting the label.
Fix: GetParameter label handling (validate the label grammar before resolving a version).
Traces: ssm-parameter-label-naming-rules-reported-invalid#task#6

Cause 6 of 9: DescribeInstancePatchStatesForPatchGroup reports ValidationException for a non-integer filter value.
AWS: recorded "__type": "InvalidFilter" with Message 'Inventory filter with attribute MissingCount has input data (several) with an incorrect type.' - fixed text 'Inventory filter with attribute ' + the filter key + ' has input data (' + the submitted value + ') with an incorrect type.'
Emulator: "__type": "ValidationException" and no Message.
Why: the modeled filter error and the diagnostic naming the attribute and value are both lost.
Fix: DescribeInstancePatchStatesForPatchGroup filter validation and error mapping.
Traces: ssm-patch-group-states-non-integer-filter-value#task#2

Cause 7 of 9: ListResourceComplianceSummaries reports ValidationException for an unknown filter key.
AWS: recorded "__type": "InvalidFilter" with Message "Attribute name 'ResourceColour' is not defined for the given type" - fixed text as in Cause 2, with the key from the request.
Emulator: "__type": "ValidationException", no Message.
Why: same as Cause 2, on the compliance-summary path.
Fix: ListResourceComplianceSummaries filter validation and error mapping.
Traces: ssm-resource-compliance-summaries-unknown-filter-key#task#2

Cause 8 of 9: UpdateAssociation reports InvalidTargetMaps where AWS reports InvalidParameters.
AWS: Smithy: CreateAssociation/UpdateAssociation model both InvalidParameters and InvalidTargetMaps (client, 400). For TargetMaps supplied on a non-Automation association the recording shows "__type": "InvalidParameters" with Message 'Target Maps only support in Automation' (entirely fixed text).
Emulator: "__type": "InvalidTargetMaps" with Message "Both Targets and TargetMaps can't be specified together".
Why: the emulator states a co-occurrence rule AWS does not apply here; the real rule is that TargetMaps is Automation-only, so a client rewrites the request the wrong way.
Fix: UpdateAssociation validation (document-type gate on TargetMaps, raising InvalidParameters).
Traces: ssm-update-association-refuses-bad-schedule-parameters-target-maps-and-document-type#task#6 (cluster also covers task#7)

Cause 9 of 9: UpdateDocument reports InvalidDocumentSchemaVersion for unparsable content.
AWS: Smithy: UpdateDocument models InvalidDocumentContent and InvalidDocumentSchemaVersion separately. For content whose schemaVersion value is not a known version the recording shows "__type": "InvalidDocumentContent" with Message 'Document schema version is invalid. Value: 9.9 at Line: 1, Column: 26' - fixed text 'Document schema version is invalid. Value: ' + the submitted value + ' at Line: <line>, Column: <column>'.
Emulator: "__type": "InvalidDocumentSchemaVersion" with Message "Document schema version '9.9' isn't supported for a Command document; the supported schema versions are 1.2, 2.0, 2.2".
Why: AWS treats this as a content-parse failure (position included); the emulator's substituted code and wording change which error a client handles.
Fix: UpdateDocument content validation error mapping.
Traces: ssm-update-document-content-refusals#task#4

## Evidence
Replay of simparity-wire-aws-v1, status matched at 400 but __type (and usually the message) diverged:
1. StartAutomationExecution: InvalidAutomationExecutionParametersException / 'Invalid target value for key InstanceIds' -> InvalidTarget / 'Targets resolved no resource in this Region to run the automation for' (2 steps).
2. ListComplianceItems: InvalidFilter / "Attribute name 'Colour' is not defined for the given type" -> ValidationException / Message missing (2 steps).
3. GetOpsSummary: InvalidTypeNameException / 'Resource type name [AWS:NoSuchOpsDataType] is invalid...' -> InvalidAggregatorException / "The specified aggregator isn't valid for the group type...".
4. DescribeInstanceInformation: InvalidInstanceInformationFilterValue -> ValidationException.
5. GetParameter: ValidationException / 'Invalid label format awsrelease...' -> ParameterVersionNotFound / 'Systems Manager could not find a version...'.
6. DescribeInstancePatchStatesForPatchGroup: InvalidFilter / 'Inventory filter with attribute MissingCount has input data (several) with an incorrect type.' -> ValidationException / Message missing.
7. ListResourceComplianceSummaries: InvalidFilter / "Attribute name 'ResourceColour' is not defined for the given type" -> ValidationException / Message missing.
8. UpdateAssociation: InvalidParameters / 'Target Maps only support in Automation' -> InvalidTargetMaps / "Both Targets and TargetMaps can't be specified together" (2 steps).
9. UpdateDocument: InvalidDocumentContent / 'Document schema version is invalid. Value: 9.9 at Line: 1, Column: 26' -> InvalidDocumentSchemaVersion / "Document schema version '9.9' isn't supported...".

## Steps to Reproduce
Replay the corpus and inspect ssm-automation-rate-control-target-forms#task#3, ssm-compliance-items-filter-name-not-defined#task#2, ssm-get-ops-summary-unknown-type-name#task#3, ssm-instance-information-filter-key-outside-vocabulary#task#3, ssm-parameter-label-naming-rules-reported-invalid#task#6, ssm-patch-group-states-non-integer-filter-value#task#2, ssm-resource-compliance-summaries-unknown-filter-key#task#2, ssm-update-association-refuses-bad-schedule-parameters-target-maps-and-document-type#task#6, ssm-update-document-content-refusals#task#4.
