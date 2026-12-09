Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-create-trail-multi-region-needs-global-service-events
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-create-trail-multi-region-needs-global-service-events cloudtrail-trail-basic-event-selectors-replaced-by-advanced cloudtrail-create-trail-malformed-kms-key-id cloudtrail-create-trail-s3-key-prefix-length-bound cloudtrail-update-trail-invalid-s3-bucket-name cloudtrail-update-trail-s3-key-prefix-length-bound cloudtrail-update-trail-without-trail-name
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|CreateTrail|4xx->2xx|$.Message
Issue-Key: cloudtrail|CreateTrail|4xx->2xx|$.__type
Issue-Key: cloudtrail|CreateTrail|4xx->2xx|status
Issue-Key: cloudtrail|GetTrail|4xx->2xx|$.Message
Issue-Key: cloudtrail|GetTrail|4xx->2xx|$.__type
Issue-Key: cloudtrail|GetTrail|4xx->2xx|status
Issue-Key: cloudtrail|PutEventSelectors|4xx->2xx|$.Message
Issue-Key: cloudtrail|PutEventSelectors|4xx->2xx|$.__type
Issue-Key: cloudtrail|PutEventSelectors|4xx->2xx|status
Issue-Key: cloudtrail|GetEventSelectors|2xx->2xx|$.EventSelectors[*].DataResources[*].Values[*]
Issue-Key: cloudtrail|GetEventSelectors|2xx->2xx|$.EventSelectors[*].ReadWriteType
Issue-Key: cloudtrail|CreateTrail|4xx->4xx|$.Message
Issue-Key: cloudtrail|CreateTrail|4xx->4xx|$.__type
Issue-Related: 20261209T100636Z-cloudtrail-trail-identifier-handling-malformed-arns-accepted-and.md
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# cloudtrail trail configuration validation: invalid inputs accepted and refusals misworded (7 causes)

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTrail

## Description
Seven net-new causes in the validation of trail-configuration input on CreateTrail / UpdateTrail / PutEventSelectors: two inputs AWS refuses are accepted (and the accepted state is then observable on the read paths), one refusal is classified as the wrong modeled error, and three refusals carry emulator-authored sentences instead of AWS's. Every cause below must be closed before this issue is submitted.

Cause 1 of 7: CreateTrail accepts IsMultiRegionTrail=true together with IncludeGlobalServiceEvents=false.
AWS: CreateTrail models InvalidParameterCombinationException (httpError 400, awsQueryError code InvalidParameterCombinationError). The recorded answer for that combination is 400 with __type InvalidParameterCombinationException and Message "Multi-Region trail must include global service events." - entirely fixed text, no value from the request.
Emulator: 200, and the trail is created.
Why: a client gets a multi-Region trail AWS would never have created, so the configuration error surfaces (if at all) much later, and code that depends on the refusal never sees it.
Fix: CreateTrail's input validation (the parameter-combination check), before the trail is written to state.
Traces: cloudtrail-create-trail-multi-region-needs-global-service-events#task#3.

Cause 2 of 7: GetTrail then reports a trail that must not exist.
AWS: after the refusal in cause 1 no trail exists, so GetTrail for that name is refused: recorded 400 with __type TrailNotFoundException and Message "Unknown trail: <trailName> for the user: <accountId>" - fixed text "Unknown trail: " ... " for the user: ", with the requested trail name and the caller's account id as the variable parts. (The model declares TrailNotFoundException httpError 404; the recording shows CloudTrail answering 400, which the emulator already matches elsewhere.)
Emulator: 200 with the trail body, because cause 1 persisted it.
Why: the emulator's state diverges from AWS's for the whole rest of the session - a client sees a trail that does not exist on AWS.
Fix: follows from cause 1 (nothing is written when the combination is refused); the step is listed separately because it is its own replayed assertion and must be re-run.
Traces: cloudtrail-create-trail-multi-region-needs-global-service-events#task#4.

