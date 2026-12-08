Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore|_http#24|Timeout|with urllib.request.urlopen(req, timeout=timeout_s) as resp:
Issue-Commit: 9c945a1da31e352be706de9bb45768a821eaf339

# apigatewayv2: DisableExecuteApiEndpoint is unobservable — the AWS_PROXY HTTP API never serves its execute-api URL, so neither the 404 {"message":"Not Found"} refusal nor the restore to 200 is produced (1 cause)

> _Note: this issue was identified against the code base at commit `9c945a1da31e352be706de9bb45768a821eaf339`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
Cause 1 of 1: an HTTP API with an AWS_PROXY Lambda integration and an AutoDeploy $default stage never answers on its execute-api invoke URL, so the whole DisableExecuteApiEndpoint contract (refuse on the default endpoint, keep serving on an enabled twin, restore on clearing the flag) reaches no verdict at all.
Failing check: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore

AWS: an HTTP API with a route `GET /hit` bound to an AWS_PROXY integration (PayloadFormatVersion 2.0) and a `$default` stage created with AutoDeploy=true serves that route on its default execute-api invoke URL, returning the backend's status, headers and body (here 200 text/plain with the function's MARKER value — the marker is a per-run value, the requirement is that the backend's own body is returned verbatim). After UpdateApi(ApiId, DisableExecuteApiEndpoint=true), every request to that API's default execute-api URL is refused by the gateway BEFORE the integration is called: HTTP status 404 with the body exactly `{"message":"Not Found"}` — that JSON envelope is entirely fixed text, it has no variable parts, and the backend's body must not appear in it. The refusal is edge-side, so the backend is never invoked: no log line for a refused request's nonce ever appears in /aws/lambda/<fn>. A sibling API on the SAME backend whose flag is still false keeps serving 200 with the backend body in the same instant — the flag is per-API, not per-backend. GetApi must report the flag exactly as set: true for the updated API and false for the untouched one, and false again after UpdateApi(DisableExecuteApiEndpoint=false), at which point the same URL serves 200 with the backend's body again and the backend is invoked again. Smithy (apigatewayv2): UpdateApi input member DisableExecuteApiEndpoint (__boolean, jsonName disableExecuteApiEndpoint), PATCH /v2/apis/{ApiId}, success 200, errors BadRequestException 400 / ConflictException 409 / NotFoundException 404 / TooManyRequestsException 429; GetApi output member DisableExecuteApiEndpoint (__boolean, jsonName disableExecuteApiEndpoint), GET /v2/apis/{ApiId}. The 404 `{"message":"Not Found"}` envelope itself is not modelled — recorded behavior / AWS doc (http-api-disable-default-endpoint) only.

Emulator: the replay produces no verdict — 'Error: Check timed out after 60.0s'. The check's very first beat is a positive control: it polls both APIs' invoke URLs with `_wait_routes_deployed` (requires any non-404 integer status on 3 consecutive rounds, 150 s budget) before it asserts anything. That gate never passes, so the run is cut at the suite's 60 s cap. Consequently the emulator exhibits no 404 refusal on a disabled default endpoint, no `{"message":"Not Found"}` envelope, no per-API isolation against the enabled twin, no 'backend not reached' guarantee, and no restore to 200 after the flag is cleared.

Why: a client that disables the default execute-api endpoint (the standard way to force all traffic through a custom domain or a WAF-fronted front door) gets no signal that the change took effect, and a client that simply invokes the API gets nothing at all instead of its backend's response — an AWS_PROXY HTTP API is unusable on its default endpoint. Because the refusal is absent rather than wrong, a caller cannot distinguish 'endpoint disabled' from 'gateway broken', and IaC/test code that asserts the 404 hangs instead of failing fast.

