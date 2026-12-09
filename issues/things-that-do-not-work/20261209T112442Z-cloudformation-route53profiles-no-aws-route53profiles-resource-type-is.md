Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__route53profiles.deploy-route53profiles-profile-association-vpc-round-trip-priority-update-then-child-delete cloudformation__route53profiles.deploy-route53profiles-profile-round-trip-tag-update-then-stack-delete cloudformation__route53profiles.deploy-route53profiles-resource-association-firewall-rule-group-round-trip-then-child-delete cloudformation__route53profiles.deploy-route53profiles-resource-association-reserved-firewall-priority-rejected
Issue-Key: cloudformation__route53profiles|CreateStack|ValidationError
Issue-Commit: 021658adf3b9949eb490b2615dbf64ac9bc54bb9

# cloudformation__route53profiles: no AWS::Route53Profiles::* resource type is registered — CreateStack refuses every Profile / ProfileAssociation / ProfileResourceAssociation template with "Unrecognized resource types"

> _Note: this issue was identified against the code base at commit `021658adf3b9949eb490b2615dbf64ac9bc54bb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry has no AWS::Route53Profiles::* types, so template validation rejects every stack that declares a Route 53 Profile or either of its association resources, and no Route53Profiles resource can ever be provisioned from a template. All four of this service pairing's deploy checks die on the very first call (CreateStack) and nothing downstream of the stack is exercised.

AWS: CreateStack accepts a template whose Resources declare the public, CloudFormation-registered types AWS::Route53Profiles::Profile (Properties: Name, Tags; Ref -> profile id; GetAtt Id/Arn/Name), AWS::Route53Profiles::ProfileAssociation (Properties: Name, ProfileId, ResourceId, Priority, Tags; Ref -> profile-association id; GetAtt Id) and AWS::Route53Profiles::ProfileResourceAssociation (Properties: Name, ProfileId, ResourceArn, ResourceProperties; Ref -> resource-association id; GetAtt Id/ResourceType, e.g. "FIREWALL_RULE_GROUP"). AWS answers 200 with the new StackId and provisions the resources by calling the route53profiles control plane (CreateProfile / AssociateProfile / AssociateResourceToProfile), so the stack reaches CREATE_COMPLETE, Priority and ResourceProperties are updatable in place without replacement, dropping only the child association disassociates it while the Profile still answers, and DeleteStack reaps the Profile. Smithy: CreateStack (com-amazonaws-cloudformation-cloudformation) models only AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException; the "Template format error: ..." refusal is the query-protocol common ValidationError (HTTP 400, Code ValidationError) AWS raises only for a template it genuinely cannot parse or whose types it does not know. Route53Profiles itself IS stood up in this emulator (route53profiles scores 20/20), so only the CloudFormation-side type registration is missing.

Emulator: CreateStack answers HTTP 400 with Code "ValidationError" and message "Template format error: Unrecognized resource types: [<comma-separated list of the template's unknown types, in template order>]" — observed as "[AWS::Route53Profiles::Profile]", "[AWS::Route53Profiles::Profile, AWS::Route53Profiles::ProfileAssociation]" and "[AWS::Route53Profiles::Profile, AWS::Route53Profiles::ProfileResourceAssociation]". The fixed text is "Template format error: Unrecognized resource types: [" ... "]"; the bracketed list is the variable part, taken from the request's own template. No stack is created, so no StackId is returned and none of the lifecycle behavior (priority/ResourceProperties in-place update, child-only delete, stack delete reaping the Profile, the reserved-DNS-Firewall-priority rejection surfacing as a CREATE_FAILED resource event) can be observed at all.

Why: a client that provisions Route 53 Profiles declaratively — any CloudFormation/CDK/SAM template, including the common "VPC + Profile + ProfileAssociation" and "FirewallRuleGroup + Profile + ProfileResourceAssociation" shapes — cannot deploy against the emulator. The failure is a template-format ValidationError, which a client reads as "my template is malformed" rather than "this emulator lacks the type", so it is indistinguishable from a real authoring bug and sends users debugging their own templates. Infrastructure-as-code coverage of Route53Profiles is zero even though the service's own API works.

Fix: CloudFormation's resource-type registry / template validation plus the provisioning handlers for the three types. Register AWS::Route53Profiles::Profile, AWS::Route53Profiles::ProfileAssociation and AWS::Route53Profiles::ProfileResourceAssociation with their property schemas, Ref/GetAtt resolution, create/update(no-replacement for Priority and ResourceProperties)/delete lifecycles backed by the existing route53profiles state, and map a route53profiles refusal (e.g. a reserved DNS Firewall priority) onto a CREATE_FAILED resource event with the service's error as the reason.

Traces: the four cloudformation__route53profiles deploy checks listed in trace_ids, each failing at its first CreateStack.

## Evidence
Expected (AWS): CreateStack -> HTTP 200, CreateStackResult with a StackId; the stack then settles CREATE_COMPLETE with the Route53Profiles resources provisioned and readable through GetProfile / GetProfileAssociation / GetProfileResourceAssociation.

Actual (emulator), from the replay of all four checks:
  botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Route53Profiles::Profile]
  ... Unrecognized resource types: [AWS::Route53Profiles::Profile, AWS::Route53Profiles::ProfileAssociation]
  ... Unrecognized resource types: [AWS::Route53Profiles::Profile, AWS::Route53Profiles::ProfileResourceAssociation]  (twice)

The templates the checks submit declare exactly:
  "DnsProfile": {"Type": "AWS::Route53Profiles::Profile", "Properties": {"Name": <name>}}
  "VpcLink": {"Type": "AWS::Route53Profiles::ProfileAssociation", "Properties": {"Name": <name>, "ProfileId": {"Ref": "DnsProfile"}, "ResourceId": {"Ref": "Network"}, "Priority": <int>, "Tags": [...]}}
  "GroupLink": {"Type": "AWS::Route53Profiles::ProfileResourceAssociation", "Properties": {"Name": <name>, "ProfileId": {"Ref": "DnsProfile"}, "ResourceArn": {"Fn::GetAtt": ["BlockList", "Arn"]}, "ResourceProperties": "{\"priority\": <int>}"}}
with Outputs taking Ref of each resource and Fn::GetAtt ["VpcLink", "Id"] / ["GroupLink", "ResourceType"] (expected "FIREWALL_RULE_GROUP"). Sibling types used in the same templates (AWS::EC2::VPC, AWS::Route53Resolver::FirewallRuleGroup) are NOT reported unrecognized — only the AWS::Route53Profiles::* ones are. Route53Profiles' own API passes 20/20 behavioral checks, so the gap is confined to CloudFormation's type registry.

## Steps to Reproduce
1. Boot the emulator.
2. Submit a minimal template to CloudFormation:
   aws cloudformation create-stack --stack-name r53p-min --template-body '{"AWSTemplateFormatVersion":"2010-09-09","Resources":{"DnsProfile":{"Type":"AWS::Route53Profiles::Profile","Properties":{"Name":"p1"}}},"Outputs":{"ProfileRef":{"Value":{"Ref":"DnsProfile"}}}}'
3. Observe HTTP 400 ValidationError "Template format error: Unrecognized resource types: [AWS::Route53Profiles::Profile]" instead of 200 with a StackId.
4. Repeat adding an AWS::EC2::VPC plus an AWS::Route53Profiles::ProfileAssociation (Name/ProfileId/ResourceId/Priority/Tags), and an AWS::Route53Resolver::FirewallRuleGroup plus an AWS::Route53Profiles::ProfileResourceAssociation (Name/ProfileId/ResourceArn/ResourceProperties): the message lists both Route53Profiles types and omits the EC2 / Route53Resolver ones.
5. Confirm the underlying service works: CreateProfile / AssociateProfile / AssociateResourceToProfile over the route53profiles API succeed, so only the CloudFormation registration is missing.