Cause 3 of 7: PutEventSelectors accepts a DataResources.Values entry that is not an ARN or partial ARN.
AWS: PutEventSelectors models InvalidEventSelectorsException (httpError 400). Smithy DataResource.Values doc: "An array of Amazon Resource Name (ARN) strings or partial ARN strings for the specified resource type" (for AWS::S3::Object, forms like arn:aws:s3:::bucket/prefix). A bare "<bucket>/<prefix>" value is refused: recorded 400, __type InvalidEventSelectorsException, Message "Value <value> for DataResources.Values is invalid." - fixed text "Value " ... " for DataResources.Values is invalid.", with the offending value copied from the request.
Emulator: 200, and the selector is stored as given.
Why: a client that mis-specifies a data resource believes data-event logging is configured when AWS would have rejected it.
Fix: PutEventSelectors' validation of EventSelectors[].DataResources[].Values.
Traces: cloudtrail-trail-basic-event-selectors-replaced-by-advanced#task#6.

Cause 4 of 7: GetEventSelectors then reports the wrongly accepted selector instead of the one AWS retained.
AWS: the read back after the refusal in cause 3 still describes the previously accepted selector - recorded EventSelectors[0].DataResources[0].Values[0] = "arn:aws:s3:::<bucket>/<prefix>" (ARN form) and EventSelectors[0].ReadWriteType = "WriteOnly" (the value that was put).
Emulator: returns Values[0] = "<bucket>/<prefix>" (the bare, non-ARN value it should have refused) and ReadWriteType = "All" (the model's documented default for EventSelector.ReadWriteType - "By default, the value is All"), i.e. the refused request overwrote the retained selector and its ReadWriteType fell back to the default.
Why: a client reading its trail's data-event configuration sees a resource value in a form AWS never stores and a read/write scope it did not ask for, so it logs the wrong events.
Fix: follows from cause 3, plus GetEventSelectors' rendering of stored selectors (the stored value must round-trip in the form AWS reports, and a stored ReadWriteType must not be replaced by the default); listed separately because it is its own replayed assertion.
Traces: cloudtrail-trail-basic-event-selectors-replaced-by-advanced#task#7.

Cause 5 of 7: a malformed KmsKeyId is classified as not-found rather than invalid.
AWS: CreateTrail models both InvalidKmsKeyIdException ("thrown when the KMS key ARN is not valid", httpError 400) and KmsKeyNotFoundException (httpError 400). For a KmsKeyId that is not a valid key id/ARN at all, the recorded answer is 400 with __type InvalidKmsKeyIdException and a Message beginning with the fixed text "KMS key ID " followed by the key id supplied in the request (the remainder of the recorded sentence is clipped in the replay detail - take it verbatim from the fixture step).
Emulator: 400 with __type KmsKeyNotFoundException and its own sentence.
Why: the two errors mean opposite things to a client: "your input is malformed, fix the request" versus "the key does not exist, create it or grant access". Retry and remediation logic branching on __type does the wrong thing.
Fix: CreateTrail's KMS key validation order - check the key id's syntax and answer InvalidKmsKeyIdException before any existence lookup.
Traces: cloudtrail-create-trail-malformed-kms-key-id#task#3.

Cause 6 of 7: the over-long S3KeyPrefix refusal is reworded.
AWS: CreateTrail models InvalidS3PrefixException (httpError 400). The recorded Message is "S3 prefix is longer than maximum length: <prefix>" - fixed text "S3 prefix is longer than maximum length: " followed by the offending prefix from the request (the recorded sentence is clipped in the replay detail; take it verbatim from the fixture). Status and __type match already.
Emulator: "S3KeyPrefix is 201 characters long; the maximum length is 200 characters" - an emulator-authored sentence naming the member and the limit instead of AWS's wording.
Why: operators and clients that match or display the service's message see text AWS never emits.
Fix: CreateTrail's S3 key-prefix validation message (shared with UpdateTrail's, per the clustered update step).
Traces: cloudtrail-create-trail-s3-key-prefix-length-bound#task#3 (and #task#4).

