Issue-Severity: MEDIUM
Issue-Commit: dd9aa48571dd7ab06b67e518ee8e4a0c2074cb9d

# events__s3__sqs: the POST-Object vs PutObject reason-scoped EventBridge scenario reaches no verdict — the run stalls past the 60 s cap instead of answering its signed POST Object upload or delivering the Object Created event

> _Note: this issue was identified against the code base at commit `dd9aa48571dd7ab06b67e518ee8e4a0c2074cb9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostObject

## Description
1 net-new root cause, grounded in the one failing check under the `events__s3__sqs` heading that is neither ALREADY FILED nor OWNED (its sibling, s3-multi-event-type-routing-sqs, is OWNED by 20261201T040345Z-events-s3-sqs-the-per-event-type-s3.md and is skipped).

Nearest open issue: 20261028T105230Z-s3-8-net-new-root-causes-in-the.md reports POST Object as unrouted in S3's request surface. It does not carry this check's replay key, it is filed against the `s3` heading rather than this scenario, and it claims a refusal (an unrouted request), not a stall — so it does not cover the no-verdict outcome below, which is what this check observes. Precedent for filing a stall as its own cause: 20261129T231503Z-ec2-s3-sqs-ssm-the-guest-written-s3.md.

Cause 1 of 1: the scenario never reaches a verdict — one of its blocking waits never completes, so the whole run hangs to the suite's 60 s cap with no response, status or error recorded.
  AWS: each step of this scenario completes in ordinary API time. s3 PutBucketNotificationConfiguration with NotificationConfiguration={'EventBridgeConfiguration': {}} makes the bucket emit `aws.s3` / detail-type 'Object Created' events to the default bus, and an EventBridge rule whose pattern pins detail.reason receives only the matching creations: a plain PutObject carries detail.reason 'PutObject', and a browser form upload carries detail.reason 'POST Object' (https://docs.aws.amazon.com/AmazonS3/latest/userguide/EventBridge.html). A signed POST Object to the bucket endpoint with success_action_status=201 answers HTTP 201 (or a 307 naming a replacement <Endpoint> that is followed), and HeadObject then reports the uploaded ContentLength (https://docs.aws.amazon.com/AmazonS3/latest/API/API_PostObject.html). Each of the check's polls is bounded (180 s), so against AWS the first poll returns within seconds.
  Emulator: nothing is answered at all — the replay reports only `Check timed out after 60.0s`, with no assertion reached, no HTTP status and no error code. The first blocking wait is the positive control (a plain PutObject's 'Object Created'/reason 'PutObject' event reaching the rule's queue); the second is the signed multipart/form-data POST to the bucket URL, which `_http_post_following_redirect` sends with urllib and no timeout, so an endpoint that accepts the connection and never responds hangs the run there. Either way the scenario is unobservable: it produces no verdict rather than a wrong one. Recorded behavior only as to which of the two waits hangs — the report carries no response from the emulator.
  Why: a client gets neither an answer nor a refusal. A browser-based form upload (the only way a browser PUTs to S3 without credentials) either never completes or its creation event never arrives, and automation that distinguishes a PutObject creation from a POST Object creation by detail.reason — the documented way to tell them apart — can never run. A hang is worse than a refusal: SDK/HTTP callers block to their own timeouts and cannot retry on a code.
  Fix: whichever of the two seams holds the request open — S3's POST Object route (the bucket-level POST handler and its policy/signature verification, which must answer 201/303/4xx promptly) and the S3→EventBridge notification emitter that must publish 'Object Created' with detail.reason set from the creating operation ('PutObject' vs 'POST Object'). Neither may leave a request or a delivery outstanding.
  Traces: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Per-service pass rate: events__s3__sqs 39/41 (95%), 2 failed; one is OWNED (s3-multi-event-type-routing-sqs), the other is this one.

[mismatch] events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
  Error: Check timed out after 60.0s

No assertion in the check was reached, so the emulator recorded no status, no error code and no message for any step. The scenario's sequence is: create a bucket; PutBucketNotificationConfiguration with an empty EventBridgeConfiguration and confirm it is reported back; create two queues and two rules on source 'aws.s3', detail-type 'Object Created', one pinning detail.reason='PutObject' and one 'POST Object'; PutObject and wait (bounded 180 s) for the PutObject-scoped queue to receive the event (the positive control, which also measures S3→EventBridge→SQS latency); then send a SigV4-signed multipart/form-data POST Object to the bucket URL and assert HTTP 201 and HeadObject ContentLength; then wait for the POST-scoped rule to receive the event with detail.reason 'POST Object' while the PutObject-scoped queue stays empty.

Expected (AWS): HTTP 201 from the form POST (or a 307 carrying <Endpoint>, which the check follows), HeadObject ContentLength equal to the posted payload length, one 'Object Created' event with detail.reason 'POST Object' on the POST-scoped queue and none on the PutObject-scoped one — all within the bounded polls.
Actual (emulator): no response at all; the run hangs to the 60 s cap. The 60 s value is the harness's cap and the bucket/queue/rule names are per-run values; the requirement is that each call answers and each delivery arrives.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule (report heading `events__s3__sqs`).
3. Isolate the first wait: create a bucket, s3 put_bucket_notification_configuration(Bucket=b, NotificationConfiguration={'EventBridgeConfiguration': {}}); create an SQS queue with a policy allowing events.amazonaws.com; events put_rule with pattern {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":[b]},"reason":["PutObject"]}} and put_targets to the queue; s3 put_object; receive_message on the queue.
   Expected: one event with detail.reason='PutObject' within seconds. Note whether it ever arrives.
4. Isolate the second wait: build a SigV4-signed POST policy form for the same bucket (success_action_status=201) and send a multipart/form-data POST with fields in order key, …, file to the bucket URL, with a client-side timeout set.
   Expected: HTTP 201 (or 307 naming <Endpoint>), and head_object reporting the posted ContentLength. Actual: the request does not complete — set a short timeout to observe it rather than hanging.
5. With both legs answering, confirm the POST creation's event carries detail.reason='POST Object' and is withheld from the PutObject-scoped rule's queue.
