Issue-Source: trace-sweep-divergence
Issue-Trace: s3c-access-grants-location-delete-identifier-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3c-access-grants-location-delete-identifier-edges s3control-delete-access-grant-id-not-in-uuid-form-refused multi-region-access-point-operation-token-at-model-max-length-rejected s3control-get-multi-region-access-point-name-of-fifty-one-characters-refused
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|DeleteAccessGrantsLocation|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|DeleteAccessGrantsLocation|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|DeleteAccessGrantsLocation|4xx->4xx|$.ErrorResponse.Error.URI
Issue-Key: s3control|DeleteAccessGrantsLocation|4xx->4xx|status
Issue-Key: s3control|DeleteAccessGrant|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|DeleteAccessGrant|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|DeleteAccessGrant|4xx->4xx|$.ErrorResponse.Error.URI
Issue-Key: s3control|DeleteAccessGrant|4xx->4xx|status
Issue-Key: s3control|DescribeMultiRegionAccessPointOperation|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|DescribeMultiRegionAccessPointOperation|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|DescribeMultiRegionAccessPointOperation|4xx->4xx|$.ErrorResponse.Error.URI
Issue-Key: s3control|DescribeMultiRegionAccessPointOperation|4xx->4xx|status
Issue-Key: s3control|GetMultiRegionAccessPoint|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|GetMultiRegionAccessPoint|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|GetMultiRegionAccessPoint|4xx->4xx|$.ErrorResponse.Error.URI
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 5992addd8e58f0c1865e43f00a9b3719b3ebfefa

# s3control path identifiers are not refused as InvalidURI when they violate their URI constraints

