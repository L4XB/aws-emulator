Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.authorizer-protected-method-invoke-flow apigateway.deploy-authorizer-cfn-enforces-identity-source apigateway.flush-caches-bypass-ttl
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.authorizer-protected-method-invoke-flow|run#38|AssertionError|assert _json(denied_body) == _DENY_BODY, f"unexpected explicit-deny body {denied_body!r}"
Issue-Key: apigateway.deploy-authorizer-cfn-enforces-identity-source|run#25|AssertionError|assert json.loads(body_wrong) == {
Issue-Key: apigateway.flush-caches-bypass-ttl|_poll_for_stable_id#30|AssertionError|raise AssertionError(
Issue-Commit: c930132b07862879c695d17df5576b4fdcac02a6

# apigateway: 2 causes — the explicit-deny 403 body is truncated on a REST Lambda-authorizer denial, and the per-method response-cache/FlushStageCache scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `c930132b07862879c695d17df5576b4fdcac02a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Two independent causes on the REST execute-api data plane of a deployed stage, both surfaced under the `apigateway` service heading.

Cause 1 of 2: the execute-api explicit-deny 403 body omits the fixed trailing text ' in an identity-based policy'.
AWS: recorded behavior only — the execute-api data plane is not modelled in Smithy (the apigateway Smithy model covers only the control plane; no shape describes this gateway response). When a deployed REST stage's CUSTOM (Lambda TOKEN) authorizer returns a policyDocument whose statement for the invoked methodArn has Effect: Deny, API Gateway refuses the request with HTTP 403 and the body {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}. That whole string is FIXED text: no part of it is taken from the request, the authorizer's principalId, the method ARN or emulator state.
Emulator: answers HTTP 403 (correct) with {"Message":"User is not authorized to access this resource with an explicit deny"} — the fixed trailing text ' in an identity-based policy' is dropped. Observed identically on a hand-built API (authorizer-protected-method-invoke-flow, assertion at check line 165) and on a CloudFormation-deployed API whose authorizer enforces its identitySource (deploy-authorizer-cfn-enforces-identity-source, assertion at check line 195); in the latter the 401 {"message":"Unauthorized"} leg and the 200 allow leg are correct, so only the deny body diverges.
Why: a client, log pipeline or policy-debugging tool that matches AWS's refusal wording cannot distinguish an explicit Deny in an identity-based policy from the other 403 classes (the 'no identity-based policy allows the execute-api:Invoke action' and resource-policy variants), because the wording is the only thing that separates them; the status alone does not.
Fix: the execute-api front door's authorizer-refusal serializer — the component that renders the 403 body after evaluating a Lambda authorizer's policyDocument. The same truncation is already filed for other service headings it surfaced under (20261208T053524Z-apigateway-cloudwatch-lambda-apigateway-explicit-deny-403-body-omits-in-an.md, 20261208T053524Z-apigateway-lambda-apigateway-rest-lambda-authorizer-refusals-carry-the-wrong.md, 20261208T053524Z-apigateway-lambda-secretsmanager-apigateway-request-authorizer-denial-body-omits-in-an.md); none of those issues carries the two checks named here, which the suite reports under the bare `apigateway` heading.
Traces: apigateway.authorizer-protected-method-invoke-flow, apigateway.deploy-authorizer-cfn-enforces-identity-source

Cause 2 of 2: the stage response-cache scenario (per-method caching + FlushStageCache while the entry's TTL is live) reaches no verdict — the cache is never observably settled.
AWS: recorded behavior only (the control plane is modelled: CreateStage.cacheClusterEnabled/cacheClusterSize, GetStage.cacheClusterStatus, UpdateStage methodSettings cachingEnabled/cacheTtlInSeconds, FlushStageCache 202). With caching enabled on GET /items and a 300 s TTL, repeated GETs within the TTL are served from the cache, so a run of consecutive responses carries ONE backend-minted id; FlushStageCache is accepted 202 and, while that entry's 300 s TTL is still live, subsequent GETs reach the backend again and settle on a fresh id.
Emulator: the check never gets as far as grading the flush. Its control phase — the stage reaching cacheClusterStatus AVAILABLE and the HTTP_PROXY-backed stage answering — consumes the run budget, so the cache poll's window is clamped to 1 s and exactly ONE GET is issued: 'AssertionError: the cache never settled on one response for 5 consecutive GETs within 1s; last ids [...<one id>...]'. Nothing about caching, the TTL or FlushStageCache is therefore observable on the emulator. Hypothesis: the pre-cache phase (the 10 s-interval cacheClusterStatus poll and/or the retried first GETs through the HTTP_PROXY integration) is slow enough on the emulator to leave no budget for the cache probe; the recorded run on AWS reaches the flush legs comfortably.
Why: a client that enables stage caching cannot verify that responses are cached, that a 300 s TTL holds, or that FlushStageCache invalidates an entry before its TTL expires — the whole cache contract of a stage is unverifiable.
Fix: the stage response-cache path of the execute-api front door together with the stage cache-cluster lifecycle (cacheClusterStatus) and the FlushStageCache / FlushStageAuthorizersCache handlers — serve repeated requests of a caching-enabled method from one cached entry and invalidate it on flush, and settle the cluster status without a long provisioning wait.
Traces: apigateway.flush-caches-bypass-ttl

## Evidence
Cause 1 — apigateway.authorizer-protected-method-invoke-flow, check line 165: 'AssertionError: unexpected explicit-deny body b'{"Message":"User is not authorized to access this resource with an explicit deny"}'' where the check's _DENY_BODY is {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"}. apigateway.deploy-authorizer-cfn-enforces-identity-source, check line 195: 'AssertionError: unexpected explicit-deny body '{"Message":"User is not authorized to access this resource with an explicit deny"}'' against the same expected text. Status 403 is correct in both.
Cause 2 — apigateway.flush-caches-bypass-ttl, check line 117 -> _poll_for_stable_id line 246: 'AssertionError: the cache never settled on one response for 5 consecutive GETs within 1s; last ids ['<single request id>']' — the 180 s poll budget was clamped to 1 s (one GET) by the time left in the run, so the FlushStageCache legs were never reached. The earlier assertions in the same check (cacheClusterStatus AVAILABLE, methodSettings '~1items/GET' cachingEnabled=true with cacheTtlInSeconds=300) passed.

## Steps to Reproduce
Cause 1:
1. CreateRestApi (REGIONAL), add a resource with a MOCK (or AWS_PROXY) integration and PutMethod authorizationType=CUSTOM bound to a Lambda TOKEN authorizer that returns Effect: Deny for any token other than the allowed one.
2. CreateDeployment + stage, then GET the method through the deployed stage with the denied token.
3. The answer is 403 but its body omits the fixed trailing text ' in an identity-based policy'. Repeat with a CloudFormation-deployed API (AWS::ApiGateway::Authorizer with an identitySource) for the same result.

Cause 2:
1. Create a backend REST API whose MOCK integration response template returns a fresh $context.requestId per invocation; deploy it.
2. Create a front REST API with an HTTP_PROXY GET integration to that backend, CreateStage with cacheClusterEnabled=true, cacheClusterSize='0.5', wait for cacheClusterStatus AVAILABLE, then UpdateStage with /~1items/GET/caching/enabled=true and ttlInSeconds=300.
3. GET the front stage repeatedly: on AWS five consecutive GETs return one id; call FlushStageCache (202) and observe a fresh id while the 300 s TTL is still live. On the emulator the check never settles on a cached id and never reaches the flush legs.
