Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-list-distributions-by-connection-mode-argument-errors
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-list-distributions-by-connection-mode-argument-errors list-distributions-by-connection-function-errors key-group-distribution-listing-page-argument-refusals origin-request-policy-distribution-listing-page-argument-refusals cloudfront-list-key-value-stores-argument-errors cloudfront-list-realtime-log-configs-argument-errors
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListDistributionsByConnectionMode|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|ListDistributionsByConnectionMode|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|ListDistributionsByConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|ListDistributionsByConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|ListDistributionsByKeyGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|ListDistributionsByOriginRequestPolicyId|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|ListKeyValueStores|4xx->2xx|$.ErrorResponse
Issue-Key: cloudfront|ListKeyValueStores|4xx->2xx|status
Issue-Key: cloudfront|ListRealtimeLogConfigs|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|ListRealtimeLogConfigs|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|ListRealtimeLogConfigs|4xx->4xx|status
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront list pagination arguments are refused with the wrong code and message

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDistributionsByConnectionMode

## Description
The emulator's pagination-argument refusals diverge from AWS on all three axes: the Marker message is worded differently (and differently again depending on which list operation is called), a non-numeric MaxItems is reported as a semantic argument error rather than a parse failure, a zero MaxItems is not refused at all, and an unknown realtime-log marker is reported as a missing resource. 7 net-new causes across six list operations.

Cause 1 of 7: ListDistributionsByConnectionMode with a Marker that is not a distribution id.
AWS: 400 with message `Marker must be a valid distribution Id` — fixed text, lower-case `distribution`, no interpolation. Recorded behavior (the operation models `InvalidArgument` @400; the sentence itself is recorded only).
Emulator: 400 with `Marker must be a valid Distribution Id` (capital D).
Why: the message is a requirement of the error class; a client or test matching AWS's sentence does not match.
Fix: the shared marker-validation message for the distribution-listing handlers.
Traces: cloudfront-list-distributions-by-connection-mode-argument-errors#task#3.

Cause 2 of 7: ListDistributionsByConnectionMode with a non-numeric MaxItems.
AWS: 400 with `Error.Code` = `MalformedInput` and message `'<value>' can not be converted to Integer` — fixed text around the rejected query-string value. This is a wire-level parse failure, raised before the operation sees the value. Smithy: `MaxItems` is an httpQuery integer with no range constraint, so there is no semantic bound to report.
Emulator: 400 with `Error.Code` = `InvalidArgument` and message `MaxItems must be a non-zero positive integer.`
Why: the client is told its value is out of range when in fact it was not a number; `MalformedInput` (a protocol-level code) is never surfaced, so SDK error mapping differs.
Fix: the query-string integer deserializer for the list operations — a value that does not parse must produce `MalformedInput` with the value echoed.
Traces: cloudfront-list-distributions-by-connection-mode-argument-errors#task#4.

Cause 3 of 7: ListDistributionsByConnectionFunction with a non-numeric MaxItems.
AWS: 400 `MalformedInput`, `'<value>' can not be converted to Integer`.
Emulator: 400 `InvalidArgument`, `MaxItems must be a non-zero positive integer.`
Fix: as Cause 2.
Traces: list-distributions-by-connection-function-errors#task#3.

Cause 4 of 7: ListDistributionsByKeyGroup with an invalid Marker.
AWS: 400 with message `Invalid marker supplied: <marker>` — fixed prefix `Invalid marker supplied: ` plus the marker value from the request.
Emulator: 400 with `Marker must be a valid Distribution Id` — the wrong template, and it drops the offending value.
Why: the operator loses the echo of the marker that was refused.
Fix: the marker-validation message for the by-key-group listing handler.
Traces: key-group-distribution-listing-page-argument-refusals#task#5.

