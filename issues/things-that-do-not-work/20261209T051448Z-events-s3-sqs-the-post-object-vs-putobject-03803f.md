Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
Issue-Key: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule|_drain#36|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Commit: 12035809caa3d79c338d4cdb1f2b04ee78b3c904

# events__s3__sqs: the POST-Object vs PutObject reason-scoped EventBridge scenario still reaches no verdict — the signed POST Object upload / the 'Object Created' delivery never answers and the run stalls to the harness cap

> _Note: this issue was identified against the code base at commit `12035809caa3d79c338d4cdb1f2b04ee78b3c904`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostObject

## Description
1 net-new root cause, grounded in the single failing check under the `events__s3__sqs` heading that the replay marks neither ALREADY FILED nor OWNED (its sibling, s3-multi-event-type-routing-sqs, is OWNED by 20261201T040345Z-events-s3-sqs-the-per-event-type-s3.md and is skipped).

Nearest open issues, named here because neither carries this check's replay key as an owner: 20261209T040731Z-events-s3-sqs-the-post-object-vs-putobject--r3.md describes the same scenario stalling (filed against an earlier commit, dd9aa48571dd7ab06b67e518ee8e4a0c2074cb9d) and 20261201T040345Z-events-s3-sqs-the-per-event-type-s3.md covers only the per-event-type routing sibling. The replay still reports this check as failing, so the behavior is unchanged and is re-filed with the current replay key.

Cause 1 of 1: the scenario produces no answer at all — one of its two blocking waits never completes, so the run hangs to the suite's 60 s per-check cap with no HTTP status, no error code and no delivered event recorded.
  AWS: s3 PutBucketNotificationConfiguration with NotificationConfiguration={'EventBridgeConfiguration': {}} makes the bucket publish `aws.s3` / detail-type 'Object Created' events to the default event bus, and the creating operation is reported in detail.reason — a plain PutObject carries detail.reason 'PutObject', a browser form upload carries detail.reason 'POST Object' (https://docs.aws.amazon.com/AmazonS3/latest/userguide/EventBridge.html). An EventBridge rule whose pattern pins detail.reason therefore receives only the matching creations. A SigV4-signed POST Object to the bucket endpoint with success_action_status=201 answers HTTP 201, or answers 307 carrying a replacement <Endpoint> to follow, and HeadObject then reports the posted ContentLength (https://docs.aws.amazon.com/AmazonS3/latest/API/API_PostObject.html). POST Object is an HTML-form operation and is not in the Smithy model, so for the form POST itself this is documented/recorded behavior only; the reason literals and the bus publication are as documented above. Every poll in the check is bounded at 180 s, so against AWS the first poll returns in seconds.
  Emulator: nothing is answered. The replay records only `Check timed out after 60.0s` — no assertion in the check was reached, so no status, error code or message exists for any step. The first blocking wait is the positive control (a plain PutObject's 'Object Created' event with detail.reason 'PutObject' reaching the rule's queue); the second is the signed multipart/form-data POST to the bucket URL, which the check sends with urllib and follows 307s. An endpoint that accepts the connection and never responds, or a notification that is never published, hangs the run at one of those two points. Which of the two holds is recorded behavior only: the report carries no response from the emulator.
  Why: a client gets neither a result nor a refusal. A browser form-POST upload — the only way a browser writes to S3 without credentials — never completes, and automation that distinguishes a PutObject creation from a POST Object creation by detail.reason (the documented way to tell them apart) can never run. A hang is worse than a refusal: SDK and plain-HTTP callers block to their own timeouts and have no error code to retry on.
  Fix: whichever of the two seams holds the request open — S3's POST Object route (the bucket-level POST handler with its policy/signature verification, which must answer 201/303/4xx promptly rather than holding the connection) and the S3→EventBridge notification emitter, which must publish 'Object Created' to the default bus with detail.reason set from the creating operation ('PutObject' vs 'POST Object'). Neither may leave a request or a delivery outstanding.
  Traces: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Overall 1070/1159 (92.3%). Per-service: events__s3__sqs 39/41 (95%), 2 failed — one OWNED (s3-multi-event-type-routing-sqs), the other this one.

[mismatch] events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
  Error: Check timed out after 60.0s

The scenario's sequence: create a bucket; PutBucketNotificationConfiguration with an empty EventBridgeConfiguration and confirm it is reported back by GetBucketNotificationConfiguration; create two SQS queues (policy allowing events.amazonaws.com) and two rules on source 'aws.s3', detail-type 'Object Created', one pinning detail.reason='PutObject' and one detail.reason='POST Object'; PutObject and wait (bounded 180 s) for the PutObject-scoped queue to receive the event (positive control, which also measures the S3→EventBridge→SQS latency); send a SigV4-signed multipart/form-data POST Object (success_action_status=201) to the bucket URL and assert HTTP 201 plus HeadObject ContentLength; then wait for the POST-scoped rule to receive the event with detail.reason 'POST Object' while the PutObject-scoped queue stays empty.

Expected (AWS): HTTP 201 from the form POST (or a 307 naming <Endpoint>, which the check follows), HeadObject ContentLength equal to the posted payload length, exactly one 'Object Created' event with detail.reason 'POST Object' on the POST-scoped queue and none on the PutObject-scoped one, all inside the bounded polls.
Actual (emulator): no response at all; the run stalls to the harness cap with nothing recorded. The 60 s value is the harness's cap, and the bucket/queue/rule names and payload sizes are per-run values — the requirement is that every call answers and every matching delivery arrives.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule (report heading `events__s3__sqs`).
3. Isolate the first wait: create a bucket b; s3 put_bucket_notification_configuration(Bucket=b, NotificationConfiguration={'EventBridgeConfiguration': {}}); create an SQS queue with a policy allowing events.amazonaws.com to sqs:SendMessage; events put_rule with EventPattern {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":[b]},"reason":["PutObject"]}} and put_targets to that queue; s3 put_object(Bucket=b, Key='nd-post/x.bin', Body=b'x'*1024); receive_message on the queue. Expected: one event with detail.reason='PutObject' within seconds — note whether it ever arrives.
4. Isolate the second wait: build a SigV4-signed POST policy form for the same bucket (conditions: bucket, starts-with $key, x-amz-algorithm/credential/date, success_action_status=201, content-length-range) and send a multipart/form-data POST with the fields ordered key, …, file to the bucket URL, with a short client-side timeout set so the hang is observable. Expected: HTTP 201 (or 307 naming <Endpoint>), then head_object reporting the posted ContentLength.
5. With both legs answering, confirm the form-POST creation's event carries detail.reason='POST Object', reaches only the POST-scoped rule's queue, and that the PutObject-scoped queue stays empty (depth 0) while a later put_object still reaches it.
