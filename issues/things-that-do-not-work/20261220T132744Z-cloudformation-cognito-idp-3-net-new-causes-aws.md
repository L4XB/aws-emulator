Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cognito-idp.deploy-user-pool-replica-in-home-region-rejected cloudformation__cognito-idp.deploy-user-pool-replica-round-trip-then-stack-delete cloudformation__cognito-idp.deploy-terms-declared-terms-id-not-honoured cloudformation__cognito-idp.cfn-log-delivery-configuration-user-auth-events-rejected-without-plus-tier
Issue-Key: cloudformation__cognito-idp|CreateStack|ValidationError
Issue-Key: cloudformation__cognito-idp.deploy-terms-declared-terms-id-not-honoured|run#7|AssertionError|assert stack["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation__cognito-idp.cfn-log-delivery-configuration-user-auth-events-rejected-without-plus-tier|run#20|AssertionError|assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: a581af116b07bad1fb358ac3bab13ec6f20042ed

# cloudformation__cognito-idp: 3 net-new causes — AWS::Cognito::UserPoolReplica is an unrecognized resource type, a declared read-only Terms TermsId rolls the stack back, and the ESSENTIALS log-streaming refusal is classified InvalidRequest

> _Note: this issue was identified against the code base at commit `a581af116b07bad1fb358ac3bab13ec6f20042ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three independent root causes in the CloudFormation emulator's Cognito resource coverage. Each must be closed before this issue is resubmitted.

Cause 1 of 3: the resource type AWS::Cognito::UserPoolReplica is not registered, so CreateStack refuses the template outright.
Failing checks: cloudformation__cognito-idp.deploy-user-pool-replica-in-home-region-rejected, cloudformation__cognito-idp.deploy-user-pool-replica-round-trip-then-stack-delete.
AWS: CreateStack accepts a template whose Resources include an AWS::Cognito::UserPoolReplica, validates it in the resource handler, and provisions it; the handler is where a replica declared in the pool's own home Region is refused, and where a valid replica round-trips and is removed on stack delete. Recorded behavior only — CloudFormation resource-type registration is not described by any Smithy model; the recordings show CreateStack returning a StackId for both templates and the outcome being decided by stack events, not by the CreateStack call.
Emulator: CreateStack is refused at template validation with HTTP 400 ValidationError and the message "Template format error: Unrecognized resource types: [AWS::Cognito::UserPoolReplica]". Fixed text: "Template format error: Unrecognized resource types: [" ... "]"; the variable part is the list of type names taken from the request's template. Because the call never returns a StackId, neither the home-Region refusal nor the replica round-trip/delete behaviour is reachable at all.
Why: a client deploying any template that manages user-pool replicas cannot create the stack; the error it gets names a template defect rather than the provisioning outcome, so it has no way to distinguish an unsupported type from a malformed template.
Fix: register AWS::Cognito::UserPoolReplica in the CloudFormation emulator's resource-type registry and add its create/read/delete handler (which must itself refuse a replica in the pool's home Region and support delete on stack delete).

Cause 2 of 3: the AWS::Cognito::Terms handler rejects a template that declares the read-only TermsId instead of ignoring the declared value.
Failing check: cloudformation__cognito-idp.deploy-terms-declared-terms-id-not-honoured.
AWS: TermsId is a read-only attribute of AWS::Cognito::Terms. A template that nevertheless declares it deploys: the handler ignores the declared value, Cognito mints its own version-4 UUID, the stack reaches CREATE_COMPLETE, Fn::GetAtt [Doc, TermsId] answers the minted id (never the declared one), DescribeTerms/ListTerms serve that minted id, and DescribeTerms of the declared id is refused ResourceNotFoundException "Terms does not exist.". Recorded behavior only for the handler contract; the Cognito model's DescribeTerms carries ResourceNotFoundException.
Emulator: the Doc resource goes CREATE_FAILED with ResourceStatusReason 'Resource handler returned message: "this emulator does not apply the TermsId property of AWS::Cognito::Terms" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' and the stack ends ROLLBACK_COMPLETE. The emulator-authored sentence "this emulator does not apply the TermsId property of AWS::Cognito::Terms" is not text AWS ever emits.
Why: an otherwise valid template is undeployable, and the failure reason tells the operator the template is invalid when AWS deploys it unchanged.
Fix: the AWS::Cognito::Terms resource handler — treat TermsId as read-only (drop it from the create input, surface the minted id as the GetAtt attribute) rather than refusing the request. The open issue 20261127T225047Z-cloudformation-cognito-idp-7-net-new-causes-declared.md reports declared read-only properties rolling stacks back on other Cognito resources; it does not carry this check's replay key and does not cover AWS::Cognito::Terms.

Cause 3 of 3: the ESSENTIALS-tier log-streaming refusal is surfaced with HandlerErrorCode InvalidRequest instead of GeneralServiceException.
Failing check: cloudformation__cognito-idp.cfn-log-delivery-configuration-user-auth-events-rejected-without-plus-tier.
AWS: when an AWS::Cognito::LogDeliveryConfiguration declaring a userAuthEvents log stream is created against a pool that is not on the PLUS tier, the Cognito service refuses SetLogDeliveryConfiguration and the CloudFormation resource handler reports the service's own exception as HandlerErrorCode GeneralServiceException. The CREATE_FAILED reason is 'Resource handler returned message: "The following feature is not available for the <tier> pricing tier configured: <feature> (Service: CognitoIdentityProvider, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: GeneralServiceException)'. Fixed text: "The following feature is not available for the", "pricing tier configured:", "(Service: CognitoIdentityProvider, Status Code: 400, Request ID:", "(SDK Attempt Count:", and the HandlerErrorCode wrapper; variable parts: the pool's configured tier (ESSENTIALS here), the feature name (Log Streaming), and the per-run request id, attempt count and request token.
Emulator: the message text matches exactly, but the handler stamps HandlerErrorCode: InvalidRequest.
Why: CloudFormation and Cloud Control clients key retry and fault attribution off HandlerErrorCode, not off the message. GeneralServiceException attributes the failure to the downstream service; InvalidRequest attributes it to the caller's template, so automation reports the wrong fault class and will not retry a tier change.
Fix: the AWS::Cognito::LogDeliveryConfiguration handler's error mapping — a refusal that came back from the Cognito API must be classified GeneralServiceException, not InvalidRequest.

## Evidence
Cause 1 — checks deploy-user-pool-replica-in-home-region-rejected and deploy-user-pool-replica-round-trip-then-stack-delete:
  botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Cognito::UserPoolReplica]
  Expected (AWS): CreateStack returns a StackId; the replica outcome is decided in stack events.

Cause 2 — check deploy-terms-declared-terms-id-not-honoured, line 97:
  assert stack["StackStatus"] == "CREATE_COMPLETE"
  AssertionError: the template declaring TermsId ended 'ROLLBACK_COMPLETE': [('Doc', 'CREATE_FAILED', 'Resource handler returned message: "this emulator does not apply the TermsId property of AWS::Cognito::Terms" (RequestToken: b4852462-596f-7326-9d7a-384e4cbf4081, HandlerErrorCode: InvalidRequest)')]
  Expected (AWS): CREATE_COMPLETE; Fn::GetAtt TermsId a v4 UUID != the declared value; DescribeTerms(declared) -> ResourceNotFoundException "Terms does not exist."

Cause 3 — check cfn-log-delivery-configuration-user-auth-events-rejected-without-plus-tier, line 221:
  AssertionError: handler reason ('The following feature is not available for the ESSENTIALS pricing tier configured: Log Streaming (Service: CognitoIdentityProvider, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest'), expected (<same message>, 'GeneralServiceException')
  Expected HandlerErrorCode: GeneralServiceException. Actual: InvalidRequest. Message text matches.

## Steps to Reproduce
Cause 1: CreateStack with a template containing a resource of Type AWS::Cognito::UserPoolReplica (UserPoolId Ref of an AWS::Cognito::UserPool). Observe CreateStack is refused ValidationError "Template format error: Unrecognized resource types: [AWS::Cognito::UserPoolReplica]" instead of returning a StackId.

Cause 2: CreateStack with AWS::Cognito::UserPool + AWS::Cognito::UserPoolClient + AWS::Cognito::Terms whose Properties include TermsId: <any uuid4>, TermsName, TermsSource: LINK, Enforcement: NONE, Links. Poll DescribeStacks: the stack reaches ROLLBACK_COMPLETE with the Doc resource CREATE_FAILED / HandlerErrorCode InvalidRequest instead of CREATE_COMPLETE.

Cause 3: CreateStack with an AWS::Cognito::UserPool on a non-PLUS tier plus an AWS::Cognito::LogDeliveryConfiguration declaring a userAuthEvents log stream. Read DescribeStackEvents for the CREATE_FAILED row and parse its ResourceStatusReason: the HandlerErrorCode is InvalidRequest where AWS reports GeneralServiceException.
