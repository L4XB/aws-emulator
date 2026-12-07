Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__connectcases.deploy-cfn-cases-domain-name-conflict-rolls-back-stack
Issue-Key: cloudformation__connectcases.deploy-cfn-cases-domain-name-conflict-rolls-back-stack|run#14|AssertionError|assert got_reason == _CONFLICT, (
Issue-Commit: 416227b247223a884a35613073be6f81f1f65271

# cloudformation__connectcases: a Cases resource refused by ConnectCases is reported with the wrong HandlerErrorCode and without the SDK diagnostic the reason carries

> _Note: this issue was identified against the code base at commit `416227b247223a884a35613073be6f81f1f65271`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes (2 of 2) in this service pairing. Both show up on the ResourceStatusReason CloudFormation records for an AWS::Cases::Domain whose declared Name the account already holds: the stack does roll back (ROLLBACK_COMPLETE is reached, and the pre-existing domain survives untouched), but the reason the Domain's CREATE_FAILED event carries diverges from AWS in two independent ways, each owned by a different component.

Cause 1 of 2 — the handler error class for a ConnectCases conflict is ResourceConflict where AWS reports AlreadyExists.
Failing check: cloudformation__connectcases.deploy-cfn-cases-domain-name-conflict-rolls-back-stack.
AWS: a Cases domain name is per-account unique, and Amazon Connect Cases refuses a second CreateDomain under a name the account holds with its modelled ConflictException. Smithy (com-amazonaws-connectcases-amazonconnectcases): CreateDomain input name @required @length(1..100) @pattern ^.*[\S]$; modelled errors AccessDeniedException(403), ConflictException(409), InternalServerException(500), ServiceQuotaExceededException(402), ThrottlingException(429), ValidationException(400). CloudFormation reports that refusal on the resource's CREATE_FAILED event in the one provider envelope, 'Resource handler returned message: "<the service's sentence>" (RequestToken: <token>, HandlerErrorCode: <class>)', and the class for a create refused because the identity is already taken is AlreadyExists (recorded behavior; it is the same class this emulator already records for a duplicate AWS::EC2::LaunchTemplate name and a second AWS::EFS::MountTarget in one AZ — see the comments in services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioning/sdk_diagnostics.rs).
Emulator: the reason is classed HandlerErrorCode: ResourceConflict. The generic code-to-class table maps any error code containing 'Conflict' to ResourceConflict (HANDLER_ERROR_CLASSES in sdk_diagnostics.rs), and the Cases provider supplies no class of its own, so ConnectCases' ConflictException — which for a create is specifically a name already in use — lands in the conflict class instead of the already-exists class.
Why: a client that branches on HandlerErrorCode (a CDK/CloudFormation consumer, a deployment pipeline that retries or renames on AlreadyExists, a Hook or drift report that groups resource failures by class) sees ResourceConflict for a name collision and takes the wrong branch — ResourceConflict reads as a transient 'resource busy / in use / wrong state' condition that clears on its own, so the deploy is retried unchanged instead of the name being changed.
Fix: the per-type provisioner for the AWS::Cases::* family must state its owning service's conflict mapping — Provisioner::handler_error_class for the Cases resources (services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/cases_resources.rs), reporting ConnectCases' ConflictException on a CREATE under HANDLER_ERROR_ALREADY_EXISTS rather than falling through to the generic 'Conflict' substring arm.
Traces: cloudformation__connectcases.deploy-cfn-cases-domain-name-conflict-rolls-back-stack.

