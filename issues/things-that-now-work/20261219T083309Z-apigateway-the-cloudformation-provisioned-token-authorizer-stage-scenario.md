Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.deploy-authorizer-cfn-enforces-identity-source
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: cda0ec6f094b9e0e684558fbafa3c141adb9dd25

# apigateway: the CloudFormation-provisioned TOKEN-authorizer stage scenario still reaches no verdict — TestInvokeMethod's authorizer bypass and the stage's 401/403/200 are never answered inside the 60 s budget

> _Note: this issue was identified against the code base at commit `cda0ec6f094b9e0e684558fbafa3c141adb9dd25`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeMethod

## Description
Cause 1 of 1: a REST API whose TOKEN authorizer was created by CloudFormation, with the CUSTOM-authorized method added afterwards by PutMethod, produces no answer at all — the check process outlives its 60 s budget and is killed before any assertion is reached. This failure is NOT marked ALREADY FILED or OWNED in the replay report, so it is filed; the open reports 20261218T082822Z-apigateway-the-cloudformation-provisioned-token-authorizer-stage-check.md, 20261218T161702Z-apigateway-a-cloudformation-provisioned-token-authorizer-over-a.md, 20261218T192159Z-apigateway-a-cloudformation-created-token-authorizer-gating-a.md, 20261219T021239Z-apigateway-a-cloudformation-created-token-authorizer-gating-a-d17dc4.md and 20261219T032023Z-apigateway-a-cloudformation-created-token-authorizer-gating-a-e274e2.md record the same scenario and 20261027T030000Z-apigateway-a-token-lambda-authorizer-allow-decision-is-never-obtained.md records a TOKEN-authorizer Allow answering 500 AUTHORIZER_CONFIGURATION_ERROR on the deployed stage, which is consistent with a poll that never reaches 200/401/403; this one should be closed together with them if the same gate is the cause.
AWS: recorded behavior only for the data plane (execute-api is not in the Smithy model); the control-plane operations the scenario uses — CreateStack, PutMethod, PutIntegration, PutMethodResponse, PutIntegrationResponse, CreateDeployment, TestInvokeMethod — are all modeled in com.amazonaws.apigateway#BackplaneControlService and all answer 2xx in the recording. AWS's behaviour: TestInvokeMethod BYPASSES a custom authorizer, so it answers status 200 with the integration-response body both with and without the identity-source header; the deployed stage enforces the authorizer end to end — HTTP 401 with body {"message": "Unauthorized"} when the identity-source header is absent, HTTP 403 with body {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"} when the authorizer function returns Effect=Deny, and HTTP 200 with the integration body when it returns Effect=Allow. Those two refusal bodies are fixed text with no variable part; only the 200 body comes from the integration response template in the request.
Emulator: nothing is answered — 'the check timed out: its process outlived its 60s budget and was killed'. The stage-invoke helper returns as soon as it observes 200, 401 or 403, so the emulator served none of those for the authorizer-protected method in that window; whether the stall is in the stack reaching CREATE_COMPLETE or in the invoke leg is not stated by the recording (Hypothesis: the authorizer gate on the deployed stage answers something outside that set, or never answers, so the retry loop spends the whole budget).
Why: a client gets no answer where AWS answers in seconds, and three behaviours are unobservable: that TestInvokeMethod ignores a custom authorizer, that a missing identity source is a 401 Unauthorized, and that an authorizer Deny is a 403 with the explicit-deny message. A hang is worse than a wrong status — the caller cannot even classify the failure or fall back.
Fix: the execute-api invoke path's custom (TOKEN) authorizer gate in the apigateway crate's deployed-stage invoke service, plus TestInvokeMethod's authorizer-bypass path; and, if the stall is in provisioning rather than invoke, CloudFormation's AWS::ApiGateway::Authorizer/Deployment/Stage handling so the stack settles. The stage must answer one of 200/401/403 instead of leaving the caller polling.
Traces: apigateway.deploy-authorizer-cfn-enforces-identity-source.

## Evidence
Check apigateway.deploy-authorizer-cfn-enforces-identity-source
  Error: the check timed out: its process outlived its 60s budget and was killed
  No assertion was reached, so there is no status or body to diff: the divergence is the absence of any answer.
