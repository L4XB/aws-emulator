Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-sentiment-job-tag-stop-lifecycle
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-sentiment-job-tag-stop-lifecycle comprehend-describe-endpoint-arn-form-refusals comprehend-list-document-classifier-summaries-max-results-bounds
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|TagResource|4xx->2xx|$
Issue-Key: comprehend|TagResource|4xx->2xx|status
Issue-Key: comprehend|ListTagsForResource|2xx->2xx|$.Tags[*]
Issue-Key: comprehend|DescribeEndpoint|4xx->4xx|$.Message
Issue-Key: comprehend|DescribeEndpoint|4xx->4xx|$.__type
Issue-Key: comprehend|ListDocumentClassifierSummaries|4xx->4xx|$.Message
Issue-Key: comprehend|ListDocumentClassifierSummaries|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 727b5a301510142e60bcd63296c59beb7559e257

# Comprehend refusal paths accept system tags and return the wrong error class and message

> _Note: this issue was identified against the code base at commit `727b5a301510142e60bcd63296c59beb7559e257`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
FOUR net-new root causes (four distinct divergence clusters) in the comprehend crate's REQUEST-REFUSAL layer: a validation rule that is missing entirely (so a request AWS refuses succeeds and poisons state), and two refusals that answer with the wrong error class and the wrong message. A fixer must close all FOUR causes before submitting.

PRIOR ART: replay reports owned_by EMPTY and stub_path EMPTY for all four steps; no open comprehend issue carries these replay keys. The open issues listed for comprehend concern inference content (confidence scores, annotation spans) and stubs, not tag validation or error-class mapping.

Cause 1 of 4: TagResource accepts a reserved 'aws:'-prefixed system tag instead of refusing the call. Fixture comprehend-sentiment-job-tag-stop-lifecycle, step task#9.
  AWS: Smithy: TagResource(ResourceArn required: ComprehendArn @length 0..256 pattern '^arn:aws(-[^:]+)?:comprehend:...$', Tags required: TagList of Tag{Key required @length 1..128, Value @length 0..256}) -> empty output; errors ConcurrentModificationException (400), InvalidRequestException (400), ResourceNotFoundException (404), TooManyTagsException (400), InternalServerException (500). Tag keys in the reserved 'aws:' namespace are system tags that a caller may not create or update, so the whole call is refused: recorded response HTTP 400 with __type 'InvalidRequestException' and Message 'SYSTEM_TAG_VALIDATION_FAILURE: System tag found in the request. You are not allowed to update a system tag'. That message is entirely fixed text for this error class - the 'SYSTEM_TAG_VALIDATION_FAILURE: ' reason prefix followed by the two sentences - with no value interpolated from the request. The refusal is all-or-nothing: no tag from the request is applied.
  Emulator: answers HTTP 200 with an empty body ({}) and applies the tag, i.e. the reserved-namespace check does not exist on the TagResource path.
  Why: a client that probes whether its tagging input is legal gets a success for input AWS rejects, so tag-governance code (which must surface the refusal to the user and retry with a legal key) is never exercised, and the resource silently acquires a key in the namespace AWS reserves for the service - which then changes what every later read of that resource's tags returns (see cause 2).
  Fix: the TagResource handler's input validation in the comprehend crate - reject any Tags[].Key in the reserved 'aws:' namespace before mutating state, returning 400 InvalidRequestException with the message above and applying no tag from the request.
  Traces: comprehend-sentiment-job-tag-stop-lifecycle#task#9.

Cause 2 of 4: ListTagsForResource returns the reserved system tag that the earlier TagResource call should never have been able to store, instead of the resource's user tag. Fixture comprehend-sentiment-job-tag-stop-lifecycle, step task#11.
  AWS: Smithy: ListTagsForResource(ResourceArn required) -> {ResourceArn, Tags: TagList}; errors InvalidRequestException (400), ResourceNotFoundException (404), InternalServerException (500). Because the system-tag call was refused, the tag set read back is exactly the tags the accepted calls applied - in this fixture the single user tag Key 'stage' / Value 'trial'; the key and value are request-supplied values, the requirement being that the set contains the accepted user tags and no key the service rejected.
  Emulator: the single element of $.Tags is the 'aws:'-prefixed key from the refused call carrying the same value ({'Key': 'aws:owner', 'Value': 'trial'} where the recording has {'Key': 'stage', 'Value': 'trial'}), so the stored tag set is wrong both in what it contains and in what it lost.
  Why: tag-driven logic (cost allocation, access control conditions, inventory filters) keys on exact tag keys. Reading back a reserved key that AWS would never have stored - and NOT reading back the user key the client set - makes every tag-filtered query diverge, and this is state corruption that outlives the request that caused it.
  Fix: once cause 1 refuses the call, the tag store for comprehend resources holds only accepted user tags; verify the ListTagsForResource projection returns the stored set verbatim and does not synthesize 'aws:' keys of its own.
  Traces: comprehend-sentiment-job-tag-stop-lifecycle#task#11.

