Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-create-document-reserved-name-prefixes
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-create-document-reserved-name-prefixes ssm-create-document-schema-2-2-plugin-and-type-refusals ssm-create-document-schema-version-by-document-type ssm-create-document-type-format-pairings-refused ssm-deregister-patch-group-baseline-id-length-edge ssm-inventory-schema-type-name-and-page-size-bounds ssm-put-parameter-advanced-tier-policy-attribute-refusals ssm-put-parameter-empty-policy-array-needs-advanced-tier ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count ssm-describe-maintenance-windows-page-size-and-filter-count-edges ssm-describe-patch-properties-page-size-edge ssm-maintenance-window-targets-window-id-and-filters-length
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|CreateDocument|2xx->4xx|$.DocumentDescription
Issue-Key: ssm|CreateDocument|2xx->4xx|status
Issue-Key: ssm|DescribeDocument|4xx->2xx|$.Message
Issue-Key: ssm|DescribeDocument|4xx->2xx|$.__type
Issue-Key: ssm|DescribeDocument|4xx->2xx|status
Issue-Key: ssm|CreateDocument|4xx->2xx|$.message
Issue-Key: ssm|DeregisterPatchBaselineForPatchGroup|4xx->2xx|$.Message
Issue-Key: ssm|GetInventorySchema|4xx->2xx|$.Message
Issue-Key: ssm|GetInventorySchema|4xx->2xx|$.__type
Issue-Key: ssm|GetInventorySchema|4xx->2xx|status
Issue-Key: ssm|PutParameter|4xx->2xx|$.message
Issue-Key: ssm|DescribeMaintenanceWindowExecutionTasks|2xx->4xx|$.WindowExecutionTaskIdentities
Issue-Key: ssm|DescribeMaintenanceWindowExecutionTasks|2xx->4xx|status
Issue-Key: ssm|DescribeMaintenanceWindows|2xx->4xx|$.WindowIdentities
Issue-Key: ssm|DescribeMaintenanceWindows|2xx->4xx|status
Issue-Key: ssm|DescribePatchProperties|2xx->4xx|$.Properties
Issue-Key: ssm|DescribePatchProperties|2xx->4xx|status
Issue-Key: ssm|DescribeMaintenanceWindowTargets|2xx->4xx|$.Targets
Issue-Key: ssm|DescribeMaintenanceWindowTargets|2xx->4xx|status
Issue-Related: 20261209T123728Z-ssm-input-validation-absent-refusals-aws-returns-400.md
Issue-Related: 20261219T095403Z-ssm-accept-refuse-verdicts-invert-on-parameter-and.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: a21b051c1de14de3855045ef93d9836f72d1a3fc

# SSM accept/refuse verdict inverts across document, patch, inventory, parameter and maintenance-window requests

