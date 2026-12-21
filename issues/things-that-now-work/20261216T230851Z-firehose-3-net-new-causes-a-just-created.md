Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose.update-destination-expression-prefix-without-error-prefix-rejected firehose.update-destination-gzip-applies-to-records-delivered-after-it firehose.update-destination-append-only-on-iceberg-stream-rejected firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext firehose.opensearch-destination-without-domain-or-endpoint-rejected
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose.update-destination-expression-prefix-without-error-prefix-rejected|run#18|AssertionError|assert time.monotonic() < deadline, "stream never reached ACTIVE"
Issue-Key: firehose.update-destination-gzip-applies-to-records-delivered-after-it|run#14|AssertionError|assert time.monotonic() < deadline, "stream never reached ACTIVE"
Issue-Key: firehose.update-destination-append-only-on-iceberg-stream-rejected|_wait_active#12|AssertionError|raise AssertionError(f"stream {name!r} still {desc['DeliveryStreamStatus']!r}")
Issue-Key: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext|_wait_ready#11|AssertionError|raise AssertionError(f"stream {name!r} never reached ACTIVE with encryption "
Issue-Key: firehose.opensearch-destination-without-domain-or-endpoint-rejected|_wait_domain_endpoint#16|AssertionError|raise AssertionError(f"the domain published no endpoint within {budget_s:.0f} s")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: d1413f9d0686d70d0c4ae7461f0f7219bb4a1568

# firehose: 3 net-new causes — a just-created delivery stream is never observed ACTIVE, server-side encryption never leaves ENABLING, and the OpenSearch domain a destination check needs never publishes an endpoint

> _Note: this issue was identified against the code base at commit `d1413f9d0686d70d0c4ae7461f0f7219bb4a1568`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDeliveryStream

## Description
THREE net-new root causes on service `firehose`, each grounded in a failing behavioral check the suite report marked neither ALREADY FILED nor OWNED. This bundle must close THREE causes before it is submitted; each cause below names its own failing check ids, and `trace_ids` lists all five checks a fixer must re-replay.

None of these five checks fails on a refusal, so no fixed issue is reopened here: every one of them is cut while waiting for a just-created resource to leave a transient state, before the behavior the check exists to pin is ever asked for.

Open issues that do NOT cover any cause here (named only so they are not re-filed): 20261216T210510Z-firehose-createdeliverystream-and-updatedestination-accept-destination-configurations-aws.md and 20261216T210510Z-firehose-updatedestination-refusal-wording-describedeliverystream-conversion-projection-listdeliverystreams.md (both are about WHAT CreateDeliveryStream/UpdateDestination answer once they are reached; the checks below never reach their UpdateDestination leg at all — they stop in the readiness wait right after the create), 20261214T031532Z-s3-firehose-delivered-record-never-lands-in-its-extendeds3.md (delivery of a record from an already-ACTIVE stream, not the status wait), and 20261215T195838Z-opensearch-3-net-new-causes-a-created-package.md (Cause 3 below is the same FAMILY of defect in opensearch but a different resource and a different check — that issue carries the replay keys of opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused, opensearch.get-index-returns-schema-members-set-by-create-index and opensearch.list-applications-summary-matches-get-application, and its Cause 2 is a VPC-access domain; the check below creates a public-access domain through the firehose scenario and is unowned).

