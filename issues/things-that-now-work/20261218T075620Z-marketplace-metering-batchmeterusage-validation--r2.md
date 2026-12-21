Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 4802031f22cfddb97b7b8a2ee8ae37a4d76e679f

# BatchMeterUsage accepts a usage record dated exactly 24 hours before now, which the model says is not accepted

_Filed: 2026-12-18T07:56:20Z_
_Operation: BatchMeterUsage | Class: validation_

> _Note: this issue was identified against the code base at commit `4802031f22cfddb97b7b8a2ee8ae37a4d76e679f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The reported-instant window for a `BatchMeterUsage` record is decided by `usage_instant_out_of_bounds`, which refuses an instant only when it is STRICTLY older than the backdating span: `timestamp_secs < now_secs - window.backdating_secs`. With `BATCH_METER_USAGE_BACKDATING_SECS = 24 * 3600`, a record whose `Timestamp` is exactly `now - 86400` is therefore inside the window and is metered (200, `Status: "Success"`, a ledger record written).

The operation's own model documentation states the bound with the opposite edge: "Usage records aren't accepted 24 hours or more after an event." A record submitted exactly 24 hours after its event is "24 hours or more after an event", so it must be refused with `TimestampOutOfBoundsException` ("After this grace period, we return a TimestampOutOfBoundsException error" / `TimestampOutOfBoundsException` — "The timestamp value passed in the UsageRecord is out of allowed range"), not metered.

The crate's constant is justified against a DIFFERENT, weaker sentence — `UsageRecord$Timestamp`, "Your application can meter usage for up to 24 hours in the past" — which is what the comment on `BATCH_METER_USAGE_BACKDATING_SECS` cites, and the same `<` comparison is shared with `MeterUsage`, where the inclusive edge is correct because that operation's model text is worded the other way round: "If you submit records more than six hours after events occur, the records won't be accepted" (more than six hours). So the one shared comparison is right for `MeterUsage`'s band and one second too generous for `BatchMeterUsage`'s, and nothing in the crate addresses the sharper sentence.

Impact is a one-second edge of the band, hence LOW: a record at exactly the 24-hour boundary is billed instead of being rejected, and because the whole batch is refused on an out-of-range record ("if any of the records are outside of the allowed range, the entire batch is not processed"), the divergence also decides the fate of every other record in that batch.

## Evidence

The comparison, in the shared helper both metering handlers call — `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state/usage_window.rs:86-92`:

    pub fn usage_instant_out_of_bounds(
        timestamp_secs: i64,
        now_secs: i64,
        window: UsageWindow,
    ) -> bool {
        if timestamp_secs > now_secs || timestamp_secs < now_secs - window.backdating_secs {
            return true;
        }

The span it is applied with for this operation — `.../src/state/usage_window.rs:19-23`:

    /// How far in the past a `BatchMeterUsage` record's timestamp may be.
    ///
    /// Cited: `UsageRecord$Timestamp` — "Your application can meter usage for up to 24
    /// hours in the past."
    pub const BATCH_METER_USAGE_BACKDATING_SECS: i64 = 24 * 3600;

and where the handler reaches it — `.../src/ops/batch_meter_usage.rs:392-403`:

    if let Some(message) = crate::state::usage_instant_problem(
        record.timestamp.secs(),
        now,
        crate::state::BATCH_METER_USAGE_WINDOW,
    ) {
        return Err(BatchMeterUsageErrorModeled::TimestampOutOfBoundsException(

The model sentence the code contradicts — `smithy_query(query="doc", shape="BatchMeterUsage")`:

    "Usage records should be submitted in quick succession following a recorded event. Usage records aren't accepted 24 hours or more after an event. At the end of each billing cycle, a 6-hour grace period applies. ... After this grace period, we return a TimestampOutOfBoundsException error."

and the differently-worded sentence for the sibling operation, which the SAME `<` comparison serves correctly — `smithy_query(query="doc", shape="MeterUsage")`:

    "If you submit records more than six hours after events occur, the records won't be accepted."

Test coverage: the inclusive edge is pinned, with no stated reason beyond the row label, in the helper's own unit table — `.../src/state/usage_window.rs:142-157`:

    let window = BATCH_METER_USAGE_WINDOW;
    let rows: &[(&str, i64, bool)] = &[
        ("now", 0, false),
        ("a second in the future", 1, true),
        ("one second inside the band", -window.backdating_secs + 1, false),
        ("exactly at the band's edge", -window.backdating_secs, false),
        ("one second past the band", -window.backdating_secs - 1, true),
    ];

so the `exactly at the band's edge` expectation is the single assertion that changes; `the_problem_names_the_offending_instant` (`:216-232`) uses `-BACKDATING_SECS - 1` and `-60` and is unaffected, as is the grace-period test at `:160-213` (its rows are decided by the billing-cycle clause, not the band — the test itself asserts they are all inside the band).

## Steps to Reproduce

1. Read `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state/usage_window.rs:91`: an instant is out of bounds only when `timestamp_secs < now_secs - window.backdating_secs`, so `timestamp_secs == now_secs - 86400` is inside the band for `BATCH_METER_USAGE_WINDOW`.
2. Evaluate the helper directly: `usage_instant_out_of_bounds(now - BATCH_METER_USAGE_BACKDATING_SECS, now, BATCH_METER_USAGE_WINDOW)` answers `false` (this is the `"exactly at the band's edge"` row pinned at `.../src/state/usage_window.rs:148`).
3. Over the wire: seed a published product P with dimension "Users" entitling buyer 315241236658 (as `src/state/catalog.rs:149-175` does), then POST `AWSMPMeteringService.BatchMeterUsage` with `{"ProductCode": P, "UsageRecords": [{"Timestamp": <server now - 86400>, "CustomerAWSAccountId": "315241236658", "Dimension": "Users", "Quantity": 1}]}` in the same whole second the handler reads its clock.
4. Observe HTTP 200 with `Results[0].Status == "Success"` and a minted `MeteringRecordId`, i.e. the record is metered, although the operation's model documentation says "Usage records aren't accepted 24 hours or more after an event" and that such a record is answered `TimestampOutOfBoundsException`.
5. Contrast with `MeterUsage`, where the same `<` comparison is correct: its model text refuses records "more than six hours after events occur", so an instant exactly `now - 6h` is rightly accepted — the one shared comparison cannot satisfy both wordings.
