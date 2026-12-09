Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.capacity-provider-explicit-mode-without-explicit-tags-rejected lambda.capacity-provider-explicit-mode-without-tags-rejected lambda.capacity-provider-explicit-tags-over-forty-rejected lambda.capacity-provider-explicit-tags-past-forty-rejected lambda.code-signing-config-listing-unissued-marker-rejected lambda.create-code-signing-config-body-at-5120-bytes-and-one-over-rejected lambda.create-function-twenty-mib-zipfile-runs-with-matching-code-size lambda.publish-layer-version-twenty-mib-zipfile-serves-its-bytes lambda.update-function-code-twenty-mib-zip-runs-and-publishes-its-own-sha256 lambda.update-function-code-zip-over-the-direct-upload-request-ceiling-rejected lambda.durable-callback-heartbeat-accepted-while-callback-open lambda.durable-callback-heartbeat-after-callback-closed-rejected lambda.durable-checkpoint-by-caller-records-step-result lambda.durable-execution-state-read-by-holder-of-live-token lambda.esm-empty-kms-key-arn-stops-filter-criteria-encryption lambda.update-event-source-mapping-empty-kms-key-arn-stops-filter-criteria-encryption lambda.esm-empty-on-failure-destination-removes-the-destination lambda.event-invoke-config-put-reads-back-and-overwrite-drops-omitted lambda.update-event-invoke-config-on-failure-queue-receives-the-failed-event lambda.function-url-without-invoke-mode-serves-a-buffered-response
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.capacity-provider-explicit-mode-without-explicit-tags-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: lambda.capacity-provider-explicit-mode-without-tags-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Key: lambda.capacity-provider-explicit-tags-over-forty-rejected|run#22|AssertionError|assert got == expected, f"41 explicit tags on create answered {got!r}, expected {expected!r}"
Issue-Key: lambda.capacity-provider-explicit-tags-past-forty-rejected|_assert_limit_refusal#15|AssertionError|assert (code == "ValidationException"
Issue-Key: lambda.code-signing-config-listing-unissued-marker-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected the listing to be refused, but it answered: {result!r}")
Issue-Key: lambda.create-code-signing-config-body-at-5120-bytes-and-one-over-rejected|_refused#19|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Key: lambda|CreateFunction|413
Issue-Key: lambda|PublishLayerVersion|413
Issue-Key: lambda|UpdateFunctionCode|413
Issue-Key: lambda.update-function-code-zip-over-the-direct-upload-request-ceiling-rejected|run#19|AssertionError|assert got == want, f"a {len(oversized)}-byte zip was answered {got!r}, expected {want!r}"
Issue-Key: lambda.durable-callback-heartbeat-accepted-while-callback-open|_handoff#15|AssertionError|raise AssertionError("the durable invocation never handed over its execution ARN and checkpoint token")
Issue-Key: lambda.durable-callback-heartbeat-after-callback-closed-rejected|_handoff#15|AssertionError|raise AssertionError("the durable invocation never handed over its execution ARN and checkpoint token")
Issue-Key: lambda.durable-checkpoint-by-caller-records-step-result|_handoff#15|AssertionError|raise AssertionError("the durable invocation never handed over its execution ARN and checkpoint token")
Issue-Key: lambda.durable-execution-state-read-by-holder-of-live-token|_handoff#16|AssertionError|raise AssertionError("the durable invocation never handed over its execution ARN and checkpoint token")
Issue-Key: lambda.esm-empty-kms-key-arn-stops-filter-criteria-encryption|run#33|Timeout|time.sleep(2)
Issue-Key: lambda|CreateEventSourceMapping|InvalidParameterValueException
Issue-Key: lambda.esm-empty-on-failure-destination-removes-the-destination|run#17|AssertionError|assert mapping.get("DestinationConfig") == {"OnFailure": {}}, (
Issue-Key: lambda.event-invoke-config-put-reads-back-and-overwrite-drops-omitted|_wait_for#35|AssertionError|raise AssertionError(f"timed out waiting for {what}; last observation {last!r}")
Issue-Key: lambda.update-event-invoke-config-on-failure-queue-receives-the-failed-event|_first_record#24|AssertionError|raise AssertionError(f"no record reached the on-failure queue within {budget_s:.0f}s")
Issue-Key: lambda.function-url-without-invoke-mode-serves-a-buffered-response|run#10|AssertionError|assert re.fullmatch(r"[a-z0-9]+", labels[0]) and labels[1:3] == ["lambda-url", ctx.region] and (
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# Lambda control plane: 10 net-new causes - capacity-provider tag validation, code-signing-config validation, direct uploads answered with a bare 413, ESM destination/KMS handling, durable handover, and the function URL address

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Ten net-new root causes in the Lambda service. Each is numbered with its own failing check ids.

