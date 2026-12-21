Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-get-patch-baseline-id-length-129-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-get-patch-baseline-id-length-129-refused ssm-effective-patches-baseline-id-and-page-size-ceilings get-maintenance-window-task-ids-checked-against-their-patterns update-maintenance-window-task-ids-one-past-fixed-length ssm-describe-document-name-and-version-pattern ssm-list-document-versions-name-pattern-edge ssm-list-compliance-items-filter-key-length-bounds ssm-create-document-type-and-format-outside-enum ssm-describe-patch-baselines-max-results-101-refused ssm-automation-rate-control-target-forms ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|GetPatchBaseline|4xx->4xx|$.Message
Issue-Key: ssm|GetPatchBaseline|4xx->4xx|$.__type
Issue-Key: ssm|DescribeEffectivePatchesForPatchBaseline|4xx->4xx|$.Message
Issue-Key: ssm|DescribeEffectivePatchesForPatchBaseline|4xx->4xx|$.__type
Issue-Key: ssm|GetMaintenanceWindowTask|4xx->4xx|$.Message
Issue-Key: ssm|UpdateMaintenanceWindowTask|4xx->4xx|$.Message
Issue-Key: ssm|DescribeDocument|4xx->4xx|$.Message
Issue-Key: ssm|DescribeDocument|4xx->4xx|$.__type
Issue-Key: ssm|ListDocumentVersions|4xx->4xx|$.Message
Issue-Key: ssm|ListDocumentVersions|4xx->4xx|$.__type
Issue-Key: ssm|ListComplianceItems|4xx->4xx|$.__type
Issue-Key: ssm|ListComplianceItems|4xx->4xx|$.message
Issue-Key: ssm|CreateDocument|4xx->4xx|$.message
Issue-Key: ssm|DescribePatchBaselines|4xx->4xx|$.message
Issue-Key: ssm|StartAutomationExecution|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 24cc10a71abceb75e08f4c31e5a161f482dd3db6

# ssm: refusals answer the wrong error code and name the wrong resource (10 causes)

