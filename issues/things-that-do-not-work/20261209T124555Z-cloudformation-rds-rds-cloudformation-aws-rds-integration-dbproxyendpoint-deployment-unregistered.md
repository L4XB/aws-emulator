Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds.deploy-cfn-rds-cluster-parameter-group-enhanced-binlog-without-binlog-format-rejected cloudformation__rds.deploy-cfn-rds-group-resource-types-provision-and-deprovision cloudformation__rds.deploy-cfn-rds-zero-etl-integration-reads-back-then-child-and-stack-delete cloudformation__rds.deploy-rds-db-proxy-endpoint-double-hyphen-name-rejected cloudformation__rds.deploy-rds-db-proxy-endpoint-round-trip-update-and-delete cloudformation__rds.deploy-rds-deployment-blue-green-reads-back-through-rds-then-stack-delete cloudformation__rds.deploy-rds-deployment-name-over-60-characters-rejected
Issue-Key: cloudformation__rds.deploy-cfn-rds-cluster-parameter-group-enhanced-binlog-without-binlog-format-rejected|run#14|AssertionError|assert status == "ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__rds.deploy-cfn-rds-group-resource-types-provision-and-deprovision|run#26|AssertionError|assert cpg_params == {"autocommit": "1"}, f"cluster user parameters were {cpg_params!r}"
Issue-Key: cloudformation__rds|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# RDS CloudFormation: AWS::RDS::Integration/DBProxyEndpoint/Deployment unregistered, an invalid cluster-parameter-group is accepted, and declared parameters are not recorded

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three net-new root causes in the RDS + CloudFormation surface. Open issues 20261127T225047Z-cloudformation-rds-2-net-new-causes-a-dbinstanceclass.md, 20261201T035612Z-cloudformation-rds-an-aurora-db-cluster-s-endpoint.md, 20261122T043035Z-cloudformation-rds-3-net-new-causes-dbsubnetgroup-in.md and 20261201T145506Z-cloudformation-rds-an-aws-rds-dbparametergroup-s-declared.md own other rds checks; none of the three below is carried by them.

Cause 1 of 3: CloudFormation does not register AWS::RDS::Integration, AWS::RDS::DBProxyEndpoint or AWS::RDS::Deployment.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` under code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException with `ValidationError` as CloudFormation's common 400 code; the registry is not in the Smithy model (recorded behavior only) — the recordings show the zero-ETL integration, the proxy endpoint and the blue/green deployment provisioned, updated and removed with the stack, and the negative cases refused by RDS's own name validation.
Emulator: CreateStack is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::RDS::Integration]` / `[AWS::RDS::DBProxyEndpoint]` / `[AWS::RDS::Deployment]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot model zero-ETL integrations, RDS proxy endpoints or blue/green deployments in CloudFormation at all — the template is rejected during validation, so none of those lifecycles, nor the double-hyphen-name and over-60-character-name refusals, can be reached.
Fix: the CloudFormation resource-type registry and CreateStack/UpdateStack template validator, plus AWS::RDS::Integration, AWS::RDS::DBProxyEndpoint and AWS::RDS::Deployment provisioning handlers wired to the rds service state.
Traces: cloudformation__rds.deploy-cfn-rds-zero-etl-integration-reads-back-then-child-and-stack-delete, cloudformation__rds.deploy-rds-db-proxy-endpoint-double-hyphen-name-rejected, cloudformation__rds.deploy-rds-db-proxy-endpoint-round-trip-update-and-delete, cloudformation__rds.deploy-rds-deployment-blue-green-reads-back-through-rds-then-stack-delete, cloudformation__rds.deploy-rds-deployment-name-over-60-characters-rejected.

Cause 2 of 3: a cluster parameter group that enables enhanced binlog without setting binlog_format is accepted.
AWS: RDS refuses the parameter combination — the resource fails and the stack settles at ROLLBACK_COMPLETE with RDS's reason naming the missing binlog_format; the group is not left behind.
Emulator: the refused stack settles at `CREATE_COMPLETE` with the group reaching CREATE_COMPLETE.
Why: a client's invalid parameter combination deploys and is then applied to a cluster, where AWS would have stopped it at deploy time; the misconfiguration surfaces only as broken replication later.
Fix: the AWS::RDS::DBClusterParameterGroup provider's parameter cross-validation (enhanced binlog requires binlog_format) in the ModifyDBClusterParameterGroup path.
Traces: cloudformation__rds.deploy-cfn-rds-cluster-parameter-group-enhanced-binlog-without-binlog-format-rejected.

Cause 3 of 3: parameters a stack declares on a DB/cluster parameter group are not recorded as user-set.
AWS: DescribeDBClusterParameters (and DescribeDBParameters) report each parameter the template set with `Source` = `user` and the declared value; the stack's declared parameters are visible on the group.
Emulator: the group's user parameters read back as `{}` — nothing the template declared is recorded.
Why: a client that verifies its declared parameters landed, or that diffs user-set against engine-default values (the documented way to audit a parameter group), sees an empty group; drift detection and "did my parameter apply" checks are impossible.
Fix: the AWS::RDS::DBParameterGroup / AWS::RDS::DBClusterParameterGroup providers' parameter application and the rds state behind DescribeDBClusterParameters' Source projection.
Traces: cloudformation__rds.deploy-cfn-rds-group-resource-types-provision-and-deprovision.

## Evidence
Cause 1 — `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::RDS::Integration]`, `... [AWS::RDS::DBProxyEndpoint]` (x2), `... [AWS::RDS::Deployment]` (x2).
Cause 2 — `AssertionError: refused stack ended 'CREATE_COMPLETE': [('Binlog', 'CREATE_COMPLETE'), ('sim2real-ebl-badstack-...', 'CREATE_COMPLETE')]`.
Cause 3 — `AssertionError: cluster user parameters were {}`.

## Steps to Reproduce
1. Replay the seven checks in trace_ids.
2. Cause 1: CreateStack with a template declaring AWS::RDS::Integration, AWS::RDS::DBProxyEndpoint or AWS::RDS::Deployment.
3. Cause 2: CreateStack an AWS::RDS::DBClusterParameterGroup enabling enhanced binlog with no binlog_format; observe CREATE_COMPLETE.
4. Cause 3: CreateStack a DB/cluster parameter group with explicit Parameters, then call DescribeDBClusterParameters and look for Source == 'user' entries.
