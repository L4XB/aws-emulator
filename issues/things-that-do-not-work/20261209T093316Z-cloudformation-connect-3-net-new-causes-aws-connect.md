Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__connect.deploy-connect-metric-formula-with-undeclared-alias-rejected-beside-a-working-twin cloudformation__connect.deploy-connect-metric-round-trip-update-then-child-and-stack-delete cloudformation__connect.deploy-connect-metric-status-change-replaces-the-metric-under-a-new-id cloudformation__connect.deploy-connect-prompt-from-missing-s3-object-rejected-beside-a-working-twin cloudformation__connect.deploy-connect-security-key-pem-with-trailing-newline-rejected cloudformation__connect.deploy-connect-vocabulary-on-unknown-instance-rejected-beside-a-working-twin cloudformation__connect.deploy-connect-quick-connect-phone-number-round-trip-update-and-delete cloudformation__connect.deploy-connect-task-template-name-field-not-required-rejected
Issue-Key: cloudformation__connect.deploy-connect-metric-formula-with-undeclared-alias-rejected-beside-a-working-twin|_instance_outputs#9|AssertionError|assert _UUID.fullmatch(instance_id), f"instance id output is not a UUID ({len(instance_id)} chars)"
Issue-Key: cloudformation__connect.deploy-connect-metric-round-trip-update-then-child-and-stack-delete|_instance_outputs#8|AssertionError|assert _UUID.fullmatch(instance_id), f"instance id output is not a UUID ({len(instance_id)} chars)"
Issue-Key: cloudformation__connect.deploy-connect-metric-status-change-replaces-the-metric-under-a-new-id|_instance_outputs#9|AssertionError|assert _UUID.fullmatch(instance_id), f"instance id output is not a UUID ({len(instance_id)} chars)"
Issue-Key: cloudformation__connect.deploy-connect-prompt-from-missing-s3-object-rejected-beside-a-working-twin|run#18|AssertionError|assert re.fullmatch(arn_shape, instance_arn), (
Issue-Key: cloudformation__connect.deploy-connect-security-key-pem-with-trailing-newline-rejected|run#7|AssertionError|assert re.fullmatch(
Issue-Key: cloudformation__connect.deploy-connect-vocabulary-on-unknown-instance-rejected-beside-a-working-twin|run#9|AssertionError|assert _UUID.fullmatch(instance_id), f"GetAtt Id is not a UUID ({len(instance_id)} chars)"
Issue-Key: cloudformation__connect.deploy-connect-quick-connect-phone-number-round-trip-update-and-delete|stack_outputs#11|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__connect|UpdateStack|ValidationError
Issue-Commit: 7b478f4d2891f127360fddff18179a35c4b626d8

# cloudformation__connect: 3 net-new causes — AWS::Connect::Instance GetAtt Id/Arn carry the CloudFormation-generated physical id instead of the instance's UUID, a stack Output is returned with no OutputValue, and AWS::Connect::TaskTemplate is an unregistered resource type

