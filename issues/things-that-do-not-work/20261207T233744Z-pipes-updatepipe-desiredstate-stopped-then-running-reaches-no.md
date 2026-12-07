Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.update-pipe-desired-state-halts-then-resumes-delivery
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.update-pipe-desired-state-halts-then-resumes-delivery|_receive_all#19|Timeout|resp = sqs.receive_message(
Issue-Commit: 031f15baee71e83f82ebc126019ba02d1ca950c7

# pipes: UpdatePipe DesiredState=STOPPED then RUNNING reaches no observable halt/resume verdict — the toggled pipe's delivery is never seen

> _Note: this issue was identified against the code base at commit `031f15baee71e83f82ebc126019ba02d1ca950c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
This issue has 1 cause; it must be closed before submitting.

Cause 1 of 1: toggling a live SQS→SQS pipe with UpdatePipe(DesiredState=STOPPED) and then UpdatePipe(DesiredState=RUNNING) never yields the withhold-then-resume behavior a client observes on AWS: the check reaches no verdict at all, so neither the positive control delivery, nor the withholding of a message sent while STOPPED, nor the delivery of that withheld message after the resume is observable. Failing check: pipes.update-pipe-desired-state-halts-then-resumes-delivery.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#UpdatePipe, PUT /v1/pipes/{Name}, success 200, idempotent; input Name (PipeName, httpLabel, required, @length 1..64, @pattern ^[\.\-_A-Za-z0-9]+$) and RoleArn (required) plus optional DesiredState (RequestedPipeState); output carries Arn, Name, DesiredState, CurrentState (PipeState), CreationTime, LastModifiedTime; modeled errors ConflictException 409, NotFoundException 404, ValidationException 400, ThrottlingException 429, InternalException 500. DescribePipe (GET /v1/pipes/{Name}) reports DesiredState and CurrentState, which is how a client observes the toggle settling (STOPPING -> STOPPED, STARTING -> RUNNING). The data-plane consequence is recorded behavior only: a pipe whose CurrentState is RUNNING polls its SQS source and delivers each record to the target with no client action; once it has settled on STOPPED it stops consuming, so a message sent afterwards stays on the SOURCE queue and is counted by ApproximateNumberOfMessages and never appears at the target; setting DesiredState back to RUNNING resumes polling and that withheld message is then delivered. UpdatePipe is the toggle IaC tools use, so it must drive the data plane exactly as StopPipe/StartPipe do.

Emulator: the check never completes. Replay reports `[mismatch] pipes.update-pipe-desired-state-halts-then-resumes-delivery / Error: Check timed out after 60.0s`, with no frame captured, so the sequence produces no delivered set, no source-depth reading and no resumed delivery. Control-plane calls do answer in this run (pipes passed 93/96 including the other UpdatePipe checks; SQS, IAM and DescribePipe all serve), so the divergence is in what the toggle does to the running poller. Hypothesis (the replay reached no assertion, so this is not confirmed by it): the first leg already fails — the RUNNING pipe does not deliver the control message within the budget — or UpdatePipe's hand-off never signals an ALREADY-running poller, leaving the STOPPED/RUNNING transitions write-only (the UpdatePipe handler only calls `crate::state::data_plane::drive_pipe` to start a poller for a pipe that has none).

Why: stopping a pipe is how a client drains, pauses for maintenance or cuts off a consumer, and IaC tools express it as UpdatePipe(DesiredState) rather than StopPipe/StartPipe. A client reads back DesiredState/CurrentState STOPPED and believes delivery has halted; if the toggle is write-only, either records keep flowing to the target after the pause (a correctness and cost problem the client cannot see) or nothing flows before or after it, so resuming silently never drains the backlog it accrued. Either way the state the API reports does not describe what the pipe is doing.

Fix: the UpdatePipe handler's data-plane hand-off and the poller's lifecycle — services/service-com-amazonaws-pipes-pipes/src/ops/update_pipe.rs (the DesiredState settle and the branch that drives the poller only when the pipe has none) together with services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs (`poll_pipe`, `next_pass`, `RunningPipe::runs_now`/`resolved_now` and `collect_batch`/`receive`), so a settled STOPPED pipe stops consuming its source and leaves messages visible, and a pipe returned to RUNNING resumes polling and delivers the backlog.

Caveat recorded for the fixer, not a requirement: this check holds STOPPED for an unconditional 40 s, then drains the target for an unconditional 45 s, on top of RUNNING/STOPPED settle polls of up to 180 s, so the 60.0 s harness cap is reached inside the check's own waiting; confirm by driving the sequence by hand or with the cap raised which leg diverges. Related history, named because a reader will find it: resolved issues 20261130T231051Z-pipes-updatepipe-desiredstate-stopped-then-running-on-a.md, 20261128T195231Z-pipes-updatepipe-desiredstate-stopped-then-running-never-reaches--r2.md and 20261121T222335Z-pipes-updatepipe-desiredstate-stopped-then-running-never-reaches.md claimed this scenario fixed, so treat this as a regression of that toggle. The other two pipes failures in this run are OWNED/ALREADY FILED (20261207T002323Z TagResource message, 20261103T175414Z UpdatePipe FilterCriteria) and are not part of this issue.

Traces: pipes.update-pipe-desired-state-halts-then-resumes-delivery.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): Total 182/189 passed (96.3%); Mismatched 7, Errored 0, Skipped 0, Unloadable 0. No bootstrap signal — the emulator was serving (pipes 93/96).

Failing check:
  [mismatch] pipes.update-pipe-desired-state-halts-then-resumes-delivery
  Error: Check timed out after 60.0s   (no frame reported)

Expected (the shape is the requirement; names, markers and ids are per-run values):
  1. CreatePipe(Name, RoleArn, Source=<source queue arn>, Target=<target queue arn>, SourceParameters={SqsQueueParameters:{BatchSize:1}}, TargetParameters={InputTemplate:"<$.body>"}, DesiredState="RUNNING") and DescribePipe settling to CurrentState=="RUNNING".
  2. Positive control: a message sent to the source is delivered to the target with Body equal to the source body (the InputTemplate renders the body verbatim).
  3. UpdatePipe(Name, RoleArn, DesiredState="STOPPED") -> 200; DescribePipe then reports DesiredState=="STOPPED" and settles on CurrentState=="STOPPED" and HOLDS it (re-checked across a window — it must not drift back).
  4. A message sent after the stop has settled is NOT delivered to the target, and the source queue's ApproximateNumberOfMessages reads 1 — the withheld message is still at the source.
  5. UpdatePipe(Name, RoleArn, DesiredState="RUNNING") -> 200; DescribePipe reports DesiredState=="RUNNING" and CurrentState=="RUNNING", and the withheld message is then delivered to the target with its original body.

Actual: the check is killed at the 60.0 s cap, so no leg yields a reading: no control delivery, no leaked/withheld set, no ApproximateNumberOfMessages value and no resumed delivery. No modeled error is returned — UpdatePipe answers 200 and DescribePipe reports the requested states — so the divergence is that the reported state does not correspond to any observable change in delivery.

Code corroboration: services/service-com-amazonaws-pipes-pipes/src/ops/update_pipe.rs computes the settled requested state and calls `crate::state::data_plane::drive_pipe(...)` only to start a poller for a pipe that has none; services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs — `poll_pipe` (line ~496), `next_pass` (line ~887) and `RunningPipe::runs_now` (line ~1959) are where a running poller must notice that the pipe is no longer meant to run, and `collect_batch`/`receive` (lines ~2333/~2403) are the source consumption that must cease while STOPPED.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite). Observe pipes.update-pipe-desired-state-halts-then-resumes-delivery failing with "Check timed out after 60.0s".
2. By hand (or with the harness cap raised above the check's unconditional 40 s hold and 45 s drain windows): create two SQS queues and an IAM role trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source and sqs:SendMessage on the target.
3. CreatePipe(Name, RoleArn, Source=<source arn>, Target=<target arn>, SourceParameters={SqsQueueParameters:{BatchSize:1}}, TargetParameters={InputTemplate:"<$.body>"}, DesiredState="RUNNING"); poll DescribePipe until CurrentState=="RUNNING".
4. SendMessage a control body to the source and confirm it arrives at the target with that exact Body (positive control). If this already never happens, the toggle cannot be graded and that is the first divergence.
5. UpdatePipe(Name, RoleArn, DesiredState="STOPPED"); poll DescribePipe until DesiredState=="STOPPED" and CurrentState=="STOPPED", then re-read CurrentState repeatedly for ~40 s and confirm it holds STOPPED.
6. SendMessage a second body. Drain the target for ~45 s: that body must NOT appear. GetQueueAttributes on the source: ApproximateNumberOfMessages must read 1.
7. UpdatePipe(Name, RoleArn, DesiredState="RUNNING"); poll DescribePipe until CurrentState=="RUNNING", then wait for the withheld body at the target — it must be delivered with its original content.
8. DeletePipe and re-replay pipes.update-pipe-desired-state-halts-then-resumes-delivery to confirm the fix.
