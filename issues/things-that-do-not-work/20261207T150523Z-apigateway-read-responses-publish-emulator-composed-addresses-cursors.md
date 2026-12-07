Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-rest-api-import-export-and-put
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-rest-api-import-export-and-put apigateway-rest-api-import-export-put apigw-envelope-api-keys-position-walk apigateway-iam-auth-agreement-endpoint-method-discovery
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|GetExport|2xx->2xx|$.servers[*].url
Issue-Key: apigateway|GetApiKeys|2xx->2xx|$.position
Issue-Key: apigateway|TestInvokeMethod|2xx->2xx|$.log
Issue-Commit: e839e657dbf68c3e446e8d59101ac829eed32c6b

# apigateway read responses publish emulator-composed addresses, cursors and execution logs (3 causes)

> _Note: this issue was identified against the code base at commit `e839e657dbf68c3e446e8d59101ac829eed32c6b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetExport

## Description
Three net-new causes on the apigateway (REST, com.amazonaws.apigateway#BackplaneControlService) surface. All three are a 2xx response field the emulator composes from its own local shortcut — a template host, a store-minted cursor, a self-authored execution log — instead of the value AWS reports there. Status agrees in every one of them (200 vs 200), so nothing but the body field diverges. ALL THREE must be closed before this issue is submitted.

Cause 1 of 3 — GetExport's OpenAPI 3.0 export advertises a `servers[0].url` authority the emulator does not answer on (fixture apigateway-rest-api-import-export-and-put, step task#5; same cluster also at apigateway-rest-api-import-export-put#task#5).
AWS: Smithy apigateway GetExport — GET /restapis/{restApiId}/stages/{stageName}/exports/{exportType}, success code 200, output ExportResponse{contentType @httpHeader Content-Type, contentDisposition @httpHeader Content-Disposition, body Blob @httpPayload} (restApiId/stageName/exportType @httpLabel required, parameters @httpQueryParams, accepts @httpHeader Accept; errors BadRequestException 400, NotFoundException 404, ConflictException 409, LimitExceededException 429, TooManyRequestsException 429, UnauthorizedException 401). The model documents the payload only as "The binary blob response to GetExport, which contains the export" and says nothing about the document's contents, so for the Server Object this is RECORDED BEHAVIOR ONLY: the recording shows the single `servers` entry of an oas30 export is `https://<authority that actually serves this stage>/{basePath}`, with `{basePath}` defaulting to the stage name. The fixed parts are the `https://` scheme and the trailing `/{basePath}` variable segment; the api id, the region and the stage name are values taken from the request and from state. The requirement is that the advertised authority is one the serving host answers on — no single run's host string is itself the requirement.
Emulator: answers 200 and renders the url from a fixed `{api-id}.execute-api.{region}.amazonaws.com` template, i.e. the api's own notional AWS execute-api endpoint rather than the address the request reached it on. The replay verdict for `$.servers[0].url` is `host_not_own`: the emulator announced an address other than the one it is reached on. No error code or error message is involved, only this field.
Why: the exported definition is the artifact handed to client generators, spec importers, mock servers, contract tests and plain HTTP clients. Built against this export, every generated client and every re-import dials an authority that is not served by the emulator, so invoke traffic never reaches the emulated stage even though the export itself succeeded.
Fix: the GetExport handler's document builder — specifically the 3.0 Server Object renderer `server_object` (services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/get_export.rs, around line 945), which expands `AnnouncedInvokeAddress::own_execute_api_endpoint(api_id, region)`. The 2.0 dialect's `host` in the same file already uses the reached/announced address (`crate::service::invoke::announced_invoke_address`, around line 1863); the 3.0 renderer must derive its authority the same way (or the data plane must genuinely answer on the execute-api host it claims host-style).
Traces: apigateway-rest-api-import-export-and-put#task#5 and apigateway-rest-api-import-export-put#task#5 (GetExport, 200 vs 200, key $.servers[0].url, verdict host_not_own).

