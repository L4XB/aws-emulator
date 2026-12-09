Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-sse-aws-owned-key-enable-disable-round-trip
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-sse-aws-owned-key-enable-disable-round-trip
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose|DescribeDeliveryStream|2xx->2xx|$.DeliveryStreamDescription.VersionId
Issue-Commit: f663039a1c60e8dd8e4d4501b1ed43ad0cfd3fa7

# firehose DescribeDeliveryStream VersionId is never incremented by an SSE enable/disable round trip

> _Note: this issue was identified against the code base at commit `f663039a1c60e8dd8e4d4501b1ed43ad0cfd3fa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDeliveryStream

## Description
Cause 1 of 1: DescribeDeliveryStream reports a stale DeliveryStreamDescription.VersionId after a server-side-encryption state change (StartDeliveryStreamEncryption / StopDeliveryStreamEncryption).

AWS: the delivery stream carries a monotonically increasing version counter. Smithy: DescribeDeliveryStreamOutput.DeliveryStreamDescription (required) -> DeliveryStreamDescription.VersionId, documented as "Each time the destination is updated for a Firehose stream, the version ID is changed, and the current version ID is required when updating the destination. This is so that the service knows it is applying the changes to the correct version of the delivery stream." The counter is the optimistic-concurrency token that UpdateDestination requires as CurrentDeliveryStreamVersionId (Smithy: UpdateDestinationInput.CurrentDeliveryStreamVersionId, required, @pattern ^[0-9]+$, @length 1..50). Recorded behavior: a freshly created stream is described with VersionId "1"; after a mutation of the stream's configuration (here StartDeliveryStreamEncryption with an AWS-owned key, then StopDeliveryStreamEncryption) the next DescribeDeliveryStream reports the next integer value — the recording asserts "2" at the step following the encryption-enable call. The general requirement is that each accepted configuration mutation advances VersionId by one and that DescribeDeliveryStream returns the current value as a decimal string.

Emulator: DescribeDeliveryStream answers HTTP 200 with a well-formed DeliveryStreamDescription but $.DeliveryStreamDescription.VersionId still carries the creation-time value "1" after the encryption state change (expected "2", got "1"), i.e. the version counter is written once at CreateDeliveryStream and never advanced by an SSE transition. The same mismatch recurs at the later describe in the same round trip, so neither the enable nor the disable transition bumps it.

Why: a client that reads VersionId from DescribeDeliveryStream and feeds it back as UpdateDestination.CurrentDeliveryStreamVersionId gets the wrong token. Against AWS this is the optimistic-concurrency guard, so a client cannot detect that the stream changed under it (it sees an unchanged version across a real mutation), and tooling that waits for or diffs on VersionId to confirm a configuration change applied never observes the change. Conversely a client that caches the pre-mutation version keeps succeeding where AWS would raise ConcurrentModificationException, so a lost-update bug is masked in the emulator and appears only in production.

Fix: the firehose state model's delivery-stream record and the handlers that mutate it — the version counter should live with the stream's stored configuration and be incremented by every accepted mutation path (StartDeliveryStreamEncryption, StopDeliveryStreamEncryption, UpdateDestination, and any other configuration write), with DescribeDeliveryStream's serializer rendering the current counter as a decimal string rather than a constant.

Traces: firehose-sse-aws-owned-key-enable-disable-round-trip#task#7 (representative) and firehose-sse-aws-owned-key-enable-disable-round-trip#task#9, both DescribeDeliveryStream, status 200 -> 200, key $.DeliveryStreamDescription.VersionId.

No open issue covers this; the nearest firehose issues (e.g. 20261209T050503Z-firehose-createdeliverystream-enum-refusal-message-omits-the-rejected.md, 20261028T075033Z-firehose-3-net-new-root-causes-the-resourcenotfoundexception.md) concern error messages, not the version counter.

## Evidence
Fixture firehose-sse-aws-owned-key-enable-disable-round-trip, step task#7, operation DescribeDeliveryStream.
Expected status 200, actual status 200.
Divergence: $.DeliveryStreamDescription.VersionId: value_mismatch (expected '2', got '1').
Cluster divergence_key: service=firehose|DescribeDeliveryStream|status=200->200|keys=$.DeliveryStreamDescription.VersionId; affected_count 2 (also step task#9 of the same fixture).
Expected: VersionId advanced to the next integer after the accepted encryption state change. Actual: VersionId pinned at the creation value '1' for the whole enable/disable round trip.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture firehose-sse-aws-owned-key-enable-disable-round-trip.
2. CreateDeliveryStream for a stream and DescribeDeliveryStream it — note DeliveryStreamDescription.VersionId is "1".
3. Call StartDeliveryStreamEncryption on that stream with an AWS-owned-key DeliveryStreamEncryptionConfigurationInput.
4. Call DescribeDeliveryStream again (fixture step task#7): the emulator returns VersionId "1" where AWS returns the incremented value ("2" in the recording).
5. Call StopDeliveryStreamEncryption and DescribeDeliveryStream again (step task#9): VersionId is still unchanged.