> _Note: this issue was identified against the code base at commit `24cc10a71abceb75e08f4c31e5a161f482dd3db6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPatchBaseline

## Description
SHARED FAULT: these refusals carry AWS's HTTP status but the wrong error code (`__type`) and/or a message that names the wrong resource or is reworded. A client branching on the error code takes the wrong branch, and a client that retries or recreates on "does not exist" does the wrong thing.

Cause 1 of 10: GetPatchBaseline — an id that is not a baseline id/ARN must be AccessDeniedException, not DoesNotExistException.
AWS: recorded 400 body {"__type": "AccessDeniedException", "Message": "One or more request parameters are invalid. Invalid ARN."}. Fixed text: "One or more request parameters are invalid. Invalid ARN." (no variable part).
Emulator: 400 {"__type": "DoesNotExistException", "Message": "Patch Baseline to be retrieved does not exist."}.
Why: a malformed BaselineId is an authorization/ARN-shape refusal at AWS; reporting it as "does not exist" tells a client the baseline was deleted and it will try to recreate it.
Fix: GetPatchBaseline's handler — classify a BaselineId that is not a well-formed baseline id or ARN as AccessDeniedException before the state lookup.
Traces: ssm-get-patch-baseline-id-length-129-refused#task#2.

Cause 2 of 10: DescribeEffectivePatchesForPatchBaseline — same misclassification.
AWS: 400 {"__type": "AccessDeniedException", "Message": "One or more request parameters are invalid. Invalid ARN."}.
Emulator: 400 {"__type": "DoesNotExistException", "Message": "Patch Baseline to be retrieved does not exist."}.
Fix: the same ARN-shape gate in DescribeEffectivePatchesForPatchBaseline's handler.
Traces: ssm-effective-patches-baseline-id-and-page-size-ceilings#task#4.

Cause 3 of 10: GetMaintenanceWindowTask — the not-found message names the maintenance window instead of the task.
AWS: 400 Message = "Maintenance window task <windowTaskId> does not exist" — fixed text "Maintenance window task " + the WindowTaskId from the request + " does not exist". Smithy: GetMaintenanceWindowTask errors include DoesNotExistException.
Emulator: "Maintenance window <windowId> does not exist" — it substitutes the window id and drops the word "task".
Why: the client cannot tell whether the window or the task is missing, which are different remediations.
Fix: GetMaintenanceWindowTask's not-found path — key the message on WindowTaskId when the window exists but the task does not.
Traces: get-maintenance-window-task-ids-checked-against-their-patterns#task#3.

Cause 4 of 10: UpdateMaintenanceWindowTask — same wrong-resource message.
AWS: "Maintenance window task <windowTaskId> does not exist".
Emulator: "Maintenance window <windowId> does not exist".
Fix: as cause 3, in UpdateMaintenanceWindowTask.
Traces: update-maintenance-window-task-ids-one-past-fixed-length#task#3.

Cause 5 of 10: DescribeDocument on an absent (but syntactically legal) document name — wrong error class and no message.
AWS: 400 {"__type": "InvalidDocument", "Message": "Document with name <name> does not exist."} — fixed text "Document with name " + the requested Name + " does not exist.". Smithy: DescribeDocument declares InvalidDocument.
Emulator: 400 {"__type": "ValidationException"} with no Message member at all.
Why: the modelled InvalidDocument is the error SDKs catch for a missing document; ValidationException makes it look like a malformed request.
Fix: DescribeDocument's handler — a name that passes validation but resolves to nothing must raise InvalidDocument with that message.
Traces: ssm-describe-document-name-and-version-pattern#task#4.

Cause 6 of 10: ListDocumentVersions on an absent document — same substitution.
AWS: 400 {"__type": "InvalidDocument", "Message": "Document with name <name> does not exist."}.
Emulator: 400 {"__type": "ValidationException"}, Message absent.
Fix: as cause 5, in ListDocumentVersions.
Traces: ssm-list-document-versions-name-pattern-edge#task#6.

Cause 7 of 10: ListComplianceItems with an over-long filter key — wrong error class and emulator-authored message.
AWS: 400 {"__type": "ValidationException", "message": "A validation exception occurred, please re-check input values."} — fixed text, no variable part.
Emulator: 400 {"__type": "InvalidFilter", "message": "Attribute name '<key>' is not defined for the given type"}.
Why: AWS refuses the request shape; the emulator instead reports a semantic filter error, so a client that catches InvalidFilter to fall back to an unfiltered list never sees the real fault.
Fix: ListComplianceItems' filter validation — enforce the filter-key length bound as a ValidationException before the attribute-name lookup.
Traces: ssm-list-compliance-items-filter-key-length-bounds#task#3.

Cause 8 of 10: CreateDocument with a DocumentType outside the enum — the clause is the generic enum-set clause instead of AWS's documentType wording.
AWS: 400 message = "1 validation error detected: Value at 'documentType' failed to satisfy constraint: Member is not a valid documentType" — fixed text, member name is the variable part.
Emulator: "1 validation error detected: Value at 'documentType' failed to satisfy constraint: Member must satisfy enum value set: [Automation.ChangeTemplate, AutoApprovalPolicy, ...]" — it enumerates the whole modelled DocumentType set.
Why: the emitted list is an API-surface disclosure AWS does not make here, and the text differs from the refusal clients assert on.
Fix: CreateDocument's DocumentType validation — emit the "Member is not a valid documentType" clause.
Traces: ssm-create-document-type-and-format-outside-enum#task#1.

Cause 9 of 10: DescribePatchBaselines with a repeated filter key — AWS reports the duplicate key, not a list-length violation.
AWS: 400 message = one "<FILTER_KEY> should not be specified more than one time." sentence per offending duplicate, joined by ",\n" (here five lines of "NAME_PREFIX should not be specified more than one time."). Fixed text "<key> should not be specified more than one time."; the variable part is the filter key.
Emulator: "1 validation error detected: Value '[PatchOrchestratorFilter(key=NAME_PREFIX, values=[...]), ...]' at 'filters' failed to satisfy constraint: Member must have length less than or equal to 5" — it reports the list bound and dumps the whole filter list, including a Java-style debug rendering of internal structs.
Why: the request is refused for the wrong reason, so a client that de-duplicates its filters is told to shorten the list instead.
Fix: DescribePatchBaselines' filter validation — detect duplicate filter keys and emit one sentence per duplicate before the list-length check.
Traces: ssm-describe-patch-baselines-max-results-101-refused#task#4.

Cause 10 of 10: StartAutomationExecution — the permitted-target-key enumeration is truncated mid-word.
AWS: 400 Message = "Target key can have only following values : ParameterValues, ResourceGroup or begin with tag:, AWS::EC2::Instance, InstanceIds, instanceids, CloudConnector, AzureCloudConnector, GcpCloudConnector".
Emulator: the same sentence truncated to "... InstanceIds, instanceids, CloudConnect" — the list ends mid-token and omits AzureCloudConnector and GcpCloudConnector.
Why: the message is the documentation a client reads to pick a legal target key; truncated, it names a key ("CloudConnect") that does not exist and hides two that do.
Fix: StartAutomationExecution's target validation — the permitted-key list is a fixed string and must be emitted whole.
Traces: ssm-automation-rate-control-target-forms#task#4 (also ssm-automation-typed-parameters-resolve-into-script-and-refuse-malformed#task#5).

## Evidence
Representative (GetPatchBaseline, ssm-get-patch-baseline-id-length-129-refused#task#2): expected 400 {"__type": "AccessDeniedException", "Message": "One or more request parameters are invalid. Invalid ARN."}; actual 400 {"__type": "DoesNotExistException", "Message": "Patch Baseline to be retrieved does not exist."}. DescribeEffectivePatchesForPatchBaseline (task#4) reproduces it verbatim. GetMaintenanceWindowTask (task#3): expected Message 'Maintenance window task 0123456F-89AB-4CDE-8F01-23456789ABCD does not exist', actual 'Maintenance window mw-0123456789abcdef0 does not exist'. DescribeDocument (task#4) / ListDocumentVersions (task#6): expected __type 'InvalidDocument' + 'Document with name <name> does not exist.', actual __type 'ValidationException' and no Message. ListComplianceItems (task#3): expected __type 'ValidationException' + 'A validation exception occurred, please re-check input values.', actual __type 'InvalidFilter' + "Attribute name 'KKKK...' is not defined for the given type". DescribePatchBaselines (task#4): expected five repetitions of 'NAME_PREFIX should not be specified more than one time.', actual a 'filters' length-bound clause containing a PatchOrchestratorFilter(...) debug dump. StartAutomationExecution (task#4): expected list ends '...CloudConnector, AzureCloudConnector, GcpCloudConnector', actual ends '...CloudConnect'.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (trace set simparity-wire-aws-v1).
2. GetPatchBaseline / DescribeEffectivePatchesForPatchBaseline with a 129-char BaselineId -> expect AccessDeniedException 'One or more request parameters are invalid. Invalid ARN.', observe DoesNotExistException.
3. GetMaintenanceWindowTask / UpdateMaintenanceWindowTask with an existing WindowId and an unknown WindowTaskId -> the message names the window, not the task.
4. DescribeDocument / ListDocumentVersions with a legal but unknown document name -> observe ValidationException with no Message instead of InvalidDocument.
5. ListComplianceItems with a 200-char filter key; DescribePatchBaselines with the same filter key repeated six times; CreateDocument with DocumentType='NotAType'; StartAutomationExecution with an illegal target key — compare each refusal with the recorded body.
