Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__apigatewayv2.product-rest-endpoint-page-renders-method-docs-and-a-deleted-stage-fails
Issue-Key: apigateway__apigatewayv2.product-rest-endpoint-page-renders-method-docs-and-a-deleted-stage-fails|run#12|AssertionError|assert shown == want_shown, f"the live-stage page displays {shown!r}, expected {want_shown!r}"
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway GetProductRestEndpointPage renders only the endpoint — the method's documentation body and operation name are missing from the live-stage page

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductRestEndpointPage

## Description
Cause 1 of 1: the product REST endpoint page for a live stage omits the documented method's body and operation name, rendering only the endpoint URL.
AWS: recorded behaviour only — GetProductRestEndpointPage for a REST API's live stage renders the endpoint page with the method's documentation: an 'OperationName' ('GET - /pets'), a 'Body' built from the documentation part ('List the pets in the shelter\n\n### Responses\n\n#### 200\n\n') and the 'Endpoint' the stage is reached at. The OperationName is '<HTTP method> - <resource path>' from the method, and the Body is the documentation part's rendered markdown; both are state values, the key set is the requirement.
Emulator: the page displays only {'Endpoint': ...} — neither 'Body' nor 'OperationName' is present, so a consumer of the portal page sees an endpoint with no documentation.
Why: the endpoint page IS the published documentation for a product's REST endpoint; without the operation name and body the page carries nothing a consumer can act on, and a publisher cannot tell that their documentation parts were ingested.
Fix: the GetProductRestEndpointPage renderer — resolve the stage's method and its documentation parts and emit the OperationName and Body fields beside the Endpoint. Related but NOT covering: open issue 20261209T020246Z-apigateway-getproductrestendpointpage-reports-an-internal-unable-to-generate.md reports this operation answering an internal 'Unable to generate the display content' statusException; here the call answers a page, but the page is missing its documentation fields, and this check is reported with no owner.
Traces: apigateway__apigatewayv2.product-rest-endpoint-page-renders-method-docs-and-a-deleted-stage-fails.

## Evidence
Behavioral suite, listed under '### apigateway__apigatewayv2', verdict [mismatch], not 'ALREADY FILED' and not 'OWNED by':

  AssertionError: the live-stage page displays {'Endpoint': 'https://<host>:<port>/_aws/execute-api/<api-id>/live'}, expected {'Body': 'List the pets in the shelter\n\n### Responses\n\n#### 200\n\n', 'Endpoint': 'https://<host>:<port>/_aws/execute-api/<api-id>/live', 'OperationName': 'GET - /pets'}

The host, port and api id are per-run values; the missing 'Body' and 'OperationName' fields are the divergence.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Create a REST API with a documented GET /pets method (documentation part with a summary/description), deploy a 'live' stage and publish it as a product endpoint.
3. Call GetProductRestEndpointPage for the live stage. Expect the page to carry OperationName 'GET - /pets' and the rendered documentation Body beside the Endpoint; actual: only Endpoint is rendered.