Cause 7 of 7: the too-short S3BucketName refusal is reworded.
AWS: InvalidS3BucketNameException (httpError 400). The recorded Message is "S3 bucket name too short. Minimum allowed length: 3 characters. Specified name length: 2 characters." - fixed text "S3 bucket name too short. Minimum allowed length: ", " characters. Specified name length: ", " characters."; the variable parts are the service's minimum (3) and the length of the name in the request.
Emulator: "S3 bucket name <name> is not valid" - a single generic sentence that neither states the rule nor the lengths.
Why: as cause 6; the caller is not told which bucket-name rule was broken.
Fix: the shared S3 bucket-name validation message used by UpdateTrail (and CreateTrail).
Traces: cloudtrail-update-trail-invalid-s3-bucket-name#task#6 (cluster also covers #task#7, #task#8, cloudtrail-update-trail-s3-key-prefix-length-bound#task#4, cloudtrail-update-trail-without-trail-name#task#5).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout:
- cloudtrail-create-trail-multi-region-needs-global-service-events#task#3: expected 400, __type InvalidParameterCombinationException, Message "Multi-Region trail must include global service events."; actual 200 with no error members.
- cloudtrail-create-trail-multi-region-needs-global-service-events#task#4 (GetTrail): expected 400, __type TrailNotFoundException, Message "Unknown trail: <name> for the user: 000000000000"; actual 200.
- cloudtrail-trail-basic-event-selectors-replaced-by-advanced#task#6 (PutEventSelectors): expected 400, __type InvalidEventSelectorsException, Message "Value <bucket>/<prefix> for DataResources.Values is invalid."; actual 200.
- cloudtrail-trail-basic-event-selectors-replaced-by-advanced#task#7 (GetEventSelectors): expected Values[0]="arn:aws:s3:::<bucket>/<prefix>" and ReadWriteType="WriteOnly"; actual Values[0]="<bucket>/<prefix>" and ReadWriteType="All".
- cloudtrail-create-trail-malformed-kms-key-id#task#3: expected __type InvalidKmsKeyIdException with Message starting "KMS key ID <supplied key id>"; actual __type KmsKeyNotFoundException with a different sentence.
- cloudtrail-create-trail-s3-key-prefix-length-bound#task#3: expected Message "S3 prefix is longer than maximum length: <prefix>"; actual "S3KeyPrefix is 201 characters long; the maximum length is 200 characters".
- cloudtrail-update-trail-invalid-s3-bucket-name#task#6 (cluster of 5): expected Message "S3 bucket name too short. Minimum allowed length: 3 characters. Specified name length: 2 characters."; actual "S3 bucket name ab is not valid".
All clusters report verdict=mismatch with empty stub_path and empty owned_by.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. Run replay_wire_corpus on simparity-wire-aws-v1 and read the service=cloudtrail clusters for CreateTrail, GetTrail, PutEventSelectors, GetEventSelectors and UpdateTrail.
3. By hand: (a) CreateTrail with IsMultiRegionTrail=true, IncludeGlobalServiceEvents=false -> expect 400 InvalidParameterCombinationException "Multi-Region trail must include global service events.", observe 200; then GetTrail on that name -> expect 400 TrailNotFoundException, observe 200. (b) PutEventSelectors with DataResources[{Type:"AWS::S3::Object",Values:["<bucket>/<prefix>"]}] -> expect 400 InvalidEventSelectorsException "Value <bucket>/<prefix> for DataResources.Values is invalid.", observe 200; then GetEventSelectors -> expect the previously stored ARN-form value with ReadWriteType WriteOnly, observe the bare value with ReadWriteType All. (c) CreateTrail with a syntactically invalid KmsKeyId -> expect InvalidKmsKeyIdException, observe KmsKeyNotFoundException. (d) CreateTrail with a 201-character S3KeyPrefix, and UpdateTrail with S3BucketName="ab" -> compare the Message text against the recorded responses.
