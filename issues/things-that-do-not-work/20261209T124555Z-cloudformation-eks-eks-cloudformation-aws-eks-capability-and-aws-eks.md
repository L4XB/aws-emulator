Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__eks.cfn-eks-cluster-unsupported-property-change-set-rejected cloudformation__eks.cfn-eks-create-only-property-change-sets-plan-replacement cloudformation__eks.deploy-cfn-capability-unsupported-delete-propagation-policy-rejected cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete
Issue-Key: cloudformation__eks.cfn-eks-cluster-unsupported-property-change-set-rejected|run#12|AssertionError|assert bad["Status"] == "FAILED", (
Issue-Key: cloudformation__eks|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# EKS CloudFormation: AWS::EKS::Capability and AWS::EKS::CertificateAuthority unregistered, and a change set over an unsupported cluster property reports CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes in the EKS + CloudFormation surface. The open issues 20261117T115837Z-cloudformation-eks-the-aws-eks-cluster-resource-handler.md and 20261120T171441Z-cloudformation-eks-an-aws-eks-fargateprofile-resource-reaches.md cover the cluster auto-mode and fargate-profile causes; neither covers the two below.

Cause 1 of 2: CloudFormation does not register AWS::EKS::Capability or AWS::EKS::CertificateAuthority.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` under code `ValidationError` / HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException with `ValidationError` as CloudFormation's common 400; the registry is not in the model (recorded behavior only) — the recordings show the capability installing its CRD and reading back, and the create-only-property change set planning a replacement of the certificate authority.
Emulator: CreateStack is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::EKS::Capability]` / `[AWS::EKS::CertificateAuthority]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined type names + `]`, names echoed from the request template.
Why: a client cannot model an EKS capability (add-on-style CRD install) or certificate authority in CloudFormation — the template is rejected during validation, so the CRD install, the unsupported delete-propagation-policy refusal and the create-only-property replacement plan are all unreachable.
Fix: the CloudFormation resource-type registry / CreateStack-UpdateStack template validator plus AWS::EKS::Capability and AWS::EKS::CertificateAuthority provisioning handlers wired to the eks service state.
Traces: cloudformation__eks.cfn-eks-create-only-property-change-sets-plan-replacement, cloudformation__eks.deploy-cfn-capability-unsupported-delete-propagation-policy-rejected, cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete.

Cause 2 of 2: a change set over an AWS::EKS::Cluster property the type does not declare reports CREATE_COMPLETE instead of FAILED.
AWS: CreateChangeSet for a template that sets a property not in the AWS::EKS::Cluster resource schema (here `ReplicaCount`) produces a change set whose Status is FAILED with a StatusReason naming the unsupported property; the change set is not AVAILABLE for execution.
Emulator: the change set reaches Status `CREATE_COMPLETE`, so the invalid template is executable.
Why: a client that gates a deploy on change-set status sees an unsupported property as safe to apply; the error only surfaces (if at all) at execution, and `cfn-lint`-style pre-flight gating is defeated.
Fix: the CreateChangeSet template/resource-schema validation stage for AWS::EKS::Cluster (unknown-property rejection).
Traces: cloudformation__eks.cfn-eks-cluster-unsupported-property-change-set-rejected.

## Evidence
Cause 1 — `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::EKS::CertificateAuthority]` and `... [AWS::EKS::Capability]` (x2).
Cause 2 — `AssertionError: a cluster with property ReplicaCount produced change set status 'CREATE_COMPLETE'` (expected FAILED).

## Steps to Reproduce
1. Replay the four checks in trace_ids.
2. Cause 1: CreateStack with a template declaring an AWS::EKS::Capability or AWS::EKS::CertificateAuthority resource.
3. Cause 2: CreateChangeSet on a stack whose AWS::EKS::Cluster Properties include `ReplicaCount`, then DescribeChangeSet and read Status/StatusReason.
