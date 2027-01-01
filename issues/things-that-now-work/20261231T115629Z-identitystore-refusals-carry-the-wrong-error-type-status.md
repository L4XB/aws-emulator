Issue-Source: trace-sweep-divergence
Issue-Trace: identitystore-delete-group-revision-length-bounds
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: identitystore-delete-group-revision-length-bounds identitystore-get-group-id-external-id-length-bounds identitystore-list-groups-filter-attribute-path-length-bound identitystore-list-groups-filter-attribute-value-length-bound
Issue-Shape-Id: com.amazonaws.identitystore#AWSIdentityStore
Issue-Key: identitystore|DeleteGroup|4xx->4xx|$.Message
Issue-Key: identitystore|DeleteGroup|4xx->4xx|$.__type
Issue-Key: identitystore|DeleteGroup|4xx->4xx|status
Issue-Key: identitystore|GetGroupId|4xx->4xx|$.Message
Issue-Key: identitystore|GetGroupId|4xx->4xx|$.ResourceType
Issue-Key: identitystore|GetGroupId|4xx->4xx|$.__type
Issue-Key: identitystore|ListGroups|4xx->4xx|$.Message
Issue-Key: identitystore|ListGroups|2xx->4xx|$.Groups
Issue-Key: identitystore|ListGroups|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: c5e11236a03a5e3f4a2ad3a38d7e90ed3a0a092a

# identitystore refusals carry the wrong error type, status and message for revision and filter checks