Cause 1 of 10: CreateCapacityProvider accepts PropagateTags Mode 'Explicit' with no ExplicitTags.
AWS: when PropagateTags.Mode is Explicit the request must carry the tags to propagate; a request with Mode Explicit and no ExplicitTags (or an empty map) is refused with a 400 validation refusal naming propagateTags.explicitTags, and no capacity provider is created.
Emulator: answers 202 and creates the provider with PropagateTags {'Mode': 'Explicit'} and no tags.
Why: a provider is created in a state AWS forbids, so nothing is propagated and the client never learns its request was incomplete.
Fix: the CreateCapacityProvider input validation (PropagateTags mode/tags coupling).
Traces: lambda.capacity-provider-explicit-mode-without-explicit-tags-rejected, lambda.capacity-provider-explicit-mode-without-tags-rejected

Cause 2 of 10: the over-40-ExplicitTags refusal message omits the offending value.
AWS: the refusal is ValidationException with the standard one-error form that quotes the value: "1 validation error detected: Value '{A=value-A, B=value-B, ...}' at 'propagateTags.explicitTags' failed to satisfy constraint: Member must have length less than or equal to 40". The fixed text is "1 validation error detected: Value '" ... "' at 'propagateTags.explicitTags' failed to satisfy constraint: Member must have length less than or equal to 40"; the quoted map is the request's own tags rendered as {k=v, ...}.
Emulator: ValidationException with "1 validation error detected: Value at 'propagateTags.explicitTags' failed to satisfy constraint: Member must have length less than or equal to 40" - the "Value '<the map>'" part is missing.
Why: clients and humans that read the quoted value out of the message (the standard AWS validation shape) lose it, and the message differs from AWS's wording.
Fix: the validation-message formatter for map-valued members in the capacity-provider handler.
Traces: lambda.capacity-provider-explicit-tags-over-forty-rejected, lambda.capacity-provider-explicit-tags-past-forty-rejected

Cause 3 of 10: ListCodeSigningConfigs accepts a Marker that was never issued.
AWS: Marker is an opaque pagination token (Smithy: lambda ListCodeSigningConfigs input Marker httpQuery, errors InvalidParameterValueException httpError 400); a token the service never issued is refused with InvalidParameterValueException (400), not treated as 'past the end'.
Emulator: answers 200 with CodeSigningConfigs: [].
Why: a client paginating with a corrupted/foreign token silently sees an empty page instead of an error, so it concludes there are no configs.
Fix: the lambda pagination-token validation in the ListCodeSigningConfigs handler.
Traces: lambda.code-signing-config-listing-unissued-marker-rejected

Cause 4 of 10: CreateCodeSigningConfig accepts a request body over the service's 5120-byte ceiling.
AWS: the CreateCodeSigningConfig request body is capped at 5120 bytes; a body at the bound is accepted (201) and one byte over is refused (400). Recorded behaviour only for the exact ceiling - it is not in the model; Smithy: CreateCodeSigningConfig errors InvalidParameterValueException httpError 400, success 201.
Emulator: the over-the-bound request is accepted with 201 and a config is minted.
Why: a client gets a config AWS would not have created, so its over-large AllowedPublishers list behaves differently here than on AWS and the boundary cannot be tested.
Fix: the request-body size check in the CreateCodeSigningConfig handler.
Traces: lambda.create-code-signing-config-body-at-5120-bytes-and-one-over-rejected

