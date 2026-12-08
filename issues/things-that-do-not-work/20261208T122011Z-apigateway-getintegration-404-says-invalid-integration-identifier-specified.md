Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-import-rest-api-greedy-proxy-any-method-extension
Issue-Step: task#3
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-import-rest-api-greedy-proxy-any-method-extension
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|GetIntegration|4xx->4xx|$.message
Issue-Commit: 190aa6e90f5dfe021970def942df13257749e96e

# apigateway GetIntegration 404 says "Invalid Integration identifier specified" where AWS says "Invalid Method identifier specified"

> _Note: this issue was identified against the code base at commit `190aa6e90f5dfe021970def942df13257749e96e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIntegration

## Description
One cause.

Cause 1 of 1: GetIntegration's NotFoundException message names the wrong resource kind when the integration cannot be resolved (fixture apigateway-import-rest-api-greedy-proxy-any-method-extension, step task#3).

AWS: GetIntegration is modeled GET /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}/integration with success code 200 and errors BadRequestException(400), NotFoundException(404), UnauthorizedException(401), TooManyRequestsException(429) (Smithy: GetIntegration, model services/service-com-amazonaws-apigateway-backplanecontrolservice/smithy-model/com-amazonaws-apigateway-backplanecontrolservice.json; NotFoundException doc: "The requested resource is not found. Make sure that the request URI is correct."). The Smithy model does not fix the message text, so the wording is recorded behavior only: when the addressed method/integration pair does not resolve (the method carries no integration, e.g. after an import whose integration declaration AWS rejected), AWS answers HTTP 404 NotFoundException with the body message "Invalid Method identifier specified" — i.e. it reports the failure at the METHOD identifier, not at the integration. That whole string is fixed text for this error class; it interpolates no value from the request or from state (no restApiId, resourceId or httpMethod appears in it).

Emulator: answers HTTP 404 (status matches) but with the body message "Invalid Integration identifier specified" — the same fixed-text template with the resource kind substituted, i.e. the handler reports the missing child (the integration) instead of AWS's method-level wording.

Why: a client that branches on the error message — SDK/CLI error handling, Terraform/CloudFormation-style importers and test suites that distinguish "this method has no integration / the method identifier did not resolve" from other 404s — sees a message AWS never emits for this call, so the branch does not match and the condition is reported as an unknown API Gateway 404 instead of the known no-such-method/no-integration case. The HTTP status and error shape are right, so nothing else flags the difference.

Fix: the GetIntegration handler's not-found path in the apigateway service crate (the method/integration lookup that builds the NotFoundException) must emit AWS's method-level wording "Invalid Method identifier specified" for the unresolved-integration case, with no interpolated identifiers.

Traces: apigateway-import-rest-api-greedy-proxy-any-method-extension#task#3.

Note: no open issue covers this message. The nearest open apigateway issues are different faults and are listed in the replay report as owners of other clusters: 20261130T050522Z-apigateway-accepts-control-plane-requests-aws-refuses-so.md (requests AWS refuses are admitted, including this same fixture's ImportRestApi step), 20261206T060927Z-apigateway-control-plane-reads-are-refused-403-accessdenied.md and 20261207T150523Z-apigateway-read-responses-publish-emulator-composed-addresses-cursors.md. None of them carries this step's replay key or this message.

## Evidence
Replay of fixture apigateway-import-rest-api-greedy-proxy-any-method-extension, step task#3, operation GetIntegration (service apigateway):
  divergence_key: service=apigateway|GetIntegration|status=404->404|keys=$.message
  expected_status 404, actual_status 404 (status agrees)
  detail: $.message: value_mismatch (expected 'Invalid Method identifier specified', got 'Invalid Integration identifier specified')
Expected (AWS, recorded): 404, error shape NotFoundException, body message exactly "Invalid Method identifier specified" (fixed text, no request- or state-derived parts).
Actual (emulator): 404, body message "Invalid Integration identifier specified".
Smithy citation: GetIntegration errors include NotFoundException @httpError 404; message text is not modeled (recorded behavior only).

## Steps to Reproduce
1. Replay fixture apigateway-import-rest-api-greedy-proxy-any-method-extension against the emulator (replay_wire_corpus).
2. Observe step task#3: GET /restapis/{restApiId}/resources/{resourceId}/methods/ANY/integration for a greedy-proxy ANY method whose integration does not resolve.
3. Compare the 404 response body's "message" field: the recording has "Invalid Method identifier specified"; the emulator returns "Invalid Integration identifier specified".
