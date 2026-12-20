Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__s3tables.table-warehouse-location-serves-object-writes-and-metadata-reads s3__s3tables.table-warehouse-bucket-refuses-listing-and-object-delete
Issue-Key: s3__s3tables|PutObject|NoSuchBucket
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# s3__s3tables: a table's warehouseLocation bucket does not exist in S3 — every object write/read against the warehouse is refused NoSuchBucket

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTable

## Description
One root cause, grounded in both failing s3__s3tables checks.

Cause 1 of 1: GetTable reports a well-formed warehouseLocation (and metadataLocation under it) for a table, but no such bucket exists in the S3 emulator, so the very first S3 call against it is refused with NoSuchBucket. Failing check ids: s3__s3tables.table-warehouse-location-serves-object-writes-and-metadata-reads; s3__s3tables.table-warehouse-bucket-refuses-listing-and-object-delete.
AWS: Smithy: GetTable (GET /get-table) outputs warehouseLocation (WarehouseLocation, @required, len 1..2048) and metadataLocation (MetadataLocation, len 1..2048). The model does not say what stands at those locations, so the storage behavior is recorded behavior only: in AWS a table's warehouseLocation is real S3 storage named s3://<table-id>--table-s3, and the ordinary S3 API serves it — PutObject under data/ answers 200 with an ETag, HeadObject and GetObject return the bytes and that ETag, and the metadata object at metadataLocation (<warehouse>/metadata/<...>.metadata.json) is readable and describes the table's own schema and location. That storage is restricted, not absent: ListObjectsV2 on it is refused with HTTP 405, Code MethodNotAllowed, Message "The specified method is not allowed against this resource.", and DeleteObject with HTTP 403, Code AccessDenied, Message "Access Denied" (all fixed text for those S3 error classes), while the object stays readable and unchanged after the refused delete.
Emulator: s3tables mints the warehouse name as a formatted string only (services/service-com-amazonaws-s3tables-s3tablebuckets/src/state.rs, warehouse_location(): "s3://{table_id}--table-s3") and never creates that bucket in the S3 emulator or writes any object into it. Both checks pass the shape assertions on warehouseLocation/metadataLocation and then fail on their first S3 call:
  botocore.errorfactory.NoSuchBucket: An error occurred (NoSuchBucket) when calling the PutObject operation: The specified bucket does not exist
That is HTTP 404, Code NoSuchBucket, Message "The specified bucket does not exist" (fixed text for S3's no-such-bucket class, with the bucket name carried in the response's BucketName element — here the warehouse bucket the s3tables emulator itself just named). Because the bucket does not exist at all, the warehouse's restrictions cannot be observed either: the 405 on ListObjectsV2 and the 403 on DeleteObject can never be reached.
Why: the S3 Tables data plane is unusable. Every Iceberg engine and every ETL job reads a table by taking warehouseLocation/metadataLocation from GetTable (or GetTableMetadataLocation) and then calling S3 on it; against this emulator that first call fails with NoSuchBucket, which a client reasonably interprets as "the table bucket was deleted". Writers that stage data files under the warehouse's data/ prefix cannot write at all, and code that relies on the warehouse refusing ListObjectsV2 (405) and DeleteObject (403) sees a plain not-found instead, so it cannot distinguish a restricted warehouse from a missing one.
Fix: the s3tables table/table-bucket state and whatever stands up a table's warehouse storage in S3 — creating a table must materialise its warehouse bucket (or serve it on demand) in the S3 emulator, together with the metadata object at the metadataLocation GetTable reports, and that bucket must carry the warehouse restrictions (ListObjectsV2 → 405 MethodNotAllowed, DeleteObject → 403 AccessDenied) while serving PutObject/HeadObject/GetObject normally. What must not happen is reporting a required location at which nothing exists. Related open issue 20261215T075507Z-s3tables-a-succeeded-table-migration-leaves-no-objects.md names the same missing warehouse storage for the MIGRATION commit path only; it does not cover a plainly created table's warehouse or the warehouse's own refusals, and these two checks are not listed by it.
Traces: s3__s3tables.table-warehouse-location-serves-object-writes-and-metadata-reads (PutObject on <warehouse>/data/stock-batch-1.json); s3__s3tables.table-warehouse-bucket-refuses-listing-and-object-delete (PutObject on <warehouse>/data/refusal-control.txt). Emulator code: services/service-com-amazonaws-s3tables-s3tablebuckets/src/state.rs warehouse_location(); services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/get_table.rs.

## Evidence
Expected (AWS), both checks: GetTable returns warehouseLocation matching s3://[a-z0-9-]+--table-s3 and metadataLocation <warehouse>/metadata/<...>.metadata.json; s3.PutObject(Bucket=<warehouse netloc>, Key="data/<name>", Body=<bytes>) → HTTP 200 with an ETag; HeadObject/GetObject return the same length, ETag and bytes; GetObject on the metadata key returns a JSON document whose "location" equals the warehouse location and whose schemas[0].fields match the table's created schema. ListObjectsV2 on the warehouse → (MethodNotAllowed, "The specified method is not allowed against this resource.", 405); DeleteObject on the warehouse → (AccessDenied, "Access Denied", 403), after which HeadObject/GetObject still return the original bytes and ETag.

Actual (emulator): GetTable's warehouseLocation and metadataLocation have the right shape, but the first S3 call against the warehouse bucket fails:
  botocore.errorfactory.NoSuchBucket: An error occurred (NoSuchBucket) when calling the PutObject operation: The specified bucket does not exist
(HTTP 404, Code NoSuchBucket, Message "The specified bucket does not exist"). No warehouse bucket and no metadata object were ever created; warehouse_location() in src/state.rs only formats the string "s3://{table_id}--table-s3".

## Steps to Reproduce
1. s3tables CreateTableBucket(name=<unique>) and note the returned ARN.
2. CreateNamespace(tableBucketARN=<arn>, namespace=["inventory"]).
3. CreateTable(tableBucketARN=<arn>, namespace="inventory", name="stock", format="ICEBERG", metadata={"iceberg":{"schema":{"fields":[{"name":"sku","type":"string","required":true},{"name":"qty","type":"int"}]}}}).
4. GetTable(tableBucketARN=<arn>, namespace="inventory", name="stock") and take warehouseLocation (s3://<table-id>--table-s3) and metadataLocation.
5. s3 PutObject(Bucket=<netloc of warehouseLocation>, Key="data/stock-batch-1.json", Body=b'{"sku": "A-1", "qty": 3}\n') — the emulator answers 404 NoSuchBucket "The specified bucket does not exist"; AWS answers 200 with an ETag.
6. (Unreachable against the emulator, same setup) s3 GetObject on the metadataLocation key, then ListObjectsV2(Bucket=<warehouse>) expecting 405 MethodNotAllowed and DeleteObject(Bucket=<warehouse>, Key=...) expecting 403 AccessDenied with the object still readable afterwards.
