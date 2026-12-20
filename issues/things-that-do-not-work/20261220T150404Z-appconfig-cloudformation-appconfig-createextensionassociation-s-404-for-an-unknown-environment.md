Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__cloudformation.extension-association-on-unknown-environment-of-stack-application-rejected
Issue-Key: appconfig__cloudformation.extension-association-on-unknown-environment-of-stack-application-rejected|run#20|AssertionError|assert (err.get("Code"), status, msg is not None) == ("ResourceNotFoundException", 404, True), (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b

# AppConfig CreateExtensionAssociation's 404 for an unknown environment says 'Resource with ARN ...' instead of 'Environment with ARN ...' (1 cause)

> _Note: this issue was identified against the code base at commit `0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExtensionAssociation

## Description
One net-new root cause in AppConfig's CreateExtensionAssociation refusal wording.

Cause 1 of 1: the ResourceNotFoundException message does not name the kind of resource the ResourceIdentifier ARN addresses.
AWS: CreateExtensionAssociation given a ResourceIdentifier that is a well-formed AppConfig environment ARN whose application exists but whose environment segment names no environment refuses with HTTP 404, error code ResourceNotFoundException, and the message 'Environment with ARN <resourceIdentifier> could not be found for account <accountId>.' The fixed text is 'Environment with ARN ' ... ' could not be found for account ' ... '.', and the two variable parts are the ResourceIdentifier ARN copied from the request and the 12-digit account id under which the emulator is serving. Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): CreateExtensionAssociation models errors {BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 402}; the message text itself is recorded behavior.
Emulator: returns the right status (404) and the right code (ResourceNotFoundException), but the message 'Resource with ARN <resourceIdentifier> could not be found for account <accountId>.' — the fixed text says the generic 'Resource' where AWS names the addressed resource kind ('Environment').
Why: the ARN in the message is the one the caller already sent, so the only new information in the refusal is which resource kind on that path is missing. A client that creates-if-absent, or a template/automation that keys recovery on the refusal text (create the environment and retry versus create the application and retry), cannot tell a missing environment from any other missing resource and takes the wrong recovery branch; assertions that match AWS's wording fail outright.
Fix: CreateExtensionAssociation's handler/validation path — the not-found refusal must be raised for the resource kind the ResourceIdentifier ARN addresses and formatted with that kind's name, not with a generic 'Resource' prefix. Related open issue 20261217T004948Z-appconfig-nested-resource-404-names-the-parent-application.md covers the same family of AppConfig not-found wording on the path-id operations (GetEnvironment, DeleteEnvironment, ListDeployments and others); it does NOT cover CreateExtensionAssociation or the ARN-addressed form, so this is a separate work item.
Traces: appconfig__cloudformation.extension-association-on-unknown-environment-of-stack-application-rejected.

## Evidence
Check appconfig__cloudformation.extension-association-on-unknown-environment-of-stack-application-rejected, [mismatch].
Positive control in the same run passes: the stack's own extension association on the application's real environment reads back from GetExtensionAssociation with the expected ResourceArn, so the create path works.
The check then calls CreateExtensionAssociation(ExtensionIdentifier='AWS.AppConfig.DeploymentNotificationsToEventBridge', ExtensionVersionNumber=1, ResourceIdentifier='<app arn>/environment/<unknown env id>').
Expected (check line 144): Code 'ResourceNotFoundException', HTTP 404, and Message fullmatching r"Environment with ARN (?P<arn>\\S+) could not be found for account (?P<acct>\\d{12})\\." with arn == the ResourceIdentifier sent and acct == the serving account.
Got: Code 'ResourceNotFoundException', HTTP 404, Message 'Resource with ARN arn:aws:appconfig:us-west-2:000000000000:application/ho65pb1/environment/zz00zz0 could not be found for account 000000000000.' — the status and code agree; the leading fixed text is 'Resource with ARN' where AWS writes 'Environment with ARN'.
The region, account id, generated application id and the environment id in that recorded string are request- and state-derived values filling the template, not literal requirements.

## Steps to Reproduce
1. Create an AppConfig application and one environment under it (the check does this through a CloudFormation stack and reads the ids back from the stack Outputs).
2. Confirm the control: CreateExtensionAssociation against '<application arn>/environment/<real environment id>' succeeds and GetExtensionAssociation reads it back.
3. Call CreateExtensionAssociation(ExtensionIdentifier='AWS.AppConfig.DeploymentNotificationsToEventBridge', ExtensionVersionNumber=1, ResourceIdentifier='<application arn>/environment/<an environment id that does not exist>').
4. Observe HTTP 404 / ResourceNotFoundException with the message beginning 'Resource with ARN ' instead of 'Environment with ARN '.
5. Re-replay appconfig__cloudformation.extension-association-on-unknown-environment-of-stack-application-rejected to confirm.
