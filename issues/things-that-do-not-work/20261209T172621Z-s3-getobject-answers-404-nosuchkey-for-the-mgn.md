Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-import-file-enrichment-job
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-import-file-enrichment-job
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: s3|GetObject|2xx->4xx|$headers.x-amz-checksum-sha256
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Commit: 8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea

# s3 GetObject answers 404 NoSuchKey for the mgn enrichment output object that must exist

> _Note: this issue was identified against the code base at commit `8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1 — the enriched network CSV that the mgn file-enrichment job writes into the target S3 bucket is never present, so GetObject on its key answers 404 NoSuchKey instead of serving the object.
AWS: recorded behavior only (the S3 model does not describe mgn's enrichment artifact). In the recording, after the mgn file-enrichment job runs, GetObject on the enrichment output key returns 200 with Content-Type 'binary/octet-stream', the object-metadata headers accept-ranges 'bytes', last-modified, etag, x-amz-checksum-sha256, x-amz-checksum-type 'FULL_OBJECT' and x-amz-server-side-encryption 'AES256', and a CSV body whose header row is the quoted columns "mgn:server:user-provided-id","mgn:launch:nic:0:private-ip","launch:nic:0:remarks","mgn:launch:nic:0:subnet-id" followed by one row per enriched server; the remarks column carries the fixed text 'Unable to find a subnet that matches the private IP <ip>.\nCheck your subnet CIDR reservations.\nFor more information, see https://docs.aws.amazon.com/vpc/latest/userguide/subnet-sizing.html#subnet-sizing-ipv4.\n' with <ip> taken from that row's private-ip value, and an empty subnet-id.
Emulator: GetObject answers 404 with the S3 REST XML error Code 'NoSuchKey', Message 'The specified key does not exist.' and Content-Type 'application/xml' — the key was never written, and none of the object-metadata headers are present.
Why: a client that starts an mgn enrichment job and then reads the enriched CSV back from S3 — the only way to obtain the per-server enrichment remarks — gets a hard NoSuchKey and cannot complete the import/enrichment workflow at all.
Fix: whichever component writes the enrichment artifact must put the object into the target bucket under the job's output key so S3's GetObject serves it with the object metadata above; if the write already happens, the fault is in s3's object store retaining/addressing that key.
Traces: mgn-import-file-enrichment-job#task#5 and #task#8 (same cluster).

Related open issue that does NOT cover this: 20261208T180340Z-mgn-s3-mgn-startexport-s-inventory-sheet-omits-the-identity.md concerns missing identity COLUMNS in a StartExport inventory sheet that does exist; here the enrichment object does not exist at all.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Fixture mgn-import-file-enrichment-job, step task#5 (service s3, GetObject): status expected 200, got 404
  $: type_mismatch — expected the enriched CSV body (header row "mgn:server:user-provided-id","mgn:launch:nic:0:private-ip","launch:nic:0:remarks","mgn:launch:nic:0:subnet-id" plus one row per server with the 'Unable to find a subnet that matches the private IP <ip>. / Check your subnet CIDR reservations. / For more information, see https://docs.aws.amazon.com/vpc/latest/userguide/subnet-sizing.html#subnet-sizing-ipv4.' remarks), got {'Error': {'Code': 'NoSuchKey', 'Message': 'The specified key does not exist.', 'Key': 'network/static.csv', ...}}
  $headers.accept-ranges: missing (expected 'bytes', got None)
  $headers.last-modified: missing
  $headers.etag: missing
  $headers.x-amz-checksum-sha256: missing
  $headers.x-amz-checksum-type: missing (expected 'FULL_OBJECT', got None)
  $headers.content-type: value_mismatch (expected 'binary/octet-stream', got 'application/xml')
  $headers.x-amz-server-side-encryption: missing (expected 'AES256', got None)
Same cluster: mgn-import-file-enrichment-job#task#8.

The object key, the recorded checksum value, the RequestId/HostId and the sample IP addresses are per-run values and are not part of the requirement; the requirement is that the enrichment output object exists and GetObject serves it as 200 with the object metadata headers and the CSV shape above.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-import-file-enrichment-job, step task#5 — run the fixture up to the point where the mgn file-enrichment job has completed, then GET the enrichment output object from the target S3 bucket (key network/static.csv in the recording).
4. Observe 404 with XML <Error><Code>NoSuchKey</Code><Message>The specified key does not exist.</Message></Error> and Content-Type application/xml, instead of 200 with the enriched CSV and the accept-ranges/etag/last-modified/x-amz-checksum-*/x-amz-server-side-encryption headers.
5. Step task#8 of the same fixture repeats the read and fails identically.
6. Re-replay mgn-import-file-enrichment-job#task#5 and #task#8 to confirm the cause is closed.
