Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-disable-kinesis-streaming-precision-outside-enum-rejected
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-disable-kinesis-streaming-precision-outside-enum-rejected disable-kinesis-streaming-destination-precision-enum enable-kinesis-streaming-destination-table-and-stream-arn-length-edges update-kinesis-streaming-destination-table-and-stream-arn-length-edges
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|DisableKinesisStreamingDestination|4xx->2xx|$.__type
Issue-Key: dynamodb|DisableKinesisStreamingDestination|4xx->2xx|$.message
Issue-Key: dynamodb|DisableKinesisStreamingDestination|4xx->2xx|status
Issue-Key: dynamodb|DisableKinesisStreamingDestination|4xx->4xx|$.message
Issue-Key: dynamodb|DescribeKinesisStreamingDestination|2xx->2xx|$.KinesisDataStreamDestinations[*].DestinationStatus
Issue-Key: dynamodb|DisableKinesisStreamingDestination|2xx->4xx|$.DestinationStatus
Issue-Key: dynamodb|DisableKinesisStreamingDestination|2xx->4xx|$.StreamArn
Issue-Key: dynamodb|DisableKinesisStreamingDestination|2xx->4xx|$.TableName
Issue-Key: dynamodb|DisableKinesisStreamingDestination|2xx->4xx|status
Issue-Key: dynamodb|EnableKinesisStreamingDestination|4xx->4xx|$.message
Issue-Key: dynamodb|UpdateKinesisStreamingDestination|4xx->4xx|$.message
Issue-Commit: 2cd63db59895ffdbeaef7bb02e30f084dd3ca4df

# DynamoDB Kinesis streaming destination validation and state transitions diverge from AWS

