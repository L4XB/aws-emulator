Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 9cc922373a59e42d83c1fd4df3ba6669ac8ceafe

# An S3 write the object store refused with a code outside the absent/denied families is discarded, so the export reports SUCCEEDED (manifest + itemsCount) for objects nothing wrote

_Filed: 2026-12-08T19:54:46Z_
_Operation: StartDomainExport | Class: error-response_

> _Note: this issue was identified against the code base at commit `9cc922373a59e42d83c1fd4df3ba6669ac8ceafe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartDomainExport` writes the export's artifacts through this emulator's own Amazon S3 and maps a refused write onto the export's `failureCode`/`failureMessage`, which is what makes the terminal status the clock owes it `FAILED`. The mapping (`ExportFailure::refusing`) only records a failure for two answer families — `ObjectRead::Absent` and `ObjectRead::Denied`, i.e. the codes `NoSuchBucket`/`NoSuchKey`/`NoSuchVersion`/`NotFound` and `AccessDenied`/`AllAccessDisabled`. EVERY OTHER code the object store answers the write with lands in the `ObjectRead::Unreadable` arm, which records nothing and returns `None`. `run_export` then answers `None` to the handler, the handler records no failure, and `StoredExport::settle` moves the record to `SUCCEEDED`, sets `export_manifest` and publishes `itemsCount` — for an export whose artifacts were never written. The store's refusal is turned into a success and the caller is told its data is in the bucket.

This is reachable with input the model admits, without touching any bound:

1. `s3SseAlgorithm: "KMS"` with an `s3SseKmsKeyId` (modelled `@length(1, 2048)`, any text) that this emulator's KMS holds no key for. S3's `PutObject` relays KMS's own refusal with the code `KMS.NotFoundException` (`crate` s3: `put_object.rs:836-841` -> `sse_kms.rs:673-679`, `KMS_NOT_FOUND_CODE = "KMS.NotFoundException"`). That code is in neither family, so the export is reported SUCCEEDED while the bucket holds none of its objects. The crate's own request table already exercises exactly this request shape (`start_cases()` row "SSE-KMS with a key" with `arn:aws:kms:us-west-2:000000000000:key/1234abcd`), only against a router with no S3 mounted.
2. Any other answered refusal of the same write — e.g. S3's `KeyTooLongError` for a composed key the store will not store (`put_object.rs:1313-1320`) — behaves identically.

The handler path contradicts its own stated reason for existing: `run_export`'s doc justifies resolving the bucket up front because "reporting its data written would leave a caller believing in objects nothing ever wrote", and the discarding arm's own log line says "so no object was written" — and then the record is settled to SUCCEEDED with a manifest. NOTE for the triager: the open issue `20261207T043133Z-simpledbv2-startdomainexport-wrong-behavior` is a DIFFERENT cause (`record_export_failure` has no status guard, so a recorded failure can be stamped on a terminal record). This one is that no failure is recorded at all for an answered refusal outside the two code families; fixing the status guard does not fix it.

## Evidence

