Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: b70e70604985438a024f2adf55ea0cb3a3646682

# MeterUsage applies the once-per-hour de-duplication even when the request carries a UNIQUE ClientToken, so a second report in the hour is refused DuplicateRequestException and its usage is lost

_Filed: 2026-12-10T05:30:33Z_
_Operation: MeterUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b70e70604985438a024f2adf55ea0cb3a3646682`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model gives `MeterUsage` TWO duplicate-validation regimes and says which one applies when a `ClientToken` is supplied: without one, the `Timestamp` is rounded down to the hour and only one report per (dimension, hour) is accepted; WITH an idempotency token the timestamp "is not rounded down to the hour and is not used for duplicate validation" and "Requests with duplicate Timestamps are aggregated as long as the ClientToken is unique".

The handler only ever implements the first regime. The `ClientToken` index is consulted for a token it has ALREADY seen (replay or 409 conflict); on a MISS — i.e. exactly the "ClientToken is unique" case the model says must aggregate — control falls through to the hour-bucket de-duplication index, which:

* answers `DuplicateRequestException` when the earlier record for that (product, customer, dimension, hour) carried a different quantity — nothing is written, so the newly reported usage is dropped even though the caller supplied a fresh idempotency token; and
* replays the EARLIER record's `MeteringRecordId` when the quantity happens to match, so two distinct reports collapse into one stored record.

So a caller that does exactly what the model instructs for the multiple-reports-per-hour regime (a unique `ClientToken` per report — which the model also notes the latest SDKs/CLI insert automatically) cannot report usage twice in one hour at all: the second call is a 400 and the ledger never grows. Nothing in the crate justifies carrying the hour rule into the token case: the constant that performs the rounding is cited to the NON-token sentence only, and the handler's own module doc describes the two paths without ever stating that the hour rule still holds for a request carrying a fresh token.

## Evidence

Smithy — `smithy_query(query="doc", shape="MeterUsage")`, the paragraph that governs a request carrying a `ClientToken` (also reproduced verbatim in the handler header, services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/meter_usage.rs:96-104):

> "For Amazon Bedrock AgentCore Runtime deployments, you can report usage multiple times per hour for the same dimension. You do not need to aggregate metering records by the hour. You must include an idempotency token in the ClientToken request parameter. If using an Amazon SDK or the Amazon Web Services CLI, you must use the latest version which automatically includes an idempotency token in the ClientToken request parameter so that the request is processed successfully. The Timestamp request parameter is not rounded down to the hour and is not used for duplicate validation. Requests with duplicate Timestamps are aggregated as long as the ClientToken is unique."

The handler consults the token index only for a token already recorded — src/ops/meter_usage.rs:388-406:
```
        if let Some(entry) = input
            .client_token
            .as_deref()
            .and_then(|token| state.idempotency.get(token))
        {
            if entry.request_fingerprint != fingerprint {
                return Err(MeterUsageErrorModeled::IdempotencyConflictException(
...
            return Ok(MeterUsageOutput {
                metering_record_id: Some(entry.metering_record_id.clone()),
            });
        }
```
and on a MISS (a unique token) the hour bucket decides anyway — src/ops/meter_usage.rs:408-433:
```
        // Already metered for this product, customer, dimension and hour: the same
        // quantity is the idempotent replay the model documents, a different one is a
        // duplicate request, because a recorded value cannot be modified.
        let already_metered = state
            .dedup_entry(
                &input.product_code,
                "",
                &customer,
                &input.usage_dimension,
                timestamp_secs,
            )
            .cloned();
        let metering_record_id = match already_metered {
            Some(entry) if entry.quantity != quantity => {
                return Err(MeterUsageErrorModeled::DuplicateRequestException(
```
The key the lookup uses floors the instant to the hour — src/state.rs:427-449:
```
/// The [`DedupKey`] for a reported usage instant: the timestamp is rounded DOWN to
/// the hour, as `MeterUsage`'s once-per-hour rule requires.
pub fn dedup_key(... timestamp_secs: i64) -> DedupKey {
    (... hour_bucket(timestamp_secs))
}
...
pub fn hour_bucket(timestamp_secs: i64) -> i64 {
    timestamp_secs.div_euclid(USAGE_BUCKET_SECS)
}
```
and the bucket is cited ONLY to the other regime's sentence — src/state.rs:67-71:
```
/// The number of seconds in the bucket `MeterUsage` de-duplicates within.
///
/// Cited: `MeterUsage` — "The Timestamp request parameter is rounded down to the
/// hour and used to enforce this once-per-hour rule for idempotency."
pub const USAGE_BUCKET_SECS: i64 = 3600;
```

Test coverage: nothing pins the unique-token case, so no test justifies the divergence. `tests/all/metering_loop.rs:1150-1240` (`meter_usage_deduplicates_within_the_reported_hour`) sends NO `ClientToken` at all (request body at :1165-1170), and `tests/all/metering_loop.rs:1245-1291` (`meter_usage_client_token_replays_or_conflicts`) only ever retries the SAME token (:1271, :1278-1288) — no row reports a second quantity in the same hour under a FRESH token.

## Steps to Reproduce

1. Seed the engine as tests/all/metering_loop.rs::seeded does: product PRODUCT published with dimension "Users" and the caller account in entitled_customers.
2. POST / with `X-Amz-Target: AWSMPMeteringService.MeterUsage`, signed with a security token, body {"ProductCode": "<PRODUCT>", "UsageDimension": "Users", "UsageQuantity": 10, "Timestamp": <now-600>, "ClientToken": "11111111-2222-4333-8444-000000000001"} — observe HTTP 200 and a MeteringRecordId, and one record in state.metering_records.
3. POST the same target again with a DIFFERENT, unique ClientToken and a second report for the same dimension inside the same hour: {"ProductCode": "<PRODUCT>", "UsageDimension": "Users", "UsageQuantity": 4, "Timestamp": <now-60>, "ClientToken": "11111111-2222-4333-8444-000000000002"}.
4. Observe HTTP 400 DuplicateRequestException (src/ops/meter_usage.rs:424-432) although the ClientToken is unique and the model says such requests are aggregated; state.metering_records.len() is still 1, so the 4 units are never metered.
5. Repeat step 3 with "UsageQuantity": 10 (same quantity, unique token) and observe HTTP 200 carrying the FIRST call's MeteringRecordId with still only one stored record — the second report is swallowed rather than aggregated.
