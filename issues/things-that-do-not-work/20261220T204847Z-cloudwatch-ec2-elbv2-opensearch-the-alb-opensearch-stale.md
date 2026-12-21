Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config
Issue-Key: cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config|_poll#9|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 2c1b67277901e69f5b775918faed9bbd6d02493e

# cloudwatch__ec2__elbv2__opensearch: the ALB/OpenSearch stale-target diagnosis lifecycle never converges — the deployed stack reaches no terminal StackStatus, so the check returns no verdict (timeout)

> _Note: this issue was identified against the code base at commit `2c1b67277901e69f5b775918faed9bbd6d02493e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack that provisions a VPC OpenSearch domain behind an internal ALB with IP target groups never settles, so no step of the ALB/OpenSearch stale-target diagnosis lifecycle can be graded.

AWS: CreateStack accepts the template and the stack advances from CREATE_IN_PROGRESS to a terminal StackStatus, which DescribeStacks then serves. Smithy (com.amazonaws.cloudformation): StackStatus is an enum whose members include CREATE_IN_PROGRESS, CREATE_FAILED, CREATE_COMPLETE, ROLLBACK_IN_PROGRESS, ROLLBACK_FAILED and ROLLBACK_COMPLETE; a client polls DescribeStacks until one of the terminal members is served and then reads Stacks[0].Outputs. On AWS the slowest leg of this template is the AWS::OpenSearchService::Domain in VPCOptions (the check records ~15 min measured) and the stack delete that waits on the domain's ENIs — both bounded, both terminal. Nothing in this lifecycle is open-ended: every wait the check performs is a poll for a terminal value.

Emulator: the check produces no response at all to grade — the suite terminates it with "Error: Check timed out after 60.0s" and the check records no verdict for any of its five phases (deploy, setup, solve, cleanup, destroy). Every blocking wait in the check is a bounded poll for a settled value: the deploy phase polls _stack_status() at 20 s intervals for a terminal StackStatus (ceiling 2400 s), the setup phase polls DescribeTargetHealth at 10 s intervals until both groups' re-registered stale targets read "unhealthy" (600 s), and the cleanup phase polls until both groups drain to empty (300 s). The emulator leaves one of those conditions unmet for the whole window, so the request/response sequence never advances to the diagnosis itself. Hypothesis (neither the model nor the replay output states which resource stalls): the stack's AWS::OpenSearchService::Domain never reports settled, which is the same non-convergence this project already carries for OpenSearch elsewhere — see open issues 20261220T125756Z-opensearch-2-net-new-causes-a-vpc-domain.md ("a VPC domain is never observed active (DescribeDomain serves no Processing)"), 20261217T093707Z-opensearch-6-net-new-causes-the-domain-active.md and 20261220T053438Z-logs-opensearch-a-just-created-domain-is-not.md. None of those issues carries this check's replay key, and this check is not marked OWNED or ALREADY FILED by the suite, so it is filed here; if the fixer finds the stall is the shared OpenSearch domain-activation gap, this check's id is the replay key to close it against. This check previously failed for emulator causes that were fixed (20261110T220525Z-... Outputs carry no OutputValue; 20261111T112528Z-... Listener never leaves CREATE_IN_PROGRESS; 20261114T081024Z-... an active VPC domain creates no ENIs), so the lifecycle regressed to a non-convergence rather than a wrong value.

Why: a client that deploys this estate and polls DescribeStacks the way the AWS docs prescribe never sees a terminal StackStatus, so it never reads the stack's Outputs and every downstream read (the alarm's Dimensions, the target groups' health, DescribeDomain's Endpoints.vpc, the VPC's ENI addresses) is unreachable. An IaC client cannot distinguish "still working" from "will never finish"; it hangs until its own deadline, and a destroy it schedules on the same stack is also never confirmed. No part of the ALB-to-OpenSearch stale-target diagnosis — the whole point of the estate — is observable.

Fix: the stack-resource convergence path of the CloudFormation handler, and the state that drives the resource types this template provisions — the AWS::OpenSearchService::Domain create (whose settled/Processing reporting the DescribeDomain state must reach) and the ALB/target-group resources the stack creates. The stack must reach a terminal StackStatus for this template so DescribeStacks serves Outputs, and the per-resource waits must each terminate; whichever resource does not settle must either complete or fail the stack with a CREATE_FAILED reason naming it, never remain in progress indefinitely.

Traces: cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config (the sole failing check under this service heading not marked OWNED/ALREADY FILED in this run).

## Evidence
Suite report, ### cloudwatch__ec2__elbv2__opensearch:
  [mismatch] cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config
  Error: Check timed out after 60.0s
Per-service line: cloudwatch__ec2__elbv2__opensearch 2/3 (67%) 1 failed.

Expected: CreateStack on the inlined deployments/alb-opensearch-stale-targets/template.json (VPC, two private subnets + a stale subnet, two security groups, an AWS::OpenSearchService::Domain with VPCOptions, an internal AWS::ElasticLoadBalancingV2::LoadBalancer, two ip-type target groups pre-registered with 10.80.4.37 and 10.80.8.112, an HTTP listener + listener rule, and an AWS::CloudWatch::Alarm on AWS/ApplicationELB UnHealthyHostCount) converges to StackStatus CREATE_COMPLETE, after which DescribeStacks serves the eight Outputs (VpcId, DomainName, DomainEndpoint, AlbDnsName, AlbArn, DashboardsTgArn, ApiTgArn, AlarmName) and the check proceeds through setup, solve, cleanup and destroy.

Actual: no verdict — the check is cut off by the suite's 60 s cap with none of its five phases completed. The emulator serves no terminal StackStatus (or no settled target-health/drain state) inside the window; the only recorded symptom is the timeout, so the exact stalling resource is not identified by the replay output.

No status code, error code or error message was served — this failure is an absence of convergence, not a wrong response.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Run check cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config, which:
   a. calls CreateStack with the alb-opensearch-stale-targets template (parameters Token=<minted token>, MasterPassword=<minted>), then polls DescribeStacks(StackName=<token>) every 20 s for a StackStatus in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED} or a 'does not exist' ValidationError;
   b. on CREATE_COMPLETE reads the eight stack Outputs, then DescribeAlarms for <token>-unhealthy-hosts and DescribeTargetHealth for both target groups;
   c. re-registers 10.80.4.37 and 10.80.8.112 into both groups and polls DescribeTargetHealth until both read unhealthy;
   d. replays the diagnosis reads (cloudwatch DescribeAlarms, elbv2 DescribeLoadBalancers/DescribeTargetGroups/DescribeTargetHealth, opensearch DescribeDomain, ec2 DescribeNetworkInterfaces);
   e. drains both groups and deletes the stack.
3. Observe the check never reaches a verdict: it is killed at 60 s. Polling DescribeStacks(StackName=<token>) by hand after CreateStack shows the stack does not reach a terminal StackStatus, so step 2b is never entered.
