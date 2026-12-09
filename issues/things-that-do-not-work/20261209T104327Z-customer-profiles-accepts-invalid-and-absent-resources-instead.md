Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-profile-object-type-get-list-and-delete
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-profile-object-type-get-list-and-delete customer-profiles-rule-based-matches-on-a-matching-domain customer-profiles-segment-definition-created-at-as-epoch-seconds customer-profiles-segment-definition-delete-and-not-found customer-profiles-segment-definition-delete-lifecycle customer-profiles-segment-definition-list-membership-and-delete customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|PutProfileObjectType|4xx->2xx|$.Message
Issue-Key: customer-profiles|PutProfileObjectType|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: customer-profiles|PutProfileObjectType|4xx->2xx|status
Issue-Key: customer-profiles|CreateDomain|4xx->2xx|$.Message
Issue-Key: customer-profiles|CreateDomain|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: customer-profiles|CreateDomain|4xx->2xx|status
Issue-Key: customer-profiles|GetSegmentDefinition|4xx->2xx|$.Message
Issue-Key: customer-profiles|GetSegmentDefinition|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: customer-profiles|GetSegmentDefinition|4xx->2xx|status
Issue-Key: customer-profiles|MergeProfiles|4xx->4xx|$.Message
Issue-Key: customer-profiles|MergeProfiles|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: customer-profiles|MergeProfiles|4xx->4xx|status
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# Customer Profiles accepts invalid and absent resources instead of refusing them

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutProfileObjectType

## Description
Four Customer Profiles requests that AWS refuses are answered with a success or with the wrong error class by the emulator. The shared fault is missing or misclassified refusal logic: a precondition AWS enforces is not checked at all, or the miss is reported as the wrong exception. 4 causes.

Cause 1 of 4: PutProfileObjectType accepts a Keys map that does not define exactly one unique key.
AWS: Smithy: PutProfileObjectType takes Keys (KeyMap) and reports client refusals with BadRequestException (httpError 400). Recorded behavior: AWS requires the object type's key map to declare exactly one _unique key and refuses any other arrangement with 400 and the fixed text "Need one and only one _unique identifier" (no variable part).
Emulator: 200 - the object type is created and persisted, with no refusal at all.
Why: the domain ends up holding an object type whose identity resolution AWS would never have allowed, so subsequent ingestion/profile-key behaviour is built on state unreachable on AWS; a client testing its own validation against the service sees the bad definition accepted.
Fix: the PutProfileObjectType input validation - count the _unique entries in Keys and raise the 400 BadRequestException with AWS's sentence.
Traces: customer-profiles-profile-object-type-get-list-and-delete#task#5.

Cause 2 of 4: CreateDomain accepts a rule-based matching rule naming an attribute that is not valid for rule-based matching.
AWS: Smithy: CreateDomain takes RuleBasedMatching (RuleBasedMatchingRequest, whose MatchingRules carry the attribute names) and reports refusals with BadRequestException (httpError 400). Recorded behavior: AWS validates every attribute named in a matching rule against the set that rule-based matching supports and refuses an unsupported one with 400 and the message "Invalid Rule: (<attribute>) is not a valid rule based matching attribute" - fixed text "Invalid Rule: (" ... ") is not a valid rule based matching attribute", with the offending attribute name from the request as its only variable part.
Emulator: 200 - the domain is created with the invalid rule.
Why: the client believes an unsupported attribute is matchable, so matching silently never behaves as configured; worse, the typo AWS would surface immediately only shows up as missing matches.
Fix: the CreateDomain handler's RuleBasedMatching validation - check each MatchingRule attribute against the supported rule-based matching attribute set before persisting the domain.
Traces: customer-profiles-rule-based-matches-on-a-matching-domain#task#2.

Cause 3 of 4: GetSegmentDefinition still answers 200 for a segment definition that was deleted.
AWS: Smithy: GetSegmentDefinition is @readonly with modeled error ResourceNotFoundException (httpError 404). Recorded behavior: after DeleteSegmentDefinition succeeds, a Get for that name answers 404 with the message "Segment definition <segmentDefinitionName> is not found" - fixed text "Segment definition " ... " is not found", with the name from the request as its only variable part.
Emulator: 200, returning the deleted definition's body - the delete left the definition readable.
Why: this is a stale read of deleted state: a client that polls Get to confirm a delete never observes completion, and anything that iterates and re-reads definitions resurrects a resource AWS has removed.
Fix: the DeleteSegmentDefinition/GetSegmentDefinition state - the delete must remove (or tombstone) the definition, and the Get lookup-miss branch must raise the 404 ResourceNotFoundException with AWS's sentence.
Traces: customer-profiles-segment-definition-created-at-as-epoch-seconds#task#6.