> _Note: this issue was identified against the code base at commit `a21b051c1de14de3855045ef93d9836f72d1a3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDocument

## Description
10 net-new causes, all one shared fault: the emulator's SSM request-admission decision is inverted relative to AWS. Five document/patch/inventory/parameter requests that AWS refuses with a 400 are accepted with 200 and no error body, and five document and maintenance-window requests that AWS serves with 200 are refused with a 400. Each cause is independent and must be closed separately.

Cause 1 of 10 — CreateDocument refuses a document name that is not reserved (fixture ssm-create-document-reserved-name-prefixes, step task#6).
AWS: Smithy: CreateDocument.Name @required, target DocumentName @pattern ^[a-zA-Z0-9_\-.]{3,128}$; CreateDocument's modeled client errors are DocumentAlreadyExists, DocumentLimitExceeded, InvalidDocumentContent, InvalidDocumentSchemaVersion, MaxDocumentSizeExceeded, NoLongerSupportedException and TooManyUpdates — none of which covers a name prefix. AWS reserves only the exact `aws-`, `amazon` and `amzn` document-name prefixes; a name that merely starts with those letters followed by other characters (the recording uses an `awsx-` prefixed name) is a legal customer document name, so AWS answers 200 and returns DocumentDescription with the requested Name, Owner = the caller's account, DocumentType Command, SchemaVersion 2.2, DocumentFormat JSON, DefaultVersion/DocumentVersion/LatestVersion '1' and Status 'Creating'.
Emulator: 400, with no DocumentDescription member in the body.
Why: a client cannot create any document whose name begins with a string the emulator mistakes for a reserved prefix; the document never exists, so every later association, Run Command or maintenance-window task that names it fails too.
Fix: the reserved-name-prefix check in the CreateDocument handler's validation — it must match the reserved prefixes AWS actually reserves, not any name beginning with those letters.

Cause 2 of 10 — DescribeDocument answers 200 for a document that does not exist (fixture ssm-create-document-schema-2-2-plugin-and-type-refusals, step task#3).
AWS: Smithy: DescribeDocument error InvalidDocument (client, HTTP 400). The message is the fixed text "Document with name <name> does not exist." where <name> is the request's Name member, taken verbatim from the request.
Emulator: 200, with no __type and no Message — a document body is served for a name that was never created.
Why: a client cannot tell a created document from an absent one, so a read-after-create guard passes on a document that does not exist and subsequent operations on it fail in unrelated ways.
Fix: the DescribeDocument handler's document lookup/state — a miss must raise InvalidDocument rather than synthesise a body. Hypothesis: these reads follow CreateDocument calls AWS refused and the emulator accepted (cause 3), so the name is present in emulator state; the lookup itself may also be too permissive and should be checked independently.

Cause 3 of 10 — CreateDocument accepts an invalid DocumentType/DocumentFormat pairing (fixture ssm-create-document-type-format-pairings-refused, step task#1).
AWS: recorded behavior only (CreateDocument does not model ValidationException; Smithy: DocumentFormat enum = YAML|JSON|TEXT, so the value passes constraint validation and the refusal is a handler-level pairing check). AWS answers 400 with __type 'ValidationException' and message 'Invalid document format: TEXT' — fixed text "Invalid document format: " followed by the DocumentFormat value taken from the request.
Emulator: 200, with no __type and no message — the document is created.
Why: a client that relies on AWS rejecting an unsupported type/format pairing gets a document the real service would never have stored, and the mismatch only surfaces later when the content cannot be executed.
Fix: the CreateDocument handler's DocumentType/DocumentFormat pairing validation.

Cause 4 of 10 — DeregisterPatchBaselineForPatchGroup accepts a baseline id AWS rejects as a malformed ARN (fixture ssm-deregister-patch-group-baseline-id-length-edge, step task#4).
AWS: recorded behavior only (the operation models only InvalidResourceId and InternalServerError; Smithy: BaselineId @required @length 20..128 @pattern ^[a-zA-Z0-9_\-:/]{20,128}$, so the probe value satisfies the constraints and the refusal is a handler-level ARN check). AWS answers 400 with __type 'AccessDeniedException' and Message 'One or more request parameters are invalid. Invalid ARN.' — this message is entirely fixed text and interpolates nothing from the request.
Emulator: 200, with no __type and no Message.
Why: a client treating a non-error as proof the patch group was detached from that baseline proceeds on a deregistration that never happened.
Fix: the DeregisterPatchBaselineForPatchGroup handler's BaselineId ARN validation.

Cause 5 of 10 — GetInventorySchema accepts an invalid custom typeName (fixture ssm-inventory-schema-type-name-and-page-size-bounds, step task#1).
AWS: Smithy: GetInventorySchema error InvalidTypeNameException (client, HTTP 400); input TypeName target InventoryItemTypeNameFilter @length 0..100. AWS answers 400 with __type 'InvalidTypeNameException' and Message whose fixed text is "Invalid typeName specified: <typeName>. In order to get sub inventory type schema, the specified typeName has to be a valid parent type, for example, AWS:ComplianceItem." — <typeName> is the request's TypeName value; the rest of the sentence, including the AWS:ComplianceItem example, is fixed.
Emulator: 200, with no __type and no Message.
Why: a client probing which inventory types it may query is told every type name is valid, so it builds inventory queries against type names the real service rejects.
Fix: the GetInventorySchema handler's TypeName validation.

Cause 6 of 10 — PutParameter accepts an invalid parameter policy (fixture ssm-put-parameter-advanced-tier-policy-attribute-refusals, step task#1; same cluster covers ssm-put-parameter-empty-policy-array-needs-advanced-tier#task#1).
AWS: Smithy: PutParameter errors InvalidPolicyAttributeException and IncompatiblePolicyException (client, HTTP 400); input Policies target ParameterPolicies @length 1..4096, Tier target ParameterTier. AWS answers 400 with __type 'InvalidPolicyAttributeException' and message 'Attribute Before must be a positive integer.' — fixed text "Attribute <attribute> must be a positive integer." naming the offending policy attribute from the submitted policy document.
Emulator: 200, with no __type and no message — the parameter is written with the invalid policy attached.
Why: a parameter is stored carrying a policy the real service would never accept, so expiration/notification behaviour a client depends on silently never applies, and the request that should have been corrected at write time succeeds.
Fix: the PutParameter handler's parameter-policy validation (attribute types and the Standard/Advanced tier compatibility rule).

Cause 7 of 10 — DescribeMaintenanceWindowExecutionTasks refuses a valid request (fixture ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count, step task#3).
AWS: Smithy: input WindowExecutionId @required @length 36..36 @pattern ^[0-9a-fA-F]{8}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{12}$, Filters @length 0..5, MaxResults @range 10..100; the only modeled errors are DoesNotExistException and InternalServerError. A request at those constraint edges for a window execution with no matching tasks is served 200 with WindowExecutionTaskIdentities: [].
Emulator: 400 and no WindowExecutionTaskIdentities member.
Why: a client paging at the modeled MaxResults/filter-count bounds gets an error where AWS gives it an answer, so maintenance-window task enumeration cannot run at the documented limits.
Fix: the DescribeMaintenanceWindowExecutionTasks handler's input validation — its accepted MaxResults/Filters bounds must match the modeled @range 10..100 and @length 0..5, and an empty result must be 200 with an empty list.

Cause 8 of 10 — DescribeMaintenanceWindows refuses a valid request (fixture ssm-describe-maintenance-windows-page-size-and-filter-count-edges, step task#4).
AWS: Smithy: input Filters @length 0..5, MaxResults @range 10..100; DescribeMaintenanceWindows models NO client error at all (only InternalServerError), so a 4xx is never a correct answer for it. AWS answers 200 with WindowIdentities listing the caller's windows (Cutoff, Description, Duration, Enabled, Name, NextExecutionTime, Schedule, StartDate, WindowId).
Emulator: 400 and no WindowIdentities member.
Why: listing maintenance windows at the modeled page-size or filter-count bounds fails outright, so a client cannot enumerate its windows.
Fix: the DescribeMaintenanceWindows handler's input validation / page-size bounds.

Cause 9 of 10 — DescribePatchProperties refuses a valid MaxResults edge (fixture ssm-describe-patch-properties-page-size-edge, step task#2).
AWS: Smithy: input OperatingSystem @required, Property @required, MaxResults @range 1..50; DescribePatchProperties models NO client error (only InternalServerError). AWS answers 200 with Properties — for the severity property, the list of severity names the catalog defines.
Emulator: 400 and no Properties member.
Why: the patch-property catalog cannot be read at the modeled page-size bound, so a client cannot discover the valid classification/severity values it must supply to patch-baseline calls.
Fix: the DescribePatchProperties handler's MaxResults bound.

Cause 10 of 10 — DescribeMaintenanceWindowTargets refuses a valid request (fixture ssm-maintenance-window-targets-window-id-and-filters-length, step task#5).
AWS: Smithy: input WindowId @required @length 20..20 @pattern ^mw-[0-9a-f]{17}$, Filters @length 0..5, MaxResults @range 10..100; modeled errors are DoesNotExistException and InternalServerError only. For an existing window AWS answers 200 with Targets, each entry carrying WindowId, WindowTargetId, Name, OwnerInformation, ResourceType and Targets.
Emulator: 400 and no Targets member.
Why: a client cannot read back the targets it registered on a window at the modeled WindowId/filter bounds.
Fix: the DescribeMaintenanceWindowTargets handler's input validation / filter-count bound.

Related but NOT covering these: open issues 20261209T123728Z-ssm-input-validation-absent-refusals-aws-returns-400.md, 20261209T123728Z-ssm-refuses-requests-aws-serves-valid-automation-parameter.md and 20261219T095403Z-ssm-accept-refuse-verdicts-invert-on-parameter-and.md describe the same family of faults on different operations; the replay reports every cause above as unowned by any open issue.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (493 fixtures, 2874 steps, 93.4%), 10 unowned divergence clusters, all service=ssm, stub_path empty, owned_by empty.

AWS refuses, emulator accepts 200:
- DescribeDocument ssm-create-document-schema-2-2-plugin-and-type-refusals#task#3 (6 steps): expected 400 __type 'InvalidDocument', Message 'Document with name <name> does not exist.'; got 200, __type missing, Message missing.
- CreateDocument ssm-create-document-type-format-pairings-refused#task#1 (2 steps): expected 400 __type 'ValidationException', message 'Invalid document format: TEXT'; got 200, both missing.
- DeregisterPatchBaselineForPatchGroup ssm-deregister-patch-group-baseline-id-length-edge#task#4: expected 400 __type 'AccessDeniedException', Message 'One or more request parameters are invalid. Invalid ARN.'; got 200, both missing.
- GetInventorySchema ssm-inventory-schema-type-name-and-page-size-bounds#task#1: expected 400 __type 'InvalidTypeNameException', Message 'Invalid typeName specified: <typeName>. In order to get sub inventory type schema, the specified typeName has to be a valid parent type, for example, AWS:ComplianceItem.'; got 200, both missing.
- PutParameter ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#1 (2 steps): expected 400 __type 'InvalidPolicyAttributeException', message 'Attribute Before must be a positive integer.'; got 200, both missing.

AWS serves, emulator refuses 400:
- CreateDocument ssm-create-document-reserved-name-prefixes#task#6 (6 steps): expected 200 with DocumentDescription (DocumentType Command, SchemaVersion 2.2, DocumentFormat JSON, Status 'Creating'); got 400 with DocumentDescription missing.
- DescribeMaintenanceWindowExecutionTasks ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count#task#3: expected 200 WindowExecutionTaskIdentities []; got 400, member missing.
- DescribeMaintenanceWindows ssm-describe-maintenance-windows-page-size-and-filter-count-edges#task#4: expected 200 WindowIdentities [one window identity]; got 400, member missing.
- DescribePatchProperties ssm-describe-patch-properties-page-size-edge#task#2: expected 200 Properties [Critical, Important, Low, Medium, None]; got 400, member missing.
- DescribeMaintenanceWindowTargets ssm-maintenance-window-targets-window-id-and-filters-length#task#5: expected 200 Targets [one registered target]; got 400, member missing.

(Generated window ids, document ids, account ids and timestamps in the recordings are environment values, not requirements; the requirements asserted here are the HTTP status, the error code and the message's fixed text with its request-derived variable parts.)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Representative: fixture ssm-create-document-reserved-name-prefixes, step task#6 — CreateDocument with a customer document name beginning with a non-reserved prefix returns 400 instead of 200 + DocumentDescription.
4. Replay each bundled fixture#step listed in trace_ids to reproduce the other nine causes:
   - ssm-create-document-schema-2-2-plugin-and-type-refusals#task#3 (DescribeDocument should be 400 InvalidDocument)
   - ssm-create-document-type-format-pairings-refused#task#1 (CreateDocument should be 400 ValidationException)
   - ssm-deregister-patch-group-baseline-id-length-edge#task#4 (should be 400 AccessDeniedException)
   - ssm-inventory-schema-type-name-and-page-size-bounds#task#1 (should be 400 InvalidTypeNameException)
   - ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#1 (should be 400 InvalidPolicyAttributeException)
   - ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count#task#3 (should be 200 with an empty list)
   - ssm-describe-maintenance-windows-page-size-and-filter-count-edges#task#4 (should be 200 WindowIdentities)
   - ssm-describe-patch-properties-page-size-edge#task#2 (should be 200 Properties)
   - ssm-maintenance-window-targets-window-id-and-filters-length#task#5 (should be 200 Targets)
5. All ten clusters must pass before this issue is closed.
