Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer
Issue-Key: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing|run#20|AssertionError|assert (details.get("FailureStage"), details.get("FailureType")) == ("Invocation", "Action"), (
Issue-Key: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them|_poll#5|Timeout|return last
Issue-Key: ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer|<lambda>#5|Timeout|sent = _call_with_retry(lambda: ssm.send_command(
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 0aca573bb0aa42d604fdcec1cccf4b110d6fa462

# EC2/SSM: 2 net-new causes — an aws:createTags runbook step fails as FailureType 'Verification' instead of 'Action', and two in-guest network data-plane flows never settle

> _Note: this issue was identified against the code base at commit `0aca573bb0aa42d604fdcec1cccf4b110d6fa462`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomationExecution

## Description
Two distinct root causes under `### ec2__ssm`. A fixer must close both before submitting.

Cause 1 of 2: a runbook step whose EC2 call is refused is classified as a Verification failure, not an Action failure.
AWS: recorded behavior only — when an Automation document's `aws:createTags` step names a VPC that does not exist, EC2 refuses the CreateTags call, the step fails, and the step execution AWS reports carries `FailureDetails.FailureStage = "Invocation"` together with `FailureDetails.FailureType = "Action"`: the failure happened while invoking the step's action, not while verifying its result. Both members are fixed strings of the failure classification, not values from the request.
Emulator: reports the right stage but the wrong type — `FailureStage = "Invocation"` with `FailureType = "Verification"`.
Why: a client that branches on FailureType to tell an action error (the API call was refused — retryable or a request defect) from a verification error (the action ran but its post-condition did not hold) takes the wrong branch; runbook-failure dashboards and automation retry policies keyed on the type misreport every refused action step.
Fix: the SSM Automation step executor's failure classification — the FailureDetails it records when a step's underlying service call returns an error — and the GetAutomationExecution/DescribeAutomationStepExecutions serializer that surfaces it.
Traces: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing.

Cause 2 of 2: in-guest network data-plane flows that read packet delivery across a transit gateway and across security-group/prefix-list resolution never settle.
AWS: recorded behavior only — both flows launch managed nodes, send traffic between them with SSM Run Command, and read the result; AWS answers every call and the traffic either arrives or is dropped within the flow's own polling windows.
Emulator: neither check reaches an assertion — each is killed at the 60 s budget, so a call or a polled state in the flow never settles. Hypothesis: the in-guest command invocation or the instance/attachment state the flow waits on never reaches a terminal value, so the data-plane result is never observable.
Why: a client that provisions a transit-gateway path, or a security group resolved through a managed prefix list, and then waits for traffic to flow (or to stop flowing on a blackholed route) waits forever: neither the positive nor the negative delivery outcome is ever reported.
Fix: the EC2/SSM path these flows poll — the Run Command invocation state machine on a managed node and the transit-gateway/security-group forwarding state the guest observes; each must reach a terminal state.
Traces: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them; ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer. Open issues 20261115T000000Z-ec2-ssm-a-managed-nodes-guest-has-no-network-programs.md and 20261111T133150Z-ec2-ssm-4-net-new-causes-guests-never.md describe neighbouring guest-data-plane gaps but do not carry these two replay keys, so they do not cover them.

## Evidence
Cause 1 — ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing:
  assert (details.get('FailureStage'), details.get('FailureType')) == ('Invocation', 'Action')
  AssertionError: the step failed at 'Invocation'/'Verification'
  i.e. expected FailureType 'Action', got 'Verification' (FailureStage 'Invocation' is correct).

Cause 2 — both checks were killed before any assertion ran:
  ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them: 'Error: Check timed out after 60.0s'
  ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer: 'Error: Check timed out after 60.0s'
The recording settles both flows; the emulator never does, so no expected-vs-actual value pair exists — the non-settling is the divergence.

## Steps to Reproduce
Cause 1: register an Automation document with an `aws:createTags` step whose ResourceIds name a VPC id that does not exist, StartAutomationExecution on it, wait for the execution to fail, then read the step via DescribeAutomationStepExecutions/GetAutomationExecution and inspect FailureDetails: expected FailureStage='Invocation', FailureType='Action'; observed FailureType='Verification'. Also confirm nothing was tagged.

Cause 2: replay ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them and ec2__ssm.sg-resolution-prefix-list-and-reachability-analyzer. Each provisions two VPCs (or a security group resolved through a managed prefix list), launches managed nodes, and uses SSM Run Command in the guest to send traffic and read whether it arrives. Observe that the flow never completes within the 60 s budget.
