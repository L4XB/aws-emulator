Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected
Issue-Key: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive|run#27|Timeout|dlq_messages = sqs.receive_message(
Issue-Key: glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected|_receive_from_dlq#30|Timeout|resp = sqs.receive_message(QueueUrl=dlq_url, MaxNumberOfMessages=1, WaitTimeSeconds=wait)
Issue-Commit: 4ee12a5c9d42073e7c18d33cdcb4b4f4d236ed4e

# glue__sqs: an event-mode crawler with an EventQueueArn/DlqEventQueueArn never consumes its event queue, so both DLQ-contract checks hang to the 60 s cap

> _Note: this issue was identified against the code base at commit `4ee12a5c9d42073e7c18d33cdcb4b4f4d236ed4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
One net-new root cause (Cause 1 of 1) reached through the glue__sqs behavioral checks, grounded in two failing checks.

Cause 1 of 1 — a crawler whose S3 target carries EventQueueArn (and DlqEventQueueArn) with RecrawlPolicy.RecrawlBehavior = CRAWL_EVENT_MODE does not receive or delete anything from that queue while it crawls, so a queued event is never drained and the DLQ-vs-discard contract can never be reached. Failing checks: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive, glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected.

AWS: recorded behavior only — the Glue model types CrawlerTargets/S3Target (EventQueueArn, DlqEventQueueArn) and RecrawlPolicy/RecrawlBehavior=CRAWL_EVENT_MODE but says nothing about queue consumption. Recorded: during a crawl in event mode, the crawler receives the messages currently on the queue named by EventQueueArn and deletes each one it has handled, so after the crawl the event queue's ApproximateNumberOfMessages is 0. A message that is not a parseable S3 event notification is deleted on its FIRST receive and discarded outright: the crawl still finishes with LastCrawl.Status = 'SUCCEEDED', no catalog change is made for it (the table's partition count is unchanged), and because the message never exhausts the queue's maxReceiveCount it is NEVER redriven to the queue named by DlqEventQueueArn — that DLQ stays empty across the whole flow. A well-formed S3 event queued afterwards is still consumed on the next crawl and adds its partition, and the DLQ remains empty then too.

Emulator: neither check reaches any verdict — both end with 'Check timed out after 60.0s'. In each, the malformed message is sent to the event queue, the crawler is started and reported ready, and the check then polls the event queue's ApproximateNumberOfMessages waiting for it to fall to 0 (and long-polls the DLQ for the absence); the count never drops, so the check spends its whole budget in that wait and is cut off at the harness cap. No receive, no delete and no DLQ redrive is observable: the crawl simply ignores the configured event queue. The second check cannot even reach its positive control — the well-formed event queued after the malformed one is likewise never consumed, so the second partition never appears.

Why: a client that wires EventQueueArn (plus a DLQ) to drive incremental, event-mode crawls sees its event queue grow without bound while every crawl reports SUCCEEDED — the emulator gives no refusal and no error to debug. Incremental crawls therefore never pick up new objects (the catalog silently stops tracking data), and the two destinations a bad event can take (discarded on first receive vs. redriven to the DLQ) are indistinguishable, so logic and alarms built on the DLQ being empty-unless-broken are untestable and will behave differently against real Glue.

Fix: the crawler's event-mode queue consumer in the StartCrawler/crawl worker path — during a crawl in CRAWL_EVENT_MODE it must receive from the queue named by the target's EventQueueArn, apply each parseable S3 event notification to the catalog, DeleteMessage every message it has handled (including one it cannot parse, on the first receive, without failing the crawl), and never itself publish to the DlqEventQueueArn queue.

Related but NOT covering these checks: open issue 20261111T052620Z-glue-sqs-3-net-new-causes-an-event.md describes this absence as its Cause 3 and lists deploy-glue-crawler-sqs-dlq-configured-positive among its trace ids, but the replay attributed neither check to it (neither is reported OWNED), and glue-crawler-sqs-dlq-receives-malformed-event-rejected is not in it at all — so both are filed here; a fixer should close them together.

Traces: the two checks above; the crawler worker / event-mode consumer in services/service-com-amazonaws-glue-awsglue/src.

## Evidence
Expected (AWS): after StartCrawler on an event-mode crawler whose S3 target has EventQueueArn=<evq> and DlqEventQueueArn=<dlq>, with one unparseable message on <evq>:
  - sqs.get_queue_attributes(QueueUrl=<evq>, AttributeNames=['ApproximateNumberOfMessages'])['Attributes']['ApproximateNumberOfMessages'] == '0'
  - glue.get_crawler(...)['Crawler']['LastCrawl']['Status'] == 'SUCCEEDED'
  - glue.get_partitions(...) count unchanged by the malformed event
  - sqs.receive_message(QueueUrl=<dlq>, WaitTimeSeconds=20) returns no message carrying that body, across the whole flow
  - a well-formed S3 event sent afterwards is consumed by the next crawl and adds exactly one partition

Actual (emulator), from the replay:
  [mismatch] glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive
  Error: Check timed out after 60.0s
      (cut off inside the poll 'main queue drained of the malformed event by the crawl' — ApproximateNumberOfMessages never reaches 0)
  [mismatch] glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected
  Error: Check timed out after 60.0s
      (same wait: the malformed message is never drained from the event queue, so the DLQ absence read and the well-formed positive control are never reached)
The queue is never drained in either check, whether the crawler is created directly or deployed through CloudFormation. The bucket/queue/crawler names and the probe marker string are per-run values and are not part of the requirement.

## Steps to Reproduce
Variant A (direct):
1. Create a bucket; put data/table1/dt=2024-01-01/data.csv.
2. Create two SQS queues, <evq> and <dlq> (give <evq> a RedrivePolicy at <dlq> with maxReceiveCount 1 to make redrive observable).
3. Create a Glue crawler role allowing s3 read plus sqs receive/delete on both queues.
4. glue.create_crawler(Name=<c>, Role=<role>, DatabaseName=<db>, Targets={'S3Targets':[{'Path':'s3://<bucket>/data/','EventQueueArn':<evq arn>,'DlqEventQueueArn':<dlq arn>}]}, RecrawlPolicy={'RecrawlBehavior':'CRAWL_EVENT_MODE'}).
5. glue.start_crawler(Name=<c>); wait for READY and LastCrawl.Status == 'SUCCEEDED'.
6. sqs.send_message(QueueUrl=<evq>, MessageBody='{"not_an_s3_event": true, "marker": "..."}').
7. glue.start_crawler(Name=<c>); wait for READY, then read sqs.get_queue_attributes(QueueUrl=<evq>, AttributeNames=['ApproximateNumberOfMessages']) — observe it is still 1 (never 0), and sqs.receive_message on <dlq> stays empty. The partition count is unchanged, as expected, but the message is never consumed.
8. Send a well-formed S3 event-notification body for a new key data/table1/dt=2024-01-02/data.csv and crawl again — observe no second partition appears, because the event is never consumed either.

Variant B (CloudFormation): deploy a stack with the bucket, the event queue (VisibilityTimeout 5, RedrivePolicy at the DLQ with maxReceiveCount 1), the DLQ, the Glue role, the database and the crawler with EventQueueArn/DlqEventQueueArn, then repeat steps 5-7 against the stack outputs QueueUrl/DlqUrl — same result.
