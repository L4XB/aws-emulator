Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.delete-method-removes-integration apigateway.put-integration-without-method-not-found apigateway.get-integration-response-not-found-vs-badrequest
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.delete-method-removes-integration|run#9|AssertionError|assert message == "Invalid Integration identifier specified", f"unexpected message: {message!r}"
Issue-Key: apigateway.put-integration-without-method-not-found|run#15|AssertionError|assert absent_code_message == (
Issue-Key: apigateway.get-integration-response-not-found-vs-badrequest|run#17|AssertionError|assert msg_b == "Invalid Integration identifier specified", f"unexpected message B: {msg_b!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: a9ddd7b8ee7d7cae2f6d6a1459e19b721fd006f1

# apigateway: a 404 on an absent integration names the Method instead of the Integration — GetIntegration and GetIntegrationResponse serve 'Invalid Method identifier specified' (2 causes)

> _Note: this issue was identified against the code base at commit `a9ddd7b8ee7d7cae2f6d6a1459e19b721fd006f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIntegration

## Description
Two net-new causes in the API Gateway REST control plane's integration read paths. Both are the same class of defect — the resource-not-found refusal is worded for the wrong resource kind — but they live on two different operations and each must be closed separately.

Cause 1 of 2: GetIntegration on a method that does not exist is refused with the METHOD message instead of the INTEGRATION message.
AWS: Smithy (services/service-com-amazonaws-apigateway-backplanecontrolservice): GetIntegration -> GET /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}/integration, errors include NotFoundException (httpError 404). The model does not carry the refusal text, so for the message this is recorded behavior only: both recordings show real AWS answering 404 NotFoundException with the message "Invalid Integration identifier specified" whenever the integration cannot be read — whether the method was never created on that resource or was removed by DeleteMethod (which takes the integration with it). The message is entirely fixed text; it has no variable part taken from the request or from state (it never names the api id, resource id or httpMethod).
Emulator: the status (404) and the error code (NotFoundException) are right, but the message is "Invalid Method identifier specified". Seen on both shapes of the missing-integration read: after DeleteMethod (check apigateway.delete-method-removes-integration, AssertionError: unexpected message: 'Invalid Method identifier specified') and on a resource that never had a method (check apigateway.put-integration-without-method-not-found, AssertionError: unexpected NotFoundException message: 'Invalid Method identifier specified'). Generally: the handler appears to resolve the method first and return the method-level not-found refusal, never reaching the integration-level one. Note PutIntegration against the same method-less resource IS worded correctly ('Invalid Method identifier specified' is what AWS sends there, and that assertion passed), so the two messages must stay distinct per operation rather than be unified.
Why: a client that distinguishes "this method has no integration" from "this method does not exist" — the exact distinction these two messages exist to draw, and the one SDK/CLI users and IaC tools read out of the refusal text — is told the method is missing when the method is present and only its integration is gone. Error-handling branches keyed on the message take the wrong branch, and a re-create flow retries PutMethod instead of PutIntegration.
Fix: the GetIntegration handler's lookup/refusal path in the apigateway crate (services/service-com-amazonaws-apigateway-backplanecontrolservice) — it must emit the integration-level NotFoundException once the integration is the thing that cannot be resolved.
Traces: apigateway.delete-method-removes-integration, apigateway.put-integration-without-method-not-found.

Cause 2 of 2: GetIntegrationResponse on a method that does not exist is refused with the METHOD message instead of the INTEGRATION message.
AWS: Smithy: GetIntegrationResponse -> GET /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}/integration/responses/{statusCode}, errors include NotFoundException (httpError 404); statusCode is @pattern ^[1-5]\d\d$. Message text is recorded behavior only: the recording shows real AWS drawing two distinct 404 NotFoundException messages on this one operation — "Invalid Response status code specified" when the method and integration exist but no integration response was created for that status code, and "Invalid Integration identifier specified" when the HTTP method itself was never defined on the resource. Both are fixed text with no variable parts.
Emulator: the first branch is already right (the unknown-status-code leg asserted 'Invalid Response status code specified' and passed), but the unknown-method branch answers 404 NotFoundException with "Invalid Method identifier specified" (AssertionError: unexpected message B: 'Invalid Method identifier specified').
Why: the operation collapses two refusal reasons that AWS keeps apart in a way the caller can only see in the message, so a caller cannot tell "you never declared this status code" from "there is no such method here" and cannot decide whether to PutMethod/PutIntegration or just PutIntegrationResponse.
Fix: the GetIntegrationResponse handler's lookup/refusal path in the same crate; keep the existing status-code refusal and add the integration-level one for the method-absent case.
Traces: apigateway.get-integration-response-not-found-vs-badrequest.

Neither cause is covered by an already-filed report: the replay marked neither check ALREADY FILED nor OWNED, and the open apigateway integration issues (e.g. 20261209T095855Z-apigateway-s3-3-net-new-causes-integration-request.md, 20261216T192029Z-apigateway-createintegration-accepts-invalid-integration-combinations-and-stores.md) are about integration-request mappings and CreateIntegration validation, not these read-path refusal messages.

## Evidence
Cause 1 — apigateway.delete-method-removes-integration:
  Setup: CreateRestApi (REGIONAL) -> CreateResource -> PutMethod GET authorizationType=NONE -> PutIntegration type=MOCK -> DeleteMethod GET.
  Call: GetIntegration(restApiId, resourceId, httpMethod='GET')
  Expected: 404 NotFoundException, Error.Message == 'Invalid Integration identifier specified'
  Actual:   404 NotFoundException, Error.Message == 'Invalid Method identifier specified'
  Harness: AssertionError: unexpected message: 'Invalid Method identifier specified'

Cause 1 — apigateway.put-integration-without-method-not-found:
  Setup: CreateRestApi (REGIONAL); positive control resource with PutMethod+PutIntegration reads back type=MOCK; an 'orphan' resource with NO method.
  PutIntegration on the orphan is correctly refused 404 NotFoundException 'Invalid Method identifier specified' (that assertion passed).
  Call: GetIntegration(restApiId, orphanResourceId, httpMethod='GET')
  Expected: 404 NotFoundException, Error.Message == 'Invalid Integration identifier specified'
  Actual:   404 NotFoundException, Error.Message == 'Invalid Method identifier specified'
  Harness: AssertionError: unexpected NotFoundException message: 'Invalid Method identifier specified'

Cause 2 — apigateway.get-integration-response-not-found-vs-badrequest:
  Setup: CreateRestApi -> CreateResource 'items' -> PutMethod GET NONE -> PutIntegration MOCK -> PutMethodResponse 200 -> PutIntegrationResponse 200. Positive control GetIntegrationResponse(statusCode='200') returns statusCode '200'.
  Case A GetIntegrationResponse(httpMethod='GET', statusCode='404'): expected and actual 404 NotFoundException 'Invalid Response status code specified' (passes).
  Case B GetIntegrationResponse(httpMethod='DELETE', statusCode='200'):
    Expected: 404 NotFoundException, Error.Message == 'Invalid Integration identifier specified'
    Actual:   404 NotFoundException, Error.Message == 'Invalid Method identifier specified'
  Harness: AssertionError: unexpected message B: 'Invalid Method identifier specified'

## Steps to Reproduce
Cause 1 (deleted method):
1. CreateRestApi name=<unique> endpointConfiguration={types:[REGIONAL]}.
2. GetResources -> root id; CreateResource parentId=<root> pathPart=<unique>.
3. PutMethod restApiId=<api> resourceId=<res> httpMethod=GET authorizationType=NONE.
4. PutIntegration restApiId=<api> resourceId=<res> httpMethod=GET type=MOCK.
5. DeleteMethod restApiId=<api> resourceId=<res> httpMethod=GET.
6. GetIntegration restApiId=<api> resourceId=<res> httpMethod=GET -> AWS: 404 NotFoundException 'Invalid Integration identifier specified'; emulator: 'Invalid Method identifier specified'.

Cause 1 (method never created):
1. CreateRestApi as above; CreateResource pathPart=orphan with no PutMethod.
2. GetIntegration restApiId=<api> resourceId=<orphan> httpMethod=GET -> AWS: 404 NotFoundException 'Invalid Integration identifier specified'; emulator: 'Invalid Method identifier specified'.
   (PutIntegration on the same resource must keep answering 'Invalid Method identifier specified'.)

Cause 2:
1. CreateRestApi; CreateResource pathPart=items.
2. PutMethod GET authorizationType=NONE; PutIntegration type=MOCK requestTemplates={'application/json':'{"statusCode": 200}'}; PutMethodResponse statusCode=200; PutIntegrationResponse statusCode=200.
3. GetIntegrationResponse httpMethod=GET statusCode=404 -> 404 NotFoundException 'Invalid Response status code specified' (already correct).
4. GetIntegrationResponse httpMethod=DELETE statusCode=200 -> AWS: 404 NotFoundException 'Invalid Integration identifier specified'; emulator: 'Invalid Method identifier specified'.
