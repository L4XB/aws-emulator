Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__servicecatalog.deploy-servicecatalog-launch-role-constraint-role-arn-and-local-role-name-rejected
Issue-Key: cloudformation__s3__servicecatalog.deploy-servicecatalog-launch-role-constraint-role-arn-and-local-role-name-rejected|run#12|AssertionError|assert status == "ROLLBACK_COMPLETE", (
Issue-Commit: f3297768b382b0fa3bd3d2322853e91abbca1805

# cloudformation__s3__servicecatalog: an AWS::ServiceCatalog::LaunchRoleConstraint that sets BOTH RoleArn and LocalRoleName passes property validation — the stack reaches CREATE_COMPLETE instead of CREATE_FAILED + ROLLBACK_COMPLETE

> _Note: this issue was identified against the code base at commit `f3297768b382b0fa3bd3d2322853e91abbca1805`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause.

Cause 1 of 1: CloudFormation does not enforce the mutually-exclusive RoleArn / LocalRoleName property pair of AWS::ServiceCatalog::LaunchRoleConstraint, so a template that sets both is provisioned successfully instead of failing property validation and rolling the stack back. Failing check id: cloudformation__s3__servicecatalog.deploy-servicecatalog-launch-role-constraint-role-arn-and-local-role-name-rejected

AWS: the AWS::ServiceCatalog::LaunchRoleConstraint resource schema allows exactly one of RoleArn and LocalRoleName (a oneOf over the two single-property subschemas). This mirrors the service API itself — Smithy (servicecatalog, aws242servicecatalogservice): CreateConstraint input member Parameters documents for constraint type LAUNCH "You are required to specify either the RoleArn or the LocalRoleName but can't use both." When a template sets both, CloudFormation rejects the resource during property validation, before it calls Service Catalog: the resource records a single CREATE_FAILED event whose ResourceStatusReason is the schema-validation reason, the stack goes to ROLLBACK_COMPLETE, and every resource already created in that stack is deleted (in this template the AWS::ServiceCatalog::Portfolio and AWS::ServiceCatalog::CloudFormationProduct each record one DELETE_COMPLETE event, after which servicecatalog DescribePortfolio answers ResourceNotFoundException "There are no local or default portfolios with id <PortfolioId>" and DescribeProductAsAdmin answers ResourceNotFoundException "There are no local or default products with id <ProductId>").

The CREATE_FAILED reason is a template, not one run's string. Its fixed text is, exactly and including the newlines:
  "Properties validation failed for resource " <logical resource id> " with message:\n#: #: only 1 subschema matches out of 2\n#: #: 2 subschemas matched instead of one"
The only variable part is the logical resource id, taken from the request's template (here the LaunchRoleConstraint resource). The two "#: #:" lines are fixed schema-validator text and are not derived from the request. Likewise the two ResourceNotFoundException messages above are fixed text plus the portfolio/product id taken from emulator state.

Emulator: the CreateStack of that template settles at StackStatus 'CREATE_COMPLETE'. The LaunchRoleConstraint resource is created with both properties set; there is no CREATE_FAILED event for it, no schema-validation ResourceStatusReason, and no rollback, so the Portfolio and Product survive and stay describable.

Why: a client relying on AWS's behavior gets the opposite verdict on a malformed template. Infrastructure CI that asserts a bad launch-role constraint is refused (and that the rollback cleans up the portfolio/product it had already created) sees a green deploy against the emulator and a failed deploy against AWS. Worse, the accepted constraint is ambiguous — which of RoleArn / LocalRoleName governs the launch is undefined — so provisioning behaviour downstream of it cannot be reproduced. The absence of the rollback also hides the fact that partially created Service Catalog resources must be reaped.

Fix: the CloudFormation side — the AWS::ServiceCatalog::LaunchRoleConstraint resource type's property validation in the resource-type registry/provider (the mutually-exclusive oneOf over RoleArn and LocalRoleName must be evaluated before the Service Catalog CreateConstraint call), and the create-failure path that must emit the resource's CREATE_FAILED event with the schema-validation reason and drive the stack through ROLLBACK_IN_PROGRESS to ROLLBACK_COMPLETE, deleting the already-created Portfolio and Product. Open issues that look adjacent do NOT cover this one and should not be closed for it: 20261207T080931Z-apigatewayv2-cloudformation-a-stack-whose-aws-apigatewayv2-model.md (unenforced property validation for AWS::ApiGatewayV2::Model), 20261130T220915Z-cloudformation-s3tables-2-net-new-causes-describeevents-emits.md and 20261201T035612Z-cloudformation-ec2-4-net-new-causes-every-cdk.md (missing schema-validation events) — all are different resource types/concerns.

