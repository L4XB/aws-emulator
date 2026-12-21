Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__ssm.recommended-ecs-ami-joins-with-its-published-agent-while-a-host-denied-registration-never-joins
Issue-Key: ecs__ssm.recommended-ecs-ami-joins-with-its-published-agent-while-a-host-denied-registration-never-joins|run#34|AssertionError|assert joined == [good], (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ecs__ssm: RegisterContainerInstance is not authorized, so a host whose role denies it still joins the cluster

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterContainerInstance

## Description
Cause 1 of 1: a container instance whose instance-profile role does not allow ecs:RegisterContainerInstance registers anyway.
AWS: recorded behavior only. Two hosts launched from the recommended ECS-optimized AMI into the same cluster, one with a role granting ecs:RegisterContainerInstance and one without, result in exactly one cluster member: the allowed host (which then reports the agent version and ecs.ami-id the SSM parameter publishes). The denied host never appears in ListContainerInstances, for the whole observation window.
Emulator: both hosts join — the cluster lists the denied instance as well as the allowed one.
Why: the IAM boundary that keeps unauthorized hosts out of a cluster does not exist, so capacity that AWS rejects is admitted; anything that verifies least-privilege on container-instance roles passes wrongly, and scheduling decisions are made over hosts that would never have registered.
Fix: the authorization check in the RegisterContainerInstance handler (evaluate the calling instance role's identity policy before registering).
Traces: ecs__ssm.recommended-ecs-ami-joins-with-its-published-agent-while-a-host-denied-registration-never-joins.

## Evidence
AssertionError: members were ['denied', 'allowed'] — ListContainerInstances reported both the host whose role omits ecs:RegisterContainerInstance and the allowed host; expected only the allowed host.

## Steps to Reproduce
Create a cluster; launch two instances from the /aws/service/ecs/optimized-ami/... recommended AMI into it, one with an instance-profile role granting ecs:RegisterContainerInstance plus the agent actions and one granting only the agent actions; then list the cluster's container instances. Re-run the check in trace_ids.
