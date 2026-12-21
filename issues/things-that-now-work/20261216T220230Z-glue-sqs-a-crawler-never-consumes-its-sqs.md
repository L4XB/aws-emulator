Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected
Issue-Key: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive|run#27|Timeout|dlq_messages = sqs.receive_message(
Issue-Key: glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected|_receive_from_dlq#30|Timeout|resp = sqs.receive_message(QueueUrl=dlq_url, MaxNumberOfMessages=1, WaitTimeSeconds=wait)
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# glue__sqs: a crawler never consumes its SQS event queue, so neither the discarded malformed event nor the empty DLQ can be observed

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCrawler / StartCrawler (event-queue crawl)

## Description
Cause 1 of 1: an event-driven Glue crawler configured with an SQS event queue and a DlqEventQueueArn never drains the queue.

AWS: recorded behaviour only. A crawler with an event queue deletes a message it cannot parse on the first receive — it discards it rather than routing it to the DlqEventQueueArn queue, so the message never exhausts a receive count — while a well-formed S3 event queued after it is processed (adding one partition) and the DLQ stays empty.

Emulator: both checks waited on the crawler's effect and were killed at the 60s budget (`Check timed out after 60.0s`), so the malformed message was never drained, no partition was added for the well-formed event, and the DLQ assertion is vacuous.

Why: a client running an event-driven crawler sees messages pile up on its event queue forever, the catalog is never updated from S3 events, and the DLQ configuration appears inert.

Fix: the Glue crawler's event-queue consumption path — receive and delete messages from the configured event queue (discarding unparseable ones) and apply the well-formed events to the catalog.

Traces: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive, glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected.

## Evidence
Expected: the malformed message deleted on first receive (never dead-lettered, receive count never exhausted) and the well-formed S3 event adding one partition with the DLQ empty.
Actual: no consumption observed in either check — 'Check timed out after 60.0s'.

## Steps to Reproduce
1. Create an S3 bucket, an event queue, a dead-letter queue and a Glue crawler with EventQueueArn/DlqEventQueueArn set (directly or via CloudFormation).
2. Put a malformed message on the event queue, then a well-formed S3 ObjectCreated event, and StartCrawler.
3. Poll the event queue and the DLQ and read the table's partitions: nothing is consumed and no partition is added.

## Resolution

Cause 1 of 1 is DECLINED as not a defect: the event-queue consumption path the Fix section asks
for is in `services/service-com-amazonaws-glue-awsglue/src/state/crawl_event_source.rs`
(`consume_crawl_object_changes` -> `drain_queue`), reached from `crawl_source::perform_crawl`,
which `ops/start_crawler.rs` awaits. A crawl whose `RecrawlPolicy$RecrawlBehavior` is
`CRAWL_EVENT_MODE` receives every message waiting on each target's `EventQueueArn` and deletes
it by the receive that read it — including one no object change can be read out of — reads the
changed folder out of the well-formed ones and catalogues it as a partition, publishes nothing
to the `DlqEventQueueArn` queue, and still comes to rest `SUCCEEDED` with the crawler `READY`.

What this change adds is coverage on the two axes nothing reached:

* `core/router/tests/all/glue_event_mode_crawl_drains_its_event_queue_as_signed_traffic.rs` —
  the COUNT and ORDER of what is waiting (one body, a readable change behind an unreadable one,
  and more messages than one `ReceiveMessage` serves, so the drain takes several receives), over
  a router serving AUTHENTICATED traffic. Every suite that predates it turns request
  authentication off, so a crawl whose own in-process hop to Amazon SQS was refused would have
  looked exactly like a crawl that drained nothing; with every call signed, it still drains.
* unit tests in `crawl_event_source.rs` for what one body names, the folder a key sits in, and
  the bounds on both.

Why the two recorded checks still time out: both spend the harness's 60 s cap inside their own
dead-letter `ReceiveMessage` window, a long poll on a queue a correct crawl never publishes to,
which can only end on the client's own clock. The keys of the earlier filings of these same two
units record the progress: they moved from `_poll_until|last = probe()` — the poll for the event
queue's depth reaching 0 — to the dead-letter receive that follows it, so the drain this issue
says never happens is what carried both checks past that poll.
