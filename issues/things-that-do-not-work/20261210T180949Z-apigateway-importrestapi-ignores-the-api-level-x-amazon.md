Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-import-rest-api-root-extensions-reflected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-import-rest-api-root-extensions-reflected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|ImportRestApi|2xx->2xx|$.apiKeySource
Issue-Key: apigateway|ImportRestApi|2xx->2xx|$.disableExecuteApiEndpoint
Issue-Key: apigateway|ImportRestApi|2xx->2xx|$.minimumCompressionSize
Issue-Key: apigateway|ImportRestApi|2xx->2xx|$.policy
Issue-Key: apigateway|GetRestApi|2xx->2xx|$.apiKeySource
Issue-Key: apigateway|GetRestApi|2xx->2xx|$.disableExecuteApiEndpoint
Issue-Key: apigateway|GetRestApi|2xx->2xx|$.minimumCompressionSize
Issue-Key: apigateway|GetRestApi|2xx->2xx|$.policy
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: f19a7cfde150d31cd5a04dfd72d1eba3c736d89e

# apigateway ImportRestApi ignores the API-level x-amazon-apigateway extensions in the imported document (2 causes)

> _Note: this issue was identified against the code base at commit `f19a7cfde150d31cd5a04dfd72d1eba3c736d89e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportRestApi

## Description
TWO net-new causes on the apigateway (REST, BackplaneControlService) wire surface sharing ONE fault: ImportRestApi silently DISCARDS the API-level x-amazon-apigateway-* extensions of the imported OpenAPI document, so the created API carries emulator defaults for apiKeySource, disableExecuteApiEndpoint, minimumCompressionSize and the resource policy - both in the import response and in the stored API that GetRestApi serves. BOTH causes must be closed before this issue is submitted.

Cause 1 of 2: the ImportRestApi 201 body carries defaults instead of the imported extension values (fixture apigateway-import-rest-api-root-extensions-reflected, step task#1).
AWS: Smithy ImportRestApi - POST /restapis?mode=import, success code 201; input {body (httpPayload, required), failOnWarnings (httpQuery failonwarnings, default false), parameters (httpQueryParams)}; output RestApi{id, name, description, createdDate, version, warnings, binaryMediaTypes, minimumCompressionSize: NullableInteger, apiKeySource: ApiKeySourceType, endpointConfiguration, policy: String, tags, disableExecuteApiEndpoint, rootResourceId, securityPolicy, apiStatus, ...}; errors BadRequestException 400, ConflictException 409, NotFoundException 404, LimitExceededException 429, TooManyRequestsException 429, UnauthorizedException 401. The model does not describe the OpenAPI extension vocabulary, so the mapping is RECORDED BEHAVIOR ONLY: the recording shows the API-level extensions of the imported document reflected into the created RestApi - x-amazon-apigateway-api-key-source -> apiKeySource 'AUTHORIZER', x-amazon-apigateway-endpoint-configuration/disableExecuteApiEndpoint -> disableExecuteApiEndpoint true, x-amazon-apigateway-minimum-compression-size -> minimumCompressionSize 2048, and x-amazon-apigateway-policy -> policy (the API's resource policy, present in the body).
Emulator: answers 201 but with apiKeySource 'HEADER' (its default), disableExecuteApiEndpoint false, no minimumCompressionSize member and no policy member - i.e. every API-level extension was parsed away.
Why: the imported document is the single source of truth for an API provisioned from OpenAPI. Dropping these four settings changes the API's behaviour silently and in the permissive direction: API keys are read from the x-api-key header instead of the authorizer, the execute-api endpoint stays enabled when the document disables it, responses are never compressed, and above all the resource POLICY (in this fixture a Deny of execute-api:Invoke to every principal) is not attached at all - so an API the document locks down is served open.
Fix: the ImportRestApi handler's OpenAPI document parsing and the RestApi state it writes - read the API-level x-amazon-apigateway-api-key-source, disableExecuteApiEndpoint, minimum-compression-size and policy extensions and apply them to the created API (and report any unrecognised ones as warnings rather than dropping the recognised ones).
Traces: apigateway-import-rest-api-root-extensions-reflected#task#1 (ImportRestApi, 201 vs 201, keys $.apiKeySource, $.disableExecuteApiEndpoint, $.minimumCompressionSize, $.policy).

Cause 2 of 2: GetRestApi on the imported API reports the same defaults, confirming the state - not just the response - is wrong (fixture apigateway-import-rest-api-root-extensions-reflected, step task#2).
AWS: GetRestApi - GET /restapis/{restApiId}, success 200, output RestApi. The recording returns apiKeySource 'AUTHORIZER', disableExecuteApiEndpoint true, minimumCompressionSize 2048 and policy carrying the imported resource policy - the escaped IAM document whose Statement denies execute-api:Invoke to Principal '*' on the API's execute-api resource ARN (the account id, API id and region in that ARN come from the request/state, the policy structure comes from the document).
Emulator: answers 200 with apiKeySource 'HEADER', disableExecuteApiEndpoint false and neither minimumCompressionSize nor policy present.
Why: every later read, export and authorization decision uses the stored API, so the dropped policy and flags stay invisible to the caller; an operator inspecting the API against the emulator sees a configuration that contradicts the document they imported.
Fix: state follow-on of cause 1 - once the import writes the extension-derived fields, the read path serves them; verify GetRestApi echoes the policy document as a string member.
Traces: apigateway-import-rest-api-root-extensions-reflected#task#2 (GetRestApi, 200 vs 200, keys $.apiKeySource, $.disableExecuteApiEndpoint, $.minimumCompressionSize, $.policy).

Related but NOT covering: open issue 20261209T133528Z-apigateway-cognito-idp-importrestapi-drops-the-x-amazon.md covers ImportRestApi dropping the x-amazon-apigateway-authorizer (COGNITO_USER_POOLS) extension - a different, method/authorizer-level extension; the API-level extensions here are not in it and both clusters report owned_by []. Open issue 20261130T050522Z-apigateway-accepts-control-plane-requests-aws-refuses-so.md owns the import-warning/failOnWarnings refusal clusters, which are separate.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 269 fixtures replayed, 2592 steps (2539 passed, 50 mismatched, 3 blocked), score_pct 98.0, 35 clusters, bootstrap_signal false. Both clusters: service apigateway, verdict mismatch, stub_path "", owned_by [].

Cause 1 - fixture apigateway-import-rest-api-root-extensions-reflected, step task#1, operation ImportRestApi, divergence_key service=apigateway|ImportRestApi|status=201->201|keys=$.apiKeySource,$.disableExecuteApiEndpoint,$.minimumCompressionSize,$.policy, affected_count 1:
  status: expected 201, got 201.
  $.apiKeySource: value_mismatch - expected 'AUTHORIZER', got 'HEADER'.
  $.disableExecuteApiEndpoint: value_mismatch - expected True, got False.
  $.minimumCompressionSize: missing - expected 2048, got None.
  $.policy: missing - expected the imported resource policy (value not asserted literally at this step), got None.
  Smithy: ImportRestApi POST /restapis?mode=import code 201, output RestApi{apiKeySource: ApiKeySourceType, disableExecuteApiEndpoint, minimumCompressionSize: NullableInteger, policy: String, ...}.

Cause 2 - fixture apigateway-import-rest-api-root-extensions-reflected, step task#2, operation GetRestApi, divergence_key service=apigateway|GetRestApi|status=200->200|keys=$.apiKeySource,$.disableExecuteApiEndpoint,$.minimumCompressionSize,$.policy, affected_count 1:
  status: expected 200, got 200.
  $.apiKeySource: value_mismatch - expected 'AUTHORIZER', got 'HEADER'.
  $.disableExecuteApiEndpoint: value_mismatch - expected True, got False.
  $.minimumCompressionSize: missing - expected 2048, got None.
  $.policy: missing - expected the escaped policy document {"Version":"2012-10-17","Statement":[{"Effect":"Deny","Principal":"*","Action":"execute-api:Invoke","Resource":"arn:aws:execute-api:<region>:<account-id>:<rest-api-id>/*"}]} (region/account/api-id are per-run values from the request and state; the Deny statement is the imported document's content), got None.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus(). Both clusters are in Evidence (service=apigateway, verdict mismatch, owned_by []).
2. Cause 1: POST /restapis?mode=import with an OpenAPI document carrying API-level extensions x-amazon-apigateway-api-key-source: AUTHORIZER, x-amazon-apigateway-minimum-compression-size: 2048, an endpoint configuration disabling the execute-api endpoint, and an x-amazon-apigateway-policy denying execute-api:Invoke to Principal '*'. Expect the 201 RestApi to carry apiKeySource AUTHORIZER, disableExecuteApiEndpoint true, minimumCompressionSize 2048 and the policy; actual HEADER / false / absent / absent. Replay apigateway-import-rest-api-root-extensions-reflected (task#1).
3. Cause 2: GET /restapis/{restApiId} for that API and read the same four members - the stored API carries the defaults, so the imported configuration (including the resource policy) is nowhere. Replay apigateway-import-rest-api-root-extensions-reflected (task#2).