Cause 4 of 4: MergeProfiles reports an unknown profile id as 404 ResourceNotFoundException instead of 400 BadRequestException.
AWS: Smithy: MergeProfiles models BadRequestException (400) and ResourceNotFoundException (404). Recorded behavior: a ProfileIdsToBeMerged entry that is not a profile in the domain is a request-level refusal - AWS answers 400 with the message "Unknown profile IDs: <id>[, <id>...]", whose fixed text is "Unknown profile IDs: " and whose variable part is the list of unresolved ids taken from the request.
Emulator: 404 with x-amzn-errortype ResourceNotFoundException and the message "Profile with profileId <id> is not found in the domain" - wrong status, wrong error type, wrong text.
Why: the error class decides client behaviour: a 404 ResourceNotFoundException is commonly treated as a retryable/propagation-delay condition or routed to "resource gone" handling, whereas AWS's 400 marks the request itself as invalid. SDK retry and error-mapping logic therefore diverges, and the ids AWS lists in one message are not recoverable from the emulator's per-profile sentence.
Fix: the MergeProfiles handler's profile-resolution branch - collect unresolved ids and raise BadRequestException (400) with AWS's "Unknown profile IDs: ..." message instead of ResourceNotFoundException.
Traces: customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile#task#6.

## Evidence
Cause 1 customer-profiles-profile-object-type-get-list-and-delete#task#5 PutProfileObjectType: expected status 400, got 200; $.Message expected 'Need one and only one _unique identifier', got None; x-amzn-errortype expected (shape asserted), got none.
Cause 2 customer-profiles-rule-based-matches-on-a-matching-domain#task#2 CreateDomain: expected 400, got 200; $.Message expected 'Invalid Rule: (EmailAddress.Personal) is not a valid rule based matching attribute', got None; no x-amzn-errortype header.
Cause 3 customer-profiles-segment-definition-created-at-as-epoch-seconds#task#6 GetSegmentDefinition: expected 404, got 200; $.Message expected 'Segment definition <name> is not found', got None; no x-amzn-errortype. Also affects customer-profiles-segment-definition-delete-and-not-found#task#5, customer-profiles-segment-definition-delete-lifecycle#task#6 and customer-profiles-segment-definition-list-membership-and-delete#task#12.
Cause 4 customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile#task#6 MergeProfiles: expected 400, got 404; $.Message expected 'Unknown profile IDs: <profileId>', got 'Profile with profileId <profileId> is not found in the domain'; x-amzn-errortype got 'ResourceNotFoundException' where the recorded response carried the 400 error shape.
Model basis: Smithy PutProfileObjectType.Keys (KeyMap) with BadRequestException(400); CreateDomain.RuleBasedMatching (RuleBasedMatchingRequest) with BadRequestException(400); GetSegmentDefinition @readonly with ResourceNotFoundException(404); MergeProfiles errors BadRequestException(400) and ResourceNotFoundException(404).

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: PUT /domains/{d}/object-types/{t} with a Keys map that defines no _unique key (or more than one); the emulator returns 200 and stores the type instead of 400 'Need one and only one _unique identifier'. Fixture customer-profiles-profile-object-type-get-list-and-delete, step task#5.
3. Cause 2: POST /domains/{d} with RuleBasedMatching.MatchingRules naming an unsupported attribute such as 'EmailAddress.Personal'; the emulator creates the domain instead of refusing with 400. Fixture customer-profiles-rule-based-matches-on-a-matching-domain, step task#2.
4. Cause 3: create a segment definition, DELETE it, then GET /domains/{d}/segment-definitions/{name}; the emulator still answers 200 with the definition instead of 404. Fixture customer-profiles-segment-definition-created-at-as-epoch-seconds, step task#6.
5. Cause 4: POST /domains/{d}/profiles/objects/merge listing a profile id that is not in the domain; the emulator answers 404 ResourceNotFoundException instead of 400 with 'Unknown profile IDs: <id>'. Fixture customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile, step task#6.
