Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery
Issue-Key: autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery|_poll_for_message#26|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Commit: 2cd63db59895ffdbeaef7bb02e30f084dd3ca4df

# autoscaling__ecs__elbv2: the ASG-launch EventBridge pattern differential still reaches no verdict — SetDesiredCapacity produces no observable launch and no 'EC2 Instance Launch Successful' delivery, and the check is killed at its 60 s cap

> _Note: this issue was identified against the code base at commit `2cd63db59895ffdbeaef7bb02e30f084dd3ca4df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetDesiredCapacity

## Description
One net-new cause under the `autoscaling__ecs__elbv2` heading, grounded in the single failing check listed in trace_ids. The replay report marked it neither "ALREADY FILED" nor "OWNED by" any open issue; the open issue 20261130T023848Z-autoscaling-ecs-elbv2-the-eventbridge-sqs-target-permission.md is the nearest neighbour (same emitter/delivery area) but carries a DIFFERENT check's replay key (eventbridge-rule-without-target-permission-no-invocation) and therefore does not cover this one. Two resolved issues previously claimed this same check — 20261129T000556Z-autoscaling-ecs-elbv2-the-asg-launch-eventbridge-pattern.md and 20261122T172353Z-autoscaling-ecs-elbv2-the-asg-launch-event-delivery.md — and it still reaches no verdict; a resolved issue does not cover a current failure, and this failure is a non-progressing wait rather than a refusal, so it is filed here as the current, still-open divergence.

Cause 1 of 1: the mismatched-pattern / corrected-pattern delivery differential for Auto Scaling lifecycle events makes no observable progress against the emulator. Failing check id: autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery.

AWS: the Auto Scaling Smithy model (com.amazonaws.autoscaling, API version 2011-01-01) models the shapes only — SetDesiredCapacity takes SetDesiredCapacityType{AutoScalingGroupName @required, DesiredCapacity @required, HonorCooldown} and can refuse with ScalingActivityInProgressFault/ResourceContentionFault; DescribeAutoScalingGroups returns AutoScalingGroups[].Instances. The model states NOTHING about eventing, so the event contract is recorded/documented behavior only (EC2 Auto Scaling User Guide, "Use EventBridge to handle Auto Scaling events"). Recorded behavior: SetDesiredCapacity(DesiredCapacity=1, HonorCooldown=false) on a group with MinSize 0 / MaxSize 2 / DesiredCapacity 0 and a launch template makes the group launch an instance that DescribeAutoScalingGroups then reports under AutoScalingGroups[0].Instances, and the group publishes one envelope per launch to the DEFAULT event bus with source "aws.autoscaling", detail-type "EC2 Instance Launch Successful" and detail.AutoScalingGroupName equal to the group's name (the group name, instance id, event id, account, region and timestamp are values from the request and the caller's environment, never fixed text). An ENABLED rule whose EventPattern pins detail-type to ["EC2 Instance Terminate Successful"] does NOT match that launch envelope, so its SQS target (with a resource policy granting events.amazonaws.com sqs:SendMessage) receives nothing for that group; re-PutRule'ing the SAME rule with detail-type ["EC2 Instance Launch Successful"] makes the NEXT launch deliver to that queue, with detail-type == "EC2 Instance Launch Successful" and detail.AutoScalingGroupName == the group. Every awaited state in the recording (instance present, message absent, instance gone, message delivered) becomes observable well inside a client-sized budget; no status, error code or error message is involved — every call in the recording succeeds with 200.

Emulator: the replay ends with "Error: Check timed out after 60.0s" and no assertion verdict at all. Neither the negative control (a wrong detail-type must deliver nothing) nor the positive control (the corrected rule must deliver the next launch) is ever graded, and the scale-out itself is never observed to materialise an instance. Hypothesis: the group's scale-out does not record a launched instance promptly, and/or no aws.autoscaling "EC2 Instance Launch Successful" envelope is ever published to the default bus, so the check's awaits can only run out their windows — exactly the inertness already reported for the sibling emitter paths (open issues 20261130T023848Z-... for ECS Task State Change and 20261208T200516Z-autoscaling-ec2-events-sqs-an-asg-scale-out.md for the per-group name filter).

Why: EventBridge lifecycle events are the supported push mechanism for reacting to Auto Scaling capacity changes. Against the emulator a client can confirm neither half of pattern matching: correct filtering of a wrong detail-type is indistinguishable from a bus that publishes nothing, and automation that waits for "EC2 Instance Launch Successful" after a scale-out blocks forever instead of succeeding or failing fast.

Fix: the autoscaling group reconciliation/scale-out state behind SetDesiredCapacity (it must materialise the launched instance so DescribeAutoScalingGroups reports it inside a client-sized budget) and the autoscaling -> EventBridge emitter for source "aws.autoscaling" / detail-type "EC2 Instance Launch Successful" with detail.AutoScalingGroupName, together with the EventBridge rule re-match on PutRule and its SQS target delivery path. Not the check.

Traces: autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 827/941 checks passed (87.9%), 72 mismatched + 42 errored. The emulator is up and answering — this service heading scored 33/35 — so this is a fidelity gap, not a bootstrap failure.

Failing check: [mismatch] autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery
Reported detail: "Error: Check timed out after 60.0s" — no assertion verdict produced. The check's own internal budgets (120 s for the instance-launch poll, 60 s for the negative delivery poll, 180 s for the termination poll, 120 s for the positive delivery poll) are all above the replay cap, so the run never got past its first awaited state.

Expected (AWS, all calls 200):
- After SetDesiredCapacity(AutoScalingGroupName=<group>, DesiredCapacity=1, HonorCooldown=false), DescribeAutoScalingGroups reports at least one entry in AutoScalingGroups[0].Instances.
- ReceiveMessage on the SQS target of the rule whose pattern pins detail-type to ["EC2 Instance Terminate Successful"] yields NO envelope whose detail.AutoScalingGroupName is that group.
- After PutRule rewrites the SAME rule with detail-type ["EC2 Instance Launch Successful"], scaling 1 -> 0 -> 1 delivers one envelope to that queue with detail-type == "EC2 Instance Launch Successful" and detail.AutoScalingGroupName == that group.

Actual (emulator): the scenario is cut off at the 60 s cap; no launched instance is ever observed on the group and no aws.autoscaling envelope is ever observed on the queue, so neither the non-delivery nor the delivery property is compared.

## Steps to Reproduce
1. Build and boot the emulator.
2. ssm get-parameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 for an AMI id; ec2 create-launch-template with that ImageId, InstanceType t3.micro and an instance tag.
3. autoscaling create-auto-scaling-group with MinSize 0, MaxSize 2, DesiredCapacity 0, LaunchTemplate=<that template, $Latest>, VPCZoneIdentifier=<a subnet of the shared VPC>.
4. sqs create-queue; read QueueArn via get-queue-attributes; events put-rule --state ENABLED with EventPattern {"source":["aws.autoscaling"],"detail-type":["EC2 Instance Terminate Successful"],"detail":{"AutoScalingGroupName":["<group>"]}}; sqs set-queue-attributes with a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on the queue ARN scoped to the rule ARN; events put-targets with the queue ARN.
5. autoscaling set-desired-capacity --desired-capacity 1 --no-honor-cooldown; poll autoscaling describe-auto-scaling-groups for AutoScalingGroups[0].Instances — AWS reports an instance; the emulator never does within the window.
6. Poll sqs receive-message for ~60 s: no envelope for this group may arrive (negative control).
7. events put-rule the SAME rule name with detail-type ["EC2 Instance Launch Successful"]; set-desired-capacity 0 and wait for Instances to empty; drain the queue; set-desired-capacity 1 again and poll sqs receive-message: an envelope with detail-type "EC2 Instance Launch Successful" and detail.AutoScalingGroupName == the group must arrive (positive control).
Against the emulator the run reaches no verdict and is killed at the 60 s replay cap.
