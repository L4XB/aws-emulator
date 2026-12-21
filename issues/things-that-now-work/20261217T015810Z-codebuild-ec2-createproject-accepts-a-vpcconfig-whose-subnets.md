Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ec2.create-project-vpc-config-naming-a-security-group-of-another-vpc-rejected codebuild__ec2.create-project-vpc-config-naming-a-subnet-of-another-vpc-rejected codebuild__ec2.vpc-build-reads-its-s3-source-and-writes-its-artifact-through-a-gateway-endpoint
Issue-Key: codebuild__ec2.create-project-vpc-config-naming-a-security-group-of-another-vpc-rejected|_error#17|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codebuild__ec2.create-project-vpc-config-naming-a-subnet-of-another-vpc-rejected|_error#18|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codebuild__ec2.vpc-build-reads-its-s3-source-and-writes-its-artifact-through-a-gateway-endpoint|run#49|AssertionError|assert build["buildStatus"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ec2#AmazonEC2
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# codebuild__ec2: CreateProject accepts a vpcConfig whose subnets or security groups belong to another VPC, and a VPC build cannot read its S3 source through a gateway endpoint

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
2 causes.

Cause 1 of 2: CreateProject does not check that a vpcConfig's subnets and security groups belong to the named VPC.
AWS: Smithy: CreateProject.vpcConfig -> VpcConfig {vpcId, subnets, securityGroupIds}, error InvalidInputException httpError 400; the cross-VPC membership rule is recorded behavior. Recorded: 400 / InvalidInputException with the fixed message "Invalid vpc config: vpc ID doesn't match vpc for the security groups" when a security group of another VPC is named, and "Invalid vpc config: vpc ID doesn't match vpc for the subnets" when a subnet of another VPC is named. Both texts are fixed — no identifier from the request is echoed — and the refused project does not exist afterwards (BatchGetProjects reports the name in projectsNotFound).
Emulator: HTTP 200. The project is created and reads back a vpcConfig that mixes a VPC with a subnet and a security group of a different VPC, which no real build could ever attach to.
Why: a template or client that relies on CodeBuild validating network wiring at create time gets a project that is accepted and then cannot run, with no diagnosis at the point of the mistake.
Fix: CreateProject (and UpdateProject) vpcConfig validation — resolve each subnet and security group in EC2 and compare its VpcId with the requested vpcId before persisting.
Traces: codebuild__ec2.create-project-vpc-config-naming-a-security-group-of-another-vpc-rejected, codebuild__ec2.create-project-vpc-config-naming-a-subnet-of-another-vpc-rejected.

Cause 2 of 2: a build in a VPC fails DOWNLOAD_SOURCE instead of reading its S3 source through a gateway endpoint.
AWS: recorded behavior — a project whose vpcConfig names private subnets with an S3 gateway endpoint on their route table runs DOWNLOAD_SOURCE SUCCEEDED, reads the S3 source archive and uploads its artifact through that endpoint, ending SUCCEEDED.
Emulator: the build ends FAILED with phases [SUBMITTED SUCCEEDED, QUEUED SUCCEEDED, PROVISIONING SUCCEEDED, DOWNLOAD_SOURCE FAILED] — the source is never fetched, so neither the endpoint path nor the artifact write is observable.
Why: the documented pattern for a private-subnet build (no NAT, S3 reached via a gateway endpoint) is unusable, and the failure is reported as a source problem rather than a network one.
Fix: the DOWNLOAD_SOURCE phase of the build runtime for VPC-configured projects (S3 source retrieval).
Traces: codebuild__ec2.vpc-build-reads-its-s3-source-and-writes-its-artifact-through-a-gateway-endpoint.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__ec2, 0/3 passed:
- create-project-vpc-config-naming-a-security-group-of-another-vpc-rejected: "AssertionError: expected a refusal, but the call succeeded: {... 'vpcConfig': {'vpcId': 'vpc-...08f', 'subnets': ['subnet-...098'], 'securityGroupIds': ['sg-...0a6']} ...}"; the check asserts ('InvalidInputException', "Invalid vpc config: vpc ID doesn't match vpc for the security groups").
- create-project-vpc-config-naming-a-subnet-of-another-vpc-rejected: same shape, asserting ('InvalidInputException', "Invalid vpc config: vpc ID doesn't match vpc for the subnets").
- vpc-build-reads-its-s3-source-and-writes-its-artifact-through-a-gateway-endpoint: "AssertionError: VPC build ended 'FAILED'; phases [('SUBMITTED', 'SUCCEEDED'), ('QUEUED', 'SUCCEEDED'), ('PROVISIONING', 'SUCCEEDED'), ('DOWNLOAD_SOURCE', 'FAILED')]".
Model evidence: smithy_query operation CreateProject — vpcConfig -> VpcConfig, errors include InvalidInputException (httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create two VPCs with a subnet and a security group each; CreateProject with vpcConfig={'vpcId': vpcA, 'subnets': [subnetA], 'securityGroupIds': [sgB]} — accepted instead of refused with the security-group message; repeat with subnetB and sgA for the subnet message.
3. Create a project in private subnets with an S3 gateway endpoint, StartBuild over an S3 zip source, and poll BatchGetBuilds — the build ends FAILED at DOWNLOAD_SOURCE.
4. Re-replay the three check ids in trace_ids.
