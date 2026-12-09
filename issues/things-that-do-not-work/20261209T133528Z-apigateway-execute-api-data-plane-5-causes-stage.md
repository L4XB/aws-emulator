Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.create-rest-api-root-resource-serves-the-stage-root apigateway.create-resource-reported-id-and-path-route-stage-requests apigateway.reparented-resource-carries-its-subtree-to-the-new-path apigateway.path-value-past-method-arn-length-refused-with-414 apigateway.request-headers-past-combined-size-limit-refused apigateway.stage-cache-skips-post-and-keys-query-values-case-sensitively
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.create-rest-api-root-resource-serves-the-stage-root|run#21|AssertionError|assert status == 200, f"the signed GET of the stage root answered {status}: {body[:200]!r}"
Issue-Key: apigateway.create-resource-reported-id-and-path-route-stage-requests|_routed#17|AssertionError|raise AssertionError(
Issue-Key: apigateway.reparented-resource-carries-its-subtree-to-the-new-path|_await#31|AssertionError|raise AssertionError(f"GET {url} answered {got!r}, never {want!r}")
Issue-Key: apigateway.path-value-past-method-arn-length-refused-with-414|run#25|AssertionError|assert got == _TOO_LONG, (
Issue-Key: apigateway.request-headers-past-combined-size-limit-refused|run#20|AssertionError|assert got == (200, f'{{"pads": {under_pads}}}'), (
Issue-Key: apigateway.stage-cache-skips-post-and-keys-query-values-case-sensitively|run#32|AssertionError|assert len(posts) >= 2 and len(set(posts)) == len(posts), (
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway execute-api data plane: 5 causes — stage root and new resource paths answer 500, an unmatched path answers 403, no 414/413 request-limit refusals, request headers never reach the integration, and the stage cache serves POSTs

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
FIVE net-new causes on the execute-api data plane. All five must be closed before this issue is submitted.

