Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.fifo-batch-with-a-non-ascii-group-id-entry-rejected-whole sqs.fifo-group-id-non-ascii-letter-or-symbol-rejected
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.fifo-batch-with-a-non-ascii-group-id-entry-rejected-whole|run#6|AssertionError|assert re.fullmatch(url_form, url), f"CreateQueue QueueUrl {url!r} does not have the form {url_form!r}"
Issue-Key: sqs.fifo-group-id-non-ascii-letter-or-symbol-rejected|run#6|AssertionError|assert re.fullmatch(url_form, url), f"CreateQueue QueueUrl {url!r} does not have the form {url_form!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: db3807ec3bb3e53475b050bf86ccaf2817864f99

# sqs: CreateQueue publishes a QueueUrl whose authority is the bare loopback socket instead of the sqs.<region>.<domain> endpoint form

> _Note: this issue was identified against the code base at commit `db3807ec3bb3e53475b050bf86ccaf2817864f99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQueue

## Description
One net-new root cause, grounded in two failing behavioral checks the replay report left unmarked (no ALREADY-FILED marker, no OWNED marker).

Cause 1 of 1: the QueueUrl CreateQueue returns carries no service/region authority at all - it is the emulator's raw listener socket.

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json) models CreateQueue's output as CreateQueueResult.QueueUrl (target String) with no trait constraining its form, so the form is recorded behavior only: AWS answers HTTP 200 with a QueueUrl whose authority is the SQS service endpoint for the region the request was addressed to - host `sqs.<region>.<domain>` (the recording's `sqs.us-west-2.amazonaws.com`) - followed by the path `/<accountId>/<queueName>`. The fixed part of the value is the scheme, the `sqs.<region>.` authority prefix and the two-segment path shape; the variable parts are the region, the account id and the queue name, all taken from the request and the caller's credentials. The concrete domain suffix and port of any one recording are NOT the requirement - the checks accept `https?://sqs\.<region>\.[^/]+/<account>/<name>` - but the authority must name the service and the region, and it must be an authority the emulator also answers on, because the QueueUrl is the only handle every queue-addressed operation takes (SendMessage, SendMessageBatch, ReceiveMessage, DeleteMessage, GetQueueAttributes, SetQueueAttributes, PurgeQueue, DeleteQueue) and clients hand it straight back.

Emulator: CreateQueue answers 200 with a QueueUrl of the form `https://127.0.0.1:<port>/<accountId>/<queueName>` - the bound data-listener socket. The path half is right; the authority half carries neither the `sqs.` service label nor the region, so nothing in the value identifies the service or region.

Why: a client that parses the returned QueueUrl - which every AWS SDK does to infer region and to build the queue ARN, and which IaC, queue policies and RedrivePolicy documents do to build `Resource` strings - recovers no region and no service from it. Region inference falls back to the client's configured default or fails, ARN derivation from the URL produces a malformed ARN, and any cross-check of a stored QueueUrl against GetQueueUrl/ListQueues output is comparing values whose authority changes with every boot (the port is ephemeral). Both failing checks stop on this assertion before they ever reach the FIFO MessageGroupId behaviour they exist to grade, so that behaviour is unobservable too.

Fix: the shared queue-URL builder in the sqs crate that CreateQueue's handler/serializer calls (and that GetQueueUrl, ListQueues and ListDeadLetterSourceQueues share) - render the authority as the SQS endpoint for the request's region, `sqs.<region>.<the emulator's own served domain>`, and keep only `/<accountId>/<queueName>` from state. The emulator must serve that authority, so this is one change in the builder plus the listener/host mapping that makes `sqs.<region>.<domain>` reach the same listener.

Related, but NOT covering these checks: 20261030T043433Z-sqs-queue-urls-are-emitted-with-the-emulator.md (RESOLVED) recorded this exact value (`https://127.0.0.1:<port>/<account>/<name>`) against WIRE fixture steps and therefore owns none of these behavioral replay keys - the value has come back. 20270101T020403Z-sqs-queue-urls-announce-an-authority-the-emulator.md (open) is a WIRE issue requiring the authority to be one the emulator serves, after the emulator had been publishing the unserved `sqs.<region>.localhost:<port>`; it carries neither of these check ids. The two requirements are satisfied together only by an authority that both has AWS's `sqs.<region>.` form and is served by the emulator - neither by the raw loopback socket observed here nor by an unserved AWS production name.

