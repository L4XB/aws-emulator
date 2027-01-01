Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation__logs.immutable-log-stream-served-by-create-read-list-and-delete cloudcontrol__cloudformation__logs.role-arn-trusting-another-service-principal-rejected
Issue-Key: cloudcontrol__cloudformation__logs.immutable-log-stream-served-by-create-read-list-and-delete|run#5|AssertionError|assert STREAM_TYPE in immutable, (
Issue-Key: cloudcontrol__cloudformation__logs.role-arn-trusting-another-service-principal-rejected|_handler_actions#5|KeyError|for action in schema["handlers"][handler]["permissions"]
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudcontrol__cloudformation__logs: the type registry exposes no IMMUTABLE public resource types and its schemas carry no handlers block

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTypes

## Description
TWO net-new root causes, both in the resource-type registry's metadata. A fixer must close both.

Cause 1 of 2: ListTypes reports no PUBLIC IMMUTABLE resource types, so AWS::Logs::LogStream cannot be found among them.
AWS: cloudformation:ListTypes(Type="RESOURCE", Visibility="PUBLIC", ProvisioningType="IMMUTABLE") enumerates the public resource types that have no update handler, and AWS::Logs::LogStream is one of them (it is created, read, listed and deleted through Cloud Control but never updated).
Emulator: that listing is empty — the check reports "AWS::Logs::LogStream is missing from the 0 public IMMUTABLE resource types".
Why: ProvisioningType is the documented way to discover which types can be patched in place; with the filter returning nothing, a caller concludes no type in the account is immutable and plans in-place updates for resources that must be replaced. It also means Cloud Control has no metadata from which to refuse an unsupported UPDATE.
Fix: the type-registry listing, which must carry and filter on each type's ProvisioningType and Visibility.
Traces: cloudcontrol__cloudformation__logs.immutable-log-stream-served-by-create-read-list-and-delete.

Cause 2 of 2: a resource type's schema has no `handlers` member at all.
AWS: the Schema that DescribeType returns for a resource type contains a `handlers` object naming exactly the actions the type supports, with each action's required permissions. Callers read it to learn which actions and which IAM permissions a type needs.
Emulator: the member is absent — reading schema["handlers"] raises KeyError, so the check cannot even determine which permissions the role it builds must carry.
Why: the per-action permission list is unavailable, so a caller cannot construct a least-privilege role for a type, and the emulator itself has nothing to gate action support on.
Fix: the type-registry schema store, which must include the handlers block (actions plus their permissions) in DescribeType's Schema.
Traces: cloudcontrol__cloudformation__logs.role-arn-trusting-another-service-principal-rejected.

This pair is the CloudWatch-Logs-facing instance of a registry-metadata gap also seen elsewhere in the sweep; no open issue carries either check's replay key.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

Cause 1 — cloudcontrol__cloudformation__logs.immutable-log-stream-served-by-create-read-list-and-delete: AssertionError "AWS::Logs::LogStream is missing from the 0 public IMMUTABLE resource types" (the check paginates cloudformation.list_types with Visibility=PUBLIC and ProvisioningType=IMMUTABLE).

Cause 2 — cloudcontrol__cloudformation__logs.role-arn-trusting-another-service-principal-rejected: KeyError: 'handlers' raised at line 147 while reading json.loads(describe_type(...)['Schema'])['handlers'].

## Steps to Reproduce
Boot the emulator; cf = boto3.client("cloudformation", endpoint_url=<emulator>).

Cause 1: paginate cf.list_types(Type="RESOURCE", Visibility="PUBLIC", ProvisioningType="IMMUTABLE") → must include TypeName "AWS::Logs::LogStream"; observed an empty listing.
Cause 2: json.loads(cf.describe_type(Type="RESOURCE", TypeName="AWS::Logs::LogStream")["Schema"])["handlers"] → must be an object naming the type's supported actions and each action's permissions; observed KeyError (the member is absent).
