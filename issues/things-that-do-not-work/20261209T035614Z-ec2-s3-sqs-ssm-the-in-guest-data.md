Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer ec2__s3__sqs__ssm.sqsjob-poisoned-job-leaves-no-partial-result-and-returns-to-the-queue-until-its-input-exists ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure ec2__s3__sqs__ssm.sqsfail-guest-job-failure-keeps-the-message-writes-no-partial-result-and-redrives-to-the-dlq ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once
Issue-Key: ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer|_assert_jobs#7|AssertionError|assert got["sha256"] == spec["sha256"], (
Issue-Key: ec2__s3__sqs__ssm.sqsjob-poisoned-job-leaves-no-partial-result-and-returns-to-the-queue-until-its-input-exists|_assert_poison_refused#7|AssertionError|assert body == spec["expected_body"], (
Issue-Key: ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure|_assert_pointer_job#7|AssertionError|assert inv["ResponseCode"] == 0, (
Issue-Key: ec2__s3__sqs__ssm.sqsfail-guest-job-failure-keeps-the-message-writes-no-partial-result-and-redrives-to-the-dlq|<lambda>#7|ReadTimeoutError|lambda: ssm.send_command(
Issue-Key: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once|<lambda>#7|Timeout|lambda: ssm.send_command(
Issue-Commit: dd9aa48571dd7ab06b67e518ee8e4a0c2074cb9d

# ec2__s3__sqs__ssm: the in-guest data path corrupts S3 object bytes, the guest `aws` CLI is missing `s3api head-object`, and two worker-queue scenarios never settle