Cause 2 of 2 — no SDK diagnostic is appended to a ConnectCases refusal, so the quoted message stops at the service's sentence.
Failing check: cloudformation__connectcases.deploy-cfn-cases-domain-name-conflict-rolls-back-stack.
AWS: the resource provider calls the owning service through that service's AWS SDK, so the message CloudFormation quotes is the SDK exception message: the service's own sentence followed by the SDK's diagnostic of the refused call. For Amazon Connect Cases that is the attempt-counting shape, '<the service's sentence> (Service: ConnectCases, Status Code: <status>, Request ID: <id>) (SDK Attempt Count: <n>)' — fixed text '(Service: ConnectCases, Status Code: ', ', Request ID: ', ') (SDK Attempt Count: ', ')'; variable parts are the SDK client name for the service (ConnectCases), the HTTP status of the refusal (409 for ConflictException, per the Smithy model above), the request id of that call and the SDK's attempt count. Recorded behavior for the shape and the client name; the status comes from the modelled error.
Emulator: the quoted message is only the service's sentence — the whole parenthesised diagnostic is absent. ConnectCases has no row in SDK_SERVICE_NAMES (services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioning/sdk_diagnostics.rs), and that table documents that a service with no entry has its message reported exactly as it worded it, with no diagnostic invented — so every AWS::Cases::* refusal, not just this one, loses the diagnostic.
Why: the diagnostic is the only place the reason states the HTTP status and the request id of the refused call, so a client or operator reading DescribeStackEvents cannot tell a 409 from a 400 or correlate the failure with a service-side request id; log scrapers and tests that match the documented reason format fail to parse the reason at all.
Fix: add the ConnectCases row to the SDK service-name/diagnostic-shape table in services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioning/sdk_diagnostics.rs (SDK client name 'ConnectCases', attempt-counting shape), so every AWS::Cases::* provider refusal is quoted with the diagnostic the SDK would have carried.
Traces: cloudformation__connectcases.deploy-cfn-cases-domain-name-conflict-rolls-back-stack.

Note: the other open issue under this heading, 20261109T151837Z-cloudformation-connectcases-no-aws-cases-resource-type-is.md, is about AWS::Cases::Field/CaseRule/Layout not being registered at all, and does not cover either cause here — AWS::Cases::Domain is now registered and provisioned, and the divergence is in how its refusal is reported.

## Evidence
Check cloudformation__connectcases.deploy-cfn-cases-domain-name-conflict-rolls-back-stack.

Setup: cc.create_domain(name=<unique>) succeeds; a CloudFormation stack is then created from a template whose single resource is Domain: {Type: AWS::Cases::Domain, Properties: {Name: !Ref DomainName}} with DomainName set to that same, already-used name.

Expected (AWS): the stack reaches ROLLBACK_COMPLETE and the Domain's CREATE_FAILED event carries
  Resource handler returned message: "Domain name already exists for account: <account> (Service: ConnectCases, Status Code: 409, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: AlreadyExists)
i.e. masked reason message == 'Domain name already exists for account: <account> (Service: ConnectCases, Status Code: 409, Request ID: <id>) (SDK Attempt Count: <n>)' and HandlerErrorCode == 'AlreadyExists'. Fixed text: 'Domain name already exists for account: ' plus the SDK diagnostic '(Service: ConnectCases, Status Code: 409, Request ID: <id>) (SDK Attempt Count: <n>)'; variable parts: the account id (from the caller's identity), the request id and the attempt count (per-run values, not requirements).

Actual (emulator): AssertionError: expected the Domain CREATE_FAILED reason ('Domain name already exists for account: <account> (Service: ConnectCases, Status Code: 409, Request ID: <id>) (SDK Attempt Count: <n>)', 'AlreadyExists'), got ('Domain name already exists for account: <account>', 'ResourceConflict').

So the service's own sentence is right; what diverges is (1) HandlerErrorCode 'ResourceConflict' instead of 'AlreadyExists' and (2) the missing SDK diagnostic suffix. Everything the check asserts after the reason (the original domain still Active under its name, exactly one domain with that name, the control stack with a distinct name reaching CREATE_COMPLETE) was never reached.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. cc = client('connectcases'); name = '<unique>'; cc.create_domain(name=name).
3. cfn = client('cloudformation'); cfn.create_stack(StackName='<unique>', TemplateBody="""
   AWSTemplateFormatVersion: '2010-09-09'
   Parameters: {DomainName: {Type: String}}
   Resources:
     Domain: {Type: AWS::Cases::Domain, Properties: {Name: !Ref DomainName}}
   Outputs: {DomainId: {Value: !GetAtt Domain.DomainId}}
   """, Parameters=[{'ParameterKey': 'DomainName', 'ParameterValue': name}]).
4. Poll DescribeStacks until ROLLBACK_COMPLETE, then read DescribeStackEvents and take the ResourceStatusReason of the single CREATE_FAILED row for LogicalResourceId 'Domain'.
5. Observe HandlerErrorCode: ResourceConflict and a quoted message ending at 'Domain name already exists for account: <account>', instead of HandlerErrorCode: AlreadyExists and a quoted message ending '... (Service: ConnectCases, Status Code: 409, Request ID: <id>) (SDK Attempt Count: <n>)'.
6. Re-replay check cloudformation__connectcases.deploy-cfn-cases-domain-name-conflict-rolls-back-stack to confirm the fix.
