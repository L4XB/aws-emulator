Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation.cloudcontrol-stack-without-registry-required-key-rejected cloudcontrol__cloudformation.update-resource-on-type-without-update-handler-rejected cloudcontrol__cloudformation.stackset-create-without-registry-required-permission-model-rejected
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-stack-without-registry-required-key-rejected|run#5|KeyError|schema = json.loads(cfn.describe_type(Type="RESOURCE", TypeName=_TYPE)["Schema"])
Issue-Key: cloudcontrol__cloudformation.update-resource-on-type-without-update-handler-rejected|_handlers#3|KeyError|return set(json.loads(described["Schema"]).get("handlers", {}))
Issue-Key: cloudformation|DescribeType|TypeNotFoundException
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 84ac47bce046c7a13e4529b856e5c9f518b4fd7e

# cloudcontrol__cloudformation: 2 net-new causes — DescribeType answers public resource types with no Schema member, and AWS::CloudFormation::StackSet is absent from the registry (TypeNotFoundException)

> _Note: this issue was identified against the code base at commit `84ac47bce046c7a13e4529b856e5c9f518b4fd7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeType

## Description
Two net-new root causes in the CloudFormation extension registry that Cloud Control checks read before they drive a resource request. Both are grounded in failing behavioral checks of this suite; neither is marked ALREADY FILED or OWNED in the replay report.

Cause 1 of 2: DescribeType answers a registered public RESOURCE type with a 200 whose output carries NO `Schema` member, so every consumer that reads the type's schema out of the registry crashes before it can ask anything else. Failing check ids: cloudcontrol__cloudformation.cloudcontrol-stack-without-registry-required-key-rejected, cloudcontrol__cloudformation.update-resource-on-type-without-update-handler-rejected.
  AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json): DescribeTypeOutput declares `Schema` (target TypeSchema, @length 1..16777216) — the extension's provisioning schema as a JSON document — alongside Arn/Type/TypeName/ProvisioningType/Visibility; its only modelled errors are CFNRegistryException (400) and TypeNotFoundException (404). For a type the registry does hold, AWS returns 200 WITH `Schema`, and that document is the resource's provisioning schema (its `properties`, `required`, `primaryIdentifier` and `handlers` blocks are what Cloud Control's required-property and supported-action behavior is derived from). The emulator's own DescribeType handler doc states the same contract — it says `SchemaHandlerPermissions` is read out of "the schema the registry holds for the described version", so the `Schema` and those permissions "cannot disagree".
  Emulator: DescribeType(Type="RESOURCE", TypeName="AWS::CloudFormation::Stack") and DescribeType(Type="RESOURCE", TypeName="AWS::LakeFormation::DataCellsFilter") answer without raising, but the response has no `Schema` key at all, so `json.loads(described["Schema"])` raises `KeyError: 'Schema'` in both checks (one reading the type's `required` list, one reading its `handlers` set). The same shape shows for AWS::Logs::LogGroup in the second check's control leg.
  Why: a client cannot learn any resource type's schema from this registry. Required-property validation, primary-identifier construction and "which handlers does this type support" decisions — the things Cloud Control API callers and CloudFormation tooling derive entirely from DescribeType — have no input, and code written against the modelled, always-present `Schema` member fails with a missing-key error rather than any AWS-shaped refusal.
  Fix: the DescribeType handler's output assembly and the registry state it reads for AWS-published public types (the records that back `aws_published`), so a public RESOURCE type is described with its provisioning schema document, not with the member omitted.

Cause 2 of 2: AWS::CloudFormation::StackSet is not in the registry at all, so DescribeType for it is refused with TypeNotFoundException (404) where AWS describes it as a public resource type. Failing check id: cloudcontrol__cloudformation.stackset-create-without-registry-required-permission-model-rejected.
  AWS: Smithy: DescribeType models TypeNotFoundException (httpError 404, awsQueryError code TypeNotFoundException) for an extension the registry does not hold; AWS::CloudFormation::StackSet IS a public, AWS-published resource type in every account and Region's registry, so AWS answers 200 and describes it (its schema is what tells a caller that PermissionModel is a required create property). Recorded behavior only for the type's presence: the check reads the type before driving CreateResource, so the recording shows the describe succeeding.
  Emulator: `botocore.errorfactory.TypeNotFoundException: An error occurred (TypeNotFoundException) when calling the DescribeType operation: The type 'AWS::CloudFormation::StackSet' cannot be found.` — a 404 for a type that must be present. The refusal wording matches AWS's not-found wording; the divergence is that the type is missing, not the message.
  Why: a caller enumerating or validating against the registry concludes the account cannot provision stack sets, and any flow that reads the type's schema to discover its required properties is refused outright instead of being told what the type requires.
  Fix: the registry's AWS-published public-type catalogue (the state DescribeType resolves after the account's own registrations), which must carry AWS::CloudFormation::StackSet.

Adjacent open issues that do NOT cover these (the report marks neither check OWNED): 20261217T020047Z-cloudcontrol-cloudformation-logs-the-type-registry-exposes-no.md is about the registry exposing no IMMUTABLE public types and schemas carrying no `handlers` block for the cloudcontrol__cloudformation__logs checks, and 20261217T020047Z-cloudcontrol-cloudformation-six-net-new-causes-cloud-control.md covers hooks/read-back causes; neither names a DescribeType response that omits `Schema` entirely, nor the missing AWS::CloudFormation::StackSet record.

Traces: behavioral checks cloudcontrol__cloudformation.cloudcontrol-stack-without-registry-required-key-rejected, cloudcontrol__cloudformation.update-resource-on-type-without-update-handler-rejected and cloudcontrol__cloudformation.stackset-create-without-registry-required-permission-model-rejected. Handler and state: services/service-com-amazonaws-cloudformation-cloudformation/src/ops/describe_type.rs (module doc lines 35-57 name crate::state::registry, crate::state::registry::aws_published and crate::state::resource_schema::schema_handler_permissions as the sources it reports from).

## Evidence
Cause 1 — check cloudcontrol__cloudformation.cloudcontrol-stack-without-registry-required-key-rejected [error]:
  Call: DescribeType(Type="RESOURCE", TypeName="AWS::CloudFormation::Stack").
  Expected (AWS/Smithy): HTTP 200 whose DescribeTypeOutput includes `Schema` — the type's provisioning schema JSON (@length 1..16777216).
  Actual (emulator): HTTP 200 with no `Schema` member. Failure text: `File "check_cloudcontrol__cloudformation_cloudcontrol_stack_without_registry_required_key_rejected.py", line 78, in run / schema = json.loads(cfn.describe_type(Type="RESOURCE", TypeName=_TYPE)["Schema"]) / KeyError: 'Schema'`.

Cause 1 — check cloudcontrol__cloudformation.update-resource-on-type-without-update-handler-rejected [error]:
  Call: DescribeType(Type="RESOURCE", TypeName="AWS::LakeFormation::DataCellsFilter") (the check then does the same for AWS::Logs::LogGroup).
  Expected: 200 with `Schema`, whose `handlers` block names the handlers the type supports.
  Actual: `File "...update_resource_on_type_without_update_handler_rejected.py", line 24, in _handlers / return set(json.loads(described["Schema"]).get("handlers", {})) / KeyError: 'Schema'`. The check's own assertion that `described["TypeName"] == type_name` passed first, so the record is resolved — only the schema is absent.

Cause 2 — check cloudcontrol__cloudformation.stackset-create-without-registry-required-permission-model-rejected [error]:
  Call: DescribeType(Type="RESOURCE", TypeName="AWS::CloudFormation::StackSet").
  Expected: HTTP 200 describing the public AWS-published type.
  Actual: HTTP 404 `TypeNotFoundException` — "The type 'AWS::CloudFormation::StackSet' cannot be found."

Type names, account id and Region in the run are the request's own values; the requirements are the presence of the `Schema` member on a successful describe and the presence of the AWS::CloudFormation::StackSet record in the registry.

## Steps to Reproduce
1. Boot the emulator and point a CloudFormation client at it.
2. Call DescribeType(Type="RESOURCE", TypeName="AWS::CloudFormation::Stack"). Observe HTTP 200 whose body has no `Schema` member — AWS returns the type's provisioning schema there. Repeat with TypeName="AWS::LakeFormation::DataCellsFilter" and TypeName="AWS::Logs::LogGroup" for the same result.
3. Call DescribeType(Type="RESOURCE", TypeName="AWS::CloudFormation::StackSet"). Observe HTTP 404 TypeNotFoundException; AWS describes this public type.
4. Re-replay behavioral checks cloudcontrol__cloudformation.cloudcontrol-stack-without-registry-required-key-rejected, cloudcontrol__cloudformation.update-resource-on-type-without-update-handler-rejected and cloudcontrol__cloudformation.stackset-create-without-registry-required-permission-model-rejected to confirm the fix.
