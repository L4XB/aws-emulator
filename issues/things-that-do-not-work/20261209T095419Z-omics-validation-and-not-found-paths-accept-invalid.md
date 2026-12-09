Issue-Source: trace-sweep-divergence
Issue-Trace: omics-read-set-import-from-own-bucket-completes
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-read-set-import-from-own-bucket-completes omics-reference-import-from-s3-serves-metadata omics-run-group-tag-and-untag-round-trip omics-list-shares-resource-owner-enum-and-required omics-reference-store-name-filter-lists-then-drops-own-store
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|ListReadSets|4xx->2xx|$.message
Issue-Key: omics|ListReadSets|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: omics|ListReadSets|4xx->2xx|status
Issue-Key: omics|StartReferenceImportJob|4xx->2xx|$.message
Issue-Key: omics|StartReferenceImportJob|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: omics|StartReferenceImportJob|4xx->2xx|status
Issue-Key: omics|TagResource|4xx->2xx|$
Issue-Key: omics|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: omics|TagResource|4xx->2xx|status
Issue-Key: omics|TagResource|4xx->4xx|status
Issue-Key: omics|ListShares|4xx->4xx|$.message
Issue-Key: omics|ListReferenceStores|4xx->4xx|$.message
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# omics validation and not-found paths accept invalid input and misword validation messages

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReadSets

## Description
Request-validation and resource-resolution on the omics error paths diverge: two requests AWS rejects are accepted, one is rejected with the wrong status, and the two ValidationException messages that are produced interpolate the rejected value where AWS does not. Six causes.

Cause 1 of 6: ListReadSets accepts a sampleId filter without subjectId.
AWS: Smithy: ListReadSets input filter targets ReadSetFilter with independent sampleId and subjectId members; ValidationException (400) is modeled. Recorded rejection: HTTP 400 with body {"message": "The specified filter is invalid. Cannot have a sampleId filter without an associated subjectId"} plus an x-amzn-errortype header - the whole message is fixed text for this error class.
Emulator: answers 200 with a read-set list and no error at all.
Why: a client's malformed filter silently returns results that ignore the filter, so it reads the wrong read sets instead of being told its request is invalid.
Fix: ListReadSets input validation - reject a filter carrying sampleId without subjectId with 400 ValidationException and that message.
Traces: omics-read-set-import-from-own-bucket-completes#task#10.

Cause 2 of 6: StartReferenceImportJob succeeds against a reference store that does not exist.
AWS: Smithy: StartReferenceImportJob (POST /referencestore/{referenceStoreId}/importjob) models ResourceNotFoundException with httpError 404. Recorded response for an unknown store id: HTTP 404, body {"message": "The specified reference store does not exist."} with an x-amzn-errortype header; the message is entirely fixed text.
Emulator: answers 200 and starts an import job for the non-existent store.
Why: a typo'd or deleted store id yields a phantom job instead of an error, and the client's not-found handling never runs.
Fix: the StartReferenceImportJob handler - resolve referenceStoreId in state before creating the job and answer 404 ResourceNotFoundException when absent.
Traces: omics-reference-import-from-s3-serves-metadata#task#7.

Cause 3 of 6: TagResource accepts a reserved aws:-prefixed tag key.
AWS: Smithy: TagResource (POST /tags/{resourceArn}, 204) models ValidationException httpError 400. Recorded rejection of a tag key beginning with 'aws:': HTTP 400, body {"message": "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)"} with an x-amzn-errortype header; the message is fixed text.
Emulator: answers 204 with an empty body, storing the reserved key.
Why: callers can write into the AWS-reserved tag namespace, and state built on the emulator contains tags AWS would never accept.
Fix: TagResource input validation - reject any tag key matching a case-insensitive 'aws:' prefix with 400 ValidationException and that message.
Traces: omics-run-group-tag-and-untag-round-trip#task#7.

Cause 4 of 6: TagResource on a non-existent resource ARN answers 400 instead of 404.
AWS: Smithy: TagResource models both ValidationException (400) and ResourceNotFoundException (404); a syntactically valid ARN naming a resource that does not exist is a not-found condition, recorded as HTTP 404 with an x-amzn-errortype of ResourceNotFoundException.
Emulator: answers 400 for the same request.
Why: a client distinguishing 'bad request, do not retry' from 'resource missing, create it' takes the wrong branch.
Fix: the TagResource handler's resource resolution - resolve the ARN against state and raise ResourceNotFoundException (404) rather than a validation failure.
Traces: omics-run-group-tag-and-untag-round-trip#task#9.

Cause 5 of 6: the ListShares enum ValidationException message interpolates the rejected value.
AWS: Smithy: ListShares.resourceOwner is required and targets ResourceOwner with values [SELF, OTHER]; ValidationException httpError 400. Recorded 400 message: '1 validation error detected: Value at 'resourceOwner' failed to satisfy constraint: Member must satisfy enum value set: [SELF, OTHER]' - fixed text with the member name and the enum value list as its only variable parts; the rejected value is NOT echoed.
Emulator: returns 400 (correct status) with '1 validation error detected: Value 'EVERYONE' at 'resourceOwner' failed to satisfy constraint: Member must satisfy enum value set: [SELF, OTHER]', inserting the rejected value after 'Value'.
Why: clients and tests that match the service's validation message verbatim fail, and the emulator leaks the submitted value into an error AWS redacts.
Fix: the omics validation-message formatter for enum constraints - omit the rejected value for this member class.
Traces: omics-list-shares-resource-owner-enum-and-required#task#5 (also #task#6).

Cause 6 of 6: the ListReferenceStores range ValidationException message interpolates the rejected value.
AWS: Smithy: ListReferenceStores.maxResults is an Integer with range min 1, max 100; ValidationException httpError 400. Recorded 400 message: '1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100' - fixed text with the member name and the modeled bound as its variable parts, no echoed value.
Emulator: '1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100'.
Why: same as cause 5 - message-matching clients diverge.
Fix: the omics validation-message formatter for range constraints.
Traces: omics-reference-store-name-filter-lists-then-drops-own-store#task#3.

## Evidence
Cause 1: expected 400 {"message": "The specified filter is invalid. Cannot have a sampleId filter without an associated subjectId"} + x-amzn-errortype; got 200, no message, no errortype header.
Cause 2: expected 404 {"message": "The specified reference store does not exist."}; got 200.
Cause 3: expected 400 {"message": "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)"}; got 204 with an empty body.
Cause 4: expected 404, got 400.
Cause 5: status 400 both ways; message expected "1 validation error detected: Value at 'resourceOwner' failed to satisfy constraint: Member must satisfy enum value set: [SELF, OTHER]", got "... Value 'EVERYONE' at 'resourceOwner' ...".
Cause 6: status 400 both ways; message expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got "... Value '101' at 'maxResults' ...".

## Steps to Reproduce
1. Replay omics-read-set-import-from-own-bucket-completes step task#10 (ListReadSets with a sampleId-only filter) - expect 400, emulator answers 200.
2. Replay omics-reference-import-from-s3-serves-metadata step task#7 (StartReferenceImportJob on an unknown reference store) - expect 404, emulator answers 200.
3. Replay omics-run-group-tag-and-untag-round-trip steps task#7 (aws: tag key) and task#9 (unknown resource ARN).
4. Replay omics-list-shares-resource-owner-enum-and-required step task#5 and omics-reference-store-name-filter-lists-then-drops-own-store step task#3 and compare the ValidationException message text.