The rule the run doc states — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/domain_export_run.rs:342-349:
```
/// Write `objects` into `destination` through this emulator's own Amazon S3, answering the
/// failure the export carries when the store refused the write and `None` when the data is
/// in the bucket.
///
/// The bucket is RESOLVED first, with the operation Amazon S3 documents for exactly that
/// question ([`::service_common::s3_client::bucket_is_absent`]): an export pointed at a
/// bucket the store does not hold has nowhere to write, and reporting its data written
/// would leave a caller believing in objects nothing ever wrote.
```
The code that does exactly that — src/state/domain_export_run.rs:145-163 (the `Unreadable` arm logs "so no object was written" and records nothing):
```
        match ::service_common::s3_object_read::answered_refusal(error) {
            ObjectRead::Absent => Some(Self::no_such_bucket(bucket)),
            ObjectRead::Denied => Some(Self { code: "AccessDenied".to_string(), ... }),
            ObjectRead::Served(_) | ObjectRead::Unreadable | ObjectRead::Unanswered => {
                ::tracing::warn!(... "this emulator's Amazon S3 answered an export's write with nothing \
                     about the address it named, so no object was written");
                None
            }
        }
```
reached from the write loop — src/state/domain_export_run.rs:386-388:
```
        if let Err(error) = write.send().await {
            return ExportFailure::refusing(&error, &destination.bucket, &object.key);
        }
```
Which codes the two recorded families are — services/common/src/s3_object_read.rs:61-65 and 143-163:
```
pub const OBJECT_ABSENT_CODES: &[&str] = &["NoSuchBucket", "NoSuchKey", "NoSuchVersion", "NotFound"];
pub const OBJECT_DENIED_CODES: &[&str] = &["AccessDenied", "AllAccessDisabled"];
...
    if OBJECT_ABSENT_CODES.contains(&code) { return ObjectRead::Absent; }
    if OBJECT_DENIED_CODES.contains(&code) { return ObjectRead::Denied; }
    ... ObjectRead::Unreadable
```
The handler that drops the answer — src/ops/start_domain_export.rs:415-437:
```
        let refused =
            crate::state::domain_export_run::run_export(ctx, &region, &destination, &objects)
                .await;
...
            if let Some(failure) = &refused {
                store.record_export_failure(&export_arn, failure);
            }
```
What the record then publishes — src/state.rs:245-264 (`StoredExport::settle`):
```
        if self.export_status == STATUS_IN_PROGRESS && now >= self.succeeded_due_at {
            if self.failure_code.is_some() { self.export_status = STATUS_FAILED.to_string(); return; }
            self.export_status = STATUS_SUCCEEDED.to_string();
            self.export_manifest = Some(self.reported_manifest_key());
            self.export_data_cutoff_time = Some(self.data_snapshot_at);
        }
```
The code the object store really answers an SSE-KMS write it cannot perform with — services/service-com-amazonaws-s3-amazons3/src/state/sse_kms.rs:345 and 673-679:
```
pub const KMS_NOT_FOUND_CODE: &str = "KMS.NotFoundException";
...
fn not_found(region: &str, reference: &str) -> Relay {
    Relay { code: KMS_NOT_FOUND_CODE, status: KMS_NOT_FOUND_STATUS, message: kms_store::key_not_found_message(region, reference) }
}
```
relayed by the write — services/service-com-amazonaws-s3-amazons3/src/ops/put_object.rs:831-842:
```
        let resolved_key = match crate::state::sse_kms::write_key(...) {
            crate::state::sse_kms::WriteKey::Refused(relay) => {
                return Err(crate::scaffolded::Scaffolded::unmodeled(relay.code, relay.status, relay.message))
            }
```
The request shape the crate itself exercises (against a router with no S3, so the refusal never happens) — tests/all/domain_export_lifecycle.rs:341-343:
```
        StartCase::new("SSE-KMS with a key", "invoices", "InvoiceExports")
            .sse("KMS")
            .kms_key("arn:aws:kms:us-west-2:000000000000:key/1234abcd"),
```
Test coverage: no test in the crate ever observes a FAILED export — `grep -n 'FAILED' tests/all/*.rs` matches only the assertion text at tests/all/domain_export_lifecycle.rs:487 ("failureCode belongs to a FAILED export"), and the clock test pins the success path for a router with no S3 at all (tests/all/domain_export_lifecycle.rs:1049-1102, `emulator_with_domains(&["clocked"])`, asserting `exportStatus: SUCCEEDED`, the manifest key and `itemsCount`). So the answered-refusal case is untested in either direction.

## Steps to Reproduce

1. Assemble an emulator that mounts simpledbv2 together with Amazon S3 and KMS (tests/all/export_artifact_set.rs already assembles simpledbv2 + S3 to inspect the written artifacts).
2. Create the destination bucket through S3 CreateBucket, and the domain through the 2009-04-15 CreateDomain on the sdb endpoint (POST "/" with Action=CreateDomain&Version=2009-04-15&DomainName=orders), then write an item with PutAttributes.
3. Call POST /v2/StartDomainExport with {"domainName":"orders","s3Bucket":"<the bucket>","s3SseAlgorithm":"KMS","s3SseKmsKeyId":"arn:aws:kms:us-east-1:000000000000:key/1234abcd"} — a key reference KMS holds no key for, and the same request shape as the crate's own "SSE-KMS with a key" row.
4. S3 refuses the export's first PutObject with code KMS.NotFoundException (put_object.rs:836-841 relaying sse_kms.rs:673-679); answered_refusal classifies it ObjectRead::Unreadable (services/common/src/s3_object_read.rs:157-163), so ExportFailure::refusing answers None and StartDomainExport records no failure.
5. Poll GetExport with the returned exportArn until the status leaves IN_PROGRESS (past SUCCEEDED_SPAN): observe exportStatus "SUCCEEDED", an exportManifest, itemsCount 100 and NO failureCode/failureMessage.
6. List the bucket (S3 ListObjectsV2 under the export's prefix): it holds none of the export's artifacts — no _started marker, no data file, no manifest — so the service reported a completed export, and a manifest, for objects nothing ever wrote.
7. Repeat with any other answered refusal of the same write (e.g. a key the store refuses with KeyTooLongError, put_object.rs:1313-1320) and observe the same SUCCEEDED answer.