> _Note: this issue was identified against the code base at commit `dd9aa48571dd7ab06b67e518ee8e4a0c2074cb9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
THREE net-new root causes, grounded in the five failing checks under the `ec2__s3__sqs__ssm` heading that this replay marks neither ALREADY FILED nor OWNED (the other two failures under the heading ARE owned and are skipped). All three live in the SSM guest-execution seam and the in-guest AWS data path, which is why they are bundled under one service; a fixer must close all three before submitting.

=== Cause 1 of 3: `aws s3api get-object` inside a managed node yields a file of the correct LENGTH but not the object's stored bytes, so every digest the guest computes over it is wrong ===

AWS: GetObject returns exactly the byte sequence PutObject stored under that key (Smithy, S3: GetObject output member `Body` -> StreamingBlob with `streaming`, plus `ETag` and `ContentLength`; no modelled error is involved — the call succeeds). It follows that a guest program that downloads the object to a file, appends a salt string the SQS message carries, and runs coreutils `sha256sum` over the concatenation must produce the same SHA-256 hex digest as sha256(object_bytes + salt_bytes) computed anywhere else, and the same byte count. The guest program itself and the `sha256sum` binary are recorded behavior only; the invariant under test is that two independent implementations over two independent data paths agree on the digest of the same bytes.

Emulator: the guest reports the right byte count and the WRONG digest, for every job, in both checks. In `sqsjob-worker-drains-queue...` the worker reports sha256 `484757911860e83673f6c9045391fd331084bd9e7773cdb1f9929c337aa60c56` for job `job-00` where the digest of the bytes the check PUT plus the salt it queued is `9e98c6c6c4c937b5b6701da90cf5ed28a8ab0fb4be67f25fd77f4fc4e3b2e06c`; in `sqsjob-poisoned-job...` the result object `results/good-00.out` holds `sha256=442b89438222fe1cc783610247100a571fad7a994a16d40a0a457eddc4e61287 bytes=4138 job=good-00` where the independently computed answer is `sha256=e80c423b1ee4d58b62946da8dbbf08f636497b43015bfb9f64c2ea1877f5c211 bytes=4138 job=good-00`. (The digests and job names are per-run values filling a template: the requirement is digest equality, not these literals.) `bytes=4138` is exactly 4096 object bytes + 42 salt bytes, so the guest read a file of the right size — only its CONTENT diverges. Hypothesis: the in-guest S3 download writes length-correct filler rather than the stored body, or the guest's `sha256sum` is a stub that does not implement SHA-256; the report cannot distinguish the two, and both are in the emulator's guest seam.

Why: a client whose whole workload is "read the object, reduce it, write the answer back" gets a silently WRONG answer. Nothing fails, no error is raised, and the result object is published to S3 and the message deleted — so the corruption is undetectable from the control plane. Every checksum-, digest- or content-verification workload driven through a managed node is unusable, and a user cannot tell a faithful reduction from a fabricated one.

Fix: the in-guest execution/data seam reached by AWS-RunShellScript — the guest-side S3 object read used by the emulated `aws` CLI, and the guest's hashing utilities — in the SSM guest-execution component (services/service-com-amazonaws-ssm-amazonssm/src/state/guest_execution.rs and the EC2 instance-guest state it drives). A guest read of an S3 key must deliver the bytes the S3 plane holds for that key, byte for byte.

Traces: ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer; ec2__s3__sqs__ssm.sqsjob-poisoned-job-leaves-no-partial-result-and-returns-to-the-queue-until-its-input-exists.

=== Cause 2 of 3: `aws s3api head-object --part-number N` is not resolvable inside the guest — it fails with `sh: aws: command not found` while `aws s3api get-object` in the same program succeeds ===

AWS: HeadObject accepts `PartNumber` as the `partNumber` query parameter and answers 200 with `PartsCount` (header `x-amz-mp-parts-count`) and the `ContentLength` of that part (Smithy, S3: HeadObject input members Bucket/Key/@required plus PartNumber -> integer @httpQuery("partNumber"); output members PartsCount -> integer @httpHeader("x-amz-mp-parts-count"), ContentLength -> long @httpHeader("Content-Length"), ETag; only modelled error `NotFound`). HEAD has no response body, so a denial of the same key surfaces to a CLI caller as a bare `403` with no error code, while GetObject on it carries `AccessDenied` with the message `User: arn:aws:sts::<account-id>:assumed-role/<role-name>/<instance-id> is not authorized to perform: s3:GetObject on resource: "arn:aws:s3:::<bucket>/<key>" because no identity-based policy allows the s3:GetObject action` — fixed text as quoted, with the account id, role name, instance id, bucket and key taken from the request and the caller's identity. A command-not-found diagnostic is not an AWS behavior at all.

Emulator: the guest's HeadObject probe produces no response and no AWS error. The guest manifest is `{'error_code': 'NoErrorCodeInStderr', 'error_message': None, 'head_error_code': 'NoErrorCodeInStderr', 'job_id': '<job>', 'stage': 'head', 'stderr_tail': 'sh: aws: command not found\n'}` with ResponseCode 3, i.e. the `aws s3api head-object --bucket <b> --key <k> --part-number 1` invocation exited 127 with `sh: aws: command not found` on stderr — even though the immediately following `aws s3api get-object` on the SAME object in the SAME program returned 0. So the guest's `aws` shim resolves some subcommands and lets others fall through to a shell that has no such binary; HeadObject with `--part-number` is one of the unresolved ones. Because the probe never answers, nothing downstream is graded: the 12 MiB 3-part object's PartsCount/part-1 ContentLength, the whole-object sha256/histogram reduction, and the AccessDenied / bare-403 pair on the denied key all go unobserved.

Why: a client that asks a managed node to inspect an object's multipart layout before reducing it gets a shell diagnostic instead of S3's answer or S3's error. There is no error code to branch on, so retry and authorization logic in the guest program cannot work; and a denial is indistinguishable from a missing binary.

Fix: the emulated in-guest `aws` CLI surface in the SSM guest-execution component — every S3 subcommand a guest invokes must dispatch to the S3 plane rather than falling through to the host shell, and HeadObject with `partNumber` must answer with PartsCount and the part's ContentLength (and with a bare 403 when the instance role does not allow it).

Related already-filed work: 20261114T172248Z-ec2-s3-sqs-ssm-aws-runshellscript-invocations-that.md lists this check id and describes guest invocations ending ResponseCode 127 on `aws`/`python3`. That issue does NOT cover this failure: the replay marks this check neither ALREADY FILED nor OWNED because its replay key moved — `python3` and `aws s3api get-object` now run, and only the head-object subcommand is unresolved. Confirm the fix by re-replaying this check id, not by that issue's invocation-level repro.

Traces: ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure.

=== Cause 3 of 3: the two long-running worker-queue scenarios never settle — one call to the emulator never answers (client read timeout), the other reaches no verdict inside the harness cap ===

AWS: recorded behavior only — no model states a deadline. The recordings complete: every awaited state in these scenarios (a managed node reporting PingStatus Online, a terminal command invocation, a message reappearing with ApproximateReceiveCount 2, a redrive to the DLQ, the queue's three Approximate* depth counters reaching 0, a long poll of WaitTimeSeconds 20 returning no Messages) becomes observable well inside a client-sized budget, and every API call returns a response — a long poll returns an empty `Messages` at or before its WaitTimeSeconds, never silence.

Emulator: `sqsfail-guest-job-failure-keeps-the-message...` dies with `botocore.exceptions.ReadTimeoutError: Read timeout on endpoint URL: "https://<emulator-host>:<port>/"` — a request is accepted and never answered, so the client gives up (host and port are per-run values; the requirement is that the request is answered). `sqsrace-two-workers-one-queue-write-every-job-result-exactly-once` ends with `Check timed out after 60.0s` having produced no observation at all. Hypothesis: the same guest-execution/readiness stall that 20261129T231503Z-ec2-s3-sqs-ssm-the-guest-written-s3.md records for a sibling check, reached here through the SQS long-poll path; that issue's replay key binds only its own check id, so these two are not covered by it.

Why: a client blocks instead of getting an answer or a fast failure. A hung request cannot be retried intelligently — it burns the caller's whole timeout budget — and for the failure-path scenarios the user never learns whether a failed job correctly left the message undeleted, wrote no partial result, and redrove intact to the DLQ, nor whether two competing workers write each result exactly once.

Fix: the SSM guest-execution seam and the readiness path ahead of it, plus the SQS ReceiveMessage long-poll handler — every request must be answered (an empty long poll must return at or before WaitTimeSeconds) and every awaited state must become observable inside a client-sized budget.

Traces: ec2__s3__sqs__ssm.sqsfail-guest-job-failure-keeps-the-message-writes-no-partial-result-and-redrives-to-the-dlq; ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 731/848 passed (86.2%), 106 mismatched, 11 errored, 0 skipped, bootstrap_signal false. Per-service line: `ec2__s3__sqs__ssm 1/8 (12%) 7 failed`; two of the seven are marked OWNED (by 20261129T231503Z and 20261114T172248Z) and skipped, the five below are not.

Cause 1 — wrong digest over right-length bytes:
[mismatch] ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer
  AssertionError: the worker reports sha256 '484757911860e83673f6c9045391fd331084bd9e7773cdb1f9929c337aa60c56' for 'job-00'; the check computes '9e98c6c6c4c937b5b6701da90cf5ed28a8ab0fb4be67f25fd77f4fc4e3b2e06c' from the input bytes it generated and the salt it queued
[mismatch] ec2__s3__sqs__ssm.sqsjob-poisoned-job-leaves-no-partial-result-and-returns-to-the-queue-until-its-input-exists
  AssertionError: the result object 'results/good-00.out' holds b'sha256=442b89438222fe1cc783610247100a571fad7a994a16d40a0a457eddc4e61287 bytes=4138 job=good-00\n'; the answer the check computed independently is b'sha256=e80c423b1ee4d58b62946da8dbbf08f636497b43015bfb9f64c2ea1877f5c211 bytes=4138 job=good-00\n'
EXPECTED (AWS): the guest downloads `in/<job>` with `aws s3api get-object`, concatenates the message's salt, and `sha256sum` over the concatenation equals sha256(object_bytes + salt_bytes); the result object body is `sha256=<that digest> bytes=<len(object)+len(salt)> job=<job>\n`.
ACTUAL (emulator): the byte count agrees exactly (4096 + 42 = 4138) and the digest does not, for every job in both checks — the guest read something of the right length that is not the stored object (or did not SHA-256 it). Digests, job names and sizes are per-run; the requirement is digest equality.

Cause 2 — guest `aws s3api head-object` unresolved:
[mismatch] ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure
  AssertionError: the guest job failed: rc=3 manifest={'error_code': 'NoErrorCodeInStderr', 'error_message': None, 'head_error_code': 'NoErrorCodeInStderr', 'job_id': 'sim2real-s3ptr-job-3ee04d70b474-ok', 'stage': 'head', 'stderr_tail': 'sh: aws: command not found\n'} stderr=''
EXPECTED (AWS): the 12 MiB object is PUT as a genuine 3-part multipart upload (HeadObject by the check reports ContentLength 12582912 and an ETag ending `-3`); `aws s3api head-object --bucket <b> --key input/payload.bin --part-number 1` inside the guest returns 200 with PartsCount=3 and ContentLength=5242880, after which the guest reduces the whole object and writes its manifest. On the deliberately out-of-policy key the guest must see GetObject refuse with code `AccessDenied` and message `User: arn:aws:sts::<account-id>:assumed-role/<role-name>/<instance-id> is not authorized to perform: s3:GetObject on resource: "arn:aws:s3:::<bucket>/<key>" because no identity-based policy allows the s3:GetObject action` (fixed text as quoted; account id, role name, instance id, bucket and key come from the request and caller identity) while HeadObject on the same key surfaces as a bare `403` with no error code.
ACTUAL (emulator): the head-object invocation exits 127 with `sh: aws: command not found` on stderr and no AWS error code at all, while `aws s3api get-object` in the same guest program succeeded. Nothing after the probe is graded.

Cause 3 — never settles:
[error] ec2__s3__sqs__ssm.sqsfail-guest-job-failure-keeps-the-message-writes-no-partial-result-and-redrives-to-the-dlq
  botocore.exceptions.ReadTimeoutError: Read timeout on endpoint URL: "https://127.0.0.1:46131/"  (host/port are per-run; the defect is the unanswered request)
[mismatch] ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once
  Error: Check timed out after 60.0s
EXPECTED (AWS): every request is answered — a ReceiveMessage long poll with WaitTimeSeconds=20 returns at or before 20 s, with or without Messages — and the awaited states (PingStatus Online, a terminal GetCommandInvocation, ApproximateReceiveCount reaching 2 after the visibility timeout, the DLQ redrive at maxReceiveCount=2, all three Approximate* depth counters at 0) become observable inside a client-sized budget.
ACTUAL (emulator): one request is never answered and the other scenario produces no observation before the cap.

Everything the fixtures build first is accepted in all five checks: CreateVpc (+vpc_available waiter), ModifyVpcAttribute for DNS support/hostnames, CreateSubnet, CreateInternetGateway/CreateRouteTable/CreateRoute/AssociateRouteTable, CreateSecurityGroup, CreateBucket (+PutBucketVersioning, PutBucketTagging), the multipart upload of the 12 MiB input, CreateQueue/GetQueueAttributes, the IAM role and instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore, GetParameter on /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64, RunInstances and DescribeInstanceInformation reaching PingStatus=Online.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 and re-run every check id in trace_ids (report heading `ec2__s3__sqs__ssm`). All five must pass; three distinct causes must be closed.
2. Cause 1 directly, against the emulator:
   a. Create a VPC (+DNS support/hostnames), a subnet, an internet gateway, a route table with 0.0.0.0/0 to it and an egress security group; create an S3 bucket (versioning Enabled) and an SQS queue with VisibilityTimeout=60, ReceiveMessageWaitTimeSeconds=20.
   b. PutObject `in/job-00` with 4096 bytes you generate yourself; SendMessage a body `{"job":"job-00","input_key":"in/job-00","salt":"<42-byte salt>"}`.
   c. Create an IAM role + instance profile with arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore plus s3:GetObject/PutObject on the bucket and sqs receive/delete on the queue; read the AMI from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 and RunInstances a t3.micro with that profile; poll DescribeInstanceInformation to PingStatus=Online.
   d. SendCommand DocumentName=AWS-RunShellScript with a script that receives the message, runs `aws s3api get-object --bucket <b> --key in/job-00 /tmp/in`, concatenates /tmp/in with the salt into /tmp/cat, runs `sha256sum /tmp/cat`, and PUTs `sha256=<digest> bytes=<size> job=job-00` to `results/job-00.out`.
   e. Compute sha256(object_bytes + salt_bytes) yourself and compare. Expect equality and `bytes` = 4096+len(salt). Observed: bytes match, digest does not.
3. Cause 2 directly:
   a. Upload a 12 MiB object as a 3-part multipart upload (5+5+2 MiB); confirm with your own HeadObject that ContentLength=12582912 and the ETag ends `-3`.
   b. From a managed node as above, run `aws s3api head-object --bucket <b> --key input/payload.bin --part-number 1`. Expect exit 0 with PartsCount=3 and ContentLength=5242880. Observed: exit 127 with `sh: aws: command not found` on stderr, while `aws s3api get-object` on the same key in the same script exits 0.
   c. PutObject a second key outside the instance role's only s3:GetObject grant and read it from the guest: expect GetObject to refuse with code `AccessDenied` and the message quoted in the description, and HeadObject on that key to surface as a bare `403` with no error code.
4. Cause 3 directly:
   a. On a queue with VisibilityTimeout=60 and a redrive policy maxReceiveCount=2 to a DLQ, drive the same managed-node worker through a job that fails mid-reduction. Every API call must return — in particular ReceiveMessage with WaitTimeSeconds=20 must answer at or before 20 s rather than leaving the request unanswered until the client's read timeout fires.
   b. Then assert the message reappears with ApproximateReceiveCount=2, no partial result object exists, and the message redrives intact to the DLQ; and with two workers on one queue, that each job's result object is written exactly once. Both scenarios must reach a verdict inside a client-sized budget instead of hanging.
