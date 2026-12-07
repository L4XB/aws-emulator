Issue-Severity: HIGH
Issue-Gap-Class: error-response
Issue-Commit: 5b5d423dd740641ed58a3626dcab2db2d5db980b

# BatchMeterUsage de-duplicates on MeterUsage's hour bucket, so a second in-hour record is answered DuplicateRecord and its usage is dropped

_Filed: 2026-12-07T12:25:56Z_
_Operation: BatchMeterUsage | Class: error-response_

> _Note: this issue was identified against the code base at commit `5b5d423dd740641ed58a3626dcab2db2d5db980b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

BatchMeterUsage shares the ledger's de-duplication key with MeterUsage, and that key floors the reported instant to the HOUR (`dedup_key` -> `hour_bucket`). The hour rounding is a rule the crate itself cites to `MeterUsage` alone. The consequence for BatchMeterUsage is that two records for the same customer and dimension at DIFFERENT instants inside one hour (e.g. 12:00:05 and 12:30:40) collide:

* with a different quantity the second record is answered `Status: DuplicateRecord`, no `MeteringRecordId`, and nothing is written — the usage is silently lost;
* with the same quantity the second record is answered `Success` with the FIRST record's `MeteringRecordId` and again nothing is written, so one of the two events is never metered.

The model's own definition of that status names the TIME, not the hour: `UsageRecordResult$Status` — "DuplicateRecord- Indicates that the UsageRecord was invalid and not honored. A previously metered UsageRecord had the same customer, dimension, and time, but a different quantity." The handler's own module doc quotes that same sentence as the rule it implements, while the code under it compares hour buckets. The operation doc also expects several records per hour ("Usage records should be submitted in quick succession following a recorded event"), and `UsageRecord`'s doc keys a record on "a given product, customer, dimension and time".

Nothing in the crate justifies carrying MeterUsage's rounding into this operation: the constant that performs it is documented as MeterUsage's, and no comment, test or doc states that BatchMeterUsage shares it. The result is a per-record status whose documented trigger does not hold, plus lost ledger state.

## Evidence

Smithy, the documented trigger of the status the handler answers — `smithy_query(query="shape", shape="UsageRecordResult")`, member `Status`:
"DuplicateRecord- Indicates that the UsageRecord was invalid and not honored. A previously metered UsageRecord had the same customer, dimension, and time, but a different quantity."
and `smithy_query(query="shape", shape="UsageRecord")`: "A UsageRecord indicates a quantity of usage for a given product, customer, dimension and time."

The handler's own doc quotes that sentence as its rule — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/batch_meter_usage.rs:14-15:
```
//! * `DuplicateRecord` — "A previously metered UsageRecord had the same customer,
//!   dimension, and time, but a different quantity."
```

But the code it heads compares the HOUR — src/ops/batch_meter_usage.rs:488-500:
```
            let already_metered = state
                .dedup_entry(
                    &product_code,
                    license_arn.as_deref().unwrap_or_default(),
                    &customer,
                    &record.dimension,
                    timestamp_secs,
                )
                .cloned();
            let (status, metering_record_id) = match already_metered {
                Some(entry) if entry.quantity != quantity => {
                    (crate::state::STATUS_DUPLICATE_RECORD, None)
                }
```

…because the key floors the instant — src/state.rs:403-425:
```
/// The [`DedupKey`] for a reported usage instant: the timestamp is rounded DOWN to
/// the hour, as `MeterUsage`'s once-per-hour rule requires.
pub fn dedup_key(... timestamp_secs: i64) -> DedupKey {
    (..., hour_bucket(timestamp_secs))
}
...
pub fn hour_bucket(timestamp_secs: i64) -> i64 {
    timestamp_secs.div_euclid(USAGE_BUCKET_SECS)
}
```
and the bucket is cited to the OTHER operation — src/state.rs:55-59:
```
/// The number of seconds in the bucket `MeterUsage` de-duplicates within.
///
/// Cited: `MeterUsage` — "The Timestamp request parameter is rounded down to the
/// hour and used to enforce this once-per-hour rule for idempotency."
pub const USAGE_BUCKET_SECS: i64 = 3600;
```

Test coverage: no test exercises two in-hour records at DIFFERENT instants. `tests/all/metering_loop.rs:1180` meters at `now - 300` and the batch record pinned as `DuplicateRecord` at :1188 carries the SAME `now - 300` timestamp (the comment at :1205-1206 says "Same customer, dimension and hour", but the two instants are identical), and `batch_meter_usage_retry_replays_the_stored_record_ids` (:1271-1272, :1286) replays records with identical timestamps. So the hour-collapse is invisible to the suite and nothing pins it.

## Steps to Reproduce

1. Seed the engine state as `tests/all/metering_loop.rs::seeded` does (product `PRODUCT` with dimension `Users` and `CUSTOMER_BY_ACCOUNT` entitled).
2. POST `/` with `X-Amz-Target: AWSMPMeteringService.BatchMeterUsage` and body `{"ProductCode": "<PRODUCT>", "UsageRecords": [{"Timestamp": <now-600>, "CustomerAWSAccountId": "315241236658", "Dimension": "Users", "Quantity": 3}]}` — observe `Results[0].Status == "Success"` with a `MeteringRecordId`.
3. POST the same target again with a DIFFERENT instant inside the same wall-clock hour and a different quantity: `{"ProductCode": "<PRODUCT>", "UsageRecords": [{"Timestamp": <now-60>, "CustomerAWSAccountId": "315241236658", "Dimension": "Users", "Quantity": 7}]}`.
4. Observe `Results[0].Status == "DuplicateRecord"` with no `MeteringRecordId`, although no previously metered record had that record's time — and `state.metering_records.len() == 1`, so the 7 units are never metered.
5. Repeat step 3 with `Quantity: 3` (same quantity, different instant) and observe `Success` carrying the FIRST record's `MeteringRecordId` with still only one stored record.