> _Note: this issue was identified against the code base at commit `c5e11236a03a5e3f4a2ad3a38d7e90ed3a0a092a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteGroup

## Description
Five causes, one shared fault: where the recorded service answers a condition with a particular error type, status and sentence (or with success), the emulator answers with a different error class, a different HTTP status or a sentence of its own invention. The requests are well-formed as far as the boundary validator is concerned, so each cause lives in an operation's own handler logic.

Cause 1 of 5 — an invalid resource revision is a validation error, not a conflict (DeleteGroup).
AWS: a DeleteGroup carrying a Revision that is not a valid resource revision — here 64 digits, the modelled maximum length, so it passes @length 1..64 and @pattern "^[0-9]+$" but is not a revision the store ever minted — is refused with HTTP 400, error ValidationException, Message "The provided resource revision [ <revision> ] is invalid." Fixed text: "The provided resource revision [ " and " ] is invalid." (note the spaces inside the brackets); variable part: the revision string taken verbatim from the request. (Smithy: DeleteGroup errors are ConflictException and ResourceNotFoundException plus the service-common ValidationException @httpError(400); DeleteGroupRequest's revision targets ResourceRevision, @length 1..64, @pattern "^[0-9]+$".)
Emulator: answers HTTP 409 with __type ConflictException and Message "the request expected revision <requested> but the resource is at revision 1" — it skips the validity check entirely and goes straight to comparing the supplied revision with the record's, reporting a precondition conflict for a value that is not a revision at all.
Why: the caller is told its read was stale and should re-read and retry — a retry loop that can never succeed — instead of being told the revision it sent is malformed. Error-code handling branches on ConflictException vs ValidationException, and the status (409) is one AWS does not serve here.
Fix: the DeleteGroup handler's revision precondition — validate that the supplied revision is a revision this store could have issued, and raise ValidationException with the sentence above, before comparing it with the record's revision.
Traces: identitystore-delete-group-revision-length-bounds#task#5.

Cause 2 of 5 — the stale-revision conflict carries the wrong status and an invented sentence (DeleteGroup).
AWS: a DeleteGroup whose Revision is valid but no longer current (the group was updated after the caller read it) is refused with HTTP 400 and the message "Group updated by another request" — the whole sentence is fixed text, with no variable part: it names neither the expected nor the current revision. The error code (ConflictException) matched in the replay; only the status and the sentence diverge.
Emulator: answers HTTP 409 with Message "the request expected revision 1 but the resource is at revision 2" — a sentence of its own construction that leaks the internal revision counter.
Why: a client matching the refusal text, or keying off the status, sees neither what AWS sends; the open issue 20261230T024238Z-cloudformation-identitystore-identitystore-conflictexception-is-served-with-http-409-but.md already reports the 409-vs-400 half of this for ConflictException generally (and the replay did not mark this step as owned by it) — but that issue does not touch the MESSAGE, which is the other half of this cause and has to be fixed with it.
Fix: the DeleteGroup handler's stale-revision refusal wording, plus the ConflictException status discussed in that open issue.
Traces: identitystore-delete-group-revision-length-bounds#task#7.

Cause 3 of 5 — a group that an alternate identifier does not match is a not-found, not a validation error (GetGroupId).
AWS: GetGroupId whose AlternateIdentifier resolves to no group is refused with HTTP 400 carrying error ResourceNotFoundException, Message "GROUP not found." and ResourceType "GROUP". Fixed text: "GROUP not found." and the ResourceType enum value GROUP (Smithy: GetGroupId errors include ResourceNotFoundException, whose ResourceType enum admits USER, GROUP and IDENTITY_STORE; the recorded status for it on this API is 400, not the model's @httpError(404)).
Emulator: answers HTTP 400 with __type ValidationException and no Message or ResourceType at all — it refuses the alternate identifier as malformed where AWS accepts it as well-formed and simply finds no group, so the client gets neither the error code, nor the sentence, nor the ResourceType that identifies what was missing.
Why: a client that distinguishes "no such group" (create it) from "bad request" (fix the call) takes the wrong branch, and the ResourceType/Message members an SDK surfaces are empty.
Fix: GetGroupId's alternate-identifier handling — accept an identifier that satisfies the modelled constraints and answer a miss with ResourceNotFoundException(ResourceType=GROUP, Message="GROUP not found.").
Traces: identitystore-get-group-id-external-id-length-bounds#task#4.

Cause 4 of 5 — the unsupported-filter-attribute refusal is worded differently (ListGroups).
AWS: ListGroups given a Filter whose AttributePath is well-formed (Smithy: Filter.AttributePath @length 1..255, @pattern "^(?:\p{L}+:\p{L}+:\p{L}+(?:\.\p{L}+){0,3}|\p{L}+(?:\.\p{L}+){0,2})$" — a 255-character run of letters satisfies both) but is not an attribute this operation can filter on is refused 400 ValidationException with Message "Only filter with value 'DisplayName' is allowed for this operation". That whole sentence is fixed text: it does NOT echo the offending attribute path, and it names DisplayName because that is the one attribute ListGroups filters on.
Emulator: refuses with the right status and code but with its own sentence, which also echoes the rejected path: 'AttributePath "PPPP..." is not an attribute ListGroups can filter on; the supported attribute path is DisplayName'.
Why: the message is a requirement; a client asserting on or logging it sees text AWS never produces, and the echoed 255-character path inflates every log line.
Fix: the ListGroups handler's filter validation message.
Traces: identitystore-list-groups-filter-attribute-path-length-bound#task#6.

Cause 5 of 5 — a filter AttributeValue at its modelled bound is refused instead of matching nothing (ListGroups).
AWS: ListGroups given a Filter on the supported attribute whose AttributeValue is at the modelled length bound (Smithy: Filter.AttributeValue -> SensitiveStringType, @length 1..1024) is ACCEPTED: the call answers HTTP 200 with "Groups": [] because no group carries that display name.
Emulator: refuses the request with HTTP 400 and serves no Groups member at all — the replay reports status: expected 200, got 400 and $.Groups: missing (expected [], got None). Hypothesis: the AttributeValue length check is applied with an exclusive bound, so the modelled maximum is rejected as if it were over the limit.
Why: a client filtering with a long value gets an exception instead of an empty page, and since ListGroups' Groups member is @required, any paginator over this call aborts rather than terminating normally.
Fix: the ListGroups handler's filter-value validation — the modelled bound is inclusive, and a filter that matches nothing is an empty page, not a refusal.
Traces: identitystore-list-groups-filter-attribute-value-length-bound#task#4.

## Evidence
Replay of simparity-wire-aws-v1 (emulator up). Five mismatch clusters:

1. service=identitystore|DeleteGroup|status=400->409|keys=$.Message,$.__type,status — fixture identitystore-delete-group-revision-length-bounds step task#5.
   status: expected 400, got 409
   $.__type: expected 'ValidationException', got 'ConflictException'
   $.Message: expected 'The provided resource revision [ 1111111111111111111111111111111111111111111111111111111111111111 ] is invalid.', got 'the request expected revision 1111111111111111111111111111111111111111111111111111111111111111 but the resource is at revision 1'

2. service=identitystore|DeleteGroup|status=400->409|keys=$.Message,status — fixture identitystore-delete-group-revision-length-bounds step task#7.
   status: expected 400, got 409
   $.Message: expected 'Group updated by another request', got 'the request expected revision 1 but the resource is at revision 2'

3. service=identitystore|GetGroupId|status=400->400|keys=$.Message,$.ResourceType,$.__type — fixture identitystore-get-group-id-external-id-length-bounds step task#4.
   $.__type: expected 'ResourceNotFoundException', got 'ValidationException'
   $.Message: missing (expected 'GROUP not found.', got None)
   $.ResourceType: missing (expected 'GROUP', got None)

4. service=identitystore|ListGroups|status=400->400|keys=$.Message — fixture identitystore-list-groups-filter-attribute-path-length-bound step task#6.
   $.Message: expected "Only filter with value 'DisplayName' is allowed for this operation", got 'AttributePath "PPPP...(255 chars)" is not an attribute ListGroups can filter on; the supported attribute path is DisplayName'

5. service=identitystore|ListGroups|status=200->400|keys=$.Groups,status — fixture identitystore-list-groups-filter-attribute-value-length-bound step task#4.
   status: expected 200, got 400
   $.Groups: missing (expected [], got None)

The literal revision strings and the 255-character attribute path above are this recording's values filling the templates described in the issue, not requirements in themselves.

Model reference (services/service-com-amazonaws-identitystore-awsidentitystore/smithy-model/com-amazonaws-identitystore-awsidentitystore.json): DeleteGroup errors ConflictException/ResourceNotFoundException + common ValidationException(400); ResourceRevision @length 1..64 @pattern ^[0-9]+$; Filter.AttributePath @length 1..255 with the quoted pattern, Filter.AttributeValue @length 1..1024; ListGroupsResponse.Groups is @required; ResourceNotFoundException carries ResourceType/ResourceId/Message/RequestId.

## Steps to Reproduce
1. Resolve the IdentityStoreId (sso-admin ListInstances) — call it <store>.
2. Cause 1: CreateGroup a group, then identitystore DeleteGroup(IdentityStoreId=<store>, GroupId=<id>, Revision="1111111111111111111111111111111111111111111111111111111111111111" (64 digits)). Observed: HTTP 409 ConflictException "the request expected revision ... but the resource is at revision 1". Expected: HTTP 400 ValidationException "The provided resource revision [ <revision> ] is invalid."
3. Cause 2: read a group's Revision, UpdateGroup it so the revision advances, then DeleteGroup with the stale revision. Observed: HTTP 409 with "the request expected revision 1 but the resource is at revision 2". Expected: HTTP 400 with Message "Group updated by another request".
4. Cause 3: identitystore GetGroupId(IdentityStoreId=<store>, AlternateIdentifier={ExternalId:{Issuer:<issuer>, Id:<an id no group carries>}}). Observed: HTTP 400 ValidationException with no Message/ResourceType. Expected: HTTP 400 ResourceNotFoundException, Message "GROUP not found.", ResourceType "GROUP".
5. Cause 4: identitystore ListGroups(IdentityStoreId=<store>, Filters=[{AttributePath:<255 letters>, AttributeValue:"x"}]). Observed: the emulator's own sentence echoing the path. Expected: "Only filter with value 'DisplayName' is allowed for this operation".
6. Cause 5: identitystore ListGroups(IdentityStoreId=<store>, Filters=[{AttributePath:"DisplayName", AttributeValue:<a 1024-character value no group carries>}]). Observed: HTTP 400 with no Groups member. Expected: HTTP 200 with "Groups": [].