Cause 2 of 3 — GetApiKeys answers a pagination `position` of a class AWS never emits (fixture apigw-envelope-api-keys-position-walk, step task#3).
AWS: Smithy apigateway GetApiKeys — GET /apikeys, success code 200, output shape ApiKeys{items (ListOfApiKey, jsonName "item"), position (String), warnings}; @paginated{inputToken: position, outputToken: position, items: items, pageSize: limit}; `position` is documented as "The current pagination position in the paged result set" (errors BadRequestException 400, NotFoundException 404, TooManyRequestsException 429, UnauthorizedException 401). The model does not state how the token is composed, so this is RECORDED BEHAVIOR ONLY: the recording asserts the SHAPE/class of the position AWS returns mid-walk, and the replay grades the emulator's token against that class rather than against one run's literal token. Hypothesis: API Gateway's `position` is the POSITION of the last element of the page within the collection — in practice the identifier of the last listed resource — which is why a caller can resume a walk from an element it already knows; the emulator's token carries no element identity at all.
Emulator: answers 200 with a cursor minted by the service's own paging helper (`crate::state::minted_page_of` keyed on `store.page_token_key()`, called from services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/get_api_keys.rs lines 188-216), deliberately unrelated to any api key's identity — the handler's own comment states that "a caller pages with it and reads no api key's identity out of it". The replay reports `$.position` as value_mismatch against the recorded shape (the recorded run's emulator value was a 10-character store token).
Why: `position` is the one value a client carries between pages. A cursor of a different class breaks every consumer that does more than hand it straight back: a client resuming a walk from a key it already holds (which AWS's collection-position token permits), a client that persists a position across process/emulator restarts, and any test that asserts the cursor's form all receive a token AWS would never emit, while the walk looks healthy inside the emulator.
Fix: the GetApiKeys output's position renderer and the shared cursor minting in the service's state (`minted_page_of` / `page_token_key`) — the cursor reported for an API Gateway collection must be composed the way API Gateway composes it (the collection position of the page's last element), not an opaque store token.
Traces: apigw-envelope-api-keys-position-walk#task#3 (GetApiKeys, 200 vs 200, key $.position).

Cause 3 of 3 — TestInvokeMethod's execution `log` is the emulator's own narration, not the log AWS produces for the invocation (fixture apigateway-iam-auth-agreement-endpoint-method-discovery, step task#12).
AWS: Smithy apigateway TestInvokeMethod — POST /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}, success code 200, output TestInvokeMethodResponse{status, body, headers, multiValueHeaders, log, latency}; `log` is documented as "The API Gateway execution log for the test invoke request" (errors BadRequestException 400, NotFoundException 404, TooManyRequestsException 429, UnauthorizedException 401). The model does not state the log's text, so this is RECORDED BEHAVIOR ONLY: the recording asserts the SHAPE of the execution log AWS emits for this invocation — its line sequence and each line's fixed wording — with the per-run values inside it (request id, the `<Day Mon dd HH:MM:SS UTC yyyy> :` stamps, the X-Amzn-Trace-Id, the interpolated path/parameter values) not asserted. That per-run tolerance is demonstrated inside this same replay: the TestInvokeMethod step of apigateway-resource-method-integration-full-lifecycle#task#23 passed the `$.log` check (its only diverging key was $.latency), so this failure is in the log's FIXED content and line sequence, not in a timestamp or request id.
Emulator: answers 200 with a log composed by its own line builder (services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/test_invoke_method.rs — the ExecutionLog constructor emitting "Execution log for request <id>" and "Starting execution for request: <id>" around lines 247-256, and the closing "Method response headers", "Successfully completed execution" / "Execution failed due to configuration error: <reason>" and "Method completed with status: <status>" lines around lines 865-954). For the replayed GET on /data-agreements/{agreementId} it emits, in order: Execution log for request <id>; Starting execution for request: <id>; HTTP Method: GET, Resource Path: /data-agreements/{agreementId}; Method request path: {agreementId=<value>}; Method request query string: {}; Method request headers: {}; Method request body before transformations: ; Endpoint request body after transformations: <integration request template output>; Endpoint response body before transformations: <same>; Method response body after transformations: <method response>; Method response headers: {Content-Type=..., X-Amzn-Trace-Id=...}; Successfully completed execution; Method completed with status: 200. That line set does not conform to the log the recording holds for the same invocation.
Why: the execution log is the only diagnostic a developer gets back from a test invoke — it is what consoles render and what tooling greps to decide which step of the request/integration walk happened. A log whose fixed lines are the emulator's own composition tells a different story than AWS tells for the same method, so a developer (or a parser keyed on AWS's lines) draws the wrong conclusion about what the gateway did.
Fix: the TestInvokeMethod handler's execution-log builder (the ExecutionLog line composer in ops/test_invoke_method.rs, together with the shared `crate::service::invoke::stage_logs` line helpers it reuses) must emit AWS's line set and wording for this invocation class.
Traces: apigateway-iam-auth-agreement-endpoint-method-discovery#task#12 (TestInvokeMethod, 200 vs 200, key $.log).

Related but NOT covering: open issue 20261203T015014Z-apigateway-export-and-portal-responses-publish-addresses-and.md reports the same advertised-authority fault class for apigatewayv2's ExportApi `servers[0].url` (a `.localhost:<port>` authority); Cause 1 is the REST apigateway GetExport renderer with a different replay key, and the replay reports it with empty owned_by. Open issues 20261125T063702Z-apigateway-createapi-and-reimportapi-publish-apiendpoint-as-a.md and 20261127T014922Z-apigatewayv2-cloudcontrol-cloudformation-apigatewayv2-getapi-publishes-apiendpoint-as-a-path-style.md cover apiEndpoint members of apigatewayv2 create/read responses, not an exported definition's Server Object. No open issue mentions GetApiKeys or a TestInvokeMethod execution log (the three open TestInvokeMethod issues are about Lambda-backed integrations returning 500/never answering, not the log's text). NOT filed here, deliberately: apigateway-resource-method-integration-full-lifecycle#task#23 diverges only on TestInvokeMethod `$.latency` (expected 3, got 1) — a per-run execution-time measurement in ms, where the recorded number is one run's timing and not a requirement.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true (admin health 200, data listener accepts), 238 fixtures replayed, 2301 steps (2267 passed, 34 mismatched, 0 errored, 0 blocked), 23 divergence clusters, score 98.5%, bootstrap_signal false, not_implemented 0. The three clusters below are the only ones carrying BOTH stub_path "" and owned_by [] apart from the $.latency cluster named above; every other cluster in this replay is owned by an open issue.

Cause 1 — fixture apigateway-rest-api-import-export-and-put, step task#5, service apigateway, operation GetExport, verdict mismatch, affected_count 2 (also apigateway-rest-api-import-export-put#task#5):
  divergence_key: service=apigateway|GetExport|status=200->200|keys=$.servers[0].url
  status: expected 200, got 200 (no error code, no error message involved)
  $.servers[0].url: verdict host_not_own
    Expected: scheme + an authority the serving host actually answers on + '/{basePath}' (recorded run's literal: 'https://yqqv5s1kya.execute-api.us-west-2.amazonaws.com/{basePath}'; the api id, region and stage are per-run request/state values).
    Actual:   the emulator's expansion of its own '{api-id}.execute-api.{region}.amazonaws.com' template — an authority this emulator is not reached on, hence host_not_own.
  Smithy: GetExport GET /restapis/{restApiId}/stages/{stageName}/exports/{exportType}, code 200, output ExportResponse (body Blob @httpPayload, contentType/contentDisposition @httpHeader); errors BadRequestException 400 / NotFoundException 404 / ConflictException 409 / LimitExceededException 429 / TooManyRequestsException 429 / UnauthorizedException 401. Document contents are undocumented => recorded behavior only.
  Code: ops/get_export.rs `server_object` (~line 945) uses AnnouncedInvokeAddress::own_execute_api_endpoint; the 2.0 `host` path uses crate::service::invoke::announced_invoke_address (~line 1863).

Cause 2 — fixture apigw-envelope-api-keys-position-walk, step task#3, service apigateway, operation GetApiKeys, verdict mismatch, affected_count 1:
  divergence_key: service=apigateway|GetApiKeys|status=200->200|keys=$.position
  status: expected 200, got 200
  $.position: value_mismatch
    Expected: <shaped-not-asserted> — the class of pagination position AWS returns mid-walk for this collection (one run's token is not the requirement).
    Actual:   'ea4nienw8g' — a store-minted continuation token that carries no api key's identity.
  Smithy: ApiKeys{items jsonName "item", position "The current pagination position in the paged result set", warnings}; @paginated inputToken=position outputToken=position items=items pageSize=limit.
  Code: ops/get_api_keys.rs lines 188-216 (crate::state::minted_page_of with store.page_token_key(); the comment states the cursor is "this store's own continuation token rather than one of those ids").

Cause 3 — fixture apigateway-iam-auth-agreement-endpoint-method-discovery, step task#12, service apigateway, operation TestInvokeMethod, verdict mismatch, affected_count 1:
  divergence_key: service=apigateway|TestInvokeMethod|status=200->200|keys=$.log
  status: expected 200, got 200
  $.log: value_mismatch
    Expected: <shaped-not-asserted> — the line sequence and fixed wording of AWS's execution log for this invocation, with request id, timestamps, trace id and interpolated request values not asserted.
    Actual (recorded run, per-run values in angle brackets are not the complaint): 'Execution log for request <uuid>\n<stamp> : Starting execution for request: <uuid>\n<stamp> : HTTP Method: GET, Resource Path: /data-agreements/{agreementId}\n<stamp> : Method request path: {agreementId=dua-analytics-001}\n<stamp> : Method request query string: {}\n<stamp> : Method request headers: {}\n<stamp> : Method request body before transformations: \n<stamp> : Endpoint request body after transformations: {"statusCode": 200}\n<stamp> : Endpoint response body before transformations: {"statusCode": 200}\n<stamp> : Method response body after transformations: {"agreementId": "dua-analytics-001", "served": "GET"}\n<stamp> : Method response headers: {Content-Type=application/json, X-Amzn-Trace-Id=<trace>}\n<stamp> : Successfully completed execution\n<stamp> : Method completed with status: 200\n'.
  Discriminator against a per-run-only difference: the same `$.log` shape check PASSED at apigateway-resource-method-integration-full-lifecycle#task#23 in this same replay (that cluster's only key is $.latency), so request ids and clock stamps inside the log are tolerated by the check.
  Smithy: TestInvokeMethodResponse{status, body, headers, multiValueHeaders, log "The API Gateway execution log for the test invoke request", latency "The execution latency, in ms, of the test invoke request"}.
  Code: ops/test_invoke_method.rs lines 247-256 (log header lines) and 865-954 (completion lines, Method response headers, Method completed with status).

Hosts, ports, generated api/key ids, stage names, request ids, X-Ray trace ids, clock stamps and measured latencies differ per run and are not requirements. The asserted requirements are: an advertised address is one the emulator answers on; a pagination cursor is of the class the service mints; an execution log carries the service's own line set and wording.

## Steps to Reproduce
0. git_clone(), then replay_wire_corpus(). All three clusters appear with stub_path "" and owned_by [].

Cause 1 (GetExport servers[0].url):
  a. Replay fixture apigateway-rest-api-import-export-and-put and look at step task#5, or by hand: POST /restapis to create a REST API, add a resource+method+integration, POST /restapis/{restApiId}/deployments with a stage, then GET /restapis/{restApiId}/stages/{stageName}/exports/oas30 with Accept: application/json.
  b. Parse the returned document and read servers[0].url.
     Expected: 'https://<authority the emulator answers this stage on>/{basePath}'.
     Actual: 'https://<api-id>.execute-api.<region>.amazonaws.com/{basePath}'.
  c. Dial the advertised authority with curl (or feed the document to a client generator): nothing the emulator serves is reached — the replay grades this host_not_own.
  d. Compare with the swagger (2.0) export of the same stage, whose `host` is the reached address: the two dialects of one export disagree about where the stage lives.

Cause 2 (GetApiKeys position):
  a. Replay fixture apigw-envelope-api-keys-position-walk step task#3, or by hand: POST /apikeys three times, then GET /apikeys?limit=1 and follow the walk with GET /apikeys?limit=1&position=<position>.
  b. Read `position` in each 200 body.
     Expected: the pagination position API Gateway reports for the page's last element.
     Actual: an opaque store-minted token unrelated to the listed keys.

Cause 3 (TestInvokeMethod log):
  a. Replay fixture apigateway-iam-auth-agreement-endpoint-method-discovery step task#12, or by hand: create a REST API with a resource /data-agreements/{agreementId}, a GET method with an integration and a response template, then POST /restapis/{restApiId}/resources/{resourceId}/methods/GET with pathWithQueryString set to a concrete agreement id.
  b. Read `log` in the 200 body.
     Expected: AWS's execution-log line sequence and wording for that invocation (per-run request id/timestamps/trace id aside).
     Actual: the emulator-composed sequence quoted in Evidence.
  c. Contrast with the TestInvokeMethod step of apigateway-resource-method-integration-full-lifecycle#task#23, whose log passes the same check — the difference is in the fixed lines, not in per-run values.