> _Note: this issue was identified against the code base at commit `2cd63db59895ffdbeaef7bb02e30f084dd3ca4df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisableKinesisStreamingDestination

## Description
This issue bundles 6 distinct causes in the dynamodb Kinesis-streaming-destination surface (Enable/Disable/Update/DescribeKinesisStreamingDestination). The shared fault: the Disable path neither applies AWS's parameter rule for EnableKinesisStreamingConfiguration nor keeps the destination's status machine consistent, and the Enable/Update paths over-aggregate their input-constraint refusals. All 6 causes must be closed before submitting.

Cause 1 of 6: DisableKinesisStreamingDestination carrying EnableKinesisStreamingConfiguration is refused with a state message instead of the parameter refusal.
AWS: Smithy: DisableKinesisStreamingDestination input shape KinesisStreamingDestinationInput has members TableName, StreamArn and EnableKinesisStreamingConfiguration (ApproximateCreationDateTimePrecision enum MILLISECOND|MICROSECOND); errors ResourceNotFoundException, ResourceInUseException, LimitExceededException. Recorded behavior: when a Disable call supplies EnableKinesisStreamingConfiguration at all, AWS answers HTTP 400 ValidationException ('com.amazon.coral.validate#ValidationException') with the fixed message 'Stream cannot be disabled using EnableKinesisStreamingConfiguration parameters' — all fixed text, no variable part.
Emulator: HTTP 400 with 'Table is not in a valid state to enable Kinesis Streaming Destination: KinesisStreamingDestination must be ACTIVE to perform DISABLE operation.' — an invented state message that also mislabels the operation as 'enable'.
Why: the caller is told to wait for a state transition when the real problem is that the request carries a parameter Disable does not accept; retrying never succeeds.
Fix: DisableKinesisStreamingDestination's input validation — reject the EnableKinesisStreamingConfiguration member before the destination-state check.
Traces: disable-kinesis-streaming-destination-precision-enum#task#5.

Cause 2 of 6: the same request is ACCEPTED (HTTP 200) on another path.
AWS: as cause 1 — HTTP 400 ValidationException 'Stream cannot be disabled using EnableKinesisStreamingConfiguration parameters'.
Emulator: HTTP 200 with no __type and no message — the disable is performed.
Why: this is the worst form of the divergence: a request AWS refuses mutates emulator state, so the destination is torn down against a client whose call AWS would have rejected.
Fix: DisableKinesisStreamingDestination's validation (same check as cause 1, on the code path reached when the destination IS active).
Traces: dynamodb-disable-kinesis-streaming-precision-outside-enum-rejected#task#9.

Cause 3 of 6: DescribeKinesisStreamingDestination reports DISABLING after a disable AWS never performed.
AWS: Smithy: DestinationStatus enum on KinesisDataStreamDestination. Recorded: because the refused disable (cause 2) changes nothing, the destination remains ACTIVE.
Emulator: $.KinesisDataStreamDestinations[0].DestinationStatus is 'DISABLING'.
Why: the observable state diverges from AWS, so any subsequent operation gated on ACTIVE (including a legitimate disable) takes the wrong branch.
Fix: consequence of cause 2 — DescribeKinesisStreamingDestination's state, which must not be advanced by a refused disable.
Traces: dynamodb-disable-kinesis-streaming-precision-outside-enum-rejected#task#10.

Cause 4 of 6: a well-formed DisableKinesisStreamingDestination is then refused 400 instead of succeeding.
AWS: recorded: a Disable with only TableName and StreamArn answers HTTP 200 with DestinationStatus 'DISABLING', plus the StreamArn and TableName of the destination being disabled (TableName @length 3..255, @pattern ^[a-zA-Z0-9_.-]+$).
Emulator: HTTP 400; $.DestinationStatus, $.StreamArn and $.TableName are absent.
Why: the valid disable is unavailable — combined with causes 2 and 3 the state machine is inverted: the invalid call succeeds and the valid one fails, so a client can never reach a deterministic disabled state.
Fix: DisableKinesisStreamingDestination's handler/state transition.
Traces: dynamodb-disable-kinesis-streaming-precision-outside-enum-rejected#task#11.

Cause 5 of 6: EnableKinesisStreamingDestination aggregates two validation errors where AWS reports one.
AWS: Smithy: EnableKinesisStreamingDestination input TableName target TableArn @length 1..1024, StreamArn @length 37..1024. Recorded: an over-long TableName yields HTTP 400 ValidationException with exactly "1 validation error detected: Value '<tableName>' at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024" — the fixed text is the count clause plus the constraint sentence, the variable parts are the echoed value, the member path and the bound; only the member that actually violates its constraint is reported.
Emulator: '2 validation errors detected: ...' — it reports a second, non-violating member alongside the real one.
Why: the count clause and the error list are part of the contract; a client parsing them sees a violation on a member it supplied correctly.
Fix: EnableKinesisStreamingDestination's input validation — aggregate only members that actually fail their constraint.
Traces: enable-kinesis-streaming-destination-table-and-stream-arn-length-edges#task#5.

Cause 6 of 6: UpdateKinesisStreamingDestination over-aggregates the same way.
AWS: as cause 5 (same input shape and bounds): "1 validation error detected: Value '<tableName>' at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024".
Emulator: '2 validation errors detected: ...'.
Why: same as cause 5 on the update path.
Fix: UpdateKinesisStreamingDestination's input validation.
Traces: update-kinesis-streaming-destination-table-and-stream-arn-length-edges#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 — all six clusters have empty owned_by and empty stub_path.
Cause 1 — disable-kinesis-streaming-destination-precision-enum#task#5 (400->400): expected $.message 'Stream cannot be disabled using EnableKinesisStreamingConfiguration parameters'; actual 'Table is not in a valid state to enable Kinesis Streaming Destination: KinesisStreamingDestination must be ACTIVE to perform DISABLE operation.'
Cause 2 — dynamodb-disable-kinesis-streaming-precision-outside-enum-rejected#task#9: expected status 400 with $.__type 'com.amazon.coral.validate#ValidationException' and $.message 'Stream cannot be disabled using EnableKinesisStreamingConfiguration parameters'; actual status 200 with neither member present.
Cause 3 — same fixture #task#10 (DescribeKinesisStreamingDestination, 200->200): $.KinesisDataStreamDestinations[0].DestinationStatus expected 'ACTIVE', got 'DISABLING'.
Cause 4 — same fixture #task#11 (DisableKinesisStreamingDestination): expected status 200 with $.DestinationStatus 'DISABLING', $.StreamArn and $.TableName present; actual status 400 and all three missing.
Cause 5 — enable-kinesis-streaming-destination-table-and-stream-arn-length-edges#task#5: expected message begins '1 validation error detected: Value ... at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024'; actual begins '2 validation errors detected: ...'.
Cause 6 — update-kinesis-streaming-destination-table-and-stream-arn-length-edges#task#5: identical expected-vs-actual on UpdateKinesisStreamingDestination.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture disable-kinesis-streaming-destination-precision-enum, step task#5 — DisableKinesisStreamingDestination carrying EnableKinesisStreamingConfiguration.
3. Cause 2: replay dynamodb-disable-kinesis-streaming-precision-outside-enum-rejected, step task#9 — the same shape of call against an ACTIVE destination; observe HTTP 200.
4. Cause 3: continue that fixture to step task#10 — DescribeKinesisStreamingDestination and read DestinationStatus.
5. Cause 4: continue to step task#11 — a DisableKinesisStreamingDestination with only TableName and StreamArn.
6. Cause 5: replay enable-kinesis-streaming-destination-table-and-stream-arn-length-edges, step task#5 — EnableKinesisStreamingDestination with a TableName longer than 1024 characters.
7. Cause 6: replay update-kinesis-streaming-destination-table-and-stream-arn-length-edges, step task#5.
8. Compare status, __type and message/body against each fixture's expected response.
