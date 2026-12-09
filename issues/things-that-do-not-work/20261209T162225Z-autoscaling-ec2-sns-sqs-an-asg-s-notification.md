Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-launch-and-terminate-name-the-exact-instance autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-test-notification-reaches-only-the-configured-topic
Issue-Key: autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-launch-and-terminate-name-the-exact-instance|_drain#3|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10,
Issue-Key: autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-test-notification-reaches-only-the-configured-topic|_drain#3|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10,
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# autoscaling__ec2__sns__sqs: an ASG's notification configuration never publishes to its SNS topic — neither EC2_INSTANCE_LAUNCH/_TERMINATE nor TEST_NOTIFICATION ever reaches a subscribed queue

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutNotificationConfiguration

## Description
One net-new root cause, grounded in the two failing checks under the `autoscaling__ec2__sns__sqs` heading. Both are cut off at the harness's 60 s ceiling with no verdict, which is how a never-arriving notification presents: each check polls a queue subscribed to the configured topic until the budget runs out. The Auto Scaling Smithy model was not readable from this checkout (the expected services/service-com-amazonaws-autoscaling-autoscaling/smithy-model/*.json path did not resolve), so AWS's side is recorded behavior only.

--- Cause 1 of 1: a group's notification configuration publishes nothing to its topic ---
AWS: recorded behavior only. PutNotificationConfiguration on an Auto Scaling group binds notification types to an SNS TopicARN, and AWS then publishes to that topic: (a) configuring a notification type immediately delivers an autoscaling TEST_NOTIFICATION message naming the group, to the configured topic ALONE — a second live topic→queue pipe that is not yet configured receives nothing, and configuring it too then delivers to its queue as well, while removing the configurations one at a time leaves exactly the remaining one listed by DescribeNotificationConfigurations and then none; and (b) driving the group 0 → 1 → 0 publishes an EC2_INSTANCE_LAUNCH and then an EC2_INSTANCE_TERMINATE notification, each naming the exact instance the group moved and an ActivityId that appears in the group's scaling history, with the terminated instance really shutting-down/terminated in EC2.
Emulator: nothing is ever delivered to the subscribed queue. Both checks run to the 60 s cap waiting for the first message — the launch/terminate pair in one case, the TEST_NOTIFICATION in the other — so no verdict is reached on the notification body, the instance identity, the ActivityId, or the topic-isolation differential.
Why: Auto Scaling notifications are the documented way to observe group activity out-of-band. A client subscribing a queue to the configured topic receives nothing, so lifecycle-driven workflows (fleet bookkeeping, draining, external orchestration) never fire, and because the delivery is silent there is no error for the client to react to. The topic-isolation leg is also unobservable, so a mis-configured group cannot be distinguished from a correct one.
Fix: the Auto Scaling notification-publishing component — PutNotificationConfiguration must publish the TEST_NOTIFICATION to the configured topic at configuration time, and the scaling-activity path must publish EC2_INSTANCE_LAUNCH/EC2_INSTANCE_TERMINATE notifications carrying the moved instance id, the group name and the activity's ActivityId, to the configured topics only. Related but distinct open issue: 20261208T200516Z-autoscaling-ec2-events-sqs-an-asg-scale-out.md covers the missing 'EC2 Instance Launch Successful' envelope on the EventBridge default bus; that is a different delivery path (EventBridge, not the group's own SNS notification configuration) and does not cover this cause.
Traces: autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-launch-and-terminate-name-the-exact-instance, autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-test-notification-reaches-only-the-configured-topic.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): autoscaling__ec2__sns__sqs 0/2 (0%), 2 failed. Neither check is marked ALREADY FILED or OWNED.

  [mismatch] autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-launch-and-terminate-name-the-exact-instance
    Error: Check timed out after 60.0s
    The check scales the group 0 → 1 → 0 and polls the queue subscribed to the configured topic for EC2_INSTANCE_LAUNCH then EC2_INSTANCE_TERMINATE, each naming the exact instance moved and an ActivityId from the group's scaling history.

  [mismatch] autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-test-notification-reaches-only-the-configured-topic
    Error: Check timed out after 60.0s
    The check configures one of two live topic→queue pipes and polls for a TEST_NOTIFICATION naming the group on that queue alone, then configures the second, then removes the configurations one at a time.

Both checks consume their whole budget in the observation loop, i.e. the awaited notification never arrives; no status, error code or message is produced by the emulator for either, because no refusal is involved — the publish simply does not happen. The timeout is the emulator's: the harness reached the cap waiting on an SQS receive against a queue the emulator serves.

## Steps to Reproduce
1. git clone the repo and let the behavioral suite build and boot the emulator.
2. Replay the behavioral suite (simparity-behavioral-aws-v1) and look at the `### autoscaling__ec2__sns__sqs` section.
3. Re-replay autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-test-notification-reaches-only-the-configured-topic: create two SNS topics each with an SQS queue subscribed and a policy allowing the topic to send, create an Auto Scaling group, then PutNotificationConfiguration binding the group's notification types to the FIRST topic. A TEST_NOTIFICATION naming the group must arrive on the first queue and NOT on the second; configuring the second topic must then deliver to its queue too; deleting the notification configurations one at a time must leave exactly the remaining one in DescribeNotificationConfigurations, then none.
4. Re-replay autoscaling__ec2__sns__sqs.deep-autoscaling-3-asg-notify-launch-and-terminate-name-the-exact-instance: with a notification configuration in place, drive the group's desired capacity 0 → 1 → 0. An EC2_INSTANCE_LAUNCH and then an EC2_INSTANCE_TERMINATE notification must arrive on the subscribed queue, each naming the instance the group actually moved and an ActivityId present in DescribeScalingActivities, and the terminated instance must read shutting-down/terminated in EC2.
5. Both checks must reach a verdict inside the 60 s harness budget rather than being cut off in the receive loop.
