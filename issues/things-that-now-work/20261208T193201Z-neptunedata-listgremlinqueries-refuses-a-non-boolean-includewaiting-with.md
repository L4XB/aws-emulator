Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptunedata.job-and-query-list-requests-with-bad-ids-or-flags-rejected
Issue-Shape-Id: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Key: neptunedata.job-and-query-list-requests-with-bad-ids-or-flags-rejected|run#31|AssertionError|assert got == want, f"ListGremlinQueries with a non-boolean flag: expected {want!r}, got {got!r}"
Issue-Commit: be8120ad81c33733f5d091209c428cbd1190f796

# neptunedata ListGremlinQueries refuses a non-boolean includeWaiting with an unmodelled ValidationException and the runtime's parser wording instead of InvalidParameterException "Boolean value required for: includeWaiting"

> _Note: this issue was identified against the code base at commit `be8120ad81c33733f5d091209c428cbd1190f796`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGremlinQueries

## Description
One root cause, grounded in the behavioral check neptunedata.job-and-query-list-requests-with-bad-ids-or-flags-rejected.

Cause 1 of 1: a query-string value that is not a boolean for the `includeWaiting` member of ListGremlinQueries is refused by the generic request-deserialization layer, so the refusal carries a non-modelled error code and the deserializer's internal wording rather than Neptune's parameter refusal.

AWS: a Neptune cluster's data-plane endpoint (GET /gremlin/status) refuses a request whose `includeWaiting` query parameter is neither `true` nor `false` with the modelled parameter refusal. Smithy (services/service-com-amazonaws-neptunedata-amazonneptunedataplane/smithy-model/com-amazonaws-neptunedata-amazonneptunedataplane.json): ListGremlinQueries.includeWaiting targets Boolean and is bound @httpQuery("includeWaiting"); the operation's modelled errors are AccessDeniedException, BadRequestException, ClientTimeoutException, ConcurrentModificationException, ConstraintViolationException, FailureByQueryException, IllegalArgumentException, InvalidArgumentException, InvalidParameterException (HTTP 400, "Raised when a parameter value is not valid"), MissingParameterException, ParsingException, PreconditionsFailedException, ReadOnlyViolationException, TimeLimitExceededException, TooManyRequestsException and UnsupportedOperationException. ValidationException is a shape in this model but is NOT bound to this operation, so it cannot be this refusal. Recorded behavior: HTTP 400, Error.Code `InvalidParameterException`, Error.Message `Boolean value required for: includeWaiting` — fixed text `Boolean value required for: `, with the rejected member's wire name (`includeWaiting`) as its single variable part, taken from the request. The rejected value itself does not appear in this message class. The legal neighbours still succeed: includeWaiting=true and includeWaiting=false both answer 200 with runningQueryCount 0 and an empty `queries` list (these pass today).

Emulator: the same request is refused HTTP 400 with Error.Code `ValidationException` and Error.Message ``invalid bool `sometimes` `` — the shared request-deserialization layer's own boolean-parse diagnostic, whose fixed text is `invalid bool ` plus the offending value in backticks, and which never names the member that was rejected. The handler (services/service-com-amazonaws-neptunedata-amazonneptunedataplane/src/ops/list_gremlin_queries.rs, `handle` at lines 179-214, reading `input.include_waiting.unwrap_or(false)` at line 195) is never reached, so there is no Neptune-shaped refusal anywhere on this path; the error code returned is one the operation does not model at all.

Why: a client that classifies data-plane refusals by error code gets a code ListGremlinQueries never declares, so a match over the operation's modelled errors falls through to a generic/unknown-failure branch instead of the invalid-parameter branch, and SDK error-shape unmarshalling of InvalidParameterException (detailedMessage/requestId/code members) never happens. A client or operator that reads the message to learn WHICH parameter was rejected learns only the value that failed to parse — the member name is absent — so the same message is produced for any bad boolean on any operation and cannot be attributed to `includeWaiting`.

Fix: the service's request-deserialization error mapping for @httpQuery scalar members — the path that turns a query-parameter parse failure in the centralized deserialize step into a response must, for this service, select the operation's modelled InvalidParameterException and compose AWS's message (fixed text `Boolean value required for: ` plus the member's wire name) instead of surfacing the runtime's `invalid bool ...` ValidationException. Equivalently, accept the raw value through deserialization and perform the boolean check in the operation's validation so the refusal is raised from the ListGremlinQueries handler's own error channel.