Expected (real AWS, after the CFN stack deploy and the redeploy):
  - TestInvokeMethod GET /echo, no headers -> status 200, body {"message": "authorized"} (custom authorizer bypassed)
  - TestInvokeMethod GET /echo, Authorization: <allowed token> -> status 200, body {"message": "authorized"}
  - GET <stage url>/echo, no Authorization header -> 401, body {"message": "Unauthorized"}
  - GET <stage url>/echo, wrong token -> 403, body {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"}
  - GET <stage url>/echo, allowed token -> 200, body {"message": "authorized"}
Actual: none of the five; the process is killed at the 60 s cap. The invoke helper only returns on 200/401/403, so none of those statuses was served.

## Resolution

Cause 1 of 1 — FIXED, and the check now passes on replay.

The five answers the report lists were already served: measured on the emulator a customer STARTS,
over TLS with that process's own signature verification on, the stack settles, the function reaches
`Active`, and `TestInvokeMethod` answers `200` with the integration body with and without the
identity-source header while the deployed stage answers `401 {"message":"Unauthorized"}`,
`403 {"Message":"User is not authorized to access this resource with an explicit deny in an
identity-based policy"}` and `200` with the integration body — the whole trajectory, process start
included, in about 3 s. What never finished was the scenario's TEARDOWN: `DeleteStack` left the
stack `DELETE_FAILED` ("The following resource(s) failed to delete: [<the authorizer>]") with the
api, its role and its function still standing, so a client waiting for the deletion waits forever
and the check's process is killed at its budget with nothing graded.

The gate was `HELD_BY_ANOTHER_RESOURCE` in
`services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioning.rs`, the error
codes a teardown RE-ASKS: it held only Amazon EC2's `DependencyViolation`, so the same class worded
as API Gateway's `ConflictException` ("Cannot delete authorizer '<name>', is referenced in method:
GET//<path>", HTTP 409, reported as `HandlerErrorCode: ResourceConflict`) stopped the teardown
instead. The method that held the authorizer sits on the api's `Resource`, which IS a stack resource
and which the same pass deleted — so one re-ask carries the delete through. API Gateway's
`ConflictException` and Identity and Access Management's `DeleteConflict` ("attempted to delete a
resource that has attached subordinate entities") are both in that list now, and
`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/stack_delete_reasks_a_held_record.rs`
pins the rule over an authorizer and a model held by a method attached outside the stack, plus the
bound: a holder nothing takes away still fails the deletion, with the conflict reported on the
resource it was about.

## Steps to Reproduce
1. CreateStack (Capabilities=CAPABILITY_IAM) with: an IAM role trusting lambda.amazonaws.com with AWSLambdaBasicExecutionRole; a python3.12 Lambda returning an IAM policy with Effect=Allow when event['authorizationToken'] matches the expected token and Deny otherwise; AWS::ApiGateway::RestApi; AWS::ApiGateway::Resource PathPart=echo; AWS::ApiGateway::Authorizer Type=TOKEN IdentitySource=method.request.header.Authorization AuthorizerResultTtlInSeconds=0 pointing at that function; AWS::Lambda::Permission for apigateway.amazonaws.com; a placeholder root MOCK method; AWS::ApiGateway::Deployment and AWS::ApiGateway::Stage. Wait for CREATE_COMPLETE and read the RestApiId/ResourceId/AuthorizerId/StageName outputs.
2. PutMethod restApiId=<api> resourceId=<echo> httpMethod=GET authorizationType=CUSTOM authorizerId=<authorizerId>.
3. PutIntegration type=MOCK requestTemplates={'application/json':'{"statusCode": 200}'}; PutMethodResponse statusCode=200; PutIntegrationResponse statusCode=200 responseTemplates={'application/json':'{"message": "authorized"}'}.
4. CreateDeployment restApiId=<api> stageName=<stage>.
5. TestInvokeMethod GET on the echo resource with and without the Authorization header -> AWS: 200 and the integration body both times.
6. GET <stage invoke url>/echo with no header, a wrong token and the allowed token -> AWS: 401, 403, 200 with the bodies above. The emulator answers none of them inside the 60 s budget.