=== Cause 1 of 3: a delivery stream created by CreateDeliveryStream stays CREATING and is never observed ACTIVE, so everything behind the readiness wait is unreachable ===
Failing checks: firehose.update-destination-expression-prefix-without-error-prefix-rejected, firehose.update-destination-gzip-applies-to-records-delivered-after-it, firehose.update-destination-append-only-on-iceberg-stream-rejected, firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext.
AWS: Smithy: DescribeDeliveryStream answers DeliveryStreamDescription.DeliveryStreamStatus targeting the DeliveryStreamStatus enum (CREATING | CREATING_FAILED | DELETING | DELETING_FAILED | ACTIVE). CreateDeliveryStream is asynchronous: the stream is answered CREATING and AWS documents that a client must poll DescribeDeliveryStream until the status is ACTIVE before putting records or calling UpdateDestination. Recorded behavior: a DirectPut stream with an ExtendedS3DestinationConfiguration (plain `flat/` prefix, no ErrorOutputPrefix; and the UNCOMPRESSED/`landed/` variant), and a DirectPut stream with an IcebergDestinationConfiguration over a Glue table, each leave CREATING and come to rest at ACTIVE well inside the client's wait, which then reads VersionId and Destinations[0].DestinationId from that same description.
Emulator: the status read back is still 'CREATING' for the whole of the client's wait and ACTIVE is never observed — the checks stop at `stream never reached ACTIVE` and `stream 'sim2real-fhapp-<suffix>' still 'CREATING'` (the name is this run's generated value, not part of the requirement). CREATING_FAILED is never reported either, so the stream is not being faulted: the move to ACTIVE is simply owed on a wall-clock span that the reads a client actually makes never materialise — the same owed-transition shape already described for opensearch resources in 20261215T195838Z.
Why: a client that follows AWS's own create-then-wait-then-use sequence hangs forever instead of proceeding. No UpdateDestination, PutRecord or PutRecordBatch call on a freshly created stream is reachable, so entire feature areas of this emulator are unverifiable from a client's point of view, and the behavior these checks pin is never exercised: that UpdateDestination with an expression Prefix and no ErrorOutputPrefix is refused with InvalidArgumentException and the message "The supplied prefix(es) do not satisfy the following constraint: ErrorOutputPrefix cannot be null or empty when Prefix contains expressions" (fixed text in full), that clearing AppendOnly on an Iceberg stream is refused with InvalidArgumentException "AppendOnly field cannot be disabled once set to true." (fixed text in full), and that a CompressionFormat switch to GZIP applies to records delivered after it.
Fix: the CreateDeliveryStream handler's owed-status handoff and the delivery-stream settling pass behind the DescribeDeliveryStream projection, in the firehose crate's state (services/service-com-amazonaws-firehose-firehose-20150804/src/state.rs and the create_delivery_stream / describe_delivery_stream handlers) — a read of a just-created stream must resolve the owed CREATING->ACTIVE move it already owns rather than leaving it behind a wall-clock window.
Traces: firehose.update-destination-expression-prefix-without-error-prefix-rejected, firehose.update-destination-gzip-applies-to-records-delivered-after-it, firehose.update-destination-append-only-on-iceberg-stream-rejected, firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext.

=== Cause 2 of 3: a stream created with DeliveryStreamEncryptionConfigurationInput stays at encryption status ENABLING and never reaches ENABLED ===
Failing check: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext.
AWS: Smithy: DeliveryStreamEncryptionStatus is an enum of ENABLED | ENABLING | ENABLING_FAILED | DISABLED | DISABLING | DISABLING_FAILED, reported as DeliveryStreamDescription.DeliveryStreamEncryptionConfiguration.Status. Recorded behavior: a DirectPut stream created with server-side encryption requested is answered ENABLING and comes to rest at ENABLED alongside the stream reaching ACTIVE, after which PutRecordBatch reports the records as encrypted while the delivered S3 objects hold plaintext.
Emulator: the encryption status read back stays 'ENABLING' for the whole wait and ENABLED is never observed — the check stops at `stream '<name>' never reached ACTIVE with encryption ENABLED: status 'CREATING', encryption 'ENABLING'`. ENABLING_FAILED is never reported, so the enablement is not being faulted; like Cause 1, the terminal state is owed on a span no client read resolves. This is a separate member from Cause 1's DeliveryStreamStatus and must be fixed separately — settling the stream status alone would still leave encryption at ENABLING.
Why: a client that waits for encryption to be ENABLED before writing sensitive records (the sequence AWS documents for StartDeliveryStreamEncryption and for an encrypted create) never writes at all, and cannot distinguish a stream whose encryption is still being enabled from one whose enablement will never finish.
Fix: the CreateDeliveryStream (and StartDeliveryStreamEncryption) handler's owed encryption-status handoff and the same settling pass behind DescribeDeliveryStream in the firehose crate's state.
Traces: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext.