Cause 1 of 5: a deployed stage answers 500 for paths that must be served — the root resource and a path built from CreateResource's reported ids.
AWS: a stage serves the method of the resource whose path matches the request. The root resource (path '/') serves the stage root (e.g. GET https://.../<stage>), and a resource created by CreateResource is reachable at the 'path' CreateResource reported (including path parameters), returning the method's 200.
Emulator: both answer 500 with the generic body {"message": "Internal server error"} — the signed GET of the stage root answered 500, and GET /<stage>/orders/ord-417/lines never answered 200 (last status 500).
Why: these are the most basic routing cases. A 500 instead of the integration's answer means the emulator cannot serve a plain API at all for these shapes, and the 500 body hides which stage of the pipeline failed.
Fix: the execute-api router / method resolution for the root resource and for resources created through CreateResource (path-parameter segments included) — resolve them to their methods instead of falling through to the internal-error response.
Traces: apigateway.create-rest-api-root-resource-serves-the-stage-root, apigateway.create-resource-reported-id-and-path-route-stage-requests.

Cause 2 of 5: a path that matches no resource on a deployed stage answers 403 {"message":"Missing Authentication Token"} where the recording shows a 404 naming the unmatched route.
AWS: in the recording for this check a request for a path the API does not have (here the OLD path of a resource that was reparented, whose subtree moved with it) is answered 404 whose body names the route ('route alpha/shelf/k7').
Emulator: answers 403 {"message":"Missing Authentication Token"} and never produces the 404, so the reparenting behaviour behind it is unobservable.
Why: 403 Missing Authentication Token tells a developer their credentials are wrong; 404 tells them the route is gone. Swapping them sends every debugging session down the wrong path, and the subtree-moved invariant cannot be verified.
Fix: the execute-api router's no-match branch — distinguish 'no such route on this stage' from 'no authentication token' and serve the 404 route-naming body for the former.
Traces: apigateway.reparented-resource-carries-its-subtree-to-the-new-path.

Cause 3 of 5: a request URI longer than the method-ARN bound is served instead of refused.
AWS: a signed request whose path pushes the method ARN one byte past the 1600-byte bound is refused 414 with error type RequestURITooLongException and the message 'Request URI too long'.
Emulator: answered (200, '', no error type) — the over-long request is served.
Why: the bound exists because the method ARN is what authorization and logging are keyed on. Serving past it means the emulator admits requests AWS refuses, and the documented 414 contract is untestable.
Fix: the execute-api front door's request-limit checks — compute the method ARN length and refuse past 1600 bytes with 414 / RequestURITooLongException / 'Request URI too long'.
Traces: apigateway.path-value-past-method-arn-length-refused-with-414.

Cause 4 of 5: request headers do not reach the integration, so neither header passthrough nor the combined-header-size bound can hold.
AWS: every request header line is delivered to the integration and is visible to the mapping template through $input.params().header — a request of 19000 bytes of small header lines is served 200 and the template counts all 19 X-Pad-* lines; a request past the 20480-byte combined bound is refused 413 'HTTP header is larger than 20480 bytes.'
Emulator: the served answer reported {"pads": 0} — none of the X-Pad-* request headers appear in $input.params().header, so the integration sees no request headers (and the 413 side of the bound is never reached).
Why: header passthrough is fundamental: authorization context, correlation ids and content negotiation all travel in headers, and mapping templates read them through $input.params().header. Dropping them silently makes templates compute wrong values.
Fix: the execute-api integration-request builder and the VTL $input.params() binding — populate the header map from the incoming request's headers, and enforce the 20480-byte combined bound with the 413 refusal.
Traces: apigateway.request-headers-past-combined-size-limit-refused.

Cause 5 of 5: the stage cache answers POST requests from the cache.
AWS: with stage caching enabled only GET (safe, cacheable) responses are cached — a POST is never answered from the cache, and cache keys compare query-string values case-sensitively.
Emulator: five successive POSTs to the cached stage all returned the same cached id, i.e. the POST was answered from the cache.
Why: caching a POST serves a stale body for a request that mutates state — the client believes its write happened and reads back somebody else's response.
Fix: the stage response-cache lookup/store — restrict caching to cacheable methods (no POST/PUT/PATCH/DELETE) and keep query-value comparison case-sensitive when building the cache key.
Traces: apigateway.stage-cache-skips-post-and-keys-query-values-case-sensitively.

## Evidence
Behavioral suite, all under '### apigateway', none 'ALREADY FILED' or 'OWNED by'.

Cause 1: [mismatch] apigateway.create-rest-api-root-resource-serves-the-stage-root — 'the signed GET of the stage root answered 500: \'{"message": "Internal server error"}\''; [mismatch] apigateway.create-resource-reported-id-and-path-route-stage-requests — 'GET <stage-url>/orders/ord-417/lines never answered 200; last status 500 body \'{"message": "Internal server error"}\''.

Cause 2: [mismatch] apigateway.reparented-resource-carries-its-subtree-to-the-new-path — 'GET <stage-url>/alpha/shelf/k7 answered (403, \'{"message":"Missing Authentication Token"}\'), never \'404 naming route alpha/shelf/k7\''.

Cause 3: [mismatch] apigateway.path-value-past-method-arn-length-refused-with-414 — 'a signed request one byte past the 1600-byte method ARN gave (200, \'\', None), expected (414, \'RequestURITooLongException\', \'Request URI too long\')'.

Cause 4: [mismatch] apigateway.request-headers-past-combined-size-limit-refused — '19000 bytes of headers in 19 pad lines should be served with every line counted, got (200, \'{"pads": 0}\')'. The check's integration response template counts $input.params().header keys starting with 'X-Pad-'; the follow-on assertion expects (413, 'HTTP header is larger than 20480 bytes.') past the bound.

Cause 5: [mismatch] apigateway.stage-cache-skips-post-and-keys-query-values-case-sensitively — 'a POST to the cached stage was answered from the cache: [<same uuid> x5]'.

Hosts, ports, API ids and the generated uuids/ids above are per-run values.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Cause 1: create a REST API, put a MOCK GET on the ROOT resource, deploy, and GET the stage root; then CreateResource a nested path with a path parameter, put a method, deploy and GET the reported path. Expect 200 from each integration; actual 500 {"message": "Internal server error"}.
3. Cause 2: reparent a resource (UpdateResource /parentId) and GET its OLD path on the deployed stage. Expect 404 naming the route; actual 403 {"message":"Missing Authentication Token"}.
4. Cause 3: issue a signed GET whose path makes the method ARN 1601 bytes. Expect 414 RequestURITooLongException 'Request URI too long'; actual 200.
5. Cause 4: deploy a MOCK method whose integration response template counts $input.params().header keys, then GET with ~19 KB of small X-Pad-* headers. Expect the count of pad headers; actual 0. Then send >20480 bytes of headers and expect 413 'HTTP header is larger than 20480 bytes.'
6. Cause 5: enable stage caching and POST the same body five times. Expect five distinct integration responses; actual one cached response repeated.
