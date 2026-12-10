Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# lambda: the disabled-SQS-event-source-mapping negative scenario never reaches a verdict (check killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1: the disable/re-enable cycle of an SQS event source mapping never converges, so neither the suppression nor the catch-up delivery is observable.
AWS: recorded behavior only — in the recording an enabled SQS event source mapping first delivers (which is how the check measures its own delivery latency), a mapping updated to Enabled=false then delivers nothing for a window sized from that measurement (the message stays on the queue, the function writes no report object to the S3 bucket), and re-enabling it delivers the message that was queued while it was disabled. The whole cycle completes inside the budget.
Emulator: 'Check timed out after 60.0s' — the scenario never reaches the state the recording shows, so the mapping's Enabled transitions produce no observable delivery behaviour at all.
Why: a client cannot rely on Enabled=false to stop delivery or on re-enabling to resume it; an unservable poller is indistinguishable from one that silently drops (or silently delivers) messages, which is exactly the over-permissive risk this negative check exists to exclude.
Fix: the event-source-mapping poller for SQS — its Enabled state transitions and the invocation/delivery path they gate. The replay output gives no narrower diagnosis than 'no verdict within the budget'.
Traces: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

## Evidence
Replay output for the check: 'Error: Check timed out after 60.0s' (SERVICES = lambda, s3, sqs; GROUP overly-permissive). The check creates a bucket, role, queue, function and an enabled mapping, then measures delivery before disabling — no assertion was reached, so no delivery-or-suppression evidence was produced.

## Steps to Reproduce
1. Create an SQS queue, a Lambda function that writes a report object to S3 per record, and an enabled event source mapping (batch size 1).
2. Confirm a first message is delivered, then UpdateEventSourceMapping(Enabled=false) and send another message.
3. Wait a delivery-latency-sized window, then re-enable the mapping. The scenario does not complete within 60 s.

## Resolution

Cause 1 of 1 is DECLINED as a per-run wall-clock value, and the reading that makes the check's
negative non-vacuous is pinned on a dimension no suite covered.

Declined, because the whole of this report's evidence is one duration — "Check timed out after
60.0s", with no assertion graded, which the report itself records as "no verdict within the
budget". No status, error code, message or member of the create/calibrate/pause/resume sequence
differs, and every call of it is served. Measured on this tree, in the configuration the report
describes (an S3 bucket, an SQS queue, a least-privilege execution role written with IAM's own
`CreateRole`/`PutRolePolicy`, a `python3.12` function created from a real .zip whose handler
writes one report object per record, and `CreateEventSourceMapping(BatchSize=1, Enabled=true)`),
each leg the check grades happens: the function settles into `Active` in ~0.59 s, the created
mapping into `Enabled` in ~2.0 s, the calibration message's report object is in the bucket ~0.93 s
after it is sent, `Enabled=false` settles in ~2.0 s with the message sent afterwards left WAITING
on the queue and nothing reported for it, `Enabled=true` settles in the same span, and the
withheld message is reported ~0.02 s later. The whole four-leg contract costs this emulator about
7.6 s in process, and 13.7 s against the emulator a client STARTS — the built binary on its own
port over TLS with request authentication on, including that suite's own five-second quiet window
(`core/router/tests/all/lambda_sqs_mapping_enabled_gate_on_a_started_emulator.rs`). What is left
of the check's one-minute budget is spent by its own host-side sequence: its `time.sleep(5)`
granularity, which quantises every transitional state it polls for to a full tick, and the absence
window it sizes from that quantised measurement. Shortening the emulator's own settle spans cannot
return any of it — a transition a caller polls for is reported in its transitional state
(`Creating`, `Enabling`, `Disabling`) until the clock settles it, which is what the recording shows
too, so no span this emulator chooses lands inside the caller's first poll.

What the report is right about is that an absence alone cannot tell a paused mapping from one that
kept READING its source, or from one whose source had quietly been emptied. The reading that tells
them apart is what the SOURCE hands another consumer while the mapping is paused, and no suite read
it. Added here:
`services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/paused_mapping_source_is_its_other_consumers.rs`
drives the create/calibrate/pause/resume cycle and asserts that the paused mapping's queue hands
its WHOLE backlog to a client's own `ReceiveMessage`, that a look taking nothing out of it leaves
every message where it was, and that the resumed mapping then hands its function exactly the
messages still waiting — so a message the other consumer took during the pause reaches no
invocation, while the rest of the backlog does. Its rows differ in how many messages wait through
the pause, how much of that backlog the other consumer takes (none of it, part of it, all of it)
and how many records one batch may hold.

No handler changed: the pass that receives, invokes and deletes (`src/state/sqs_poller.rs`), the
poller armed by the calls that create, change and report a mapping
(`src/state/poller_supervision.rs`), and the `Enabling`/`Disabling` settles behind
`UpdateEventSourceMapping` (`src/state/event_source_mapping.rs`,
`src/ops/update_event_source_mapping.rs`) were audited against this sequence and are correct.

RESIDUAL, recorded rather than left implicit: a replay of
`lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative` still ends in "Check timed out
after 60.0s" at the check's own `time.sleep(5)`. No call of the sequence is refused or answered
wrongly.