Traces: neptunedata.job-and-query-list-requests-with-bad-ids-or-flags-rejected (its loader-job and Neptune-ML assertions ahead of this one all passed, so the divergence is isolated to the includeWaiting refusal). Distinct from the open issues 20261207T095907Z-neptunedata-executegremlinprofilequery-refuses-an-unknown-profile-serializer-with.md (ExecuteGremlinProfileQuery serializer refusal, a handler-composed IllegalArgumentException) and 20261208T071402Z-neptunedata-neptune-neptunedata-the-writer-db-instance-of-a.md (cluster writer never reaching 'available'): this check reached the emulator and got an answer, and the wrong answer comes from the deserialization layer, not a handler.

## Evidence
Check: neptunedata.job-and-query-list-requests-with-bad-ids-or-flags-rejected (mismatch)

Request: ListGremlinQueries with includeWaiting="sometimes" (GET /gremlin/status?includeWaiting=sometimes) against a fresh Neptune cluster's data-plane endpoint, issued through a client with parameter_validation disabled so the value reaches the cluster as a raw query string.

Expected (AWS, asserted by the check):
  HTTP 400
  Error.Code    = "InvalidParameterException"
  Error.Message = "Boolean value required for: includeWaiting"
                  (fixed text "Boolean value required for: "; variable part = the rejected member's wire name from the request)

Actual (emulator):
  HTTP 400
  Error.Code    = "ValidationException"   (not a modelled error of ListGremlinQueries)
  Error.Message = "invalid bool `sometimes`"
                  (fixed text "invalid bool " + backticks; variable part = the unparseable value; the member name is absent)

Assertion raised:
  AssertionError: ListGremlinQueries with a non-boolean flag: expected (400, 'InvalidParameterException', 'Boolean value required for: includeWaiting'), got (400, 'ValidationException', 'invalid bool `sometimes`')
  at check_neptunedata_job_and_query_list_requests_with_bad_ids_or_flags_rejected.py line 90:
  assert got == want, f"ListGremlinQueries with a non-boolean flag: expected {want!r}, got {got!r}"

Passing neighbours in the same check (so the divergence is confined to the bad-boolean path): ListGremlinQueries(includeWaiting=True) and (includeWaiting=False) both answer 200 with runningQueryCount 0 and queries []; CancelLoaderJob/GetLoaderJobStatus on a malformed loadId, CancelLoaderJob on an unknown UUID, and the four Neptune-ML unknown-id refusals all matched.

Model evidence: smithy_query(query="operation", operation="ListGremlinQueries") lists includeWaiting as Boolean with httpQuery "includeWaiting" and does NOT list ValidationException among the operation's 16 errors; InvalidParameterException is bound, HTTP 400, "Raised when a parameter value is not valid".

Emulator source on the path: services/service-com-amazonaws-neptunedata-amazonneptunedataplane/src/ops/list_gremlin_queries.rs lines 179-214 (handler, never reached for this request; line 195 consumes an already-parsed Option<bool>) — the refusal is produced earlier, by the centralized deserialize step the module header documents at lines 14-15.

## Steps to Reproduce
1. Create a Neptune DB cluster and wait for its writer instance to report DBInstanceStatus 'available'.
2. Build a neptunedata client against the cluster's published data-plane endpoint (DBCluster.Endpoint:8182) with botocore parameter_validation=False, so a non-boolean value is not rejected client-side.
3. Confirm the legal neighbours: list_gremlin_queries(includeWaiting=True) and list_gremlin_queries(includeWaiting=False) each return 200 with runningQueryCount 0 and queries [] (these pass today).
4. Call list_gremlin_queries(includeWaiting="sometimes") — any string that is not "true"/"false".
5. Inspect the ClientError: the emulator answers HTTP 400 with Error.Code "ValidationException" and Error.Message "invalid bool `sometimes`". AWS answers HTTP 400 with Error.Code "InvalidParameterException" and Error.Message "Boolean value required for: includeWaiting".
6. Equivalently: replay the behavioral check neptunedata.job-and-query-list-requests-with-bad-ids-or-flags-rejected; it fails at line 90.