Cause 3 of 4: DescribeEndpoint answers an ARN whose region is wrong with ResourceNotFoundException instead of InvalidRequestException, with the wrong message. Fixture comprehend-describe-endpoint-arn-form-refusals, step task#2.
  AWS: Smithy: DescribeEndpoint(EndpointArn required: ComprehendEndpointArn @length 0..256 pattern '^arn:aws(-[^:]+)?:comprehend:[a-zA-Z0-9-]*:[0-9]{12}:(document-classifier-endpoint|entity-recognizer-endpoint)/[a-zA-Z0-9](-*[a-zA-Z0-9])*$') -> EndpointProperties; errors InvalidRequestException (400), ResourceNotFoundException (404), TooManyRequestsException (429), InternalServerException (500). The region segment of the pattern accepts any region token, so an ARN naming a region other than the endpoint's is syntactically valid and is refused by the ARN check rather than by resource lookup: recorded HTTP 400 with __type 'InvalidRequestException' and Message "Invalid resource ARN: The ARN in your request contains an invalid region. The region is either formatted incorrectly or it doesn't match the region in which you're using Amazon Comprehend. Correct the region, and try again." The message is fixed text for this error class (the 'Invalid resource ARN: ' prefix plus those three sentences); no request value is interpolated.
  Emulator: HTTP 400 with __type 'ResourceNotFoundException' and Message 'RESOURCE_NOT_FOUND: Could not find specified resource.' - i.e. the ARN region check is absent and the request falls through to a lookup miss. Note the emulator also pairs ResourceNotFoundException (modelled httpError 404) with status 400, so the code and status it returns are not even self-consistent.
  Why: the two error classes mean opposite things to a client. InvalidRequestException is a permanent caller-side mistake to be fixed by correcting the ARN; ResourceNotFoundException says the ARN is fine but the endpoint does not exist, which is what a client retries after creating it or waits out during eventual consistency. SDK error-type dispatch (catch ResourceNotFoundException vs InvalidRequestException) therefore takes the wrong branch, and the message gives the operator no hint that the region is at fault.
  Fix: the DescribeEndpoint handler's ARN validation in the comprehend crate - validate the ARN's region against the serving region before resource lookup and raise InvalidRequestException (400) with the invalid-region message; keep ResourceNotFoundException for ARNs that are well-formed and in-region but name no endpoint.
  Traces: comprehend-describe-endpoint-arn-form-refusals#task#2.

