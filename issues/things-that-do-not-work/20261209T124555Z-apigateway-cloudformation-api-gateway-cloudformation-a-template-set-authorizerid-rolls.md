Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation.deploy-cfn-authorizer-template-authorizer-id-ignored-service-mints-id apigateway__cloudformation.deploy-cfn-authorizer-template-id-ignored-service-assigns-its-own apigateway__cloudformation.deploy-cfn-getatt-authorizer-id-gate-rejects-missing-and-denied-tokens apigateway__cloudformation.deploy-cfn-method-bound-to-another-apis-authorizer-rejected
Issue-Key: apigateway__cloudformation.deploy-cfn-authorizer-template-authorizer-id-ignored-service-mints-id|run#9|AssertionError|assert stack["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: apigateway__cloudformation.deploy-cfn-authorizer-template-id-ignored-service-assigns-its-own|run#8|AssertionError|assert status == "CREATE_COMPLETE", f"stack imposing an AuthorizerId ended {status!r}"
Issue-Key: apigateway__cloudformation.deploy-cfn-getatt-authorizer-id-gate-rejects-missing-and-denied-tokens|run#22|AssertionError|assert denied == want, f"a ticket the function denies got {denied!r}, expected {want!r}"
Issue-Key: apigateway__cloudformation.deploy-cfn-method-bound-to-another-apis-authorizer-rejected|run#15|AssertionError|assert got == (
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# API Gateway CloudFormation: a template-set AuthorizerId rolls the stack back, and two authorizer refusal messages diverge

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three net-new root causes in the API Gateway + CloudFormation surface. The open issue 20261127T214652Z-apigateway-cloudformation-5-net-new-causes-api-gateway.md covers api-key/client-certificate/documentation-part causes and does not cover any of these.

Cause 1 of 3: a template that supplies the read-only AuthorizerId of AWS::ApiGateway::Authorizer rolls the whole stack back.
AWS: AuthorizerId is a read-only property of AWS::ApiGateway::Authorizer. A value supplied for a read-only property is ignored; the service mints the id, the resource reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE. Recorded behavior only (CFN resource schemas are not in the Smithy model); the recordings show CREATE_COMPLETE with a service-minted authorizer id.
Emulator: the stack settles at `ROLLBACK_COMPLETE`.
Why: a client whose template carries the authorizer id (hand-written, or round-tripped out of a previous describe) cannot deploy the stack at all, where AWS deploys it and ignores the value.
Fix: the AWS::ApiGateway::Authorizer resource provider's property handling (drop read-only properties before the create call) in the CloudFormation provisioning engine.
Traces: apigateway__cloudformation.deploy-cfn-authorizer-template-authorizer-id-ignored-service-mints-id, apigateway__cloudformation.deploy-cfn-authorizer-template-id-ignored-service-assigns-its-own.

Cause 2 of 3: the Lambda-authorizer explicit-deny body is missing its policy qualifier.
AWS: when a request carries a token the authorizer's returned policy explicitly denies, API Gateway answers HTTP 403 with body `{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}`. The fixed text is that whole sentence; there are no request-derived values in it.
Emulator: HTTP 403 with body `{"Message":"User is not authorized to access this resource with an explicit deny"}` — the trailing ` in an identity-based policy` is missing.
Why: a client that distinguishes an identity-based explicit deny from other 403s by matching the message gets the wrong classification.
Fix: the API Gateway request-authorizer evaluation path's 403 serializer (the deny-response message template).
Traces: apigateway__cloudformation.deploy-cfn-getatt-authorizer-id-gate-rejects-missing-and-denied-tokens.

Cause 3 of 3: binding a method to an authorizer that belongs to a different REST API is refused with the wrong error.
AWS: PutMethod/CreateStack binding an AWS::ApiGateway::Method to an authorizer id owned by another REST API is refused, but not as `BadRequestException: Invalid Authorizer identifier specified` — the recording shows a different code/message for a cross-API authorizer reference.
Emulator: answers `BadRequestException` with message `Invalid Authorizer identifier specified`.
Why: a client that branches on the error code/message for a cross-API authorizer reference (common in multi-API templates) takes the wrong branch.
Fix: the API Gateway authorizer-id validation in the Method handler (resolve the authorizer against the method's own rest-api id and emit the recorded refusal).
Traces: apigateway__cloudformation.deploy-cfn-method-bound-to-another-apis-authorizer-rejected.

## Evidence
Cause 1 — expected stack status CREATE_COMPLETE with a service-minted authorizer id. Actual: `AssertionError: the template setting AuthorizerId ended 'ROLLBACK_COMPLETE'` and `AssertionError: stack imposing an AuthorizerId ended 'ROLLBACK_COMPLETE'`.

Cause 2 — `AssertionError: a ticket the function denies got (403, '{"Message":"User is not authorized to access this resource with an explicit deny"}'), expected (403, '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}')`.

Cause 3 — `AssertionError: binding the method directly to the other API's authorizer answered ('BadRequestException', 'Invalid Authorizer identifier specified')`.

## Steps to Reproduce
1. Replay the checks in trace_ids.
2. Cause 1: CreateStack with an AWS::ApiGateway::Authorizer whose Properties include AuthorizerId; observe ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
3. Cause 2: deploy a REST API with a TOKEN request authorizer whose policy explicitly denies, then call the method with that token; compare the 403 body.
4. Cause 3: deploy two REST APIs, then bind a method of API A to the authorizer id of API B and compare the refusal code/message.
