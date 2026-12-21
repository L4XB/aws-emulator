Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected
Issue-Key: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive|run#27|Timeout|dlq_messages = sqs.receive_message(
Issue-Key: glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected|_receive_from_dlq#30|Timeout|resp = sqs.receive_message(QueueUrl=dlq_url, MaxNumberOfMessages=1, WaitTimeSeconds=wait)
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.sqs#AmazonSQS
Issue-Commit: ca4d1e1d75b33638d12ffcc5d0c0730e3fb85f62

# glue__sqs: both CRAWL_EVENT_MODE crawler / SQS event-queue checks reach no verdict — each is cut off at the 60 s harness cap

> _Note: this issue was identified against the code base at commit `ca4d1e1d75b33638d12ffcc5d0c0730e3fb85f62`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
Cause 1 of 1: a Glue crawler configured with RecrawlPolicy.RecrawlBehavior=CRAWL_EVENT_MODE and an S3Target carrying EventQueueArn/DlqEventQueueArn never completes the event-mode crawl flow, so both behavioral checks that exercise it are cut off at the 60 s harness cap without reaching any assertion. This is not covered by the open issue 20261111T052620Z-glue-sqs-3-net-new-causes-an-event.md, which is about WHAT an event-mode crawl publishes (one table named after the include path, no Glue Crawler State Change event) rather than the crawl never settling at all; that issue carries neither of the check ids below.
AWS: StartCrawler on an event-mode crawler moves the crawler through State RUNNING/STOPPING back to READY within the run, drains the messages it finds on the S3Target's EventQueueArn (deleting on first receive even for a payload it cannot parse as an S3 event notification, so the message never exhausts its RedrivePolicy maxReceiveCount and never reaches DlqEventQueueArn), and reports LastCrawl.Status=SUCCEEDED. Recorded behavior only — the Smithy model describes the EventQueueArn/DlqEventQueueArn members but not the crawl's runtime.
Emulator: neither check produces an assertion failure or a service error — both end as 'Check timed out after 60.0s'. The checks block in exactly the event-mode flow: the CFN-deployed variant on the stack deploy plus _first_crawl/_wait_for_crawler_ready (polling GetCrawler until Crawler.State == 'READY') and the drain of ApproximateNumberOfMessages on the event queue, and the API-created variant on the same crawler start/ready/drain sequence. So the crawler either never returns to READY or never consumes its event queue; in both cases no verdict is reachable.
Why: a client that wires S3 event notifications to a crawler sees StartCrawler accepted and then waits indefinitely: the crawl never settles, the event queue is never drained, and neither the positive (partition added, DLQ empty) nor the negative (malformed event discarded, not dead-lettered) behavior can be observed.
Fix: the Glue crawler run component in the glue service — the StartCrawler/GetCrawler state machine must reach a terminal LastCrawl.Status and READY State, and the event-mode path must receive-and-delete from the S3Target's EventQueueArn (discarding unparseable payloads rather than leaving them to redrive).
Traces: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive, glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected.

## Evidence
Expected: StartCrawler on a CRAWL_EVENT_MODE crawler settles (GetCrawler Crawler.State back to 'READY', LastCrawl.Status == 'SUCCEEDED') and the event queue's ApproximateNumberOfMessages returns to 0 while the DLQ stays empty. Actual: both checks report 'Error: Check timed out after 60.0s' with no assertion reached — no crawl verdict, no queue drain observed.

## Steps to Reproduce
Create an SQS event queue (VisibilityTimeout 5, RedrivePolicy maxReceiveCount 1 onto a DLQ), an S3 bucket notifying s3:ObjectCreated:* to that queue, a Glue database and a role trusted by glue.amazonaws.com with the SQS/S3 actions, then CreateCrawler with Targets.S3Targets=[{Path:'s3://<bucket>/data/', EventQueueArn:<queue arn>, DlqEventQueueArn:<dlq arn>}] and RecrawlPolicy={RecrawlBehavior:'CRAWL_EVENT_MODE'}. Put an object, call StartCrawler and poll GetCrawler for State=='READY' and LastCrawl.Status; then send a non-S3-event body to the event queue, StartCrawler again and poll ApproximateNumberOfMessages on the event queue and ReceiveMessage on the DLQ.
