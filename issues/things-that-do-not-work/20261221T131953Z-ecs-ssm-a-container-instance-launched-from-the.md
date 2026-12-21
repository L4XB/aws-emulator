Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__ssm.recommended-ecs-ami-joins-with-its-published-agent-while-a-host-denied-registration-never-joins
Issue-Key: ecs__ssm.recommended-ecs-ami-joins-with-its-published-agent-while-a-host-denied-registration-never-joins|run#38|AssertionError|assert got == (published["ecs_agent_version"], ami), (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: dba5b70597de77e326b5ce82b40ed79386210da6

# ecs__ssm: a container instance launched from the recommended ECS-optimized AMI registers with an agent version that does not match the one that AMI parameter publishes

> _Note: this issue was identified against the code base at commit `dba5b70597de77e326b5ce82b40ed79386210da6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeContainerInstances

## Description
Cause 1 of 1: the ECS container agent version a joined container instance reports is not the version the AWS-owned SSM parameter for that image publishes.

AWS: the public parameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended holds a JSON metadata document whose members include image_id (the AMI id of the recommended Amazon ECS-optimized Amazon Linux 2 image) and ecs_agent_version (the ECS container agent baked into THAT image). A host launched from that image_id therefore runs that agent, and when it registers, ECS reports it: Smithy (ecs, com.amazonaws.ecs) models ContainerInstance.versionInfo of shape VersionInfo whose member agentVersion is documented as 'The version number of the Amazon ECS container agent', and the instance's attributes carry ecs.ami-id naming the image it booted from. So for a host booted from the published image_id, DescribeContainerInstances must report versionInfo.agentVersion == the ecs_agent_version published alongside that image_id, and attributes['ecs.ami-id'] == that image_id (relation recorded by the check; the per-member semantics are from the model).

Emulator: the ecs.ami-id attribute matches the published image, but the agent version does not. The joined host reports (agentVersion, ecs.ami-id) = ('1.89.3', 'ami-00000010025a45fd0') while the recommended parameter publishes ecs_agent_version '1.97.0' for that very image id. The two concrete version strings are this emulator's own seeded values, not per-run noise: the defect is that the agentVersion attached at RegisterContainerInstance/DescribeContainerInstances is a constant chosen independently of the ECS-optimized-AMI metadata the SSM parameter store serves, so the two sources of truth disagree for every host.

Why: a client that pins or gates on the agent version (an agent-version precondition for a feature, an inventory reconciliation that joins DescribeContainerInstances.versionInfo.agentVersion against the published recommended-AMI metadata, or an upgrade check that compares the running agent to the recommended one) concludes that a freshly launched instance from the current recommended image is running an out-of-date agent, and will try to upgrade an image that is already current — or refuse to place work on it.

Fix: the ECS container-instance registration/representation — the agentVersion written into ContainerInstance.versionInfo must be derived from the ECS-optimized-AMI metadata the SSM public parameter serves for the instance's image (keyed by the instance's ecs.ami-id), so the two stay consistent, rather than from an unrelated hardcoded constant.

Traces: ecs__ssm.recommended-ecs-ami-joins-with-its-published-agent-while-a-host-denied-registration-never-joins (the denied-registration half of the same check behaves correctly: only the allowed host joins).

No open issue carries this check's replay key; the only neighbouring optimized-AMI issue, 20261216T215252Z-eks-ssm-the-eks-optimized-ami-public-parameter.md, is about EKS parameter resolution and does not cover it.

## Evidence
Suite report, '### ecs__ssm' 2/3 (67%), 1 failed, check NOT marked ALREADY FILED or OWNED:

[mismatch] ecs__ssm.recommended-ecs-ami-joins-with-its-published-agent-while-a-host-denied-registration-never-joins
  File "check_ecs__ssm_recommended_ecs_ami_joins_with_its_published_agent_while_a_host_denied_registration_never_joins.py", line 194, in run
    assert got == (published["ecs_agent_version"], ami)
  AssertionError: the joined host reports (agent, image) ('1.89.3', 'ami-00000010025a45fd0'); the parameter publishes ('1.97.0', 'ami-00000010025a45fd0')

Expected (AWS): DescribeContainerInstances(containerInstances=[the ARN that joined]) returns versionInfo.agentVersion equal to the ecs_agent_version member of the JSON value of /aws/service/ecs/optimized-ami/amazon-linux-2/recommended, and attributes['ecs.ami-id'] equal to that document's image_id.
Actual (emulator): attributes['ecs.ami-id'] matches, versionInfo.agentVersion does not — it is a fixed value unrelated to the published metadata. ('1.89.3' vs '1.97.0' and the ami id are this environment's seeded values filling the template; the requirement is the equality, not those strings.)

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ssm GetParameters(Names=['/aws/service/ecs/optimized-ami/amazon-linux-2/recommended', '/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id']); json.loads the recommended parameter's Value and read image_id and ecs_agent_version.
3. ecs CreateCluster; create an instance profile whose role grants ecs:RegisterContainerInstance plus the agent actions; ec2 RunInstances with ImageId = that image_id, InstanceType t3.micro and UserData 'echo ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config'.
4. Poll ecs ListContainerInstances + DescribeContainerInstances until a host reports versionInfo.agentVersion.
5. Compare versionInfo.agentVersion with the parameter's ecs_agent_version and attributes['ecs.ami-id'] with its image_id — the AMI id agrees, the agent version does not.
6. Re-replay check ecs__ssm.recommended-ecs-ami-joins-with-its-published-agent-while-a-host-denied-registration-never-joins.
