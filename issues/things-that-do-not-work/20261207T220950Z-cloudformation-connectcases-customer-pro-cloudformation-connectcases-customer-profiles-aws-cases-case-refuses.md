Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__connectcases.deploy-cfn-cases-template-case-relateditem-against-live-customer-profile
Issue-Key: cloudformation__connectcases.deploy-cfn-cases-template-case-relateditem-against-live-customer-profile|_deploy_cfn#24|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Commit: 416227b247223a884a35613073be6f81f1f65271

# cloudformation__connectcases__customer-profiles: AWS::Cases::Case refuses its Title and CustomerId properties, so every stack declaring a case CREATE_FAILEDs and rolls back

> _Note: this issue was identified against the code base at commit `416227b247223a884a35613073be6f81f1f65271`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause (1 of 1) in this service pairing.

Cause 1 of 1: the AWS::Cases::Case resource provider carries only the properties that are literally CreateCase's own members, so a declaration that states the case's Title and CustomerId — the properties the type publishes for a case's title and its customer — fails the resource, and the whole stack rolls back.

AWS: a template may declare Case: {Type: AWS::Cases::Case, Properties: {DomainId, TemplateId, Title, CustomerId}} and CloudFormation creates the case from the template in the named Cases domain, reaching CREATE_COMPLETE. Ref of the resource is the case's ARN (arn:<partition>:cases:<region>:<account>:domain/<domainId>/case/<caseId>) and GetAtt CaseId is the case id; the case is then readable through Amazon Connect Cases' own GetCase with fields [{id: title}, {id: customer_id}] reporting stringValue == the declared Title and the declared CustomerId (a Customer Profiles profile ARN), and templateId == the sibling template's id. The type's Title and CustomerId properties are the declarative spelling of the two field values CreateCase takes in its fields list — Smithy (com-amazonaws-connectcases-amazonconnectcases): CreateCase input domainId @httpLabel @required, templateId @required, fields @required (FieldValueList), performedBy, tags, clientToken @idempotencyToken; errors AccessDeniedException(403), ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400). That the resource type publishes Title and CustomerId beside Fields is recorded behavior only — the Smithy model describes the API, not the CloudFormation resource schema — and the recording shows AWS accepting the declaration and the case carrying those two field values.

Emulator: the Case resource goes CREATE_FAILED and CloudFormation rolls the stack back, so the stack ends ROLLBACK_COMPLETE with the decisive event rows [('Template','CREATE_COMPLETE'), ('Case','CREATE_FAILED'), ('Case','DELETE_COMPLETE'), ('Template','DELETE_COMPLETE'), (<stack name>,'ROLLBACK_COMPLETE')]. The sibling AWS::Cases::Template in the same template succeeds, so the family is registered and provisioned — it is this one type's property set that is short. Hypothesis (from the code, not from the replay output, which does not surface the resource's ResourceStatusReason): services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/cases_resources.rs declares CASE_MAPPED_PROPERTIES = [DomainId, Fields, PerformedBy, Tags, TemplateId] and refuses any declared property outside that set rather than dropping it (refuse_unmapped_properties), so Title and CustomerId are refused and the create never reaches CreateCase.

Why: no client can deploy a Cases case as infrastructure-as-code against the emulator. Because CloudFormation's documented OnFailure default is ROLLBACK, the failure takes the whole stack down with it, so everything declared beside the case — here the Cases template and the related comment item, and in general anything wired to the case by Ref/GetAtt — is deleted too, and the failure is reported as the customer's template being wrong (an unsupported property) rather than as missing emulator coverage.

Fix: the AWS::Cases::Case arm of the CloudFormation crate's per-type provisioner (services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/cases_resources.rs) must accept the type's Title and CustomerId properties and carry them into CreateCase's required fields list as the field values {id: 'title', value: {stringValue: <Title>}} and {id: 'customer_id', value: {stringValue: <CustomerId>}}, merged with any Fields the declaration also states; the same two properties must be readable back for drift and for the declared-field read GetCase is asked with.

Traces: cloudformation__connectcases.deploy-cfn-cases-template-case-relateditem-against-live-customer-profile.

## Evidence
Check cloudformation__connectcases.deploy-cfn-cases-template-case-relateditem-against-live-customer-profile (listed under service heading cloudformation__connectcases__customer-profiles).

Stack A (AWS::Cases::Domain + AWS::CustomerProfiles::Domain) deploys to CREATE_COMPLETE and every read-back passes; a Customer Profiles profile is created and its ARN is passed as the CustomerArn parameter. Stack B then declares:
  Template:    {Type: AWS::Cases::Template,    Properties: {DomainId, Name, Status: Active}}
  Case:        {Type: AWS::Cases::Case,        Properties: {DomainId, TemplateId: !GetAtt Template.TemplateId, Title: !Ref CaseTitle, CustomerId: !Ref CustomerArn}}
  RelatedItem: {Type: AWS::Cases::RelatedItem, Properties: {DomainId, CaseId: !GetAtt Case.CaseId, Type: Comment, Content: {Comment: {Body, ContentType: Text/Plain}}}}

Expected (AWS): stack B reaches CREATE_COMPLETE with Outputs TemplateId/TemplateRef/CaseId/CaseRef/RelatedItemId/RelatedItemRef; GetCase(fields=[{id:'title'},{id:'customer_id'}]) reports the declared Title and the profile ARN, and templateId is the sibling template's id.

Actual (emulator): AssertionError: expected stack arn:aws:cloudformation:<region>:<account>:stack/<name>/<uuid> CREATE_COMPLETE, got 'ROLLBACK_COMPLETE': [('Template', 'CREATE_COMPLETE'), ('Case', 'CREATE_FAILED'), ('Case', 'DELETE_COMPLETE'), ('Template', 'DELETE_COMPLETE'), ('<stack name>', 'ROLLBACK_COMPLETE')].

The Case is the only declared resource that fails; the Template beside it, declared against the same domain in the same stack, reaches CREATE_COMPLETE. Everything the check asserts after stack B's deployment (ListTemplates/GetTemplate read-backs, the case ARN as Ref, the case's title and customer_id field values, the related item's comment content, the deletion tombstones) was never reached. The stack id, name and uuid above are this run's values, not requirements.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. cfn = client('cloudformation'); deploy a stack declaring CasesDomain: {Type: AWS::Cases::Domain, Properties: {Name: <unique>}} and ProfilesDomain: {Type: AWS::CustomerProfiles::Domain, Properties: {DomainName: <unique>, DefaultExpirationDays: 30}}; wait for CREATE_COMPLETE and take !GetAtt CasesDomain.DomainId.
3. cp = client('customer-profiles'); profile_id = cp.create_profile(DomainName=<profiles domain>, FirstName='Sim2real')['ProfileId']; customer_arn = 'arn:<partition>:profile:<region>:<account>:domains/<profiles domain>/profiles/' + profile_id.
4. Deploy a second stack declaring
     Template: {Type: AWS::Cases::Template, Properties: {DomainId: <cases domain id>, Name: <unique>, Status: Active}}
     Case:     {Type: AWS::Cases::Case, Properties: {DomainId: <cases domain id>, TemplateId: !GetAtt Template.TemplateId, Title: <unique>, CustomerId: <customer_arn>}}
5. Poll DescribeStacks: the stack settles ROLLBACK_COMPLETE instead of CREATE_COMPLETE, and DescribeStackEvents shows Case CREATE_FAILED while Template reached CREATE_COMPLETE.
6. Re-replay check cloudformation__connectcases.deploy-cfn-cases-template-case-relateditem-against-live-customer-profile to confirm the fix.
