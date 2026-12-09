Issue-Source: trace-sweep-divergence
Issue-Trace: inspector2-own-account-status-read
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: inspector2-own-account-status-read inspector2-suppression-rule-tag-set-replace-remove
Issue-Shape-Id: com.amazonaws.inspector2#Inspector2
Issue-Key: inspector2|BatchGetAccountStatus|2xx->4xx|$.accounts
Issue-Key: inspector2|BatchGetAccountStatus|2xx->4xx|$.failedAccounts
Issue-Key: inspector2|BatchGetAccountStatus|2xx->4xx|status
Issue-Key: inspector2|BatchGetAccountStatus|2xx->2xx|$.failedAccounts
Issue-Key: inspector2|BatchGetAccountStatus|4xx->4xx|$.message
Issue-Key: inspector2|TagResource|2xx->2xx|status
Issue-Key: inspector2|UntagResource|2xx->2xx|status
Issue-Key: inspector2|TagResource|4xx->4xx|$.message
Issue-Key: inspector2|ListFilters|2xx->2xx|$.filters[*].createdAt
Issue-Key: inspector2|ListFilters|2xx->2xx|$.filters[*].updatedAt
Issue-Key: inspector2|ListTagsForResource|4xx->4xx|$.message
Issue-Key: inspector2|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Commit: 110a777fe110ca4b9c7fdc45c7a23461ec9d9b26

# inspector2 tagging, account-status and filter reads diverge from AWS wire contract (8 causes)

> _Note: this issue was identified against the code base at commit `110a777fe110ca4b9c7fdc45c7a23461ec9d9b26`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetAccountStatus

## Description
Replay of the inspector2 wire fixtures shows eight distinct defects in how the emulator shapes inspector2 responses: empty-body tagging operations use the wrong HTTP status, modeled output members are dropped, timestamps are serialized in a non-AWS form, a valid account-status read is rejected outright, and three error messages are wrong (two of them are the Smithy error shape's *documentation* string emitted verbatim as the error `message`). They are bundled because they all live in the inspector2 response/validation layer; each must be fixed and closed separately. Model used throughout: services/service-com-amazonaws-inspector2-inspector2/smithy-model/com-amazonaws-inspector2-inspector2.json (restJson1).

Cause 1 of 8 - BatchGetAccountStatus rejects a valid account-status read with 400 instead of answering 200 (fixture inspector2-own-account-status-read, step task#4).
AWS: Smithy BatchGetAccountStatus POST /status/batch/get, output BatchGetAccountStatusResponse { accounts (required, AccountStateList @length 0..100), failedAccounts }; input accountIds targets AccountIdSet with @length min 0, max 100 and @uniqueItems, i.e. an empty/absent accountIds is INSIDE the modeled constraints. The recording shows AWS answering 200 with accounts = [ { accountId: <caller account>, resourceState: { codeRepository, ec2, ecr, lambda, lambdaCode each with a status }, state: { status } } ] and failedAccounts = [].
Emulator: answers HTTP 400 with no accounts and no failedAccounts for that same request.
Hypothesis: the step reuses the request form of the earlier passing reads but with an accountIds list the emulator's validator treats as out of range (empty list, or a list whose single member equals the caller's own account id) even though AccountIdSet permits min 0; the validator appears to reject before the handler runs.
Why: a client that reads its own Inspector2 enablement state - the normal first call of any inspector2 integration - gets a hard ValidationException instead of its per-resource-type scan status, so enablement cannot be observed at all and any code branching on resourceState.ec2/ecr/lambda status fails closed.
Fix: BatchGetAccountStatus input validation (reject only on the modeled AccountIdSet constraints) and its handler, so an in-constraint request reaches the account-status state read.
Traces: inspector2-own-account-status-read#task#4.

Cause 2 of 8 - BatchGetAccountStatus omits the failedAccounts member entirely (fixture inspector2-own-account-status-read, step task#1; cluster also covers task#2).
AWS: Smithy BatchGetAccountStatusResponse declares failedAccounts (FailedAccountList @length 0..100). Recorded behavior: AWS always serializes the member, as an empty JSON array `"failedAccounts": []`, when every requested account succeeded.
Emulator: the key is absent from the JSON body (replay reports `$.failedAccounts: missing (expected [], got None)`); status is otherwise correct (200) and accounts is right.
Why: SDK clients model this as a list and typically iterate it unconditionally; an absent member deserializes to null in strongly typed SDKs, so callers that loop over failedAccounts to report partially failed batches throw a null dereference instead of seeing an empty batch-failure set.
Fix: the BatchGetAccountStatus response serializer - emit failedAccounts as an empty list rather than skipping the member when nothing failed.
Traces: inspector2-own-account-status-read#task#1, inspector2-own-account-status-read#task#2.

Cause 3 of 8 - BatchGetAccountStatus ValidationException message is per-member and not aggregated into AWS's single bracketed constraint list (fixture inspector2-own-account-status-read, step task#3).
AWS: Smithy ValidationException (httpError 400, members message required, reason required, fields). For an accountIds member that is not a 12-digit account id, AWS emits ONE validation error naming the LIST member path, with the member's constraints collected into a bracketed set. Fixed text: "<n> validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy constraint: [<constraint list>]"; the variable parts are the error count, the member path taken from the request's input member (here the accountIds list, reported as 'accountIds', not an element-indexed path) and the constraint list for AccountId ("Member must have length less than or equal to 12, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: \\d{12}"). Recorded message: "1 validation error detected: Value at 'accountIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 12, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: \\d{12}]".
Emulator: status 400 is right but the message is "2 validation errors detected: Value at 'accountIds.1.member' failed to satisfy constraint: Member must have length greater than or equal to 12; Value at 'accountIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: \\d{12}" - it counts each failed constraint as its own error, uses an element-indexed path 'accountIds.<i>.member', and emits the constraints as separate semicolon-joined clauses instead of one bracketed "Member must satisfy constraint: [...]" group.
Why: the error count, the member path and the bracketed constraint set are what clients and tests parse to tell the user which field was wrong; a different count and a different path make assertions on the message fail and mislead about which element AWS blamed.
Fix: the inspector2 validation-error message builder - aggregate all constraint failures for one input member into a single error with the member-level path and the bracketed "Member must satisfy constraint: [...]" form.
Traces: inspector2-own-account-status-read#task#3.

Cause 4 of 8 - TagResource answers 200 where AWS answers 204 No Content (fixture inspector2-suppression-rule-tag-set-replace-remove, step task#3).
AWS: Smithy TagResource POST /tags/{resourceArn}, output TagResourceResponse with NO members and no @http code in the model (code 200 is the protocol default, codeDefaulted). Recorded behavior: AWS returns HTTP 204 for the empty-body success of this operation.
Emulator: returns HTTP 200.
Why: callers and HTTP-level assertions that distinguish 204 (no entity) from 200 see the wrong success status; a 200 with no body also makes strict clients attempt to parse an empty payload.
Fix: the TagResource handler/serializer success status for an empty output shape.
Traces: inspector2-suppression-rule-tag-set-replace-remove#task#3.

Cause 5 of 8 - UntagResource answers 200 where AWS answers 204 No Content (fixture inspector2-suppression-rule-tag-set-replace-remove, step task#5).
AWS: Smithy UntagResource DELETE /tags/{resourceArn} (tagKeys as httpQuery), output UntagResourceResponse with no members, code defaulted. Recorded behavior: AWS returns HTTP 204 on success.
Emulator: returns HTTP 200. Same root as Cause 4 but a separate operation and a separate handler path, so it must be fixed and verified separately.
Why: as Cause 4 - the documented success status of an untag is 204, and clients that branch on it take the wrong path.
Fix: the UntagResource handler/serializer success status for an empty output shape.
Traces: inspector2-suppression-rule-tag-set-replace-remove#task#5.

Cause 6 of 8 - TagResource rejects an aws:-prefixed tag key with the Smithy shape's documentation text instead of AWS's reserved-prefix message (fixture inspector2-suppression-rule-tag-set-replace-remove, step task#7).
AWS: tag keys are reserved against the aws: prefix (Smithy TagKey pattern ^(?!aws:)[a-zA-Z+-=._:/]+$, @length 1..128). Recorded 400 message, which is entirely fixed text with no request-derived values: "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)".
Emulator: status 400 is right, but the message is "One or more tags submitted as part of the request is not valid." - which is verbatim the @documentation string of the model's BadRequestException shape, i.e. the error's doc comment is being used as its runtime message.
Why: the message is the only place the API says WHY the tag was refused; a caller (or a test) that distinguishes a reserved aws: prefix from a malformed key or an over-long value cannot tell them apart, and the case-insensitivity rule is lost.
Fix: TagResource tag-key validation - emit the reserved-prefix message for a key matching aws: case-insensitively, and stop defaulting error messages to the error shape's documentation.
Traces: inspector2-suppression-rule-tag-set-replace-remove#task#7.

Cause 7 of 8 - ListFilters serializes Filter createdAt/updatedAt as a fractional epoch float, not in the recorded DateTimeTimestamp form (fixture inspector2-suppression-rule-tag-set-replace-remove, step task#9).
AWS: Smithy Filter.createdAt and Filter.updatedAt are required members targeting DateTimeTimestamp. The fixture asserts the SHAPE of these values, not their instants (the instant is a per-run value and is NOT the requirement here); the recorded shape is the one AWS's restJson1 serializer produces for DateTimeTimestamp.
Emulator: emits raw sub-second floats (replay: `$.filters[0].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796817795.5812457)`, likewise updatedAt), which does not match the recorded serialized form; createdAt and updatedAt are also byte-identical to each other on a filter that has been updated.
Hypothesis: the handler is passing a float system clock straight through instead of routing it through the service's timestamp serializer, and the update path is not re-stamping updatedAt.
Why: clients deserialize these into date types and display/compare them; a timestamp in the wrong serialized form either fails to parse or parses to the wrong precision, and equal createdAt/updatedAt hides whether a suppression rule was ever modified.
Fix: the ListFilters (and shared Filter) response serializer - serialize DateTimeTimestamp members through the protocol's timestamp serializer - plus the filter state's updatedAt stamping on update.
Traces: inspector2-suppression-rule-tag-set-replace-remove#task#9.

Cause 8 of 8 - ListTagsForResource on a deleted filter returns the ResourceNotFoundException documentation string instead of AWS's not-found message (fixture inspector2-suppression-rule-tag-set-replace-remove, step task#11).
AWS: Smithy ListTagsForResource GET /tags/{resourceArn}, error ResourceNotFoundException (httpError 404, message required). Recorded 404 message, all fixed text: "Resource was not found".
Emulator: status 404 is right, but the message is "The operation tried to access an invalid resource. Make sure the resource is specified correctly." - again verbatim the @documentation of the model's ResourceNotFoundException shape rather than the message AWS sends. Replay additionally reports the x-amzn-errortype response header as diverging from the recorded shape (emulator sends the bare code `ResourceNotFoundException`); Hypothesis: the recording carries the code with AWS's trailing shape-id/URI suffix.
Why: a client reading tags of a resource that no longer exists is shown a different sentence than AWS's, and the error-type header shape differs, so message/header assertions and user-facing error text both diverge.
Fix: the ListTagsForResource not-found path (and the shared inspector2 error serializer) - carry an explicit per-case message, never the error shape's documentation, and emit x-amzn-errortype in the recorded form.
Traces: inspector2-suppression-rule-tag-set-replace-remove#task#11.

Related open issues, none of which cover these causes: 20261206T005724Z-inspector2-getcodesecurityscanconfiguration-reports-a-synthesized-periodic-frequencyexpression-the.md (owns the GetCodeSecurityScanConfiguration frequencyExpression cluster, skipped here), 20261030T014339Z-inspector2-listfindingaggregations-enum-validationexception-message-interpolates-the-rejected.md (a different operation's ValidationException text).

## Evidence
Replay of trace set simparity-wire-aws-v1 (13 fixtures, 80 steps, 49 passed, score 61.3%, emulator_up=true, bootstrap_signal=false). Per cause, expected (recorded AWS) vs actual (emulator):

1) inspector2-own-account-status-read#task#4 BatchGetAccountStatus - expected 200 with accounts=[{accountId '<caller>', resourceState{codeRepository,ec2,ecr,lambda,lambdaCode each with status}, state{status}}] and failedAccounts=[]; actual 400 with no accounts and no failedAccounts. Replay detail: "status: expected 200, got 400; $.accounts: missing; $.failedAccounts: missing".

2) inspector2-own-account-status-read#task#1 (and task#2) BatchGetAccountStatus - expected body member failedAccounts=[]; actual member absent. Replay detail: "$.failedAccounts: missing (expected [], got None)". Status 200 on both sides.

3) inspector2-own-account-status-read#task#3 BatchGetAccountStatus - status 400 on both sides. Expected $.message = "1 validation error detected: Value at 'accountIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 12, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: \\d{12}]"; actual $.message = "2 validation errors detected: Value at 'accountIds.1.member' failed to satisfy constraint: Member must have length greater than or equal to 12; Value at 'accountIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: \\d{12}". Fixed text: the "<n> validation error(s) detected: Value at '<path>' failed to satisfy constraint: Member must satisfy constraint: [...]" frame; variable parts: the count, the member path from the request, and the target shape's constraint list.

4) inspector2-suppression-rule-tag-set-replace-remove#task#3 TagResource - expected status 204, actual 200 (empty body both sides).

5) inspector2-suppression-rule-tag-set-replace-remove#task#5 UntagResource - expected status 204, actual 200.

6) inspector2-suppression-rule-tag-set-replace-remove#task#7 TagResource - status 400 both sides. Expected $.message = "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)" (all fixed text); actual $.message = "One or more tags submitted as part of the request is not valid.", identical to the @documentation of com.amazonaws.inspector2#BadRequestException in the on-disk model.

7) inspector2-suppression-rule-tag-set-replace-remove#task#9 ListFilters - status 200 both sides; $.filters[0].createdAt and $.filters[0].updatedAt failed the fixture's shape assertion, actual values the identical float 1796817795.5812457. Model: Filter.createdAt/updatedAt required, target com.amazonaws.inspector2#DateTimeTimestamp. The instant itself is per-run and not asserted; the serialized form is.

