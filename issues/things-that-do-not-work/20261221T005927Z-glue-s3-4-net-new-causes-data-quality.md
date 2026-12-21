Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__s3.etl-evaluate-data-quality-disabled-publishing-withholds-result glue__s3.fgac-job-run-system-logs-url-downloads-the-logs-object-from-s3 glue__s3.iceberg-create-table-at-a-location-in-a-missing-bucket-rejected glue__s3.iceberg-schema-update-on-a-hive-table-rejected-and-writes-no-metadata
Issue-Key: glue__s3.etl-evaluate-data-quality-disabled-publishing-withholds-result|run#34|AssertionError|assert len(listed) == 1, f"the job run published {len(listed)} results, expected 1: {listed!r}"
Issue-Key: glue__s3.fgac-job-run-system-logs-url-downloads-the-logs-object-from-s3|run#29|ParseError|error = ElementTree.fromstring(refused.content)
Issue-Key: glue__s3.iceberg-create-table-at-a-location-in-a-missing-bucket-rejected|run#23|AssertionError|assert (code, head) == (
Issue-Key: glue__s3.iceberg-schema-update-on-a-hive-table-rejected-and-writes-no-metadata|run#26|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c

# glue__s3: 4 net-new causes — data-quality results never published, a tampered presigned-URL refusal carries no S3 XML error body, and two Iceberg catalog refusals are emulator-authored

> _Note: this issue was identified against the code base at commit `e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
Four distinct root causes, all under the suite's `glue__s3` heading. Each must be closed before this issue is submitted.

Cause 1 of 4: an EvaluateDataQuality Glue ETL run publishes no data-quality result.
  AWS: recorded behavior only (the Glue model has no trait for publishing side effects). The recording shows a Glue 4.0 `glueetl` job run on two G.1X workers that calls EvaluateDataQuality with publishing left at its default; after the run reaches SUCCEEDED, ListDataQualityResults/the result listing for that ruleset returns exactly one published result, while the sibling run with publishing turned off publishes none.
  Emulator: the listing returns zero results — `AssertionError: the job run published 0 results, expected 1: []`. The positive half of the differential never appears, so the negative half (publishing-off withholds a result) carries no information.
  Why: a client that enables data-quality publishing and then reads results back to gate a pipeline sees an empty list and concludes the evaluation found nothing, instead of reading the ruleset outcome. Publishing-off vs publishing-on become indistinguishable.
  Fix: the Glue job-run execution path and the data-quality result store — StartJobRun's runtime must actually evaluate the ruleset and the EvaluateDataQuality result must be recorded so the data-quality result read path lists it. Related open issues describe Glue job runs never executing a script (e.g. 20261025T000830Z-glue-job-runs-are-recorded-but-never-executed.md, 20261209T082855Z-glue-4-net-new-causes-spark-job-runs.md); neither carries this check's replay key, so this cause is filed here.
  Traces: glue__s3.etl-evaluate-data-quality-disabled-publishing-withholds-result

Cause 2 of 4: an S3 presigned GetSystemLogsForJobRun URL whose signature has been altered is refused without S3's XML error document.
  AWS: recorded behavior only for the body shape (the S3 REST error document is not in the Smithy model as a shape). The recording shows GET on a presigned S3 URL with a forged signature answering HTTP 403 with an `application/xml` body whose `<Error>` element carries `<Code>SignatureDoesNotMatch</Code>` and `<Message>The request signature we calculated does not match the signature you provided. Check your key and signing method.</Message>`. In that message every word is fixed text; the only request-derived parts in the full AWS document are the `<AWSAccessKeyId>`, `<StringToSign>`, `<SignatureProvided>` and `<RequestId>`/`<HostId>` members, which the check does not compare.
  Emulator: the 403 status is produced, but the body is not well-formed XML at all — `xml.etree.ElementTree.ParseError: not well-formed (invalid token): line 1, column 0`, i.e. the refusal body is empty or non-XML, so no `Code`/`Message` can be read.
  Why: every AWS SDK and every browser-side uploader parses the S3 REST error document to recover the error code. With no XML body the SDK surfaces a bare 403 with no code, so a caller cannot distinguish a bad signature from an authorization denial or an expired URL.
  Fix: the S3 presigned-URL/SigV4 verification path's error serializer — a signature-verification refusal on the object GET route must emit the S3 REST `<Error>` XML document, not an empty 403.
  Traces: glue__s3.fgac-job-run-system-logs-url-downloads-the-logs-object-from-s3

Cause 3 of 4: CreateTable for an Iceberg table at a location in a nonexistent bucket is refused with an emulator-authored message.
  AWS: Smithy: Glue CreateTable models `InvalidInputException` (client error, HTTP 400) among its errors; `OpenTableFormatInput.IcebergInput.MetadataOperation=CREATE` makes Glue write the first metadata file to S3 before cataloguing. Recorded behavior: the refusal is `InvalidInputException` whose message begins with the fixed text `Exception occurred while writing metadata file to S3: The specified bucket does not exist`, followed by the quoted S3 answer in the fixed form ` (Service: Amazon S3; ...; Error Code: NoSuchBucket; ...)`. The fixed text is the whole leading sentence; the only variable parts are the quoted S3 detail's per-request ids and status, which are not part of the template.
  Emulator: the message is `The Iceberg table metadata could not be written to s3://<bucket>/tables/<table>/metadata/<nnnnn>-<uuid>.metadata.json: The specified bucket does not exist (<bucket>)` — different fixed text, the object key and bucket spliced in, and no quoted `Service: Amazon S3 ... Error Code: NoSuchBucket` section. The code `InvalidInputException` is correct.
  Why: clients and Iceberg catalog libraries match on the `Error Code: NoSuchBucket` fragment to tell a missing bucket apart from a permissions failure or a metadata-writer bug; with that fragment absent the refusal is unclassifiable and retry/repair logic mis-routes.
  Fix: the Glue CreateTable handler's Iceberg metadata-materialisation branch — the message it raises when the S3 write fails must carry AWS's leading sentence and quote the underlying S3 error, not an emulator-authored sentence naming the metadata key.
  Traces: glue__s3.iceberg-create-table-at-a-location-in-a-missing-bucket-rejected