> _Note: this issue was identified against the code base at commit `7b478f4d2891f127360fddff18179a35c4b626d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Three distinct root causes in the CloudFormation emulator's Amazon Connect resource coverage, found by replaying the cloudformation__connect deploy checks. None of the eight checks below is marked ALREADY FILED or OWNED by the suite report. Related but NOT covering: 20261109T151851Z-cloudformation-connect-2-net-new-causes-five-aws.md (its cause 1 lists five other AWS::Connect::* types — not TaskTemplate; its cause 2 is that the instance never appears in Connect's ListInstances, not the shape of the Id/Arn attributes the stack publishes) and 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md (same shape of defect for a different resource type).

Cause 1 of 3: Fn::GetAtt on AWS::Connect::Instance answers the CloudFormation-generated physical resource name for "Id", and an ARN built from that name for "Arn".
AWS: recorded behavior only for the CloudFormation registry (resource types are not described by a Smithy model). CloudFormation provisions AWS::Connect::Instance through Connect's CreateInstance (Smithy: Connect CreateInstance -> PUT /instance, output members Id and Arn; DescribeInstance -> GET /instance/{InstanceId} with ResourceNotFoundException 404). A Connect instance id is a 36-character lowercase UUID, and its ARN is arn:<partition>:connect:<region>:<account-id>:instance/<that UUID>. So Fn::GetAtt ["<logical id>", "Id"] must resolve to the UUID the Connect API issued for that instance, and Fn::GetAtt ["<logical id>", "Arn"] to arn:aws<partition-suffix>:connect:<region>:<account>:instance/<same UUID> — the last ARN segment is the same UUID, which is why every one of these checks derives the instance id from the ARN or compares the two.
Emulator: the handler mints a CloudFormation-style physical name of the form <stack-name>-<logical-id>-<random suffix> and publishes it as both the Id attribute and the resource component of the Arn attribute. Replay shows GetAtt Arn = 'arn:aws:connect:us-west-2:000000000000:instance/sim2real-cfncx-center-4a44f726f214-Center-692F57608180' where the required shape is arn:aws[a-z-]*:connect:<region>:<account>:instance/<UUID>; and GetAtt Id values of 56, 60 and 61 characters that are not UUIDs (the stack name, logical id and suffix are per-run values; the requirement is the UUID shape, not those strings). The partition, region and account segments of the ARN are correct — only the resource id is wrong.
Why: every client that deploys a Connect instance by CloudFormation and then drives the instance through the Connect API is broken: the Id it reads from the stack is not an instance id, so DescribeInstance/CreateVocabulary/CreatePrompt/CreateSecurityKey/metric calls made with it name no instance, and any ARN the client builds or parses (child resource ARNs are arn:...:instance/<uuid>/<child-type>/<child-id>) is malformed.
Emulator Fix: the AWS::Connect::Instance resource handler in the CloudFormation service crate — it must take the Id/Arn attribute values (and the physical resource id) from the Connect CreateInstance result instead of synthesizing a CloudFormation name, and the GetAtt attribute resolver for that type must return them.
Traces: cloudformation__connect.deploy-connect-metric-formula-with-undeclared-alias-rejected-beside-a-working-twin, cloudformation__connect.deploy-connect-metric-round-trip-update-then-child-and-stack-delete, cloudformation__connect.deploy-connect-metric-status-change-replaces-the-metric-under-a-new-id, cloudformation__connect.deploy-connect-prompt-from-missing-s3-object-rejected-beside-a-working-twin, cloudformation__connect.deploy-connect-security-key-pem-with-trailing-newline-rejected, cloudformation__connect.deploy-connect-vocabulary-on-unknown-instance-rejected-beside-a-working-twin.

Cause 2 of 3: DescribeStacks returns a stack Output entry that has an OutputKey but no OutputValue at all.
AWS: Smithy: cloudformation DescribeStacks -> Stacks[].Outputs[] of shape Output with members OutputKey, OutputValue, Description, ExportName. Every Output of a stack that reached CREATE_COMPLETE carries its resolved OutputValue; an Output whose Value cannot be resolved (an Fn::GetAtt naming an attribute the resource type does not support) is not silently emitted valueless — CloudFormation refuses the template at validation time with a ValidationError ("Template error: resource <logical id> does not support attribute type <attr> in Fn::GetAtt") or fails the stack. A valueless Output is never part of a successful DescribeStacks answer.
Emulator: after a stack with an AWS::Connect::Instance plus an AWS::Connect::QuickConnect (Outputs: CenterArn = GetAtt Center.Arn, TransferRef = Ref ExternalTransfer, TransferArn = GetAtt ExternalTransfer.QuickConnectArn, TransferType = GetAtt ExternalTransfer.QuickConnectType) reaches CREATE_COMPLETE, DescribeStacks(StackName=<stack id>) returns an Outputs list in which at least one entry has no OutputValue member, so building {o["OutputKey"]: o["OutputValue"]} raises KeyError: 'OutputValue'. The unresolved attribute(s) are those of AWS::Connect::QuickConnect (QuickConnectArn / QuickConnectType) — the emulator emits the Output with its key and drops the member instead of resolving the attribute (or refusing the template).
Why: a client cannot read any output of the stack: the whole Outputs mapping is unusable, and every SDK/CLI consumer that indexes OutputValue (as the AWS CLI and CloudFormation's own documented examples do) raises on the missing key rather than getting a value, so the deploy workflow stops at the first stack read.
Emulator Fix: the CloudFormation crate's Outputs resolution/serialization path for DescribeStacks (the GetAtt attribute resolver for AWS::Connect::QuickConnect must supply QuickConnectArn and QuickConnectType, and an unresolvable output must fail the stack rather than serialize an Output with no OutputValue).
Traces: cloudformation__connect.deploy-connect-quick-connect-phone-number-round-trip-update-and-delete.

Cause 3 of 3: AWS::Connect::TaskTemplate is not a registered resource type, so UpdateStack (and CreateStack) refuses every template declaring one.
AWS: recorded behavior only for the CloudFormation registry. CloudFormation publicly registers AWS::Connect::TaskTemplate and provisions it through Connect's already-modelled CreateTaskTemplate / UpdateTaskTemplate / DeleteTaskTemplate operations, so a template that declares one is accepted and the stack proceeds; a TaskTemplate whose Fields/Constraints are invalid is refused by Connect at resource level (a CREATE_FAILED/UPDATE_FAILED resource event carrying the handler reason), not by template parsing. The recorded check updates a stack to a task template whose required-field list names a field the template does not declare and expects the resource, not the template, to be refused.
Emulator: UpdateStack is refused 400 with error code ValidationError and message "Template format error: Unrecognized resource types: [AWS::Connect::TaskTemplate]". The fixed text is "Template format error: Unrecognized resource types: [" ... "]"; the bracketed list is the set of declared types the emulator's registry does not know — a value derived from the request. Nothing is parsed, so no stack event and no resource-level refusal is ever produced.
Why: Connect task templates cannot be managed by CloudFormation at all, and the property-validation contract (an invalid task template must surface as a failed resource with the Connect handler message, leaving the stack's other resources intact) is unreachable.
Emulator Fix: the CloudFormation crate's resource-type registry consulted by template validation, plus an AWS::Connect::TaskTemplate resource handler calling Connect's CreateTaskTemplate/UpdateTaskTemplate/DeleteTaskTemplate and recording the Connect-side state.
Traces: cloudformation__connect.deploy-connect-task-template-name-field-not-required-rejected.

## Evidence
Cause 1 — GetAtt Id/Arn of AWS::Connect::Instance:
  check deploy-connect-prompt-from-missing-s3-object-rejected-beside-a-working-twin:
    Expected: GetAtt Center.Arn matches 'arn:aws[a-z-]*:connect:<region>:<account>:instance/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
    Actual:   AssertionError: GetAtt Center.Arn 'arn:aws:connect:us-west-2:000000000000:instance/sim2real-cfncx-center-4a44f726f214-Center-692F57608180' is not a Connect instance ARN
  check deploy-connect-metric-formula-...-working-twin:  AssertionError: instance id output is not a UUID (61 chars)
  checks deploy-connect-metric-round-trip-... and deploy-connect-metric-status-change-...:  AssertionError: instance id output is not a UUID (60 chars)
  check deploy-connect-vocabulary-on-unknown-instance-...:  AssertionError: GetAtt Id is not a UUID (56 chars)
  check deploy-connect-security-key-pem-with-trailing-newline-rejected:  AssertionError: GetAtt Instance.Arn has shape 'aaa:aaa:aaaaaaa:aa-aaaa-9:999999999999:aaaaaaaa/aaa9aaaa-aaaaa-aaaa-999a9999a99a-aaaaaaaa-9aa9a99a9aa9' (the resource segment is a generated CloudFormation name, not a UUID)
  (host/stack/alias strings above are per-run values; the requirement is the UUID shape of the Id and of the ARN's last segment.)

Cause 2 — valueless Output:
  check deploy-connect-quick-connect-phone-number-round-trip-update-and-delete, after the stack reached CREATE_COMPLETE:
    Expected: every Outputs entry of DescribeStacks carries OutputKey and OutputValue (CenterArn, TransferRef, TransferArn, TransferType).
    Actual:   KeyError: 'OutputValue' building {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}.

Cause 3 — unregistered AWS::Connect::TaskTemplate:
  check deploy-connect-task-template-name-field-not-required-rejected:
    Expected: UpdateStack accepts the template; the invalid task template is refused at resource level by Connect.
    Actual:   botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the UpdateStack operation: Template format error: Unrecognized resource types: [AWS::Connect::TaskTemplate]

## Steps to Reproduce
Cause 1:
1. CreateStack with a template containing one AWS::Connect::Instance (IdentityManagementType CONNECT_MANAGED, unique InstanceAlias, Attributes InboundCalls/OutboundCalls false) and Outputs {"InstanceId": Fn::GetAtt ["Center","Id"], "InstanceArn": Fn::GetAtt ["Center","Arn"]}.
2. Poll DescribeStacks until CREATE_COMPLETE and read both Outputs.
3. Observe InstanceId is a generated CloudFormation physical name (<stack>-<logical id>-<suffix>), not a 36-char UUID, and InstanceArn's resource segment is that same name instead of the UUID.

Cause 2:
1. CreateStack with a template containing an AWS::Connect::Instance plus an AWS::Connect::QuickConnect (QuickConnectType PHONE_NUMBER, PhoneConfig.PhoneNumber "+1<10 digits>") and Outputs CenterArn (GetAtt Center.Arn), TransferRef (Ref), TransferArn (GetAtt ExternalTransfer.QuickConnectArn), TransferType (GetAtt ExternalTransfer.QuickConnectType).
2. Wait for CREATE_COMPLETE, then call DescribeStacks(StackName=<stack id>).
3. Observe at least one Outputs entry with an OutputKey and no OutputValue member (KeyError on OutputValue) instead of every output carrying its resolved value.

Cause 3:
1. CreateStack a stack holding an AWS::Connect::Instance, then UpdateStack with a template that adds an AWS::Connect::TaskTemplate.
2. Observe the 400 ValidationError "Template format error: Unrecognized resource types: [AWS::Connect::TaskTemplate]" instead of an accepted template whose invalid task template is refused by Connect at resource level.