Cause 5 of 7: ListDistributionsByOriginRequestPolicyId with an invalid Marker.
AWS: 400 `Invalid marker supplied: <marker>`.
Emulator: 400 `Marker must be a valid Distribution Id`.
Fix: as Cause 4.
Traces: origin-request-policy-distribution-listing-page-argument-refusals#task#4.

Cause 6 of 7: ListKeyValueStores with MaxItems = 0 is not refused.
AWS: 400 with `Error.Type` = `Sender`, `Error.Code` = `MalformedXML`, message `1 validation error detected: Value '<value>' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1` — fixed text with the rejected value and the member name `maxResults`. Recorded behavior (Smithy declares `ListKeyValueStores.MaxItems` as an unconstrained httpQuery integer, so the lower bound of 1 is recorded only).
Emulator: 200 with a normal page — the bound is not applied.
Why: a client probing its page-size bounds gets a false success and cannot discover the limit; a zero page size is silently reinterpreted.
Fix: ListKeyValueStores' input validation — enforce the lower bound on the page size.
Traces: cloudfront-list-key-value-stores-argument-errors#task#1 (also #task#3).

Cause 7 of 7: ListRealtimeLogConfigs with an invalid Marker.
AWS: 400 with `Error.Code` = `InvalidArgument` and message `The request contains an invalid real-time log marker.` (fixed text). Smithy: the operation models both `InvalidArgument` (400) and `NoSuchRealtimeLogConfig` (404); a bad marker is the argument error.
Emulator: 404 with `Error.Code` = `NoSuchRealtimeLogConfig` and `The specified real-time log configuration does not exist.`
Why: a paging client that treats 404 as "the config was deleted" aborts the walk instead of correcting its marker.
Fix: ListRealtimeLogConfigs' marker handling — refuse an unparseable marker as `InvalidArgument` rather than resolving it to a missing config.
Traces: cloudfront-list-realtime-log-configs-argument-errors#task#2.

## Evidence
Replay of simparity-wire-aws-v1 (expected -> actual):
- cloudfront-list-distributions-by-connection-mode-argument-errors#task#3: Message 'Marker must be a valid distribution Id' -> 'Marker must be a valid Distribution Id'.
- #task#4: Code 'MalformedInput' -> 'InvalidArgument'; Message "'abc' can not be converted to Integer" -> 'MaxItems must be a non-zero positive integer.'
- list-distributions-by-connection-function-errors#task#3: Code 'MalformedInput' -> 'InvalidArgument'; Message "'five' can not be converted to Integer" -> 'MaxItems must be a non-zero positive integer.'
- key-group-distribution-listing-page-argument-refusals#task#5: 'Invalid marker supplied: not-a-distribution-id' -> 'Marker must be a valid Distribution Id'.
- origin-request-policy-distribution-listing-page-argument-refusals#task#4: same divergence.
- cloudfront-list-key-value-stores-argument-errors#task#1: status 400 -> 200; the MalformedXML body naming 'maxResults' absent (2 affected steps).
- cloudfront-list-realtime-log-configs-argument-errors#task#2: status 400 -> 404; 'InvalidArgument' -> 'NoSuchRealtimeLogConfig'; 'The request contains an invalid real-time log marker.' -> 'The specified real-time log configuration does not exist.'

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. GET /2020-05-31/distributionsByConnectionMode?Marker=not-a-distribution-id and compare the message's capitalisation; repeat with MaxItems=abc and compare Error.Code (MalformedInput vs InvalidArgument).
3. GET the by-key-group and by-origin-request-policy listings with an invalid Marker: AWS echoes 'Invalid marker supplied: <marker>'.
4. GET /2020-05-31/key-value-store?MaxItems=0: emulator answers 200; AWS answers 400 MalformedXML naming 'maxResults'.
5. GET /2020-05-31/realtime-log-config?Marker=<garbage>: emulator answers 404 NoSuchRealtimeLogConfig; AWS answers 400 InvalidArgument.
6. Re-replay the fixture steps under Traces.