Fix: the apigatewayv2 execute-api data-plane request path for AWS_PROXY integrations on an AutoDeploy $default stage (route match -> Lambda invoke -> return the backend's status/headers/body), and the DisableExecuteApiEndpoint gate in front of integration dispatch on that path: when the flag is set on the API being addressed via its default execute-api host, answer 404 with the fixed body `{"message":"Not Found"}` and do not invoke the integration; when cleared, resume serving. GetApi/UpdateApi must persist and report the flag per API.

Related but NOT covering this check: open issue 20261110T153046Z-apigatewayv2-iam-lambda-logs-sts-updateapi-disableexecuteapiendpoint-true.md describes the same flag for the apigatewayv2__iam__lambda__logs__sts family (manual stage + WebSocket twin) and open issue 20261101T041930Z-apigatewayv2-3-net-new-root-causes-the-http.md covers HTTP_PROXY payload limits, the deployment snapshot and custom-domain mappings; neither carries this check's replay key, and neither states the single-protocol HTTP AWS_PROXY default-endpoint disable/restore behaviour asserted here.

Traces: apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore.

## Evidence
[mismatch] apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore
  Detail: 'Error: Check timed out after 60.0s'.

Expected (AWS):
  - Beat 1 (positive control): GET <invoke-url>/hit on BOTH the target and twin HTTP APIs -> 200 with the backend's body (the function's MARKER value).
  - Beat 2: UpdateApi(ApiId=target, DisableExecuteApiEndpoint=True); GetApi reports {target: True, twin: False}; the target's execute-api URL then answers 404 with body exactly {"message":"Not Found"} (fixed text, no variable parts) and the backend marker absent from the body, while the twin keeps answering 200 with the marker in the same instant.
  - Beat 3: no refused request's nonce ever appears in the backend log group /aws/lambda/<fn> (the gateway refuses before invoking), while every twin request's nonce does appear.
  - Beat 4: UpdateApi(DisableExecuteApiEndpoint=False); GetApi reports False; the same URL serves 200 with the marker again and the restored request's nonce appears in the backend log.

Actual (emulator): no verdict is reached. The pre-assertion readiness gate (_wait_routes_deployed: every invoke URL answering a non-404 integer status on 3 consecutive polls, 150 s budget) never passes, and the run is cut at the suite's 60 s cap. No 404 refusal, no {"message":"Not Found"} envelope, no twin-still-serving isolation and no restore-to-200 is observable; the execute-api URL of an AWS_PROXY HTTP API produces nothing even with the flag unset.

## Steps to Reproduce
Clone the repo, build and boot the emulator, then replay apigatewayv2.deep-apigatewayv2-2-enforce-disable-execute-api-endpoint-404-and-restore:
1. Create a Lambda (python3.12) whose handler echoes a MARKER env value as a 200 text/plain body and prints 'NONCE=<x-sim2real-nonce header>'.
2. For each of two roles ('target' and 'twin'): CreateApi(ProtocolType='HTTP'); CreateIntegration(IntegrationType='AWS_PROXY', IntegrationUri=<fn arn>, IntegrationMethod='POST', PayloadFormatVersion='2.0'); CreateRoute(RouteKey='GET /hit', Target='integrations/<id>'); CreateStage(StageName='$default', AutoDeploy=True); lambda AddPermission for principal apigateway.amazonaws.com with SourceArn arn:aws:execute-api:<region>:<account>:<apiId>/*/*.
3. GET <ApiEndpoint>/hit on both APIs — expect 200 and the MARKER body. Observed: no answer at all (the readiness poll never sees a non-404 status; the run hits the 60 s cap here).
4. UpdateApi(ApiId=<target>, DisableExecuteApiEndpoint=True); GetApi on both — expect target True, twin False.
5. GET the target URL with header x-sim2real-nonce: refused-<uuid> three times — expect 404 and body exactly {"message":"Not Found"} with no MARKER; interleave GETs of the twin URL — expect 200 with MARKER.
6. FilterLogEvents on /aws/lambda/<fn> for 'NONCE=' — expect every twin nonce present and no refused nonce present (watched for a further 20 s).
7. UpdateApi(ApiId=<target>, DisableExecuteApiEndpoint=False); GetApi — expect False; GET the target URL — expect 200 with MARKER and the nonce to appear in the backend log.
