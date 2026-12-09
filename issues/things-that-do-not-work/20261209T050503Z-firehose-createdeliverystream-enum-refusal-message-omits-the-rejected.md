Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-kfi-traj-kinesis-source-mistakes
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-kfi-traj-kinesis-source-mistakes
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose|CreateDeliveryStream|4xx->4xx|$.message
Issue-Commit: 12035809caa3d79c338d4cdb1f2b04ee78b3c904

# firehose CreateDeliveryStream enum refusal message omits the rejected deliveryStreamType value

> _Note: this issue was identified against the code base at commit `12035809caa3d79c338d4cdb1f2b04ee78b3c904`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: CreateDeliveryStream called with a deliveryStreamType outside the modeled enum is refused with the right status and the right error envelope, but the refusal MESSAGE is not the text AWS serves for an enum-constraint violation: it drops the clause that names the rejected value.

AWS: Smithy (firehose) models CreateDeliveryStreamInput.DeliveryStreamType as the enum DeliveryStreamType with values, in declaration order, [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]; the operation's modeled client errors are InvalidArgumentException / InvalidKMSResourceException / LimitExceededException / ResourceInUseException, all httpError 400 (defaulted). The model does not state message text, so the message form is recorded behavior only: the recording answers HTTP 400 with the validation envelope whose `message` has AWS's canonical constraint wording for an out-of-enum member —
  "1 validation error detected: Value '<rejected value>' at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]"
Fixed text (a requirement): "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]". Variable parts, taken from the request and the model: the rejected value as sent by the caller, the member path `deliveryStreamType`, and the enum value set in the model's declared order. The recorded message is shape-asserted by the fixture precisely BECAUSE it embeds a request-derived value — no single run's value is the requirement, the template is.

Emulator: the status (400) and the error envelope match, and the enum value set is listed correctly and in model order, but the message is
  "1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]"
which fails the fixture's shaped assertion on $.message (the only diverging key in the cluster; status 400 -> 400). Hypothesis for which part the shape rejects: the emulator renders "Value at '<member>'" where AWS renders "Value '<rejected value>' at '<member>'", i.e. the rejected value and its surrounding quotes are omitted; the remainder of the sentence is already AWS's form.

Why: callers and operators diagnose a 400 from the message. Without the echoed value, a client that submitted a near-miss spelling (for example a KinesisStreamAsSource typo while wiring a Kinesis-sourced stream, which is what this fixture does) is told only that *something* about deliveryStreamType was wrong, not WHAT was sent; log-scrapers and test assertions that match AWS's "Value '<x>' at '<member>'" form do not match at all, and a request whose value is computed (from config or a template) cannot be traced back from the refusal.

Fix: the shared enum-constraint message renderer used by this service's centralized request-validation stage (deserialize -> validate -> handle), not CreateDeliveryStream's handler — the handler in services/service-com-amazonaws-firehose-firehose-20150804/src/ops/create_delivery_stream.rs contains no enum/validation-message text at all, so the sentence is produced before the handler runs. The renderer must interpolate the rejected value into the "Value '<value>' at '<member>'" clause for every enum-constraint violation, keeping the rest of the sentence and the model-order value set as they are.

No open issue covers this: the firehose enum-message issues on record (20261127T214729Z / 20261127T173710Z / 20261109T171151Z, all RESOLVED) concern the compressionFormat value set's membership and order, not the deliveryStreamType message's missing value clause, and the replay reported this cluster with an EMPTY owned_by and no blocking stub.

Traces: firehose-kfi-traj-kinesis-source-mistakes#task#10.

## Evidence
Replayed against the emulator built from this checkout (trace set simparity-wire-aws-v1; emulator_up true, bootstrap_signal false).

Fixture firehose-kfi-traj-kinesis-source-mistakes, step task#10, service firehose, operation CreateDeliveryStream, expected status 400, actual status 400, verdict mismatch, divergence key service=firehose|CreateDeliveryStream|status=400->400|keys=$.message:
  $.message: value_mismatch — expected the recorded (shape-asserted) message, got
    "1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]"

Expected (AWS), for an out-of-enum deliveryStreamType:
  HTTP 400, message "1 validation error detected: Value '<rejected value>' at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]"
Actual (emulator): HTTP 400 with the same envelope and the same value set, but the "Value '<rejected value>' " clause reduced to a bare "Value ".

Model citations: Smithy firehose DeliveryStreamType enum values [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]; CreateDeliveryStreamInput.DeliveryStreamType target DeliveryStreamType (enum); CreateDeliveryStream errors InvalidArgumentException/InvalidKMSResourceException/LimitExceededException/ResourceInUseException, httpError 400 defaulted. The rejected value itself is per-run and is not part of the requirement; its PRESENCE in the message is.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() so the emulator is built and booted from this checkout.
2. Replay fixture firehose-kfi-traj-kinesis-source-mistakes and stop at step task#10, the CreateDeliveryStream call that states a deliveryStreamType outside the modeled enum while wiring a Kinesis-sourced stream.
3. Read the 400 response's `message`. Observed: "1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]".
4. AWS answers the same sentence with the rejected value interpolated: "... Value '<the value the request sent>' at 'deliveryStreamType' failed to satisfy constraint: ...".
5. Repeat with any other out-of-enum value to confirm the message never echoes what was sent.
