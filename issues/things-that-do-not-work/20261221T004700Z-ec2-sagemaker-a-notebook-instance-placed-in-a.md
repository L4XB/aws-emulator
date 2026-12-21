Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__sagemaker.notebook-instance-direct-internet-disabled-without-subnet-rejected
Issue-Key: ec2__sagemaker.notebook-instance-direct-internet-disabled-without-subnet-rejected|run#34|AssertionError|assert in_subnet == [eni_id], (
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.sagemaker#SageMaker
Issue-Commit: e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c

# ec2__sagemaker: a notebook instance placed in a customer subnet creates no elastic network interface — DescribeNotebookInstance reports a NetworkInterfaceId that EC2 DescribeNetworkInterfaces does not hold

> _Note: this issue was identified against the code base at commit `e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNotebookInstance

## Description
Cause 1 of 1: a notebook instance created with SubnetId + SecurityGroupIds (DirectInternetAccess=Disabled) is provisioned to InService and reports a NetworkInterfaceId, but no elastic network interface is ever created in EC2's network-interface store for that subnet, so the interface SageMaker says it made does not exist to any EC2 reader.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) declares CreateNotebookInstance with the optional SubnetId (length 0..32, pattern ^[-0-9a-zA-Z]+$) and SecurityGroupIds (list, max 5), and DescribeNotebookInstance output member NetworkInterfaceId documented as "The network interface IDs that SageMaker AI created at the time of creating the instance." The model does not state the EC2-side effect, so for the effect itself this is recorded behavior only: the recording shows that, once the instance reaches NotebookInstanceStatus InService, EC2 DescribeNetworkInterfaces scoped to the request's subnet returns exactly one interface and its NetworkInterfaceId equals the id DescribeNotebookInstance publishes; after DeleteNotebookInstance that interface is released and the subnet holds none (which is why the subnet and VPC can then be deleted).

Emulator: the refusal arm of this check passes (the subnet-less DirectInternetAccess=Disabled request is refused ValidationException with AWS's sentence and creates nothing), and the accepted request does reach InService and does publish a well-formed NetworkInterfaceId matching ^eni-[0-9a-f]{8,17}$ — but EC2 knows nothing about it. DescribeNetworkInterfaces filtered on the subnet returns zero interfaces while the instance is InService: replay assertion "AssertionError: the subnet holds 0 interface(s), expected only the notebook instance's". The id is minted by SageMaker and never written into EC2 state.

Why: the notebook instance's network placement is unverifiable and unmanageable. A client that confirms placement by reading the ENI back (DescribeNetworkInterfaces by id or by subnet-id filter) gets InvalidNetworkInterfaceID.NotFound or an empty set, so VPC-attachment assertions, security-group audits and "which workloads occupy this subnet" inventories silently report the subnet as empty. Teardown automation is also misled in the other direction: it sees nothing holding the subnet and will attempt DeleteSubnet/DeleteVpc while a notebook instance is still attached, a sequence AWS refuses because the ENI is there.

Fix: the CreateNotebookInstance handler's provisioning path in the sagemaker service, where it mints the NetworkInterfaceId — the interface must be materialised in the EC2 service's network-interface state (subnet, VPC, the request's security groups, the instance as the attachment owner/description) and released again by DeleteNotebookInstance, instead of being an id generated in isolation. This mirrors the already-fixed Lambda-VPC and EVS-host cases where ids were minted from a counter and never written to EC2's store; no open issue covers the SageMaker notebook-instance path (list_existing_issues shows no notebook-instance ENI issue).

Traces: ec2__sagemaker.notebook-instance-direct-internet-disabled-without-subnet-rejected.

## Evidence
Expected (recorded AWS), after CreateNotebookInstance(NotebookInstanceName=<name>, InstanceType=ml.t3.medium, RoleArn=<sagemaker-trusting role>, DirectInternetAccess=Disabled, SubnetId=<subnet of caller's VPC>, SecurityGroupIds=[<sg of that VPC>]) reaches NotebookInstanceStatus InService:
  DescribeNotebookInstance -> DirectInternetAccess 'Disabled', NetworkInterfaceId 'eni-...'
  ec2.describe_network_interfaces(Filters=[{'Name':'subnet-id','Values':[<subnet>]}]) -> exactly [that same eni id]
  after DeleteNotebookInstance -> the subnet holds no interfaces

Actual (emulator):
  DescribeNotebookInstance -> DirectInternetAccess 'Disabled' (correct), NetworkInterfaceId matches ^eni-[0-9a-f]{8,17}$ (well formed)
  ec2.describe_network_interfaces for the same subnet -> 0 interfaces

Replay assertion:
  ec2__sagemaker.notebook-instance-direct-internet-disabled-without-subnet-rejected
    check_ec2__sagemaker_notebook_instance_direct_internet_disabled_without_subnet_rejected.py:244
    AssertionError: the subnet holds 0 interface(s), expected only the notebook instance's
    (the preceding assertions — the ValidationException refusal with message 'Subnet id and security groups are required when Internet access is not enabled', the absence of the refused instance, the InService transition, DirectInternetAccess 'Disabled' and the NetworkInterfaceId format — all passed)

The subnet id, security-group id, instance name and eni id in any one run are per-run values; the requirement is the identity between the published NetworkInterfaceId and an interface EC2 actually holds in the request's subnet for the instance's lifetime.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout; point botocore ec2/sagemaker/iam clients at it.
2. Create a VPC (10.94.0.0/16), a subnet in it (10.94.4.0/24) and a security group in that VPC; create an execution role trusting sagemaker.amazonaws.com with ec2:CreateNetworkInterface/DescribeNetworkInterfaces etc.
3. sagemaker.create_notebook_instance(NotebookInstanceName=<name>, InstanceType='ml.t3.medium', RoleArn=<role>, DirectInternetAccess='Disabled', SubnetId=<subnet>, SecurityGroupIds=[<sg>]).
4. Poll describe_notebook_instance until NotebookInstanceStatus == 'InService'; note NetworkInterfaceId.
5. ec2.describe_network_interfaces(Filters=[{'Name':'subnet-id','Values':[<subnet>]}]) -> observe NetworkInterfaces == [] (AWS returns exactly the instance's ENI). ec2.describe_network_interfaces(NetworkInterfaceIds=[<that eni id>]) likewise does not resolve.
6. delete the notebook instance and confirm the subnet is (still) empty, i.e. nothing was ever released because nothing was ever created.
7. Re-replay ec2__sagemaker.notebook-instance-direct-internet-disabled-without-subnet-rejected to confirm a fix.