Cause 4 of 4: a MaxResults sent as a JSON string is refused as a validation failure instead of a protocol deserialization failure. Fixture comprehend-list-document-classifier-summaries-max-results-bounds, step task#5.
  AWS: Smithy: ListDocumentClassifierSummaries(NextToken: String @length min 1, MaxResults: MaxResultsInteger @range 1..500) -> {DocumentClassifierSummariesList, NextToken}; modelled errors InvalidRequestException (400), TooManyRequestsException (429), InternalServerException (500). A JSON string where the awsJson1_1 wire shape requires an integer fails during deserialization, BEFORE any modelled constraint is applied, so the response is the protocol-level error: recorded HTTP 400 with __type 'SerializationException' and Message 'STRING_VALUE can not be converted to an Integer' (recorded behavior only - SerializationException is not in the service model; it is the JSON protocol's deserialization error and its message is fixed text naming the target type, not a copy of the submitted value).
  Emulator: HTTP 400 with __type 'ValidationException' and Message 'expected number, got string' - a type that is not part of this service's error vocabulary at all, with a generic message of the emulator's own wording.
  Why: clients and SDK retry/branching logic key on __type. 'SerializationException' is a protocol framing fault, while 'ValidationException' is not a Comprehend error type, so an SDK deserializing this response cannot match it to any modelled error and surfaces it as an unknown/unmodelled failure; code that distinguishes malformed-payload from constraint-violation (and the bounds checks exercised by the rest of this fixture, which correctly produce InvalidRequestException) cannot tell the two apart.
  Fix: the comprehend crate's awsJson1_1 request deserializer / shared error mapping - when a member's JSON type does not match the modelled wire type, answer 400 SerializationException with the protocol's '<JSON-TYPE> can not be converted to an <TargetType>' message, and reserve constraint failures for InvalidRequestException.
  Traces: comprehend-list-document-classifier-summaries-max-results-bounds#task#5.

## Evidence
All four clusters: verdict 'mismatch'; stub_path EMPTY and owned_by EMPTY; affected_count 1 each.

Cause 1 - comprehend-sentiment-job-tag-stop-lifecycle#task#9, TagResource (cluster key service=comprehend|TagResource|status=400->200|keys=$,status):
  status: expected 400, got 200
  $: empty_body - expected {'__type': 'InvalidRequestException', 'Message': 'SYSTEM_TAG_VALIDATION_FAILURE: System tag found in the request. You are not allowed to update a system tag'}, got {}
  -> the whole refusal is missing; fixed text is the reason prefix 'SYSTEM_TAG_VALIDATION_FAILURE: ' plus 'System tag found in the request. You are not allowed to update a system tag' (no request-derived parts).

Cause 2 - comprehend-sentiment-job-tag-stop-lifecycle#task#11, ListTagsForResource (expected 200, got 200):
  $.Tags[0]: extra - expected {'Key': 'stage', 'Value': 'trial'}, got {'Key': 'aws:owner', 'Value': 'trial'}
  -> the tag key/value are the fixture's request values; the requirement is that the reserved-namespace key refused in cause 1 is absent and the accepted user tag is present.

Cause 3 - comprehend-describe-endpoint-arn-form-refusals#task#2, DescribeEndpoint (expected 400, got 400):
  $.__type: expected 'InvalidRequestException', got 'ResourceNotFoundException'
  $.Message: expected "Invalid resource ARN: The ARN in your request contains an invalid region. The region is either formatted incorrectly or it doesn't match the region in which you're using Amazon Comprehend. Correct the region, and try again.", got 'RESOURCE_NOT_FOUND: Could not find specified resource.'
  -> the entire expected message is fixed text for the error class; the emulator's text is its own wording and additionally uses an error type modelled as httpError 404 with status 400.

Cause 4 - comprehend-list-document-classifier-summaries-max-results-bounds#task#5, ListDocumentClassifierSummaries (expected 400, got 400):
  $.__type: expected 'SerializationException', got 'ValidationException'
  $.Message: expected 'STRING_VALUE can not be converted to an Integer', got 'expected number, got string'
  -> 'SerializationException' is the awsJson1_1 deserialization error (recorded behavior only, not in the Smithy model); 'ValidationException' is not in this service's error vocabulary. Other steps of the same fixture exercise the @range 1..500 bounds and pass, so only the type-mismatch path is wrong.

Signature across the bundle: all four are refusal-path defects of one layer - one rule missing (cause 1) whose state effect is observable on the next read (cause 2), and two refusals routed to the wrong error class with a message of the emulator's own wording (causes 3 and 4). No per-run value (request id, clock) is involved in any of them.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). All three fixtures replay with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for all four steps below.
2. Cause 1: fixture comprehend-sentiment-job-tag-stop-lifecycle step task#9 - call TagResource on the job ARN with a tag whose Key is in the reserved 'aws:' namespace (the fixture uses Key 'aws:owner', Value 'trial'). The emulator answers HTTP 200 with an empty body; AWS answers HTTP 400 with __type InvalidRequestException and Message 'SYSTEM_TAG_VALIDATION_FAILURE: System tag found in the request. You are not allowed to update a system tag'.
3. Cause 2: same fixture step task#11 - call ListTagsForResource on the same ARN. The emulator returns the stored reserved-namespace tag {'Key': 'aws:owner', 'Value': 'trial'} while the recording returns the resource's user tag {'Key': 'stage', 'Value': 'trial'}. Confirm that once cause 1 refuses the call, no 'aws:'-prefixed key can appear here.
4. Cause 3: fixture comprehend-describe-endpoint-arn-form-refusals step task#2 - call DescribeEndpoint with a syntactically valid ComprehendEndpointArn whose region segment is not the serving region. The emulator answers 400 / ResourceNotFoundException / 'RESOURCE_NOT_FOUND: Could not find specified resource.'; AWS answers 400 / InvalidRequestException / "Invalid resource ARN: The ARN in your request contains an invalid region. ...". Also confirm the other steps of the fixture (other malformed-ARN forms) still behave as recorded after the fix.
5. Cause 4: fixture comprehend-list-document-classifier-summaries-max-results-bounds step task#5 - POST ListDocumentClassifierSummaries with MaxResults encoded as a JSON string. The emulator answers 400 / ValidationException / 'expected number, got string'; AWS answers 400 / SerializationException / 'STRING_VALUE can not be converted to an Integer'. Re-run the in-range and out-of-range MaxResults steps of the same fixture to confirm genuine @range 1..500 violations still produce InvalidRequestException.
6. After the fix, re-replay ALL FOUR steps - comprehend-sentiment-job-tag-stop-lifecycle#task#9 and #task#11, comprehend-describe-endpoint-arn-form-refusals#task#2 and comprehend-list-document-classifier-summaries-max-results-bounds#task#5 - not only the representative task#9. Each must match the recorded status, __type and Message, and the tag set read back must contain only accepted user tags.