Cause 5 of 10: direct code uploads are answered with a bare HTTP 413 and the ceiling is far below AWS's.
AWS: a direct (ZipFile) upload is accepted up to the 50 MB package limit; a request over the request ceiling is refused with a modelled error carrying a code and message - 'RequestEntityTooLargeException' with "Request must be smaller than <ceiling> bytes for the <operation> operation" (the operation name and the ceiling are the variable parts; the rest is fixed) - so CreateFunction/UpdateFunctionCode/PublishLayerVersion with a 20 MiB zip must SUCCEED.
Emulator: a 20 MiB ZipFile is refused on CreateFunction, UpdateFunctionCode and PublishLayerVersion with HTTP 413 and an EMPTY error body (botocore reports the code as '413' with no message), and the over-ceiling case is likewise a bare ('413', '', 413) instead of the named error.
Why: ordinary deployments (any package over a few MiB) fail outright, and the failure carries no error code, so SDK retry/branching on RequestEntityTooLargeException cannot work and nothing tells the caller the body was too large.
Fix: the HTTP request-body limit in front of the lambda handlers (raise it to AWS's ceiling) and the error serializer for an over-ceiling body (emit RequestEntityTooLargeException with the operation-specific message).
Traces: lambda.create-function-twenty-mib-zipfile-runs-with-matching-code-size, lambda.publish-layer-version-twenty-mib-zipfile-serves-its-bytes, lambda.update-function-code-twenty-mib-zip-runs-and-publishes-its-own-sha256, lambda.update-function-code-zip-over-the-direct-upload-request-ceiling-rejected

Cause 6 of 10: a durable invocation never hands its execution ARN and checkpoint token to the handler.
AWS: when a function with a DurableConfig is invoked, the event the handler receives carries DurableExecutionArn (and the invoke response carries it in x-amz-durable-execution-arn) plus the checkpoint token the handler uses to call Checkpoint/Heartbeat, so a handler can read event['DurableExecutionArn'] and hand it to a caller.
Emulator: the handler never receives it - the execution fails with KeyError 'DurableExecutionArn' / the handover step reports 'the durable invocation never handed over its execution ARN and checkpoint token'.
Why: no durable handler written against AWS's event shape can run: every checkpoint, heartbeat and caller-driven step is unreachable. (The end-to-end durable surface is also tracked by 20261128T011751Z-lambda-durable-execution-is-unusable-end-to-end.md; these four checks are not covered by it.)
Fix: the durable invoke path's event construction (add DurableExecutionArn and the checkpoint token to the handler event).
Traces: lambda.durable-callback-heartbeat-accepted-while-callback-open, lambda.durable-callback-heartbeat-after-callback-closed-rejected, lambda.durable-checkpoint-by-caller-records-step-result, lambda.durable-execution-state-read-by-holder-of-live-token

Cause 7 of 10: event-source-mapping filter-criteria encryption wrongly refuses the caller.
AWS: CreateEventSourceMapping/UpdateEventSourceMapping accept KMSKeyArn to encrypt FilterCriteria; the member's pattern explicitly admits the empty string (Smithy: CreateEventSourceMapping member KMSKeyArn pattern '^(arn:(aws[a-zA-Z-]*)?:[a-z0-9-.]+:.*)|()$'), and passing an empty value stops filter-criteria encryption and leaves the mapping working. A key whose policy does allow the Lambda service principal is used without complaint.
Emulator: CreateEventSourceMapping is refused with InvalidParameterValueException 'Lambda service principal was denied access to decrypt your filter criteria. Please check your KMS key policy' even though the key policy grants it, and the empty-KMSKeyArn scenario produces no response at all inside its budget.
Why: filter criteria cannot be encrypted (or un-encrypted) at all; a correct key policy is reported as denied, sending the operator after a non-existent policy problem.
Fix: the event-source-mapping KMS handling - evaluate the key policy for the lambda service principal correctly and treat an empty KMSKeyArn as 'remove encryption'.
Traces: lambda.esm-empty-kms-key-arn-stops-filter-criteria-encryption, lambda.update-event-source-mapping-empty-kms-key-arn-stops-filter-criteria-encryption

Cause 8 of 10: an empty OnFailure Destination does not remove the destination.
AWS: UpdateEventSourceMapping with DestinationConfig {OnFailure: {Destination: ''}} removes the on-failure destination, and the mapping then reads back DestinationConfig {'OnFailure': {}} - the empty string is the documented 'clear it' value.
Emulator: the mapping reads back {'OnFailure': {'Destination': ''}} - the empty string is stored verbatim.
Why: a client cannot detach a failure destination; subsequent reads show a destination that is not a valid ARN, and anything that resolves it fails.
Fix: the UpdateEventSourceMapping DestinationConfig merge (treat an empty Destination as removal).
Traces: lambda.esm-empty-on-failure-destination-removes-the-destination

Cause 9 of 10: asynchronous on-failure destinations never receive the failed event.
AWS: with an event-invoke config whose DestinationConfig.OnFailure names a queue, an asynchronous invocation that exhausts its retries delivers a failure record to that queue (the invocation record envelope with requestContext.condition 'RetriesExhausted' and the responsePayload), both when the config is created with PutFunctionEventInvokeConfig and when it is changed with UpdateFunctionEventInvokeConfig.
Emulator: no record ever arrives - both checks exhaust their wait with no message on the destination.
Why: the async failure path is silently lossy: dead-letter/destination based error handling never fires, so failures disappear.
Fix: the asynchronous invoke pipeline's destination delivery on terminal failure (and the retry accounting that triggers it).
Traces: lambda.event-invoke-config-put-reads-back-and-overwrite-drops-omitted, lambda.update-event-invoke-config-on-failure-queue-receives-the-failed-event

Cause 10 of 10: CreateFunctionUrlConfig publishes a path-style loopback URL rather than a function-URL address.
AWS: FunctionUrl is required and is an https URL of the form https://<url-id>.lambda-url.<region>.on.aws/ - the model even constrains it to 40-100 characters (Smithy: CreateFunctionUrlConfig output member FunctionUrl required, length min 40 max 100), so the first label is the url id, the next two labels are 'lambda-url' and the region, and the path is '/'.
Emulator: publishes a path-based URL whose host is the emulator's shared loopback address and whose path carries the id ('/_aws/lambda-url/<id>/'), so the host has no url-id/lambda-url/region labels at all.
Why: a client that parses the url id or the region out of the published URL, or that relies on the host being per-resource (Host header, cookie domain, SNI, CORS origin), gets a value that cannot be parsed - and the function URL's own request context reports the loopback host. The emulator can serve this on a per-resource listener and still be reachable.
Fix: the function-URL address publication (mint a per-resource host of the documented shape and serve it) in the CreateFunctionUrlConfig handler.
Traces: lambda.function-url-without-invoke-mode-serves-a-buffered-response

## Evidence
Cause 1: AssertionError: the call was expected to be refused but succeeded: {... 'HTTPStatusCode': 202 ... 'PropagateTags': {'Mode': 'Explicit'} ...} (twice).
Cause 2: AssertionError: 41 explicit tags on create answered ('ValidationException', "1 validation error detected: Value at 'propagateTags.explicitTags' failed to satisfy constraint: Member must have length less than or equal to 40"), expected ('ValidationException', "1 validation error detected: Value '{A=value-A, B=value-B, ...}' at 'propagateTags.explicitTags' failed to satisfy constraint: Member must have length less than or equal to 40").
Cause 3: AssertionError: expected the listing to be refused, but it answered: {... 'HTTPStatusCode': 200 ...  'CodeSigningConfigs': []}.
Cause 4: AssertionError: expected a refusal, the call answered {... 'HTTPStatusCode': 201 ... 'CodeSigningConfig': {'CodeSigningConfigId': 'csc-...', ...}}.
Cause 5: botocore.exceptions.ClientError: An error occurred (413) when calling the CreateFunction operation: (empty message); same for PublishLayerVersion and UpdateFunctionCode; and AssertionError: a 56623409-byte zip was answered ('413', '', 413), expected ('RequestEntityTooLargeException', 'Request must be smaller than 70167211 bytes for the UpdateFunctionCode operation', 413).
Cause 6: AssertionError: the durable invocation never handed over its execution ARN and checkpoint token (x4); the underlying handler failure elsewhere reads {'ErrorMessage': "'DurableExecutionArn'", 'ErrorType': 'KeyError'}.
Cause 7: botocore.errorfactory.InvalidParameterValueException: ... when calling the CreateEventSourceMapping operation: Lambda service principal was denied access to decrypt your filter criteria. Please check your KMS key policy; and Error: Check timed out after 60.0s for the empty-key twin.
Cause 8: AssertionError: an empty Destination must remove the on-failure destination, the mapping reads {'OnFailure': {'Destination': ''}}.
Cause 9: AssertionError: timed out waiting for a failure record for probe 1; last observation None, and AssertionError: no record reached the on-failure queue within the budget.
Cause 10: AssertionError: CreateFunctionUrlConfig must publish <url-id>.lambda-url.<region>.<domain>/, got host labels ['0', '0'] after a 3-char id and path '/_aws/lambda-url/<32-hex id>/'.

## Steps to Reproduce
Cause 1: CreateCapacityProvider with PropagateTags {Mode: 'Explicit'} and no ExplicitTags.
Cause 2: CreateCapacityProvider with 41 ExplicitTags and read the ValidationException message.
Cause 3: ListCodeSigningConfigs with Marker='<a token the service never issued>'.
Cause 4: CreateCodeSigningConfig with a request body of 5121 bytes.
Cause 5: CreateFunction / UpdateFunctionCode / PublishLayerVersion with a 20 MiB ZipFile (must succeed), and UpdateFunctionCode with a ~54 MiB zip (must be RequestEntityTooLargeException).
Cause 6: create a function with DurableConfig and invoke it; read event['DurableExecutionArn'] in the handler.
Cause 7: CreateEventSourceMapping with FilterCriteria and a KMSKeyArn whose key policy allows lambda.amazonaws.com, then UpdateEventSourceMapping with KMSKeyArn=''.
Cause 8: UpdateEventSourceMapping with DestinationConfig {OnFailure: {Destination: ''}} and GetEventSourceMapping.
Cause 9: PutFunctionEventInvokeConfig with DestinationConfig.OnFailure to a queue, MaximumRetryAttempts 0, then invoke asynchronously a function that always raises; poll the queue.
Cause 10: CreateFunctionUrlConfig and parse the returned FunctionUrl host.
