Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__iam__lambda__logs__sts.disable-execute-api-endpoint-manual-stage-and-websocket-twin
Issue-Key: apigatewayv2__iam__lambda__logs__sts.disable-execute-api-endpoint-manual-stage-and-websocket-twin|_attempt_handshake#30|Timeout|status, body, sock = _do_handshake_attempt(ctx, api_id, stage)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: a3e9c0493e9edd623fc4badff8bebb88e358f15b

# apigatewayv2: UpdateApi(DisableExecuteApiEndpoint=true) produces no post-disable answer — the deploy-gated HTTP 404 / WebSocket 101-then-403 contract never settles and the check is cut off

> _Note: this issue was identified against the code base at commit `a3e9c0493e9edd623fc4badff8bebb88e358f15b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
Cause 1 of 1: the deploy-gated DisableExecuteApiEndpoint contract on the execute-api front door is unobservable. After UpdateApi sets the flag on an HTTP API and on a WebSocket API, the emulator never reaches any of the post-disable states the scenario is defined by, and the replay is killed at its 60 s cap with no verdict.

AWS: Smithy (apigatewayv2, sdkId ApiGatewayV2) UpdateApi — PATCH /v2/apis/{ApiId}, input member DisableExecuteApiEndpoint (__boolean, jsonName disableExecuteApiEndpoint); GetApi — GET /v2/apis/{ApiId} — echoes the same member on its output. Once the flag is true the API's default execute-api endpoint stops serving, and the two protocols differ by design. For an HTTP API the refusal is NOT deploy-gated: both the AutoDeploy $default stage and a manually-deployed stage that is still pinned to the deployment it held before the disable and has never been redeployed answer HTTP 404 with body {"message": "Not Found"} — the fixed text is `Not Found` carried under the member name `message`, with nothing interpolated from the request. For a WebSocket API the refusal IS deploy-gated: the never-redeployed stage keeps completing the signed $connect handshake with 101 Switching Protocols until a new deployment is pointed at that stage, after which the handshake is refused with HTTP 403 and a body whose fixed reason is `Forbidden` under the member `message`, alongside `connectionId` and `requestId` members whose values are minted per connection/request (those two values are per-run and are not part of the requirement; the status, the three member names and the `Forbidden` text are). References: AWS's http-api-disable-default-endpoint and websocket-api-disable-default-endpoint developer-guide pages. The recording grades exactly these: 404 + {"message":"Not Found"} on both HTTP stages, a sustained run of 101 on the WebSocket stage, then 403/Forbidden with connectionId+message+requestId after CreateDeployment + UpdateStage.

Emulator: no post-disable answer is produced at all. The replay detail for the check is `Error: Check timed out after 60.0s` — the scenario is cut off before any of the three graded answers appear, so the emulator never served a 404 on either HTTP stage, never served a sustained 101 on the WebSocket stage, and never served the 403 refusal. Hypothesis: one of the gates the check polls after UpdateApi never arrives — either the two HTTP invoke URLs settling on 404, or the signed WebSocket handshake answering 101 at all — so each poll burns the window; the replay carries no diagnosis beyond the timeout.

Why: DisableExecuteApiEndpoint is the control a client uses to take the default execute-api endpoint out of service once a custom domain fronts the API. Against this emulator a client cannot tell whether the default endpoint is still reachable, cannot distinguish the HTTP (immediate, deploy-independent) semantics from the WebSocket (deploy-gated) semantics, and receives no refusal where AWS answers 404 or 403 — so an API the operator believes is private stays open, and code that asserts on the refusal body cannot be exercised at all.

Fix: the apigatewayv2 execute-api front door — the component that consults the API's DisableExecuteApiEndpoint flag while resolving a request against a stage, and the WebSocket handshake path's per-stage deployment snapshot that makes the flag take effect only after the stage is redeployed — together with whatever keeps that state from settling so the flag is observable on the wire. It also depends on the WebSocket $connect handshake being able to answer 101 at all.

Traces: failing check apigatewayv2__iam__lambda__logs__sts.disable-execute-api-endpoint-manual-stage-and-websocket-twin. Open issues 20261129T213240Z-apigatewayv2-iam-lambda-logs-sts-apigatewayv2-updateapi-disableexecuteapiendpoint-true-reaches-no-verdict-on.md, 20261110T153046Z-apigatewayv2-iam-lambda-logs-sts-updateapi-disableexecuteapiendpoint-true.md and 20261109T143515Z-apigatewayv2-iam-lambda-logs-sts-a-signed-websocket-handshake-to-a-manually-created.md describe the same surface, but the replay report does not mark this check as OWNED by any of them, so it is filed here and they are named for cross-reference.

## Evidence
Expected (AWS): after UpdateApi(ApiId=<httpApi>, DisableExecuteApiEndpoint=True) and UpdateApi(ApiId=<wsApi>, DisableExecuteApiEndpoint=True), GetApi reports DisableExecuteApiEndpoint=true for both. A SigV4-signed GET of `GET /hit` on BOTH HTTP stages ($default with AutoDeploy, and the manual stage pinned to its pre-disable deployment) answers HTTP 404 with body {"message": "Not Found"}. Repeated signed WebSocket handshakes against the never-redeployed `live` stage each answer HTTP 101. After CreateDeployment + UpdateStage(DeploymentId=<new>) on the WebSocket stage, the handshake answers HTTP 403 with a body carrying members connectionId, message and requestId, where message is `Forbidden`.

Actual (emulator): none of those answers is ever observed. The suite reports the check as a mismatch whose only detail is `Error: Check timed out after 60.0s`. No post-disable HTTP status, no handshake status, no error code and no refusal body were produced, so the 404 / 101 / 403 contract is unverifiable against this emulator.

## Steps to Reproduce
1. CreateFunction (python3.13) whose handler returns 200 with a fixed marker body; grant apigateway invoke on arn:aws:execute-api:<region>:<account>:<apiId>/*/* for each API.
2. CreateApi ProtocolType=HTTP; CreateIntegration AWS_PROXY onto the function (IntegrationMethod=POST, PayloadFormatVersion=2.0); CreateRoute RouteKey="GET /hit" with AuthorizationType=AWS_IAM; CreateStage "$default" with AutoDeploy=true; CreateDeployment, wait DeploymentStatus=DEPLOYED, then CreateStage "manual" pinned to that DeploymentId.
3. CreateApi ProtocolType=WEBSOCKET with RouteSelectionExpression=$request.body.action; CreateIntegration AWS_PROXY (PayloadFormatVersion 1.0); CreateRoute "$connect" with AuthorizationType=AWS_IAM; CreateDeployment, wait DEPLOYED, CreateStage "live" pinned to it.
4. Positive control: a signed GET /hit on both HTTP stages answers 200 with the marker; a signed WebSocket handshake on "live" answers 101.
5. UpdateApi(DisableExecuteApiEndpoint=True) on both APIs; GetApi must report true for both.
6. Poll both HTTP invoke URLs expecting a stable 404 with {"message":"Not Found"}; repeat the signed WebSocket handshake over a sustained window expecting 101 each time; then CreateDeployment + UpdateStage on the WebSocket stage and poll the handshake expecting 403 with connectionId/message/requestId and message="Forbidden".
Observed: the run never produces any of the step-6 answers — it is cut off at the 60 s check cap with no graded result.
