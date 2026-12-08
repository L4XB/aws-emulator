Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery
Issue-Key: autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery|_poll_for_message#26|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Commit: d3cdc3eb833ca7c473426cfa360f1f212d67d6fd

# autoscaling__ecs__elbv2: the ASG launch-event EventBridge pattern differential still reaches no verdict — an ASG scale-out produces neither an instance nor an 'EC2 Instance Launch Successful' delivery on its SQS target

> _Note: this issue was identified against the code base at commit `d3cdc3eb833ca7c473426cfa360f1f212d67d6fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetDesiredCapacity

## Description
One net-new cause under the autoscaling__ecs__elbv2 heading, grounded in the single failing check listed in trace_ids. The replay report did not mark it ALREADY FILED and did not mark it OWNED by any open issue. The only open issue in this service heading, 20261130T023848Z-autoscaling-ecs-elbv2-the-eventbridge-sqs-target-permission.md, is about the SQS target-PERMISSION differential for 'ECS Task State Change' and does not cover the Auto Scaling launch-event pattern differential below; several resolved issues (20261204T215718Z-autoscaling-ecs-elbv2-the-eventbridge-detail-type-pattern.md, 20261129T000556Z-autoscaling-ecs-elbv2-the-asg-launch-eventbridge-pattern.md, 20261122T172353Z-autoscaling-ecs-elbv2-the-asg-launch-event-delivery.md, 20261118T145001Z-autoscaling-ecs-elbv2-the-eventbridge-negative-delivery-differential-4fe289.md) claimed this scenario, and a resolved issue never covers a live failure, so the cause is re-grounded in the failure observed in this run. The failure is a budget cut-off, not a refusal, so this is not opened as a REOPENS.

Cause 1 of 1: an Auto Scaling scale-out never becomes observable end-to-end — neither the launched instance nor the group's lifecycle event on an EventBridge rule's SQS target — so the pattern differential (a rule whose detail-type is wrong must deliver nothing, the same rule with the corrected detail-type must deliver the next launch) reaches no verdict. Failing check id: autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery.

AWS: Smithy (autoscaling) models SetDesiredCapacity (AutoScalingGroupName @required, DesiredCapacity @required, HonorCooldown) and DescribeAutoScalingGroups, but models nothing about eventing, so the envelope below is recorded/documented behavior only (Auto Scaling, 'Use EventBridge to handle Auto Scaling events'). Recorded behavior: a group created with MinSize 0 / DesiredCapacity 0 and a launch template, after SetDesiredCapacity DesiredCapacity=1, launches one instance that appears in DescribeAutoScalingGroups.AutoScalingGroups[0].Instances, and the group publishes to the default event bus an envelope with source 'aws.autoscaling', detail-type 'EC2 Instance Launch Successful' and detail.AutoScalingGroupName equal to the group name from the request. An ENABLED rule whose pattern requires detail-type 'EC2 Instance Terminate Successful' matches no part of that launch envelope, so an SQS target with an events.amazonaws.com sqs:SendMessage policy receives nothing; PutRule on the SAME rule name with detail-type 'EC2 Instance Launch Successful' then makes the next scale-out's launch envelope arrive on that queue, with detail-type exactly 'EC2 Instance Launch Successful'.

Emulator: the check is killed at the 60 s replay budget — 'Error: Check timed out after 60.0s' — with no assertion reached, so none of the three legs (scale-out, non-delivery on the mismatched pattern, delivery after the pattern is corrected) produces a verdict. Hypothesis: the scale-out never materialises an entry in DescribeAutoScalingGroups.Instances (the check's own 120 s wait for 'ASG launched an instance'), and/or no 'aws.autoscaling' envelope is ever published to the default bus, so the positive-control poll (120 s) also never sees a message. Stated for the fixer's benefit, not as the defect: the negative leg deliberately drains for a fixed 60 s before concluding non-delivery, so this check only fits inside the 60 s replay budget when every other step is near-instant; a fix must make both the instance registration and the launch-event delivery observable promptly.

Why: Auto Scaling lifecycle events are the supported push mechanism for reacting to capacity changes (notify a queue or Lambda when an instance launches or terminates). Against the emulator no rule ever fires, so a client waiting for 'EC2 Instance Launch Successful' blocks forever; worse, because every rule is silent, the correct behaviour (a mismatched detail-type delivering nothing) is indistinguishable from a bus that publishes nothing at all, so pattern filtering can never be validated.

Fix: the Auto Scaling group's scale-out path (recording the launched instance on the group so DescribeAutoScalingGroups reports it) and the autoscaling→EventBridge emitter for source 'aws.autoscaling' / detail-type 'EC2 Instance Launch Successful' (and 'EC2 Instance Terminate Successful') with detail.AutoScalingGroupName, plus the EventBridge rule-matching and SQS target-delivery path that must route matched envelopes to the queue.

Traces: autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery.

## Evidence
Failing check: [mismatch] autoscaling__ecs__elbv2.autoscaling-event-rule-mismatched-pattern-no-delivery
Reported detail: 'Error: Check timed out after 60.0s' (no assertion reached; check-internal budgets: 120 s for the ASG to launch an instance, 60 s negative drain, 180 s for the scale-in, 120 s for the positive-control delivery).

Expected (AWS): after SetDesiredCapacity(DesiredCapacity=1) on a MinSize 0 group, DescribeAutoScalingGroups reports at least one entry in Instances; the queue behind a rule scoped to detail-type 'EC2 Instance Terminate Successful' stays empty; after PutRule replaces that rule's pattern with {"source":["aws.autoscaling"],"detail-type":["EC2 Instance Launch Successful"],"detail":{"AutoScalingGroupName":[<group>]}} and the group is scaled 0 -> 1 again, the queue receives one envelope whose detail-type is 'EC2 Instance Launch Successful' and whose detail.AutoScalingGroupName is the group name from the request.

Actual (emulator): the run is cut off at the 60 s replay budget; no instance/event observation is ever asserted and the target queue is never observed to receive an 'aws.autoscaling' envelope.

## Steps to Reproduce
1. Build and boot the emulator.
2. ec2 create-launch-template with an AL2023 image id (from ssm get-parameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64) and InstanceType t3.micro.
3. autoscaling create-auto-scaling-group with that launch template ($Latest), MinSize 0, MaxSize 2, DesiredCapacity 0, VPCZoneIdentifier = a subnet of the shared VPC.
4. sqs create-queue; read its QueueArn; events put-rule --state ENABLED with pattern {"source":["aws.autoscaling"],"detail-type":["EC2 Instance Terminate Successful"],"detail":{"AutoScalingGroupName":[<group>]}}; sqs set-queue-attributes with a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on the queue ARN with Condition ArnEquals aws:SourceArn = the rule ARN; events put-targets with that queue as target Id 1.
5. autoscaling set-desired-capacity --desired-capacity 1 --no-honor-cooldown, then poll describe-auto-scaling-groups until Instances is non-empty. Observe whether an instance is ever recorded.
6. Poll sqs receive-message for up to 60 s: no envelope must arrive (mismatched detail-type).
7. events put-rule on the SAME rule name with detail-type 'EC2 Instance Launch Successful'; scale to 0 and wait for Instances to empty; drain the queue; set-desired-capacity 1 again and poll receive-message. Observe that no envelope with detail-type 'EC2 Instance Launch Successful' ever arrives.
