Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-on-api-without-quick-create-rejected apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored apigatewayv2__cloudformation.deploy-cors-origin-from-an-api-attribute-the-apigatewayv2-api-does-not-declare-rejected apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete|_unsigned_get#37|EgressRefused|with urllib.request.urlopen(url, timeout=20, context=_tls(verify)) as resp:
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-on-api-without-quick-create-rejected|run#23|AssertionError|assert got == refused, f"handler reason {got!r}, expected {refused!r}"
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event|until#43|Timeout|result = fn()
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored|until#46|Timeout|time.sleep(2)
Issue-Key: apigatewayv2__cloudformation.deploy-cors-origin-from-an-api-attribute-the-apigatewayv2-api-does-not-declare-rejected|run#9|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin|run#12|AssertionError|assert not bad, f"{key} {endpoint!r}: {bad}"
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# ApiGatewayV2 CloudFormation: path-style ApiEndpoint, unreachable HTTP integration host, two never-settling managed-override stacks and two wrong refusals

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApi

## Description
Five net-new root causes in the ApiGatewayV2 + CloudFormation surface. The open issue 20261129T063400Z-apigatewayv2-cloudformation-a-cfn-deployed-websocket-api-still.md covers the websocket route-selection cause only.

Cause 1 of 5: the published HTTP/WebSocket API endpoint is a path-style URL instead of a host-style one.
AWS: GetApi and the stack's endpoint Outputs return `https://<api-id>.execute-api.<region>.amazonaws.com` — the api id, the literal `execute-api` and the region are the leading host labels, and the URL has no path. Recorded behavior only for the host template; the recordings show that host form.
Emulator: publishes `https://127.0.0.1:<port>/_aws/execute-api/<api-id>` — the api id is a path segment and the host carries no api id/execute-api/region labels.
Why: a client that derives a CORS origin, a Host header, a cookie domain or a certificate name from the published endpoint gets a value that is not an API endpoint; anything host-based against the API breaks.
Fix: the ApiGatewayV2 endpoint publisher (the ApiEndpoint serializer used by GetApi and by the CloudFormation Outputs) — announce a per-api own host rather than a shared path prefix.
Traces: apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin.

Cause 2 of 5: the emulator serves no address for an HTTP integration's backend host, so the signed-route check cannot reach it.
AWS: an HTTP_PROXY integration whose URI names a backend host is reachable from the API; the run reaches the address the emulator announces.
Emulator: egress to `backend.example.com` is refused — the emulator announced an address other than the one it is reached on, so the integration target is unreachable.
Why: a client cannot exercise an HTTP integration at all; an IAM-authorized route that should return the backend's response cannot be driven.
Fix: the ApiGatewayV2 HTTP integration dispatcher / the emulator's own-host resolution for integration URIs.
Traces: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete.

Cause 3 of 5: two AWS::ApiGatewayV2::ApiGatewayManagedOverrides stacks never settle.
AWS: the stack reaches a terminal status (CREATE_COMPLETE) and the overridden stage/route/integration read back; the payload format version reaches the Lambda event and the integration defaults are restored when the override is removed.
Emulator: the check never observes a terminal status within the 60s budget — the managed-overrides resource never completes.
Why: a client deploying managed overrides hangs forever; CI waiters time out and no override is ever applied.
Fix: the AWS::ApiGatewayV2::ApiGatewayManagedOverrides resource provider's create/update completion signalling.
Traces: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event, apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored.

Cause 4 of 5: the handler reason for managed overrides on an API without a managed stage is the wrong message and code.
AWS: the CREATE_FAILED reason is `Could not find AWS::ApiGatewayV2::ApiGatewayManagedOverrides in with id: <api-id>` with HandlerErrorCode `NotFound`; the fixed text is that sentence and the api id comes from the request.
Emulator: reason `the api this AWS::ApiGatewayV2::ApiGatewayManagedOverrides declares overrides for has no API Gateway-managed stage; the resource was not created.` with HandlerErrorCode `InvalidRequest`.
Why: a client that branches on HandlerErrorCode (NotFound vs InvalidRequest) or matches the reason mis-handles the failure and cannot tell a missing API from a bad request.
Fix: the AWS::ApiGatewayV2::ApiGatewayManagedOverrides provider's validation/refusal path.
Traces: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-on-api-without-quick-create-rejected.

Cause 5 of 5: a valid control stack declaring two HTTP APIs rolls back because the second API fails to create.
AWS: the control stack (both APIs valid) reaches CREATE_COMPLETE.
Emulator: `BackendApi` reaches CREATE_FAILED and the stack rolls back to ROLLBACK_COMPLETE even though the positive control should deploy.
Why: a template with more than one AWS::ApiGatewayV2::Api cannot be deployed, so the negative case under test can never be isolated and multi-API stacks are unusable.
Fix: the AWS::ApiGatewayV2::Api resource provider's create path (second/sibling API creation in one stack).
Traces: apigatewayv2__cloudformation.deploy-cors-origin-from-an-api-attribute-the-apigatewayv2-api-does-not-declare-rejected.

## Evidence
Cause 1 — `AssertionError: HttpEndpoint 'https://127.0.0.1:42221/_aws/execute-api/mp67t4dbd4': the published endpoint's path '/_aws/execute-api/mp67t4dbd4' has no run of whole segments matching ''`.
Cause 2 — `Error: CapabilityNotOffered: the target serves no address for backend.example.com` / `simparity.egress.EgressRefused: egress refused: 'backend.example.com' is not the endpoint under test (127.0.0.1)`.
Cause 3 — `Error: Check timed out after 60.0s` (both managed-override checks).
Cause 4 — `AssertionError: handler reason ('the api this AWS::ApiGatewayV2::ApiGatewayManagedOverrides declares overrides for has no API Gateway-managed stage; the resource was not created.', 'InvalidRequest'), expected ('Could not find AWS::ApiGatewayV2::ApiGatewayManagedOverrides in with id: e77k44w5b0', 'NotFound')`.
Cause 5 — `AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('SiteApi','CREATE_COMPLETE'),('BackendApi','CREATE_FAILED'),...]`.

## Steps to Reproduce
1. Replay the checks in trace_ids.
2. Cause 1: deploy an AWS::ApiGatewayV2::Api, call GetApi and read the stack's endpoint Output; compare the URL to `https://<api-id>.execute-api.<region>.amazonaws.com`.
3. Cause 2: deploy an HTTP API with an HTTP_PROXY integration pointing at an external backend host and invoke the route.
4. Cause 3: deploy an AWS::ApiGatewayV2::ApiGatewayManagedOverrides on a quick-created API and wait for a terminal stack status.
5. Cause 4: deploy the same override on an API with no API Gateway-managed stage and read the CREATE_FAILED reason and HandlerErrorCode.
6. Cause 5: deploy a stack with two AWS::ApiGatewayV2::Api resources.
