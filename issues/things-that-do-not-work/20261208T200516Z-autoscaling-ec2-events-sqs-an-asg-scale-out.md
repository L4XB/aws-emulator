Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name
Issue-Key: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name|_drain_raw#20|Timeout|msgs = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10,
Issue-Commit: 9145146c978f5383dc32b31e7188a9936b67d152

# autoscaling__ec2__events__sqs: an ASG scale-out publishes no 'EC2 Instance Launch Successful' envelope to the default event bus, so the detail.AutoScalingGroupName rule-filter differential reaches no verdict

> _Note: this issue was identified against the code base at commit `9145146c978f5383dc32b31e7188a9936b67d152`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetDesiredCapacity

## Description
One net-new cause under the `autoscaling__ec2__events__sqs` heading, grounded in the failing check listed in trace_ids. The replay report did not mark it "ALREADY FILED" and did not mark it "OWNED by" any open issue, and there is no open issue under this service heading at all.

Cause 1 of 1: two Auto Scaling groups created with DesiredCapacity=1 never produce an observable launch event on an EventBridge rule's SQS target, so the whole filtering differential (a rule pinned to detail.AutoScalingGroupName of group A must receive A's launch event and never a sibling group B's, while a prefix-filtered control rule must receive BOTH, as ONE event per launch with the same event id reaching both rules) reaches no verdict. Failing check id: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name.

