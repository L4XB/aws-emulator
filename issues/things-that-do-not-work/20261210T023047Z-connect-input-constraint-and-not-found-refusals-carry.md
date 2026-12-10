Issue-Source: trace-sweep-divergence
Issue-Trace: connect-queue-capacity-hours-search-lifecycle
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-queue-capacity-hours-search-lifecycle
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|UpdateQueueMaxContacts|4xx->4xx|$.Message
Issue-Key: connect|UpdateQueueMaxContacts|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|SearchQueues|4xx->4xx|$.Message
Issue-Key: connect|SearchQueues|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|DescribeQueue|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 727b5a301510142e60bcd63296c59beb7559e257

# connect: input-constraint and not-found refusals carry generic emulator text instead of AWS's Connect error code and message

> _Note: this issue was identified against the code base at commit `727b5a301510142e60bcd63296c59beb7559e257`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateQueueMaxContacts

## Description
This issue bundles 3 causes in the connect crate that share one fault: the emulator refuses with the right HTTP status but the wrong error identity and wording — two constraint refusals are emitted as a generic, unmodeled ValidationException with the Smithy framework's "N validation error(s) detected..." text, and one not-found refusal carries a generic message that does not name the missing resource.

Cause 1 of 3 — UpdateQueueMaxContacts rejects a negative MaxContacts as ValidationException with framework text.
AWS: Smithy: UpdateQueueMaxContacts -> POST /queues/{InstanceId}/{QueueId}/max-contacts, member MaxContacts targets QueueMaxContacts with @range min 0; the operation's modeled client errors are InvalidParameterException(400), InvalidRequestException(400) and ResourceNotFoundException(404) — ValidationException is NOT modeled on this operation or as a service-common error. The recorded refusal is HTTP 400 with Message "The value for QueueMaxContacts must be greater than or equal to 0". That message is entirely fixed text: the subject is the shape name QueueMaxContacts and the bound 0 is the modeled @range min, so nothing in it comes from the request.
Emulator: HTTP 400 with x-amzn-errortype: ValidationException and Message "1 validation error detected: Value '-1' at 'maxContacts' failed to satisfy constraint: Member must have value greater than or equal to 0". In that text the fixed part is "N validation error(s) detected: Value '<v>' at '<member path>' failed to satisfy constraint: Member must have value greater than or equal to <min>" and the value/member path come from the request — i.e. it is the generic Smithy constraint template, not AWS's Connect sentence, and it is tagged with an error code the service does not model.
Why: an SDK maps x-amzn-errortype to a typed exception. A client writing `except connect.exceptions.InvalidParameterException` does not catch ValidationException, so it crashes on an input error it explicitly handles; code or operators matching on the message see different wording.
Fix: the connect crate's UpdateQueueMaxContacts validation path — the range refusal must be raised as InvalidParameterException with AWS's sentence rather than left to the shared Smithy constraint reporter.
Traces: connect-queue-capacity-hours-search-lifecycle#task#11.

Cause 2 of 3 — SearchQueues rejects an over-max MaxResults as ValidationException with framework text.
AWS: Smithy: SearchQueues -> POST /search-queues, member MaxResults targets MaxResult500 with @range 1..500; modeled client errors are InvalidParameterException(400), InvalidRequestException(400), ResourceNotFoundException(404) — again no ValidationException. The recorded refusal is HTTP 400 with Message "The value for MaxResults must be less than or equal to 500" — fixed text naming the input member MaxResults and the modeled maximum 500.
Emulator: HTTP 400 with x-amzn-errortype: ValidationException and Message "1 validation error detected: Value '501' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 500" — the same generic constraint template, with the rejected value and lower-cased member path taken from the request.
Why: same as cause 1 — paginating clients that clamp MaxResults by catching InvalidParameterException are instead handed an unmodeled error type, and the shared template proves the refusal is produced by the generic validator rather than by the operation.
Fix: the connect crate's SearchQueues validation path (same shared constraint-reporting seam as cause 1).
Traces: connect-queue-capacity-hours-search-lifecycle#task#13.

Cause 3 of 3 — DescribeQueue's 404 does not name the missing queue.
AWS: Smithy: DescribeQueue -> GET /queues/{InstanceId}/{QueueId}, error ResourceNotFoundException (@httpError 404, member Message, documented "The specified resource was not found"). The recorded Message is "Queue not found: <QueueId>": the fixed text is "Queue not found: " and the single variable part is the QueueId taken verbatim from the request URI (the recording's a892eeb4-5c5b-4143-aaf8-c5e69638191b is that run's id, not part of the template).
Emulator: the status (404) and the error type are right, but Message is the constant "Resource not found" — it names neither the resource kind nor the id that was not found.
Why: the id in the message is how a caller tells which of several queue ids in a batch was rejected; a constant string makes every 404 indistinguishable and breaks log/assertion matching against AWS.
Fix: the connect crate's DescribeQueue not-found path / the shared Connect not-found message builder, which must interpolate the resource kind and the requested id.
Traces: connect-queue-capacity-hours-search-lifecycle#task#17.

## Evidence
Replay of trace set simparity-wire-aws-v1 (3 divergence clusters, all service=connect, fixture connect-queue-capacity-hours-search-lifecycle):

1) task#11 UpdateQueueMaxContacts — expected 400, got 400:
   $.Message: expected 'The value for QueueMaxContacts must be greater than or equal to 0',
              got "1 validation error detected: Value '-1' at 'maxContacts' failed to satisfy constraint: Member must have value greater than or equal to 0"
   $headers.x-amzn-errortype: got 'ValidationException' (not a modeled error of this operation; AWS's modeled 400s are InvalidParameterException / InvalidRequestException)

2) task#13 SearchQueues — expected 400, got 400:
   $.Message: expected 'The value for MaxResults must be less than or equal to 500',
              got "1 validation error detected: Value '501' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 500"
   $headers.x-amzn-errortype: got 'ValidationException'

3) task#17 DescribeQueue (unknown queue id) — expected 404, got 404:
   $.Message: expected 'Queue not found: <QueueId>', got 'Resource not found'

## Steps to Reproduce
1. Create a Connect instance and a queue in it.
2. UpdateQueueMaxContacts(InstanceId, QueueId, MaxContacts=-1): expect 400 InvalidParameterException with Message 'The value for QueueMaxContacts must be greater than or equal to 0'; observe 400 ValidationException with the generic "1 validation error detected: ..." text.
3. SearchQueues(InstanceId, MaxResults=501): expect 400 InvalidParameterException with Message 'The value for MaxResults must be less than or equal to 500'; observe 400 ValidationException with the generic constraint text.
4. DescribeQueue(InstanceId, QueueId=<a queue id that was never created>): expect 404 ResourceNotFoundException with Message 'Queue not found: <that id>'; observe 404 with Message 'Resource not found'.
