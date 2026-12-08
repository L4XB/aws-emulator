Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.put-record-megabyte-burst-throttled-and-refused-record-absent
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.put-record-megabyte-burst-throttled-and-refused-record-absent|run#12|AssertionError|assert refusal is not None, (
Issue-Commit: 1c832d2141df03c1c223f75923776e17b718edbb

# kinesis: PutRecord never throttles the per-shard write quota — back-to-back one-MiB records to a single shard are all accepted instead of ProvisionedThroughputExceededException

> _Note: this issue was identified against the code base at commit `1c832d2141df03c1c223f75923776e17b718edbb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
One net-new root cause in the kinesis emulator's data plane (Cause 1 of 1).

=== Cause 1 of 1: the per-shard WRITE throughput quota is unaccounted, so PutRecord never refuses an over-rate write ===
Failing check: kinesis.put-record-megabyte-burst-throttled-and-refused-record-absent.

AWS: a single Kinesis shard admits writes at up to 1 MiB per second (and 1,000 records per second). Smithy models PutRecord with ProvisionedThroughputExceededException among its errors (errorKind client, HTTP 400), documented as "The request rate for the stream is too high, or the requested data is too large for the available throughput. Reduce the frequency or size of your requests." So a burst of back-to-back PutRecord calls each carrying ~1 MiB of Data (here 1048576-64 bytes) with one and the same PartitionKey — therefore all landing on the same shard of a 1-shard PROVISIONED stream — exceeds that shard's write throughput within the first few calls and the next call is refused HTTP 400 ProvisionedThroughputExceededException. Recorded behavior for the message: `Rate exceeded for shard <shard-id> in stream <stream-name> under account <account-id>.` — fixed text is `Rate exceeded for shard `, ` in stream `, ` under account ` and the trailing `.`; the variable parts are the shard id the record hashed to (from the emulator's own state, as PutRecord returned it), the StreamName from the request, and the caller's account id. Two further consequences of the refusal are part of the contract and are recorded: the refused record does NOT land (reading the shard past the last accepted record's SequenceNumber must not show it), and the identical record sent again once the shard has capacity is accepted and appears exactly once, at the SequenceNumber its own PutRecord returned.

Emulator: no write-rate accounting exists at all. All 24 back-to-back one-MiB PutRecord calls to the one shard were accepted with HTTP 200; ProvisionedThroughputExceededException is never raised, so the check dies at `assert refusal is not None` and the downstream contract (refused record absent, restored record present exactly once) is never reached either.

Why: every production Kinesis producer — the KPL, the SDK's own retry layer, and hand-rolled producers — is built around backing off on exactly this error and re-sending the refused record. Against the emulator that branch is never exercised: a producer that would be throttled and would have to buffer/retry in production looks correct in test, and capacity planning (shard count versus offered write rate) cannot be validated at all. It is the over-permissive direction, so the failure only surfaces in production.

Fix: per-shard write-rate accounting in the PutRecord handler and the shard's state (a byte/record budget per rolling second, charged on append and shared with the PutRecords path so a batch is charged the same way), refusing an over-budget call with the modeled ProvisionedThroughputExceededException and AWS's message before the record is appended — so the refused record leaves no trace in the shard and a later retry is admitted once the budget recovers.

Relationship to an already-filed issue: open issue 20261027T011654Z-kinesis-9-net-new-root-causes-cloudformation-aws.md carries, as its Cause 4, the mirror-image defect on the READ side (GetRecords never throttles the 5-TPS-per-shard read quota). That issue does not cover the write path: it names no PutRecord rate accounting and does not carry this check's replay key, so this cause is filed separately.

Traces: kinesis.put-record-megabyte-burst-throttled-and-refused-record-absent.

## Evidence
From the replayed behavioral suite (simparity-behavioral-aws-v1), check kinesis.put-record-megabyte-burst-throttled-and-refused-record-absent [mismatch]:

  File "check_kinesis_put_record_megabyte_burst_throttled_and_refused_record_absent.py", line 122, in run
    assert refusal is not None, (
  AssertionError: 24 back-to-back one-MiB PutRecord calls to one shard were all accepted; expected ProvisionedThroughputExceededException past the shard's write throughput

Expected: on a 1-shard PROVISIONED stream, a burst of PutRecord calls each with Data of 1048576-64 bytes and PartitionKey="hot" is accepted only while the shard's 1 MiB/s write budget lasts; the first over-budget call is refused HTTP 400, Error.Code=ProvisionedThroughputExceededException, Error.Message="Rate exceeded for shard <shard-id> in stream <stream-name> under account <account-id>." (the three values taken from the ShardId PutRecord returned, the request's StreamName and the caller's account). Reading the shard with AFTER_SEQUENCE_NUMBER from the last accepted record then shows nothing for the refused record; re-sending that identical record after a back-off is accepted and read back exactly once at the SequenceNumber its PutRecord returned.

Actual: all 24 calls returned HTTP 200 with a ShardId/SequenceNumber. No refusal of any kind was produced, so neither the error code/message nor the "refused record absent" and "restored record lands once" arms of the contract were reached.

## Steps to Reproduce
1. kinesis.create_stream(StreamName=n, ShardCount=1, StreamModeDetails={"StreamMode": "PROVISIONED"}); wait for the stream_exists waiter and for the stream to take a first write.
2. With a client configured retries={"max_attempts": 1} (so the SDK does not absorb a throttle), issue up to 24 back-to-back kinesis.put_record(StreamName=n, Data=b'z'*(1024*1024-64), PartitionKey="hot") calls — all on one partition key, hence one shard.
3. Observe: every call returns 200. Expected: an early call (well inside 24, since each record is ~1 MiB against a 1 MiB/s shard budget) is refused HTTP 400 ProvisionedThroughputExceededException with message "Rate exceeded for shard <shard-id> in stream <n> under account <account>."
4. Then: get_shard_iterator(ShardId=<shard of the last accepted record>, ShardIteratorType="AFTER_SEQUENCE_NUMBER", StartingSequenceNumber=<its SequenceNumber>) and get_records to the tip must show no record for the refused call; re-sending that identical record after a short back-off must be accepted and must then be the only record there, at the SequenceNumber its PutRecord returned.