8) inspector2-suppression-rule-tag-set-replace-remove#task#11 ListTagsForResource - status 404 both sides. Expected $.message = "Resource was not found"; actual $.message = "The operation tried to access an invalid resource. Make sure the resource is specified correctly.", identical to the @documentation of com.amazonaws.inspector2#ResourceNotFoundException. Header $headers.x-amzn-errortype also diverged from the recorded shape, actual "ResourceNotFoundException".

## Steps to Reproduce
Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1, or drive the two fixtures directly against the inspector2 endpoint:

Fixture inspector2-own-account-status-read (restJson1, POST /status/batch/get):
1. step task#1 - BatchGetAccountStatus for the caller's own account: 200 body omits failedAccounts (Cause 2; step task#2 repeats it).
2. step task#3 - BatchGetAccountStatus with an accountIds member that is not 12 digits: 400, compare $.message against the aggregated bracketed-constraint form (Cause 3).
3. step task#4 - BatchGetAccountStatus again with the in-constraint accountIds of the recorded step: emulator answers 400 instead of 200 + accounts/failedAccounts (Cause 1).

Fixture inspector2-suppression-rule-tag-set-replace-remove (suppression-rule filter lifecycle, /tags/{resourceArn} and /filters/list):
4. step task#3 - TagResource POST /tags/{filterArn} with a valid tag map: observe 200, expected 204 (Cause 4).
5. step task#5 - UntagResource DELETE /tags/{filterArn}?tagKeys=...: observe 200, expected 204 (Cause 5).
6. step task#7 - TagResource with a tag key beginning aws: (any case): 400, compare $.message (Cause 6).
7. step task#9 - ListFilters POST /filters/list: inspect $.filters[0].createdAt / updatedAt serialization form, and note the two are equal after the tag updates (Cause 7).
8. step task#11 - ListTagsForResource GET /tags/{filterArn} for the deleted filter: 404, compare $.message and the x-amzn-errortype header (Cause 8).