Traces: sqs.fifo-batch-with-a-non-ascii-group-id-entry-rejected-whole, sqs.fifo-group-id-non-ascii-letter-or-symbol-rejected.

## Evidence
Cause 1 - two failing checks, both verdict `mismatch`, both failing on the same assertion made immediately after CreateQueue and before any FIFO behaviour is exercised.

[mismatch] sqs.fifo-batch-with-a-non-ascii-group-id-entry-rejected-whole
  File "check_sqs_fifo_batch_with_a_non_ascii_group_id_entry_rejected_whole.py", line 79, in run
    assert re.fullmatch(url_form, url), f"CreateQueue QueueUrl {url!r} does not have the form {url_form!r}"
  AssertionError: CreateQueue QueueUrl 'https://127.0.0.1:33153/000000000000/sim2real-behav-batchgrp-df7fba5ca800.fifo' does not have the form 'https?://sqs\\.us\\-west\\-2\\.[^/]+/000000000000/sim2real\\-behav\\-batchgrp\\-df7fba5ca800\\.fifo'

[mismatch] sqs.fifo-group-id-non-ascii-letter-or-symbol-rejected
  File "check_sqs_fifo_group_id_non_ascii_letter_or_symbol_rejected.py", line 72, in run
    assert re.fullmatch(url_form, url), ...
  AssertionError: CreateQueue QueueUrl 'https://127.0.0.1:38743/000000000000/sim2real-behav-grpchars-558800b4c51f.fifo' does not have the form 'https?://sqs\\.us\\-west\\-2\\.[^/]+/000000000000/sim2real\\-behav\\-grpchars\\-558800b4c51f\\.fifo'

The expected form is built by the check itself as rf"https?://sqs\\.{re.escape(ctx.region)}\\.[^/]+/{re.escape(ctx.account)}/{re.escape(name)}" - i.e. the domain suffix is deliberately unconstrained ([^/]+) and no port or host literal is required; what is required is the `sqs.<region>.` authority prefix and the `/<account>/<name>` path.

Expected (AWS): HTTP 200, QueueUrl = https://sqs.<region>.<domain>/<accountId>/<queueName>, region/account/name taken from the request and credentials.
Actual (emulator): HTTP 200, QueueUrl = https://127.0.0.1:<ephemeral port>/<accountId>/<queueName> - no service label, no region.

The concrete IP, port, account id and queue names above are per-run values and are not part of the requirement.

Smithy citation: CreateQueue -> CreateQueueResult { QueueUrl: String } (no length/pattern trait); QueueUrl is the input member of every queue-addressed SQS operation. Modeled CreateQueue errors: InvalidAddress(404), InvalidAttributeName(400), InvalidAttributeValue(400), InvalidSecurity(403), QueueDeletedRecently(400), QueueNameExists(400), RequestThrottled(403), UnsupportedOperation(400) - none of them applies here; the call succeeds with a wrong value.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. Call sqs:CreateQueue(QueueName="<name>.fifo", Attributes={FifoQueue: "true", ContentBasedDeduplication: "true"}) against the emulator's endpoint and read CreateQueueResult.QueueUrl.
   Expected: it matches https?://sqs\.<region>\.[^/]+/<accountId>/<name>.fifo
   Observed: https://127.0.0.1:<port>/<accountId>/<name>.fifo
3. Confirm the returned authority is also reachable: build a fresh SQS client whose endpoint is that URL's scheme://authority and call SendMessage/ReceiveMessage with the URL - it must reach the queue just created. The fix must satisfy both: AWS's sqs.<region>.<domain> form AND reachability.
4. Re-replay the behavioral suite checks sqs.fifo-batch-with-a-non-ascii-group-id-entry-rejected-whole and sqs.fifo-group-id-non-ascii-letter-or-symbol-rejected; with the URL form correct they go on to grade the FIFO MessageGroupId refusals they exist for.