Traces: cloudformation__s3__servicecatalog.deploy-servicecatalog-launch-role-constraint-role-arn-and-local-role-name-rejected (the check's positive control — the same template with LocalRoleName only reaching CREATE_COMPLETE and DescribeConstraint reporting ConstraintParameters {"LocalRoleName": "<role name>"} — is never reached, because the negative assertion fails first).

## Evidence
Expected (AWS): DescribeStacks(StackName=<stack id>).Stacks[0].StackStatus == 'ROLLBACK_COMPLETE'; DescribeStackEvents contains exactly one row with LogicalResourceId='LaunchRoleConstraint' and ResourceStatus='CREATE_FAILED' whose ResourceStatusReason is "Properties validation failed for resource LaunchRoleConstraint with message:\n#: #: only 1 subschema matches out of 2\n#: #: 2 subschemas matched instead of one" (fixed text; the logical id is the request's); one DELETE_COMPLETE row each for LogicalResourceId 'Portfolio' and 'Product'; afterwards servicecatalog DescribePortfolio(Id=<portfolio id>) -> ResourceNotFoundException "There are no local or default portfolios with id <portfolio id>" and DescribeProductAsAdmin(Id=<product id>) -> ResourceNotFoundException "There are no local or default products with id <product id>".

Actual (emulator): the stack settles at StackStatus 'CREATE_COMPLETE'. Replay failure:
  check_cloudformation__s3__servicecatalog_deploy_servicecatalog_launch_role_constraint_role_arn_and_local_role_name_rejected.py, line 296, in run
  AssertionError: stack with both RoleArn and LocalRoleName set ended 'CREATE_COMPLETE', expected 'ROLLBACK_COMPLETE'
No CREATE_FAILED event for LaunchRoleConstraint and no rollback are produced, so the Portfolio/Product deletion and the two ResourceNotFoundException refusals are never exercised either.

Model citation: Smithy servicecatalog CreateConstraint.Parameters docs, LAUNCH: "You are required to specify either the RoleArn or the LocalRoleName but can't use both."

## Steps to Reproduce
1. Create an S3 bucket and put a trivial CloudFormation template (one AWS::SSM::Parameter) at key product.json; note its https URL.
2. CreateStack with Capabilities=['CAPABILITY_NAMED_IAM'] and a template containing:
   - AWS::ServiceCatalog::Portfolio (DisplayName, ProviderName)
   - AWS::ServiceCatalog::CloudFormationProduct (Name, Owner, ProvisioningArtifactParameters with Info.LoadTemplateFromURL = the URL from step 1)
   - AWS::ServiceCatalog::PortfolioProductAssociation (Ref Portfolio / Ref Product)
   - AWS::IAM::Role with a servicecatalog.amazonaws.com AssumeRole trust policy
   - AWS::ServiceCatalog::LaunchRoleConstraint (DependsOn the association) whose Properties set PortfolioId, ProductId, LocalRoleName: {Ref: LaunchRole} AND RoleArn: {Fn::GetAtt: [LaunchRole, Arn]} — both at once.
3. Poll DescribeStacks by StackId until a terminal status.
   Observed: 'CREATE_COMPLETE'. Expected: 'ROLLBACK_COMPLETE'.
4. DescribeStackEvents for the stack: expect one CREATE_FAILED row for LaunchRoleConstraint with the "Properties validation failed for resource LaunchRoleConstraint with message:\n#: #: only 1 subschema matches out of 2\n#: #: 2 subschemas matched instead of one" reason, and one DELETE_COMPLETE row each for Portfolio and Product. Observed: none of these rows exist.
5. Call servicecatalog DescribePortfolio / DescribeProductAsAdmin with the ids from the CREATE_COMPLETE events: AWS answers ResourceNotFoundException after the rollback; the emulator still serves them.
