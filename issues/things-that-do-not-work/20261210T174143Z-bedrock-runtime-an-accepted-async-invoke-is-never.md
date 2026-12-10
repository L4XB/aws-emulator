Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-runtime.async-invoke-output-retention-window
Issue-Shape-Id: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Key: bedrock-runtime.async-invoke-output-retention-window|run#10|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 5ca2aadffc6962f684448388cd41cc4fb67a01a8

# bedrock-runtime: an accepted async invoke is never observable in a Completed state with its S3 artifact, so GetAsyncInvoke polling never resolves a retention window

> _Note: this issue was identified against the code base at commit `5ca2aadffc6962f684448388cd41cc4fb67a01a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAsyncInvoke

## Description
This issue carries 1 net-new root cause in the bedrock-runtime asynchronous-invocation read surface. It is grounded in the one failing behavioral check in this replay that is not already carried by an open issue's replay key.

Related open issue, named here so it is not treated as coverage: 20261024T094806Z-bedrock-runtime-async-invoke-startasyncinvoke-over-validates-modelinput.md lists this check under its Cause 4 ("asynchronous invocations never run"), but it carries the check under a different replay key (an immediate terminal status='Failed' read, asserted at `final["status"] == "Completed"`). In this replay the check no longer reaches that assertion at all: the GetAsyncInvoke poll/observe loop never resolves and the check is cut off. The observable failure mode has changed, so the key that issue holds no longer matches and this facet is reported separately rather than assumed closed. A fixer closing Cause 4 of that issue should re-replay the check id listed below to confirm this facet too.

Cause 1 of 1: an accepted async invoke never becomes observable as a durable Completed record with a present S3 artifact, so the post-completion retention window is unreachable.

AWS: Smithy (services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/smithy-model/com-amazonaws-bedrockruntime-amazonbedrockfrontendservice.json): StartAsyncInvoke POST /async-invoke -> 200 with required `invocationArn` matching ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:async-invoke/[a-z0-9]{12}$; GetAsyncInvoke GET /async-invoke/{invocationArn} -> 200 with required `status` (enum AsyncInvokeStatus = InProgress|Completed|Failed), required `outputDataConfig`, required `submitTime`, optional `lastModifiedTime`/`endTime`/`failureMessage`. The retention duration itself is recorded behavior only: for an accepted video-capable async model (luma.ray-v2:0) the job leaves InProgress and settles on `status='Completed'`, the invocation's artifact is written under the configured `outputDataConfig.s3OutputDataConfig.s3Uri`, and for at least a ~60 s observation window afterwards every subsequent GetAsyncInvoke still answers 200 with `status='Completed'`, with a byte-identical `s3Uri` string (it is not re-derived or re-minted between reads), and the object under that prefix is still listable with Size > 0. The requirement is the rule — Completed is reachable, the s3Uri is stable across reads, and the artifact outlives completion — not any recorded duration, bucket name, invocation id or timestamp.

Emulator: the check creates the output bucket, StartAsyncInvoke is accepted for luma.ray-v2:0 with a well-formed modelInput (`prompt`, `aspect_ratio`, `loop`, `duration`, `resolution`) and an s3Uri under that bucket, and then the GetAsyncInvoke loop never yields a Completed record whose artifact is present: the check does not reach its terminal assertion and is cut off with `Check timed out after 60.0s`. No Completed read with a non-empty object under the configured prefix is ever observed, so the three invariants the window asserts (status stays Completed, s3Uri unchanged, artifact still present) cannot be evaluated at all. Note this differs from the previously recorded emulator behavior for the same check, which answered a fast terminal `status='Failed'` carrying the emulator's "does not run model inference for asynchronous invocations" failureMessage.

Why: a client that submits an async invoke and waits for Completed before reading the output — the only documented way to consume this API, since the artifact location is only meaningful once the job is terminal — never gets a usable answer out of the emulator. It either polls forever or gives up, where against AWS it would get a Completed record and an object it can download. Any caller or harness that treats a Completed async invoke as a precondition (output retention, terminal-state immutability, ListAsyncInvokes status partitioning, submit/lastModified/end ordering) is blocked, and a client cannot distinguish "still rendering" from "this backend will never finish".

Fix: the bedrock-runtime async-invoke job state machine and its output writer — the component that advances a minted job out of InProgress and the stage that writes the invocation's artifact to `outputDataConfig.s3OutputDataConfig.s3Uri`; plus GetAsyncInvoke's record read, which must keep answering 200 with a stable `status`/`s3Uri` after the job goes terminal. A synthetic artifact and a prompt Completed transition satisfy the requirement; the artifact's bytes are not the requirement, the reachable Completed status, the stable s3Uri and the surviving S3 object are.

Traces: bedrock-runtime.async-invoke-output-retention-window.

## Evidence
Cause 1 — check bedrock-runtime.async-invoke-output-retention-window (verdict: mismatch)
  Sequence: s3.create_bucket(<out-bucket>) -> s3.put_bucket_tagging -> bedrock-runtime.start_async_invoke(modelId='luma.ray-v2:0', modelInput={'prompt': <text>, 'aspect_ratio': '16:9', 'loop': False, 'duration': '5s', 'resolution': '540p'}, outputDataConfig={'s3OutputDataConfig': {'s3Uri': 's3://<out-bucket>/'}}) -> get_async_invoke(invocationArn=...) polled to a terminal state -> s3.list_objects_v2(Bucket=<out-bucket>, Prefix=<prefix from s3Uri>) -> get_async_invoke re-read every 2 s across a ~60 s window.

  Expected (AWS): get_async_invoke leaves InProgress and answers HTTP 200 with status='Completed' (no failureMessage on the success path); list_objects_v2 under the prefix derived from outputDataConfig.s3OutputDataConfig.s3Uri returns at least one object with Size > 0; every re-read within the observation window still answers 200 status='Completed' with the identical s3Uri string and the object still listable.

  Actual (emulator): no Completed read is ever observed — the check never reaches the post-completion assertions and the replay reports:
    Error: Check timed out after 60.0s
  Nothing in the replay shows a Completed GetAsyncInvoke record or a non-empty object under the configured prefix.

  For contrast, the same check previously recorded against this emulator the fast-terminal failure it no longer produces: status='Failed' with failureMessage='This Amazon Bedrock Runtime emulator does not run model inference for asynchronous invocations, so no output was written to the configured S3 location.' (carried as Cause 4 of 20261024T094806Z-bedrock-runtime-async-invoke-startasyncinvoke-over-validates-modelinput.md). Either way, status='Completed' is unreachable and no artifact is written; the only change is that the refusal is now a non-terminating poll rather than an immediate Failed.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite against the booted emulator and read the bedrock-runtime section; the check bedrock-runtime.async-invoke-output-retention-window reports 'Check timed out after 60.0s'.
2. Manually: s3.create_bucket(Bucket='<out-bucket>') (with CreateBucketConfiguration.LocationConstraint=<region> outside us-east-1).
3. bedrock-runtime.start_async_invoke(modelId='luma.ray-v2:0', modelInput={'prompt': 'Closeup of a cute old steampunk robot. Camera zoom in.', 'aspect_ratio': '16:9', 'loop': False, 'duration': '5s', 'resolution': '540p'}, outputDataConfig={'s3OutputDataConfig': {'s3Uri': 's3://<out-bucket>/'}}). Record the returned invocationArn.
4. Poll bedrock-runtime.get_async_invoke(invocationArn=<arn>) until status != 'InProgress'. Observe that status='Completed' is never reached (the poll does not settle on Completed).
5. s3.list_objects_v2(Bucket='<out-bucket>', Prefix=<key prefix of the returned outputDataConfig.s3OutputDataConfig.s3Uri>) and observe no object with Size > 0.
6. Expected on AWS: step 4 settles on status='Completed' and step 5 lists the written artifact; re-reading get_async_invoke every 2 s for ~60 s afterwards keeps answering status='Completed' with an unchanged s3Uri while the object stays present.
