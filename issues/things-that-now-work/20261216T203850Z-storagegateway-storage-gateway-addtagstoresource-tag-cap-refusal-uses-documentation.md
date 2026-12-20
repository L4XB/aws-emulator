Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: storagegateway.add-tags-beyond-fifty-on-tape-pool-rejected
Issue-Shape-Id: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Key: storagegateway.add-tags-beyond-fifty-on-tape-pool-rejected|run#13|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Trace-Services: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# Storage Gateway AddTagsToResource tag-cap refusal uses documentation prose instead of AWS's InvalidGatewayRequestException message

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddTagsToResource

## Description
Storage Gateway (awsJson1_1, API version 2013-06-30) refuses a tag write that would push a resource past the 50-tag cap with the right error code and HTTP status but the wrong message text: it emits the sentence from the operation's API documentation rather than the sentence AWS's AddTagsToResource tag-cap refusal actually carries. One cause.

Cause 1 of 1: the over-cap refusal message is the documentation prose, not the error message (failing check storagegateway.add-tags-beyond-fifty-on-tape-pool-rejected).
AWS: Smithy: storagegateway#AddTagsToResource takes ResourceARN (required, @length 50..500) and Tags (required, list of Tag) and declares exactly two errors, InvalidGatewayRequestException (client, httpError 400) and InternalServerError (server, httpError 500); its documentation states the rule 'You can create a maximum of 50 tags for each resource.' The recorded behavior is that a call whose resulting tag set would exceed that cap is refused HTTP 400 with Error.Code 'InvalidGatewayRequestException' and Error.Message 'The resultant tag set must not have more than 50 user tags.' The whole of that sentence is fixed text except the number, which is the service's per-resource user-tag limit (50); no request value (resource ARN, tag key, tag value) appears in it. The refusal is evaluated against the RESULTANT tag set, so a write that only overwrites keys already present at the cap must still succeed — the recording confirms both halves: overwriting one of the 50 existing keys succeeds, and adding a 51st distinct key is refused and stores nothing.
Emulator: answers HTTP 400 with the correct code 'InvalidGatewayRequestException' but Message 'You can create a maximum of 50 tags for each resource.' — the documentation sentence describing the limit, not the error sentence AWS returns.
Why: the error message is part of the error contract. A client or test that matches AWS's refusal text (to distinguish the tag-cap refusal from the other conditions that share the single InvalidGatewayRequestException code — this service multiplexes nearly all client-side refusals onto that one code, so the message is the only discriminator) never matches; log and alarm patterns, SDK-level message assertions and any retry/branching keyed on the refusal reason all take the wrong branch and the caller cannot tell a tag-cap rejection from any other bad-request rejection.
Fix: the AddTagsToResource handler's tag-cap check (and the message constructor it uses to build the InvalidGatewayRequestException) in the Storage Gateway service — emit the fixed sentence 'The resultant tag set must not have more than 50 user tags.' with the cap as its only variable part, and keep the documentation prose out of the error payload.
Traces: storagegateway.add-tags-beyond-fifty-on-tape-pool-rejected.

Related but NOT covering this: open issue 20261209T104455Z-storagegateway-addtagstoresource-stub lists this same check, but it reports AddTagsToResource answering NotImplemented from a scaffold stub; the replay shows the operation now implemented and reached (filling a tape pool to 50 tags succeeds, the 51st key is refused with the modelled code), so that issue's 501 condition is gone and the remaining defect is the message wording only. Open issue 20261110T034016Z-storagegateway-storage-gateway-error-replies-use-non-aws-exception covers Storage Gateway message wording for CreateTapePool and DescribeGatewayInformation and carries no key for AddTagsToResource.

## Evidence
Behavioral replay of suite simparity-behavioral-aws-v1, check storagegateway.add-tags-beyond-fifty-on-tape-pool-rejected (storagegateway 3/4 passed, 1 mismatch):

  AssertionError: a 51st tag key gave 'InvalidGatewayRequestException': 'You can create a maximum of 50 tags for each resource.'

  expected (code, message) == ('InvalidGatewayRequestException', 'The resultant tag set must not have more than 50 user tags.')
  actual   (code, message) ==  ('InvalidGatewayRequestException', 'You can create a maximum of 50 tags for each resource.')

HTTP status (400) and Error.Code match; only Error.Message diverges. 'You can create a maximum of 50 tags for each resource.' is verbatim the last paragraph of the AddTagsToResource documentation in the on-disk model, which indicates the message string was taken from the operation docs rather than from the refusal's own text.

Model basis: services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model/com-amazonaws-storagegateway-storagegateway-20130630.json — AddTagsToResource input {ResourceARN required @length 50..500, Tags required}, output {ResourceARN}, errors [InvalidGatewayRequestException (client, 400), InternalServerError (server, 500)].

Everything before the refusal in the check passed: CreateTapePool returned a well-shaped tapepool ARN, add_tags_to_resource filled the pool to 50 keys and echoed ResourceARN, ListTagsForResource converged on the 50 keys, the refused key was not stored, and overwriting an existing key at the cap succeeded — so only the refusal message is wrong.

## Steps to Reproduce
1. Boot the storagegateway emulator from this checkout.
2. CreateTapePool(PoolName=<unique>, StorageClass='GLACIER', Tags=[{Key:'sim2real',Value:'...'}]) and note the returned PoolARN.
3. AddTagsToResource(ResourceARN=PoolARN, Tags=[49 further distinct keys]) so the pool holds exactly 50 tags; confirm with ListTagsForResource.
4. AddTagsToResource(ResourceARN=PoolARN, Tags=[{Key:'overflow', Value:'x'}]).
5. Observe HTTP 400 / InvalidGatewayRequestException with Message 'You can create a maximum of 50 tags for each resource.' instead of AWS's 'The resultant tag set must not have more than 50 user tags.'
6. Re-replay behavioral check storagegateway.add-tags-beyond-fifty-on-tape-pool-rejected to confirm the fix.