Cause 4 of 4: an Iceberg schema update through UpdateTable on a plain Hive table is refused with the wrong message.
  AWS: Smithy: Glue UpdateTable models `InvalidInputException` (client error, HTTP 400) and takes `UpdateOpenTableFormatInput`. Recorded behavior: applying an Iceberg schema update to a table that is not an Iceberg table answers `InvalidInputException` with the message `Input table is not an iceberg table: <table name> (type=<table type>)` — `Input table is not an iceberg table: ` and the ` (type=` / `)` wrapper are fixed text; the table name comes from the request and the type from the stored table (null for a plain Hive external table).
  Emulator: the message is `Glue table metadata filepath is null (Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: <uuid>; Proxy: null)` — entirely different fixed text, naming an internal metadata-filepath condition instead of the table, and appending a service/status/request-id trailer AWS does not put on this message.
  Why: a caller cannot tell from this message which table it addressed or that the table is simply not Iceberg; it reads as an internal fault, so a client retries rather than converting the table or correcting the request.
  Fix: the Glue UpdateTable handler's Iceberg branch — the not-an-Iceberg-table precondition must be checked by table type and refused with AWS's message naming the table and its type, before any metadata_location lookup.
  Traces: glue__s3.iceberg-schema-update-on-a-hive-table-rejected-and-writes-no-metadata

## Evidence
Cause 1 — glue__s3.etl-evaluate-data-quality-disabled-publishing-withholds-result:
  expected: one published data-quality result after the SUCCEEDED run with publishing at its default
  actual:   AssertionError: the job run published 0 results, expected 1: []

Cause 2 — glue__s3.fgac-job-run-system-logs-url-downloads-the-logs-object-from-s3:
  expected: HTTP 403 with XML <Error><Code>SignatureDoesNotMatch</Code><Message>The request signature we calculated does not match the signature you provided. Check your key and signing method.</Message>...</Error>
  actual:   HTTP 403 with a body that is not XML — xml.etree.ElementTree.ParseError: not well-formed (invalid token): line 1, column 0

Cause 3 — glue__s3.iceberg-create-table-at-a-location-in-a-missing-bucket-rejected:
  expected: ('InvalidInputException', 'Exception occurred while writing metadata file to S3: The specified bucket does not exist (Service: Amazon S3; ...; Error Code: NoSuchBucket; ...)')
  actual:   ('InvalidInputException', 'The Iceberg table metadata could not be written to s3://<bucket>/tables/orphan/metadata/00000-<uuid>.metadata.json: The specified bucket does not exist (<bucket>)')

Cause 4 — glue__s3.iceberg-schema-update-on-a-hive-table-rejected-and-writes-no-metadata:
  expected: ('InvalidInputException', 'Input table is not an iceberg table: <table> (type=null)')
  actual:   ('InvalidInputException', 'Glue table metadata filepath is null (Service: glue; Status Code: 400; Error Code: InvalidInputException; Request ID: <uuid>; Proxy: null)')

## Steps to Reproduce
1. Replay the behavioral suite and select the four checks listed in trace_ids.
2. Cause 1: create a bucket and a Glue 4.0 glueetl job whose script calls EvaluateDataQuality with publishing left at its default; StartJobRun, wait for SUCCEEDED, then list the data-quality results for the ruleset — the list is empty instead of holding one result.
3. Cause 2: start a fine-grained-access Glue 5.0 Spark job run, call GetSystemLogsForJobRun, take the returned presigned S3 URL, alter one character of its X-Amz-Signature query value and GET it — the 403 body is not XML.
4. Cause 3: CreateTable with OpenTableFormatInput={'IcebergInput': {'MetadataOperation': 'CREATE', 'Version': '2'}} and StorageDescriptor.Location pointing into a bucket that does not exist — inspect the InvalidInputException message.
5. Cause 4: create a plain EXTERNAL_TABLE (no OpenTableFormatInput), then UpdateTable with UpdateOpenTableFormatInput adding a column as an Iceberg schema update — inspect the InvalidInputException message.