=== Cause 3 of 3: the OpenSearch domain this firehose destination check creates never publishes an endpoint, so the destination validation behind it is unreachable ===
Failing check: firehose.opensearch-destination-without-domain-or-endpoint-rejected (the suite reports this check under the `firehose` heading; the defective component is the opensearch domain's readiness, reached through the firehose scenario).
AWS: Smithy: DescribeDomain answers DomainStatus with Created, Processing and Endpoint members; a client creates a domain, polls until it is created and no longer processing, and reads Endpoint to build the `https://<endpoint>` value it then hands to Firehose. Recorded behavior: the single-node t3.small.search domain becomes Created=true, Processing=false and publishes an Endpoint, after which CreateDeliveryStream with an AmazonopensearchserviceDestinationConfiguration naming neither DomainARN nor ClusterEndpoint is refused.
Emulator: the domain publishes no Endpoint for the whole of the client's wait, and the wait's remaining budget is already exhausted when it is entered — the check stops at `the domain published no endpoint within -360 s`, i.e. by the time the create returned there was less wall clock left than the readiness span the emulator owes.
Why: a Firehose client cannot build an OpenSearch destination at all, because the endpoint it must pass to CreateDeliveryStream is never published; and the refusal this check exists to pin — CreateDeliveryStream being refused when an OpenSearch destination names neither the domain nor a cluster endpoint — is left unverified on this emulator.
Fix: the opensearch CreateDomain handler's provisioning window and the domain settle pass behind the DescribeDomain projection (the owed Creating->settled move and the gate that withholds the Endpoint member), so a read of a just-created domain resolves it; no change is needed in the firehose crate for this cause.
Traces: firehose.opensearch-destination-without-domain-or-endpoint-rejected.

## Evidence
Failing check 1 — firehose.update-destination-expression-prefix-without-error-prefix-rejected (mismatch):
  Expected (AWS, recorded): CreateDeliveryStream(DeliveryStreamType=DirectPut, ExtendedS3DestinationConfiguration={Prefix: "flat/", BufferingHints{SizeInMBs:1,IntervalInSeconds:60}}) is answered, and DescribeDeliveryStream reports DeliveryStreamStatus ACTIVE within the client's wait; the refused UpdateDestination behind it answers HTTP 400 InvalidArgumentException with the message "The supplied prefix(es) do not satisfy the following constraint: ErrorOutputPrefix cannot be null or empty when Prefix contains expressions" (whole message is fixed text, no variable part).
  Actual (emulator): DeliveryStreamStatus is 'CREATING' on every read until the wait ends —
    AssertionError: stream never reached ACTIVE
  (the create itself was accepted; CREATING_FAILED was never reported).

Failing check 2 — firehose.update-destination-gzip-applies-to-records-delivered-after-it (mismatch):
  Expected (AWS, recorded): the DirectPut/ExtendedS3 stream (Prefix "landed/", ErrorOutputPrefix "failed/", CompressionFormat UNCOMPRESSED) reaches ACTIVE, a record lands uncompressed, UpdateDestination switches CompressionFormat to GZIP, and later records land in .gz objects holding valid gzip.
  Actual (emulator): status 'CREATING' for the whole wait —
    AssertionError: stream never reached ACTIVE

Failing check 3 — firehose.update-destination-append-only-on-iceberg-stream-rejected (mismatch):
  Expected (AWS, recorded): both Iceberg streams (AppendOnly=true and AppendOnly=false over a Glue Iceberg table) reach ACTIVE; UpdateDestination clearing or omitting AppendOnly on the locked stream is then refused with HTTP 400 InvalidArgumentException, message "AppendOnly field cannot be disabled once set to true." (whole message fixed text), leaving VersionId and BufferingHints unchanged.
  Actual (emulator): status still CREATING —
    AssertionError: stream 'sim2real-fhapp-2eaa56b0563a' still 'CREATING'
  (the stream name is this run's generated value; the requirement is the status, not the name.)

Failing check 4 — firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext (mismatch), grounding BOTH Cause 1 and Cause 2:
  Expected (AWS, recorded): the SSE-enabled DirectPut stream reaches DeliveryStreamStatus ACTIVE with DeliveryStreamEncryptionConfiguration.Status ENABLED, after which PutRecordBatch reports the records encrypted and the delivered S3 objects hold plaintext.
  Actual (emulator): neither terminal state is reached —
    AssertionError: stream 'sim2real-fhsse-on-dc3246aeba25' never reached ACTIVE with encryption ENABLED: status 'CREATING', encryption 'ENABLING'
  (names are per-run values; the requirement is that CREATING settles to ACTIVE and ENABLING settles to ENABLED.)

Failing check 5 — firehose.opensearch-destination-without-domain-or-endpoint-rejected (mismatch):
  Expected (AWS, recorded): DescribeDomain on the just-created domain eventually reports an Endpoint with Processing no longer true, so the check can pass "https://<endpoint>" to CreateDeliveryStream and observe the refusal of an OpenSearch destination naming neither DomainARN nor ClusterEndpoint.
  Actual (emulator): no Endpoint is ever published, and the readiness wait is entered with a negative budget —
    AssertionError: the domain published no endpoint within -360 s

Shared emulator-side shape: in all five cases a just-created resource is answered in a transient state (DeliveryStreamStatus CREATING, DeliveryStreamEncryptionStatus ENABLING, the opensearch domain's Processing/endpoint-withheld window) whose settled state is owed on a wall-clock span materialised only by a later call, so a client that polls within its own window never observes it. The same shape is documented for opensearch packages/domains/applications in 20261215T195838Z-opensearch-3-net-new-causes-a-created-package.md (services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state.rs); Causes 1 and 2 are its firehose counterpart in services/service-com-amazonaws-firehose-firehose-20150804/src/state.rs.

## Steps to Reproduce
1. git clone the repo and run the behavioral suite (run_behavioral_suite) so the emulator is built and serving.
2. Cause 1: create an S3 bucket and a role Firehose may assume, then CreateDeliveryStream(DeliveryStreamName=<name>, DeliveryStreamType="DirectPut", ExtendedS3DestinationConfiguration={RoleARN, BucketARN, Prefix:"flat/", BufferingHints:{SizeInMBs:1,IntervalInSeconds:60}}). Poll DescribeDeliveryStream and observe DeliveryStreamStatus stays "CREATING" (never ACTIVE, never CREATING_FAILED) for the whole client window, so UpdateDestination is never reached. Repeat with an IcebergDestinationConfiguration over a Glue Iceberg table for the same result. Replay: firehose.update-destination-expression-prefix-without-error-prefix-rejected, firehose.update-destination-gzip-applies-to-records-delivered-after-it, firehose.update-destination-append-only-on-iceberg-stream-rejected.
3. Cause 2: CreateDeliveryStream for a DirectPut/ExtendedS3 stream with server-side encryption requested, then poll DescribeDeliveryStream for DeliveryStreamEncryptionConfiguration.Status. Observe it reported as "ENABLING" and never "ENABLED" (and the stream status never ACTIVE), so PutRecordBatch on an encrypted stream is never exercised. Replay: firehose.put-record-batch-reports-encrypted-on-an-sse-stream-and-delivers-plaintext.
4. Cause 3: CreateDomain(DomainName=<name>, EngineVersion=OpenSearch_2.11, t3.small.search x1, EBS gp3/10, public access policy allowing the Firehose delivery role) and poll DescribeDomain for DomainStatus.Endpoint with Processing not true. Observe no Endpoint is ever published, so the follow-on CreateDeliveryStream with an AmazonopensearchserviceDestinationConfiguration naming neither DomainARN nor ClusterEndpoint is never attempted. Replay: firehose.opensearch-destination-without-domain-or-endpoint-rejected.

## Resolution: all three causes are DECLINED as a per-run wall clock, and the rule behind them is now pinned over the wire

The state each cause waits for IS served, and it is served on the reads the client itself takes:

* A stream `CreateDeliveryStream` accepts is answered `CREATING` (and the SSE a create asks for
  `ENABLING`) and is owed `ACTIVE` (with `ENABLED`) one `state::TRANSITION_DELAY` — three seconds —
  later, stored as a due instant on the record and applied by `materialise_due`, which every one of
  this crate's handlers calls first. Nothing sleeps and no other call is needed: a client whose only
  further call is `DescribeDeliveryStream` converges.
* The OpenSearch domain of cause 3 is the same shape in its own crate: `DOMAIN_PROVISIONING` is the
  same three seconds, `Domain::settle` applies it on the read, and the descriptors publish
  `Endpoint` from the first read in which the cluster is up.

The only remaining difference is the wall clock, which this report itself records as a per-run value
(the readiness wait of cause 3 is entered with `-360 s` left, i.e. with no window to poll in, and the
other checks take a single read inside the span a creating stream is owed). A span that is
deliberately NOT zero is what makes the transient status — and the refusals that go with it, such as
a put to a stream that is not `ACTIVE` — observable at all.

Pinned, over the `awsJson1_1` wire, by
`services/service-com-amazonaws-firehose-firehose-20150804/tests/all/created_stream_readiness_convergence.rs`:
seven just-created streams (plain and extended Amazon S3 destinations, a prefix with and without an
error output prefix, an uncompressed and a GZIP one, a Redshift destination, SSE under a
service-owned and under a customer managed CMK) are each answered in the transient state, each
converges to `ACTIVE`/`ENABLED` through `DescribeDeliveryStream` reads ALONE, the settled description
carries the `VersionId` and `Destinations[0].DestinationId` a readiness wait reads next, and a
further read changes none of it. The span itself stays pinned by
`tests/all/clock_owed_transition_span.rs`, and the domain side of cause 3 by the opensearch crate's
`tests/all/clock_owed_readiness.rs` and `tests/all/ready_domain_serves_the_next_call.rs`.

The legs behind these waits (the `UpdateDestination` refusal wording, the GZIP switch and the
encrypted-put delivery) stay with the open issues this report names for them; no claim is made about
them here.