AWS: Smithy (com.amazonaws.autoscaling#AutoScaling_2011_01_01) models CreateAutoScalingGroup, DescribeAutoScalingGroups and SetDesiredCapacity (SetDesiredCapacityType: AutoScalingGroupName @required XmlStringMaxLen255, DesiredCapacity @required, optional HonorCooldown; errors ScalingActivityInProgressFault 400 and ResourceContentionFault 500), but models NOTHING about eventing, so the envelope contract below is recorded/documented behavior only (EC2 Auto Scaling User Guide, "Use EventBridge to handle Auto Scaling events"). Recorded behavior: a group created with MinSize 0 / MaxSize 1 / DesiredCapacity 1 and a launch template launches one instance that appears in DescribeAutoScalingGroups.AutoScalingGroups[0].Instances, and the group publishes to the DEFAULT event bus one envelope per launch with source "aws.autoscaling", detail-type "EC2 Instance Launch Successful", detail.AutoScalingGroupName equal to the group name, detail.EC2InstanceId equal to the id the group lists, and resources exactly the group's AutoScalingGroupARN plus arn:aws:ec2:<region>:<account>:instance/<that instance id> (region and account from the caller, never literal values from one run). An ENABLED rule whose pattern requires detail.AutoScalingGroupName == [group A] matches A's envelope only, so its SQS target (with an events.amazonaws.com sqs:SendMessage policy) receives A's launch event and never B's; a rule whose pattern matches detail.AutoScalingGroupName with {"prefix": <shared prefix>} receives both groups' envelopes. One launch is ONE event: the id delivered to the pinned rule's queue is the same id delivered to the control rule's queue, and distinct launches carry distinct ids. Envelope scalars follow the bus contract: a UUID id, an ISO-8601 second-resolution time, the caller's account and region.

Emulator: the check is killed at the 60 s replay budget — "Error: Check timed out after 60.0s" — with no assertion reached, so neither the positive deliveries, nor the negative (group B must not match the pinned rule), nor the single-event-id property produces a verdict. Hypothesis: no "aws.autoscaling" envelope is ever published for a launch, so the check's first collection — the control queue receiving launch events for BOTH groups, with its own 600 s drain budget — never satisfies and consumes the entire window; a sibling cause may be that the scale-out never records an instance on the group at all.

Why: Auto Scaling lifecycle events on the default bus are the supported push mechanism for reacting to capacity changes, and per-group rule filtering is how a client routes one group's launches to one consumer. Against the emulator no rule ever fires, so a consumer waiting for "EC2 Instance Launch Successful" blocks forever; worse, because every rule is silent, correct filtering (the sibling group not matching) is indistinguishable from a bus that publishes nothing at all, and fan-out identity (one launch = one event id seen by every matching rule) can never be validated.

Fix: the Auto Scaling group's scale-out path (recording the launched instance so DescribeAutoScalingGroups reports it) and the autoscaling -> EventBridge emitter for source "aws.autoscaling" / detail-type "EC2 Instance Launch Successful" (with detail.AutoScalingGroupName, detail.EC2InstanceId and the group+instance ARNs in resources, one envelope with one id per launch), plus the EventBridge rule-matching path for `detail` equality and `prefix` patterns and its SQS target delivery.

Traces: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name. Related but NOT covering (different service heading and different check; it does not carry this check's replay key): open issue 20261208T152337Z-autoscaling-ecs-elbv2-the-asg-launch-event-eventbridge.md, which grounds the same emitter gap in the detail-type pattern differential.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 475/486 checks passed (97.7%), 10 mismatched + 1 errored; the emulator is up and answering (autoscaling__ec2__events__sqs 4/5, autoscaling__ec2 35/35), so this is a fidelity gap and not a bootstrap failure.

Failing check: [mismatch] autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name
Reported detail: "Error: Check timed out after 60.0s" — no assertion reached. The check's own drain budget is 600 s and its per-group instance poll 300 s, both far above the replay cap, so the run never got past its first collection (the control queue receiving launch events for both groups).

Expected (AWS): with two groups A and B sharing a name prefix, each MinSize 0 / MaxSize 1 / DesiredCapacity 1 on its own launch template, and two ENABLED rules with SQS targets —
  * rule 1 pattern {"source":["aws.autoscaling"],"detail-type":["EC2 Instance Launch Successful"],"detail":{"AutoScalingGroupName":[<A>]}} -> its queue receives A's launch envelope and NOTHING for B;
  * rule 2 pattern with detail.AutoScalingGroupName [{"prefix": <shared prefix>}] -> its queue receives BOTH groups' launch envelopes;
  * for each group, detail.EC2InstanceId equals the id DescribeAutoScalingGroups lists for it, and resources == {the group's AutoScalingGroupARN, arn:aws:ec2:<region>:<account>:instance/<that id>};
  * A's launch reaches both rules as ONE event: the id set seen on rule 1's queue equals the id set seen on rule 2's queue for A, and all delivered ids are distinct.

Actual (emulator): the replay is cut off at the 60 s cap; no "aws.autoscaling" envelope is ever observed on either queue, so none of the above (delivery, non-delivery for the sibling group, detail/resources contents, shared event id) is compared.

## Steps to Reproduce
1. Build and boot the emulator.
2. ec2 create-vpc 10.93.0.0/16 and one subnet 10.93.1.0/24 in an AZ that offers t3.micro; ssm get-parameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 for the AMI; ec2 create-launch-template per group with that ImageId, InstanceType t3.micro and instance tag sim2real-asg=<group name>.
3. sqs create-queue twice (filtered, control); read each QueueArn; events put-rule --state ENABLED with (a) {"$or":[{"source":["aws.autoscaling"],"detail-type":["EC2 Instance Launch Successful"],"detail":{"AutoScalingGroupName":[<group A>]}},{"source":["sim2real.control"],"detail":{"nonce":[<nonce>]}}]} for the filtered queue and (b) the same with "AutoScalingGroupName":[{"prefix":"<shared prefix>-"}] for the control queue; events put-targets each queue; sqs set-queue-attributes with a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on the queue ARN.
4. Confirm both rules are live by events put-events of a "sim2real.control" event carrying each rule's nonce and draining it off the matching queue.
5. autoscaling create-auto-scaling-group for group A and group B: MinSize 0, MaxSize 1, DesiredCapacity 1, LaunchTemplate=<that group's template, $Latest>, VPCZoneIdentifier=<the subnet>.
6. Poll sqs receive-message on the control queue until envelopes with detail.AutoScalingGroupName for BOTH A and B have arrived. Observe that no "aws.autoscaling" envelope ever arrives.
7. Poll sqs receive-message on the filtered queue: exactly A's launch envelope must arrive and B's must never arrive; compare the envelope's detail.EC2InstanceId with autoscaling describe-auto-scaling-groups' Instances for that group, its resources with {group ARN, instance ARN}, and the event id on both queues for A's launch (must be identical).
Against the emulator the run reaches no verdict and is killed at the 60 s replay cap.