> _Note: this issue was identified against the code base at commit `5992addd8e58f0c1865e43f00a9b3719b3ebfefa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAccessGrantsLocation

## Description
S3 Control resolves every `httpLabel` identifier at the URI layer, BEFORE any resource lookup or input-shape validation. When a path identifier cannot be resolved as a well-formed S3-Control resource URI, AWS answers 400 with the REST-XML error code `InvalidURI`, the fixed message "Couldn't parse the specified URI." and an `<URI>` element holding the resource-relative URI that failed to parse. The emulator never produces that class of error on a path identifier: it either runs Smithy constraint validation and emits a generic `ValidationException`, or it skips straight to a state lookup and emits a 404 not-found error. This bundle collects 6 causes, all one fault — path identifiers are validated/looked up instead of being parsed.

Cause 1 of 6: DeleteAccessGrantsLocation with an AccessGrantsLocationId longer than its modeled maximum.
AWS: Smithy: DeleteAccessGrantsLocation uri /v20180820/accessgrantsinstance/location/{AccessGrantsLocationId}, AccessGrantsLocationId @httpLabel @length(min 1, max 64) @pattern ^[a-zA-Z0-9\-]+$; the service models NO errors (errors: []), so the error contract is recorded behavior only. Recording: 400, Code `InvalidURI`, Message "Couldn't parse the specified URI." (fixed text, no variable part), and `<URI>` = `accessgrantsinstance/location/<the id from the request path>`.
Emulator: 400 with Code `ValidationException` and Message "1 validation error detected: Value '<id>' at 'accessGrantsLocationId' failed to satisfy constraint: Member must have length less than or equal to 64", and no `<URI>` element at all.
Why: a client branching on `InvalidURI` (an unparseable identifier, non-retryable, fix the path) sees an error code AWS never emits on this API, and SDK error-shape matching falls through to a generic service error. Code and message are both requirements.
Fix: the s3control path/URI resolution layer that maps a request line to an operation + identifiers, ahead of the generated input validator.
Traces: s3c-access-grants-location-delete-identifier-edges#task#2

Cause 2 of 6: DeleteAccessGrantsLocation with an AccessGrantsLocationId at the modeled 64-character maximum.
AWS: same operation/model as cause 1 — the value satisfies both @length and @pattern. Recorded behavior only: 400, Code `InvalidURI`, Message "Couldn't parse the specified URI.", `<URI>` = `accessgrantsinstance/location/<id>`. The recording shows AWS refuses the identifier at URI-parse time rather than reporting the location absent.
Emulator: 404, Code `NoSuchAccessGrantsLocationError`, Message "The specified access grants location does not exist", no `<URI>` element.
Why: status class differs (400 vs 404), so a client's retry/branch logic takes the not-found path for a request AWS treats as malformed.
Fix: same URI resolution layer; the identifier must be refused before DeleteAccessGrantsLocation's handler consults state.
Traces: s3c-access-grants-location-delete-identifier-edges#task#3

Cause 3 of 6: DeleteAccessGrant with an AccessGrantId that satisfies the modeled pattern but is not a resolvable grant id.
AWS: Smithy: DeleteAccessGrant uri /v20180820/accessgrantsinstance/grant/{AccessGrantId}, AccessGrantId @httpLabel @length(min 1, max 64) @pattern ^[a-zA-Z0-9\-]+$. Recorded behavior only: 400, Code `InvalidURI`, Message "Couldn't parse the specified URI.", `<URI>` = `accessgrantsinstance/grant/<the id from the request path>`.
Emulator: 404, Code `NoSuchAccessGrantError`, Message "The specified access grant does not exist", no `<URI>`.
Why: same as cause 2 — a malformed-URI refusal is reported as a missing resource, inverting the client's 4xx handling.
Fix: DeleteAccessGrant's path identifier resolution, ahead of the grant state lookup.
Traces: s3control-delete-access-grant-id-not-in-uuid-form-refused#task#2

Cause 4 of 6: DeleteAccessGrant with an AccessGrantId containing a character outside the modeled pattern.
AWS: as cause 3; the value violates @pattern ^[a-zA-Z0-9\-]+$. Recorded behavior only: 400, Code `InvalidURI`, Message "Couldn't parse the specified URI.", `<URI>` = `accessgrantsinstance/grant/<id>`.
Emulator: 400, Code `ValidationException`, Message "1 validation error detected: Value '<id>' at 'accessGrantId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9\-]+$", no `<URI>`.
Why: the status matches but the code and message do not, so error-code dispatch fails.
Fix: as cause 1 — do not surface the generated constraint violation for an @httpLabel member; refuse the URI.
Traces: s3control-delete-access-grant-id-not-in-uuid-form-refused#task#3

Cause 5 of 6: DescribeMultiRegionAccessPointOperation with a RequestTokenARN at the model maximum.
AWS: Smithy: DescribeMultiRegionAccessPointOperation binds RequestTokenARN as an @httpLabel with @length; the service models no errors. Recorded behavior only: 400, Code `InvalidURI`, Message "Couldn't parse the specified URI.", `<URI>` = `async-requests/mrap/<the request token from the path>`.
Emulator: 404, Code `NoSuchAsyncRequest`, Message "The specified request was not found.", no `<URI>`.
Why: a client polling an async MRAP operation cannot distinguish "token is unparseable" from "token unknown"; it keeps polling a request AWS has already rejected as malformed.
Fix: the async-request path resolution for the MRAP operation route, ahead of the async-request state lookup.
Traces: multi-region-access-point-operation-token-at-model-max-length-rejected#task#2

Cause 6 of 6: GetMultiRegionAccessPoint with a Name one character past the MRAP name maximum.
AWS: Smithy: GetMultiRegionAccessPoint binds Name as an @httpLabel; the service models no errors. Recorded behavior only: 400, Code `InvalidURI`, Message "Couldn't parse the specified URI.", `<URI>` = `mrap/instances/<the name from the path>`.
Emulator: 400, Code `InvalidRequest`, Message "The provided Amazon S3 MultiRegionAccessPoint name is invalid", no `<URI>`.
Why: the emulator does refuse, but under a different error code and message than AWS, and without the `<URI>` element clients use to report which path failed.
Fix: route the overlong MRAP name through the same URI-parse refusal as the other identifiers instead of a hand-written name validator.
Traces: s3control-get-multi-region-access-point-name-of-fifty-one-characters-refused#task#2

Related open issues (none of which cover these: they concern the {AccountId}. host prefix and Batch Operations): 20261216T221148Z-s3control-reopens-the-modeled-s3control-accountid-host-prefix-is.md, 20261029T192817Z-s3control-batch-operations-jobs-never-settle-and-refuse.md.

## Evidence
Replay of trace set simparity-wire-aws-v1, all 6 clusters service=s3control.
1) s3c-access-grants-location-delete-identifier-edges#task#2 (also task#4): expected 400 Code 'InvalidURI' / Message "Couldn't parse the specified URI." / URI 'accessgrantsinstance/location/<65-char id>'; got 400 Code 'ValidationException' / Message "1 validation error detected: Value '<id>' at 'accessGrantsLocationId' failed to satisfy constraint: Member must have length less than or equal to 64" / URI absent.
2) s3c-access-grants-location-delete-identifier-edges#task#3 (also task#6): expected 400 'InvalidURI'; got 404 'NoSuchAccessGrantsLocationError' / 'The specified access grants location does not exist'; URI absent.
3) s3control-delete-access-grant-id-not-in-uuid-form-refused#task#2: expected 400 'InvalidURI' / URI 'accessgrantsinstance/grant/abc-123'; got 404 'NoSuchAccessGrantError' / 'The specified access grant does not exist'.
4) s3control-delete-access-grant-id-not-in-uuid-form-refused#task#3: expected 400 'InvalidURI'; got 400 'ValidationException' / "...at 'accessGrantId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9\\-]+$".
5) multi-region-access-point-operation-token-at-model-max-length-rejected#task#2: expected 400 'InvalidURI' / URI 'async-requests/mrap/<token>'; got 404 'NoSuchAsyncRequest' / 'The specified request was not found.'.
6) s3control-get-multi-region-access-point-name-of-fifty-one-characters-refused#task#2: expected 400 'InvalidURI' / URI 'mrap/instances/<name>'; got 400 'InvalidRequest' / 'The provided Amazon S3 MultiRegionAccessPoint name is invalid'.

## Steps to Reproduce
1. Boot the emulator and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Fixture s3c-access-grants-location-delete-identifier-edges, step task#2: DELETE /v20180820/accessgrantsinstance/location/<65 'f' characters> against the {AccountId}. host. Observe 400 ValidationException instead of 400 InvalidURI with an <URI> element.
3. Step task#3 of the same fixture: repeat with a 64-character id. Observe 404 NoSuchAccessGrantsLocationError instead of 400 InvalidURI.
4. Fixture s3control-delete-access-grant-id-not-in-uuid-form-refused, steps task#2 and task#3: DELETE /v20180820/accessgrantsinstance/grant/abc-123 and .../grant/<id containing '_'>.
5. Fixture multi-region-access-point-operation-token-at-model-max-length-rejected, step task#2, and fixture s3control-get-multi-region-access-point-name-of-fifty-one-characters-refused, step task#2.
