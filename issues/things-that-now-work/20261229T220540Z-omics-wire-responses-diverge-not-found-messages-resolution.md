Issue-Source: trace-sweep-divergence
Issue-Trace: omics-get-reference-outside-a-live-reference-store-not-found
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-get-reference-outside-a-live-reference-store-not-found omics-start-run-out-of-bound-members-refused
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetReferenceMetadata|2xx->2xx|$.files.index.s3Etag
Issue-Key: omics|GetReferenceMetadata|2xx->2xx|$.files.source.s3Etag
Issue-Key: omics|GetReference|4xx->4xx|$.message
Issue-Key: omics|GetReferenceMetadata|4xx->4xx|$.message
Issue-Key: omics|StartRun|4xx->4xx|$.message
Issue-Key: omics|StartRun|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: omics|StartRun|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 09426fa54dedf4dc25fee7626fc51fbbde4f5ef8

# omics wire responses diverge: not-found messages, resolution precedence, auth precedence and missing reference file fields

> _Note: this issue was identified against the code base at commit `09426fa54dedf4dc25fee7626fc51fbbde4f5ef8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetReferenceMetadata, GetReference, StartRun

## Description
SIX net-new root causes in the omics emulator, all grounded in wire-fixture replay of corpus simparity-wire-aws-v1 against this checkout. Causes 1-3 are in the reference plane (GetReferenceMetadata / GetReference), causes 4-6 are in StartRun. ALL SIX must be closed before this issue is submitted.

None of these is covered by the open issues 20261212T104607Z-omics-listreferenceimportjobs-emits-an-empty-importjobs-list-where.md (a list-serialization defect in ListReferenceImportJobs), 20261213T143000Z-omics-sequence-store-s3-access-point-is-not-addressable-at-the.md (access-point addressability), 20261224T144110Z-omics-s3-access-policy-plane-diverges-default-document.md (the S3 access-policy plane) or 20261229T174209Z-omics-definition-source-and-run-parameter-validation-missing.md (definition-source mutual exclusion and workflow-parameter cross-checks). Cause 4 below touches StartRun validation too, but it is the parameters/parametersUri mutual-exclusion MESSAGE, which that behavioral issue does not mention; causes 5 and 6 are resolution/authorization precedence, not parameter validation.

=== Cause 1 of 6: GetReferenceMetadata omits s3Etag from each reference file's information ===
Fixture omics-get-reference-outside-a-live-reference-store-not-found, step task#10 (GetReferenceMetadata, HTTP 200).
AWS: a successful GetReferenceMetadata returns files.source and files.index, and each of those file-information objects carries an s3Etag field alongside the modeled totalParts/partSize/contentLength/s3Access. Smithy (services/service-com-amazonaws-omics-omics/smithy-model/com-amazonaws-omics-omics.json): GetReferenceMetadata output member files targets ReferenceFiles {source: FileInformation, index: FileInformation}; FileInformation declares totalParts, partSize, contentLength and s3Access and does NOT declare s3Etag, so for this field it is recorded behavior only - the recording shows s3Etag present on BOTH files.source and files.index of a 200 response. Its value is the S3 entity tag of the stored object, derived from the stored content, so it is a per-object value and never a literal from one recording.
Emulator: answers HTTP 200 with files.source and files.index present but s3Etag absent from both (replay: "$.files.index.s3Etag: missing", "$.files.source.s3Etag: missing").
Why: a client that keys an object's identity or cache validity off the reference file's s3Etag (conditional re-download, integrity comparison against an S3 HeadObject ETag, change detection between two metadata reads) finds the field absent and either crashes on the missing key or silently treats every reference as unchanged/unknown. The field is part of the response shape AWS serves.
Fix: the GetReferenceMetadata response serializer (and the reference-file state it reads) in the omics handler - populate s3Etag on each FileInformation it emits for files.source and files.index, from the stored object's entity tag.

=== Cause 2 of 6: GetReference reports the reference STORE missing when the reference is missing ===
Fixture omics-get-reference-outside-a-live-reference-store-not-found, step task#12 (also task#14 and task#19 in the same cluster).
AWS: GET /referencestore/{referenceStoreId}/reference/{id} against an EXISTING reference store, for a reference id that store does not hold, answers HTTP 404 ResourceNotFoundException (Smithy: GetReference declares ResourceNotFoundException, errorKind client, httpError 404; ResourceNotFoundException.message is required) with the message "The specified reference does not exist." That message is entirely fixed text - it has no variable parts taken from the request or from state. The store-missing message is a DIFFERENT message, used only when the referenceStoreId itself does not resolve.
Emulator: answers HTTP 404 but with the message "The specified reference store does not exist." - i.e. it reports the containing store as absent for a request whose store does resolve, so it never emits the reference-level message at all.
Why: the two messages distinguish two different client recovery paths. A client that reads "reference store does not exist" concludes the store id it is holding is wrong and re-creates or re-looks-up the store, when in fact the store is live and only the reference id is wrong. Callers and test suites that branch on the message text take the wrong branch, and operators chasing the error are pointed at the wrong resource.
Fix: GetReference's lookup path in the omics handler - resolve the reference store first and only fall through to the store-missing error when the store itself is absent; when the store resolves but the reference id does not, raise ResourceNotFoundException with the reference-level message above.

=== Cause 3 of 6: GetReferenceMetadata reports the reference STORE missing when the reference is missing ===
Fixture omics-get-reference-outside-a-live-reference-store-not-found, step task#13.
AWS: GET /referencestore/{referenceStoreId}/reference/{id}/metadata against an existing reference store for an id that store does not hold answers HTTP 404 ResourceNotFoundException (Smithy: GetReferenceMetadata declares ResourceNotFoundException, httpError 404) with the message "The specified reference does not exist." - entirely fixed text, same wording as cause 2.
Emulator: answers HTTP 404 with "The specified reference store does not exist."
Why: same as cause 2, on the metadata path. This is listed separately because it is a distinct operation with its own handler/lookup and the replay reports it as its own cluster: fixing GetReference alone leaves GetReferenceMetadata still misreporting.
Fix: GetReferenceMetadata's lookup path in the omics handler - same two-level resolution as cause 2 (store first, then reference), with the reference-level message when only the reference is absent.

=== Cause 4 of 6: StartRun's parameters/parametersUri refusal message is truncated ===
Fixture omics-start-run-out-of-bound-members-refused, step task#15 (also task#16 in the same cluster).
AWS: StartRun takes run parameters from exactly one of parameters (a document) or parametersUri (an s3:// URI). Smithy: StartRun input declares both parameters (RunParameters document) and parametersUri (@length 1..1093, @pattern ^s3://[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]/.+$) as independent optional members, so the mutual exclusion is service-side; the operation declares ValidationException (errorKind client, httpError 400). Recorded behavior: a StartRun carrying BOTH is refused HTTP 400 ValidationException with the message "Specify either parameters or parametersUri, not both. Use parametersUri to supply run parameters that exceed the inline size limit." - entirely fixed text, including the second sentence that tells the caller which member to keep and why.
Emulator: refuses with the right status and code but the message "Specify either parameters or parametersUri, not both." - AWS's first sentence only, with the remedial second sentence dropped.
Why: the message is the contract. Clients and suites that assert on, log or surface this text read a string AWS never emits, and a caller who hit the inline size limit loses the one sentence that tells it parametersUri is the way out - so it retries by shrinking its inline parameters instead of switching member.
Fix: the message emitted by StartRun's parameters/parametersUri mutual-exclusion check in the omics handler's StartRun validation - emit AWS's full two-sentence text.

=== Cause 5 of 6: StartRun resolves runGroupId before workflowId, so a 404 names the wrong resource ===
Fixture omics-start-run-out-of-bound-members-refused, step task#17.
AWS: when a StartRun names both a workflowId that does not exist and a runGroupId that does not exist, AWS resolves the WORKFLOW first and answers HTTP 404 ResourceNotFoundException (Smithy: StartRun declares ResourceNotFoundException, httpError 404) with the message "Workflow <workflowId> not found" - fixed text "Workflow " and " not found" around the workflowId taken verbatim from the request (the recording's 9999999999 is that request's value, not part of the template). The run group is never reported while the workflow is unresolvable.
Emulator: answers HTTP 404 with "Run group <runGroupId> not found" (recorded run group id 1234567890 came from the same request), i.e. it checks the run group before the workflow and therefore names the wrong missing resource.
Why: the message names which of the request's two references is bad. A client (or a human reading a log) is told to fix its run group when the workflow id is the broken one; retrying with a corrected run group reproduces the same 404 forever, and automated remediation keyed on the reported resource repairs the wrong thing.
Fix: the resolution order in StartRun's handler in the omics emulator - resolve and validate workflowId (and workflowVersionName) before runGroupId, so the first unresolved reference reported matches AWS's precedence, and format the workflow message as above.

=== Cause 6 of 6: StartRun runs roleArn pattern validation before authorization, answering 400 where AWS answers 401 ===
Fixture omics-start-run-out-of-bound-members-refused, step task#19.
AWS: for a StartRun whose roleArn is not an ARN (here a bare "role/<name>" value), AWS answers HTTP 401 with the body message "Unauthorized" - entirely fixed text, with no member name, value or limit interpolated, and no x-amzn-errortype asserted in the recording. Smithy: StartRun.roleArn is @required with @length 1..128 and @pattern ^arn:.+$, and the operation models ValidationException (400) and AccessDeniedException (403) but NO 401 shape, so the 401/Unauthorized response is recorded behavior only. Hypothesis: the authorization decision on passing the role is taken ahead of input-pattern validation, so a roleArn the service cannot authorize is refused before its shape is ever checked.
Emulator: answers HTTP 400 with x-amzn-errortype "ValidationException" and the message "1 validation error detected: Value 'role/<role-name>' at 'roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:.+" (the role name in that message is the request's per-run value; the surrounding text is the emulator's generated constraint wording).
Why: status class and error channel both differ - 401 is an authentication/authorization failure a client retries by fixing credentials or role trust, 400 ValidationException is a non-retryable input defect it reports to the caller. An SDK's retry and error-classification logic takes a different branch for each, so a client written against AWS's 401 never exercises the path the emulator drives it down, and a client written against the emulator treats an authorization failure as a permanent input error.
Fix: the request pipeline for StartRun in the omics handler - evaluate role authorization before roleArn pattern validation, and emit HTTP 401 with body message "Unauthorized" for a roleArn that cannot be authorized.

## Evidence
All six are replay output from wire corpus simparity-wire-aws-v1 against this checkout (emulator up, /__admin/health 200; 565 steps, 540 passed).

Cause 1 - omics-get-reference-outside-a-live-reference-store-not-found#task#10, GetReferenceMetadata, expected 200 / actual 200:
  $.files.index.s3Etag: missing (expected present, got None)
  $.files.source.s3Etag: missing (expected present, got None)

Cause 2 - omics-get-reference-outside-a-live-reference-store-not-found#task#12, GetReference, expected 404 / actual 404 (cluster also covers task#14, task#19):
  $.message: expected 'The specified reference does not exist.', got 'The specified reference store does not exist.'

Cause 3 - omics-get-reference-outside-a-live-reference-store-not-found#task#13, GetReferenceMetadata, expected 404 / actual 404:
  $.message: expected 'The specified reference does not exist.', got 'The specified reference store does not exist.'

Cause 4 - omics-start-run-out-of-bound-members-refused#task#15, StartRun, expected 400 / actual 400 (cluster also covers task#16):
  $.message: expected 'Specify either parameters or parametersUri, not both. Use parametersUri to supply run parameters that exceed the inline size limit.', got 'Specify either parameters or parametersUri, not both.'

Cause 5 - omics-start-run-out-of-bound-members-refused#task#17, StartRun, expected 404 / actual 404:
  $.message: expected 'Workflow 9999999999 not found', got 'Run group 1234567890 not found'
  (9999999999 and 1234567890 are that request's workflowId and runGroupId - the variable parts; the divergence is which resource is named)

Cause 6 - omics-start-run-out-of-bound-members-refused#task#19, StartRun, expected 401 / actual 400:
  status: expected 401, got 400
  $.message: expected 'Unauthorized', got "1 validation error detected: Value 'role/sim2real-probe-omics-srv-role-739a7517' at 'roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:.+"
  $headers.x-amzn-errortype: got 'ValidationException' where the recording asserts shape only
  (the role name is a per-run probe value, not a requirement; the 401 status and the fixed message 'Unauthorized' are)

Hosts, ports, generated store/reference/workflow/run ids, role names, ETag values, timestamps and request ids in the recordings are per-run values and are not requirements.

## Steps to Reproduce
Replay wire corpus simparity-wire-aws-v1 against the emulator and re-run the two fixtures named in Issue-Trace / Issue-Step / Issue-Trace-Ids. Per cause:

1. Create a reference store and import a reference into it; GetReferenceMetadata(referenceStoreId=<store>, id=<reference>) -> HTTP 200 whose files.source and files.index each carry s3Etag (fixture step task#10).
2. With that reference store live, GetReference(referenceStoreId=<live store>, id=<an id the store does not hold>, partNumber=1, file=SOURCE) -> expect HTTP 404 ResourceNotFoundException with message exactly 'The specified reference does not exist.' (steps task#12, task#14, task#19).
3. Same request shape against GET /referencestore/<live store>/reference/<absent id>/metadata -> expect HTTP 404 ResourceNotFoundException with message exactly 'The specified reference does not exist.' (step task#13). Contrast: the same two calls against a referenceStoreId that does NOT exist must still say 'The specified reference store does not exist.'
4. StartRun(roleArn=<valid arn>, outputUri=s3://<bucket>/out/, requestId=<token>, workflowId=<live workflow>, parameters={...}, parametersUri=s3://<bucket>/params.json) -> expect HTTP 400 ValidationException with message exactly 'Specify either parameters or parametersUri, not both. Use parametersUri to supply run parameters that exceed the inline size limit.' (steps task#15, task#16).
5. StartRun(roleArn=<valid arn>, outputUri=..., requestId=<token>, workflowId=<nonexistent id>, runGroupId=<nonexistent id>) -> expect HTTP 404 ResourceNotFoundException with message 'Workflow <the request's workflowId> not found', NOT a run-group message (step task#17).
6. StartRun(roleArn='role/<name>' i.e. a value not beginning with 'arn:', outputUri=..., requestId=<token>, workflowId=<live workflow>) -> expect HTTP 401 with body {"message":"Unauthorized"}, not a 400 ValidationException about the roleArn pattern (step task#19).
