Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__glue__s3.eventbridge-rule-missing-target-permission-negative
Issue-Key: emr__glue__s3.eventbridge-rule-missing-target-permission-negative|run#38|Timeout|broken_received.extend(_receive_all(sqs, broken_queue_url))
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: 3ec76f63adbd75ba60ca5a40ee34169138219cbd

# emr__glue__s3: the Glue pythonshell job run never settles in a terminal JobRunState, so the EventBridge "Glue Job State Change" SQS target-permission differential reaches no verdict

> _Note: this issue was identified against the code base at commit `3ec76f63adbd75ba60ca5a40ee34169138219cbd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobRun

## Description
This issue carries ONE root cause.

NOTE ON OVERLAP: open issues 20261124T203912Z-emr-glue-s3-the-eventbridge-glue-job-state-58c9b9.md and 20261207T132623Z-emr-glue-s3-the-glue-pythonshell-job-run.md both record this exact check id, and 20261126T182550Z-emr-glue-s3-the-glue-amazonaws-com-role.md, 20261125T181022Z-emr-glue-s3-an-emr-cluster-s-step.md, 20261209T190512Z-athena-glue-s3-the-glue-job-failed-eventbridge.md and 20261102T114851Z-athena-glue-s3-a-glue-job-run-reached.md record non-converging Glue job runs / unpublished Glue job state changes for other check ids. The replay report did NOT mark this failure ALREADY FILED or OWNED by any of them (their replay keys bind a different frame of the same check), so it is filed here and should be closed together with them: it is the same defect still present, not a new one.

Cause 1 of 1: the Glue job run that drives the EventBridge "Glue Job State Change" delivery differential never becomes observable in a terminal JobRunState, so the client's bounded start-and-wait loop makes no progress and the check is cut off at the harness budget before any delivery assertion is reached. Failing check: emr__glue__s3.eventbridge-rule-missing-target-permission-negative.

AWS: Smithy com.amazonaws.glue#StartJobRun takes StartJobRunRequest{JobName (required, @length 1..255), Arguments, MaxCapacity, Timeout (@range min 1), ...} and answers StartJobRunResponse{JobRunId}; its modeled errors are ConcurrentRunsExceededException, EntityNotFoundException, InvalidInputException, OperationTimeoutException, ResourceNumberLimitExceededException (all client, HTTP 400) and InternalServiceException (server, 500). Smithy com.amazonaws.glue#GetJobRun takes GetJobRunRequest{JobName (required), RunId (required), PredecessorsIncluded} and answers GetJobRunResponse{JobRun}, where JobRun carries JobRunState, ErrorMessage, StartedOn, CompletedOn and ExecutionTime, and com.amazonaws.glue#JobRunState enumerates STARTING, RUNNING, STOPPING, STOPPED, SUCCEEDED, FAILED, TIMEOUT, ERROR, WAITING, EXPIRED. A pythonshell job (Command.Name=pythonshell, PythonVersion 3.9, MaxCapacity 0.0625) whose script exits 0 progresses STARTING -> RUNNING -> SUCCEEDED and carries no ErrorMessage. On that terminal transition AWS publishes an event with source "aws.glue", detail-type "Glue Job State Change" and a detail carrying jobName and state "SUCCEEDED"; an ENABLED EventBridge rule whose pattern matches it delivers it to an SQS target whose queue policy allows sqs:SendMessage to Service events.amazonaws.com conditioned on aws:SourceArn = the rule ARN, and delivers nothing at all to a sibling target queue that carries no resource policy. The requirement is that pair of observations: at least one message on the permissioned queue whose JSON body has detail.jobName equal to the request's job name and detail.state "SUCCEEDED", and zero messages on the unpermissioned queue for the whole bounded absence window. Job name, run id, queue names, bucket name and timestamps are per-run values filling the template, not requirements; delivery latency is recorded behavior only.

Emulator: the replay reports `Error: Check timed out after 60.0s` — no assertion in the check body was reached. The only progress gate before the check's first assertion is the start-and-wait cycle over StartJobRun/GetJobRun, which polls GetJobRun until JobRunState is terminal and restarts the whole run while a terminal run reports an assume-role ErrorMessage. The entire budget is consumed inside that cycle, so the emulator never presents the run in a terminal JobRunState the client accepts. Hypothesis: the Glue job-run executor and its run-state machine never drive the run to a terminal JobRunState (or settle it with a role-propagation ErrorMessage that keeps the client restarting), so the downstream terminal-transition event publication, the rule evaluation and the two SQS reads are never exercised.

Why: a client polling GetJobRun cannot distinguish a run still executing from one that will never finish, so it hangs or times out instead of acting on an outcome. Everything gated on run completion — the "Glue Job State Change" event, EventBridge rule evaluation and the SQS target queue-policy boundary — never happens, so the permission boundary AWS enforces becomes unobservable: a correctly policed target and an unpoliced target produce the same empty result and a client cannot tell that its event delivery is silently broken.

Fix: the Glue job-run executor and the StartJobRun/GetJobRun run-state machine in the glue service crate (the StartJobRun handler plus the job-run state GetJobRun reads), which must execute the referenced script and settle the run in a terminal JobRunState with AWS's ErrorMessage semantics; and the terminal-transition "Glue Job State Change" publication onto the default event bus that feeds EventBridge rule evaluation and SQS target delivery.

Traces: emr__glue__s3.eventbridge-rule-missing-target-permission-negative (replay report, service heading emr__glue__s3).

## Evidence
Failing check (verdict: mismatch): emr__glue__s3.eventbridge-rule-missing-target-permission-negative
Replay output: `Error: Check timed out after 60.0s` — no assertion in the check body was reached.

Scenario replayed: one S3 bucket holding scripts/job.py (a script that prints and exits 0); an IAM role trusting glue.amazonaws.com with arn:aws:iam::aws:policy/service-role/AWSGlueServiceRole attached plus an inline Allow on s3:GetObject/s3:ListBucket for that bucket and its keys; a Glue job (Command Name=pythonshell, PythonVersion=3.9, ScriptLocation=s3://<bucket>/scripts/job.py, MaxCapacity=0.0625, Timeout=5); an ENABLED EventBridge rule with pattern {source: ["aws.glue"], detail-type: ["Glue Job State Change"], detail: {jobName: [<job>], state: ["SUCCEEDED"]}}; two SQS queues registered as rule targets — target "ok" with a queue policy allowing sqs:SendMessage to Service events.amazonaws.com conditioned on aws:SourceArn = <rule arn>, and target "broken" with no resource policy at all (the single thing broken).

Expected per AWS: StartJobRun answers a JobRunId, then GetJobRun converges on JobRun.JobRunState "SUCCEEDED" with no ErrorMessage; ReceiveMessage on the "ok" queue yields at least one message whose JSON body has detail.jobName == the job name and detail.state == "SUCCEEDED"; ReceiveMessage on the "broken" queue yields zero messages for the whole bounded absence window.

Actual from the emulator: the start-and-wait cycle over GetJobRun never yields a terminal JobRunState the client accepts; the per-check budget expires inside that cycle and neither the positive delivery nor the negative absence is ever observed. The check's own internal waits (terminal-state poll, then the control-queue delivery poll) are never satisfied; no refusal, no error code and no non-2xx response is produced — the run simply never settles.

## Steps to Reproduce
Boot the emulator and replay emr__glue__s3.eventbridge-rule-missing-target-permission-negative from suite simparity-behavioral-aws-v1, or by hand:
1. s3:CreateBucket; s3:PutObject key scripts/job.py with a trivially succeeding Python body (print('ok')).
2. iam:CreateRole trusting glue.amazonaws.com; AttachRolePolicy arn:aws:iam::aws:policy/service-role/AWSGlueServiceRole; PutRolePolicy allowing s3:GetObject/s3:ListBucket on arn:aws:s3:::<bucket> and arn:aws:s3:::<bucket>/*.
3. glue:CreateJob(Name=<job>, Role=<role arn>, Command={Name: 'pythonshell', ScriptLocation: 's3://<bucket>/scripts/job.py', PythonVersion: '3.9'}, MaxCapacity=0.0625, Timeout=5).
4. events:PutRule(Name=<rule>, State='ENABLED', EventPattern={source: ['aws.glue'], detail-type: ['Glue Job State Change'], detail: {jobName: ['<job>'], state: ['SUCCEEDED']}}).
5. sqs:CreateQueue twice. On the 'ok' queue, SetQueueAttributes with a Policy allowing sqs:SendMessage to Service events.amazonaws.com conditioned on aws:SourceArn = <rule arn>; leave the 'broken' queue with no policy. events:PutTargets(Rule=<rule>, Targets=[{Id: 'ok', Arn: <ok queue arn>}, {Id: 'broken', Arn: <broken queue arn>}]).
6. glue:StartJobRun(JobName=<job>), then poll glue:GetJobRun(JobName=<job>, RunId=<id>) for a terminal JobRunState. AWS: SUCCEEDED within the poll window, ErrorMessage absent. Emulator: no accepted terminal JobRunState is ever observed and the check's 60 s budget expires here.
7. Then sqs:ReceiveMessage on both queues. AWS: at least one matching event on the 'ok' queue (body detail.jobName == <job>, detail.state == 'SUCCEEDED') and nothing on the 'broken' queue for the full absence window. Emulator: neither observation is reached.
