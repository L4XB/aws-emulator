Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once
Issue-Key: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once|_poll#7|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: 7fb661ffa5f1c580881e499c969f66d2a1256a67

# ec2__s3__sqs__ssm: the two-worker SQS race scenario reaches no verdict — the whole deploy/poll/run walk is cut off at the 60 s cap, so 'every job written exactly once' is unobservable

> _Note: this issue was identified against the code base at commit `7fb661ffa5f1c580881e499c969f66d2a1256a67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
1 net-new root cause (Cause 1 of 1). The failing check is marked neither ALREADY FILED nor OWNED in the replay report, so no open issue carries its replay key.

Already filed and NOT attributed to this failure: 20261209T035614Z-ec2-s3-sqs-ssm-the-in-guest-data.md (open) owns the three sibling checks of this family (s3pointer-guest..., sqsjob-poisoned-job..., sqsjob-worker-drains-queue...) and 20261114T172248Z-ec2-s3-sqs-ssm-aws-runshellscript-invocations-that.md (open) owns sqsrace-poisoned-job-writes-no-result-object-and-lands-in-dlq; both describe the in-guest data path and AWS-RunShellScript invocations, and neither carries this check id. 20261111T040849Z-ec2-s3-sqs-ssm-a-launched-ec2-instance-never-comes-online-in.md is marked FIXED and did carry this check id; this check still does not reach a verdict, but it is cut off by the harness cap rather than refused, so it is reported here as its own work item rather than as a reopening of that refusal.

Cause 1 of 1: the instance-hosted SQS worker scenario produces no observable step inside the check's budget, so neither the visibility-timeout partition nor the exactly-once result-object contract can be observed. Failing check: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once.
AWS: recorded behavior only — EC2, SSM, SQS and S3 model none of this end-to-end wiring, and the check cites AWS's visibility-timeout documentation (https://docs.aws.amazon.com/AWSSimpleQueueService/latest/SQSDeveloperGuide/sqs-visibility-timeout.html) for the behavior it grades. What the recording shows AWS doing: two t3.micro instances launched from the AL2023 AMI named by /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 with an AmazonSSMManagedInstanceCore profile become SSM-managed (DescribeInstanceInformation PingStatus 'Online'); SendCommand invocations on them settle in a terminal status; a message one worker holds is reported by GetQueueAttributes as 0 visible / 1 not-visible and the other worker long-polling the same queue receives nothing; ChangeMessageVisibility with a malformed receipt handle is refused ReceiptHandleIsInvalid 'The input receipt handle is invalid.' and releases nothing, while the real handle at VisibilityTimeout 0 makes the SAME message visible to the other worker; and across 12 jobs the two workers' conditional PutObject (If-None-Match: *) writes each result key exactly once, so the versioned bucket holds exactly one version per result object.
Emulator: the check never reaches any of those assertions — the replay reports only 'Error: Check timed out after 60.0s'. The walk that is cut off is the build phase (CreateVpc/waiter, internet gateway, subnet, route table, security group, bucket + 12 PutObject, CreateQueue, instance role, GetParameter for the AMI, RunInstances MinCount/MaxCount 2) followed by polling DescribeInstanceInformation for PingStatus 'Online' on both hosts and then a sequence of SendCommand phases in the guests. The report carries no per-call detail, so WHICH stage stalls cannot be attributed from it. Hypothesis, consistent with the sibling causes already filed for this same launch+SSM pattern: the guests never become usable SSM targets or their invocations never settle, so the readiness poll (or the first guest phase) consumes the whole budget.
Why: this is the ordinary 'EC2 workers draining one SQS queue and writing results to S3' shape. With the scenario producing nothing observable, none of the guarantees a client depends on can be relied on: that an in-flight message is invisible to a second consumer for the visibility timeout, that a refused ChangeMessageVisibility releases nothing, and above all that a conditional write makes the result of each job land exactly once rather than twice under an at-least-once delivery. A client cannot tell a working emulator from one that silently never runs the workers.
Fix: the EC2 instance lifecycle plus the SSM managed-node/RunCommand execution path in the ec2 and ssm service crates — a RunInstances instance carrying an SSM-capable instance profile must appear through DescribeInstanceInformation with PingStatus 'Online' promptly and its SendCommand invocations must execute and settle, after which the guest's SQS receive/visibility handling and its conditional S3 writes follow; whichever of those stages is consuming the budget has to settle well inside the harness cap, since an emulated launch has no real boot to wait for.
Traces: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1): service group ec2__s3__sqs__ssm scored 2/8 (25%), 6 failed; five of those six are OWNED by existing issues and this one is not.

[mismatch] ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once
  Error: Check timed out after 60.0s

No assertion was reached, so there is no diverging status, error code or message to quote: the check is killed before its first graded claim. The claims that never get evaluated, in order, are: GetQueueAttributes reporting ('0', '1') visible/not-visible while worker A holds the message; worker B long-polling three times and receiving nothing; ChangeMessageVisibility with a malformed receipt handle refused ('ReceiptHandleIsInvalid', 'The input receipt handle is invalid.') and releasing nothing; the same call with the real handle succeeding and making the SAME message visible to worker B; and, over 12 jobs, the union of the two workers' writes covering every job with no job claimed twice and exactly one S3 version per result key.

Expected (AWS): the scenario completes and every claim above holds.
Actual (emulator): no step of it is observable within the 60 s cap.

Fixed vs variable: the requirement is that the scenario settle and the claims above hold. The generated VPC/subnet/bucket/queue/instance names and ids, the 12 job ids and the emulator's host:port are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Create a VPC 10.81.0.0/16 with DNS support and hostnames enabled, an internet gateway attached to it, subnet 10.81.10.0/24 with a 0.0.0.0/0 route to the gateway, and a security group.
2. Create a versioned S3 bucket and put 12 job input objects into it; create an SQS queue with VisibilityTimeout 90; create an instance role/profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore plus access to that bucket and queue.
3. Resolve the AMI from ssm:GetParameter(Name='/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64') and run TWO t3.micro instances with that profile, a public IP and MetadataOptions HttpTokens=required.
4. Poll ssm:DescribeInstanceInformation until BOTH instances report PingStatus 'Online', then drive the guests with ssm:SendCommand (AWS-RunShellScript): hold one message on worker A, long-poll worker B, refuse a malformed receipt handle, release with the real handle, then let both workers drain the 12 queued jobs writing each result with a conditional PutObject.
   -> AWS: each stage settles and the per-stage claims in the Evidence section hold.
   -> Emulator: the walk produces no observable step and the check is cut off at 60 s.
5. Re-replay to confirm the fix: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once. It must reach and pass its graded claims, not merely take longer.
